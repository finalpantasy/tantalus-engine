//! Field data the chain and the live client both load: the event-id
//! tables from the Memoria source, field dialog text, and walkmeshes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Parses `{id, "EVT_NAME"},` rows of Memoria's `FF9DBAll.EventDB`.
pub fn parse_event_db(source: &str) -> BTreeMap<i32, String> {
    let mut table = BTreeMap::new();
    for line in source.lines() {
        let Some(body) = line.trim().strip_prefix('{') else {
            continue;
        };
        let Some((id, rest)) = body.split_once(',') else {
            continue;
        };
        let Ok(id) = id.trim().parse::<i32>() else {
            continue;
        };
        let mut quoted = rest.split('"');
        let (Some(_), Some(name)) = (quoted.next(), quoted.next()) else {
            continue;
        };
        table.insert(id, name.to_owned());
    }
    table
}

/// Per-field text facts the scripted player needs.
#[derive(Default)]
pub struct FieldTextInfo {
    pub signals: BTreeMap<u16, Vec<i32>>,
    /// Text ids that contain a `[CHOO]` choice list.
    pub choices: BTreeSet<u16>,
    /// Text ids whose choice list takes the script's mask (`[PCHM]`).
    pub masked_choices: BTreeSet<u16>,
    /// Literal text of each entry (tags dropped), for the trace record.
    pub plain: BTreeMap<u16, String>,
    /// How each entry lays out as a dialog window.
    pub layouts: BTreeMap<u16, TextLayout>,
    /// The parsed entries, for the dialog renderer.
    pub entries: BTreeMap<u16, tantalus_assets::pc::mes::MesEntry>,
}

/// A dialog text reduced to what a window draws: its rows (control codes
/// interpreted or dropped), the size and position its tags ask for and where
/// its choice list starts. Only the first page is kept (`[PAGE]` ends it).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextLayout {
    pub rows: Vec<String>,
    /// `[STRT=width,lines]`: window width in PSX pixels and text line count.
    pub size: Option<(i32, i32)>,
    /// `[MPOS=x,y]`: fixed window position.
    pub position: Option<(i32, i32)>,
    /// First row of the `[CHOO]` list; the rows after it are the answers.
    pub choice_row: Option<usize>,
}

/// Default name a party or character tag stands for in a dialog window.
fn tag_name(keyword: &str) -> &'static str {
    match keyword {
        "ZDNE" | "1" => "Zidane",
        "VIVI" | "2" => "Vivi",
        "DGGR" | "3" => "Dagger",
        "STNR" | "4" => "Steiner",
        "FRYA" | "5" => "Freya",
        "QUIN" | "6" => "Quina",
        "EIKO" | "7" => "Eiko",
        "AMRT" | "8" => "Amarant",
        _ => "Zidane",
    }
}

/// Reads a text entry's tokens into a window layout. Memoria:
/// `Dialog.Phrase`/`TextParser` (`[STRT]`, `[MPOS]`, `[CHOO]`, `[PAGE]`).
pub fn text_layout(tokens: &[tantalus_assets::pc::mes::MesToken]) -> TextLayout {
    use tantalus_assets::pc::mes::MesToken;
    let mut layout = TextLayout::default();
    let mut rows = vec![String::new()];
    let pair = |params: &[String]| -> Option<(i32, i32)> {
        Some((params.first()?.parse().ok()?, params.get(1)?.parse().ok()?))
    };
    for token in tokens {
        match token {
            MesToken::Text { text } => {
                for (index, part) in text.split('\n').enumerate() {
                    if index > 0 {
                        rows.push(String::new());
                    }
                    if let Some(row) = rows.last_mut() {
                        row.push_str(part);
                    }
                }
            }
            MesToken::Tag(tag) => match tag.code.as_str() {
                "DialogSize" => layout.size = pair(&tag.params),
                "Position" => layout.position = pair(&tag.params),
                "Choice" => layout.choice_row = Some(rows.len() - 1),
                "NewPage" => break,
                "CharacterName" | "Party" => {
                    let name = tag_name(tag.params.first().map_or("", String::as_str));
                    if let Some(row) = rows.last_mut() {
                        row.push_str(name);
                    }
                }
                "Variable" => {
                    if let Some(row) = rows.last_mut() {
                        row.push('0');
                    }
                }
                "Item" => {
                    if let Some(row) = rows.last_mut() {
                        row.push_str("Item");
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    let mut choice_row = layout.choice_row;
    let mut kept = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let row = row.split_whitespace().collect::<Vec<_>>().join(" ");
        if row.is_empty() {
            // Blank rows before the text or choices are layout only.
            if choice_row.is_some_and(|start| index < start) {
                choice_row = choice_row.map(|start| start - 1);
            }
            continue;
        }
        kept.push(row);
    }
    layout.rows = kept;
    layout.choice_row = choice_row;
    layout
}

/// Field dialog text, for the `[SIGL=n]` signals windows raise.
///
/// Memoria loads `EmbeddedAsset/Text/<lang>/Field/<zone>.mes`, where the zone
/// is `EventEngineUtils.eventIDToMESID[fldMapNo]` (`HonoluluFieldMain`,
/// `FF9TextTool.UpdateFieldText`). The path resolves through the Unity
/// `ResourceManager` container in `mainData`. The map table is read at run
/// time from the pinned Memoria source, not copied here.
pub struct FieldText {
    data_dir: PathBuf,
    language: String,
    zones: BTreeMap<i32, i32>,
    /// Lower-case resource path -> (file name, path id).
    container: BTreeMap<String, (String, i64)>,
}

impl FieldText {
    pub fn open(data_dir: &Path, map_source: &str, language: String) -> Result<Self, String> {
        use tantalus_assets::pc::resource_container::{
            RESOURCE_MANAGER_CLASS_ID, parse_resource_container,
        };
        use tantalus_assets::pc::serialized_inventory::StandaloneSerialized;
        let main = data_dir.join("mainData");
        let mut file = StandaloneSerialized::open(&main).map_err(|error| error.to_string())?;
        let manager = file
            .objects()
            .iter()
            .find(|object| object.class_id == RESOURCE_MANAGER_CLASS_ID)
            .cloned()
            .ok_or("mainData has no ResourceManager")?;
        let bytes = file
            .read_object(&manager)
            .map_err(|error| error.to_string())?;
        let externals = file.inventory().external_paths.clone();
        let mut container = BTreeMap::new();
        for entry in parse_resource_container(&bytes, &main.display().to_string())
            .map_err(|error| error.to_string())?
        {
            let file_name = match usize::try_from(entry.file_id) {
                Ok(0) => "mainData".to_owned(),
                Ok(index) => match externals.get(index - 1) {
                    Some(path) => path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned(),
                    None => continue,
                },
                Err(_) => continue,
            };
            container.insert(entry.path.to_lowercase(), (file_name, entry.path_id));
        }
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            language,
            zones: parse_mes_map(map_source),
            container,
        })
    }

    /// Reads and parses the `.mes` resource `key` from the Unity container.
    fn read_mes(&self, key: &str) -> Result<tantalus_assets::pc::mes::MesFile, String> {
        use tantalus_assets::pc::mes::parse_mes_bytes;
        let script = self.read_text_bytes(key)?;
        parse_mes_bytes(&script, key).map_err(|error| error.to_string())
    }

    /// The bytes of the text resource `key` from the Unity container.
    fn read_text_bytes(&self, key: &str) -> Result<Vec<u8>, String> {
        use tantalus_assets::pc::serialized_inventory::StandaloneSerialized;
        let (file_name, path_id) = self
            .container
            .get(key)
            .or_else(|| self.container.get(&format!("{key}.mes")))
            .ok_or_else(|| format!("resource `{key}` not in the container"))?;
        let path = self.data_dir.join(file_name);
        let mut file = StandaloneSerialized::open(&path).map_err(|error| error.to_string())?;
        let object = file
            .objects()
            .iter()
            .find(|object| object.path_id == *path_id)
            .cloned()
            .ok_or_else(|| format!("{file_name} has no object {path_id}"))?;
        let asset = file
            .read_text_asset(&object)
            .map_err(|error| error.to_string())?;
        Ok(asset.script)
    }

    /// The field location names by field id (`LocationNameImporter.LoadInternal`:
    /// `Location/loc_name.mes`, one `id:name` line each, with `FF9TextTool.RemoveOpCode`), the
    /// names the save screen shows (`FF9TextTool.LocationName`).
    pub fn location_names(&self) -> Result<BTreeMap<i32, String>, String> {
        let key = format!("embeddedasset/text/{}/location/loc_name", self.language);
        let bytes = self.read_text_bytes(&key)?;
        Ok(parse_location_names(&String::from_utf8_lossy(&bytes)))
    }

    /// Item names by item id (`ItemImporter`: `Item/itm_name.mes`), for the
    /// `[ITEM]` tag.
    pub fn item_names(&self) -> Result<BTreeMap<i32, String>, String> {
        self.names("item/itm_name")
    }

    /// Plain text of every entry of a text asset under
    /// `embeddedasset/text/<language>/`, by entry id (for example
    /// `ability/aa_name`).
    pub fn names(&self, asset: &str) -> Result<BTreeMap<i32, String>, String> {
        use tantalus_assets::pc::mes::MesToken;
        let mes = self.read_mes(&format!("embeddedasset/text/{}/{asset}", self.language))?;
        Ok(mes
            .entries
            .iter()
            .map(|entry| {
                let name: String = entry
                    .tokens
                    .iter()
                    .filter_map(|token| match token {
                        MesToken::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                (entry.id, name.trim().to_owned())
            })
            .collect())
    }

    /// The game's UI text table (`Localization`, the `Localization.txt` TextAsset in
    /// `resources.assets`: `KEY,English(US),...` rows with a `Symbol` row naming each column) in
    /// this language, by key. `\n` is a line break; button tags (`[DBTN=LEFT]`) become words
    /// and other tags are dropped, as the plain text of the Config screen's help lines.
    pub fn ui_text(&self) -> Result<BTreeMap<String, String>, String> {
        use tantalus_assets::pc::serialized_inventory::StandaloneSerialized;
        let (file_name, path_id) = self
            .container
            .iter()
            .find(|(key, _)| {
                key.rsplit('/')
                    .next()
                    .is_some_and(|name| name.starts_with("localization"))
            })
            .map(|(_, value)| value.clone())
            .ok_or("no Localization text in the container")?;
        let mut file = StandaloneSerialized::open(&self.data_dir.join(&file_name))
            .map_err(|error| error.to_string())?;
        let object = file
            .objects()
            .iter()
            .find(|object| object.path_id == path_id)
            .cloned()
            .ok_or_else(|| format!("{file_name} has no object {path_id}"))?;
        let asset = file
            .read_text_asset(&object)
            .map_err(|error| error.to_string())?;
        Ok(parse_ui_text(
            &String::from_utf8_lossy(&asset.script),
            &self.language,
        ))
    }

    /// Like [`Self::names`] for texts with line breaks and name tags (item and key item help,
    /// `FF9TextTool.ItemHelpDescription`): the lines are kept, a character or party tag stands
    /// for the default name, other tags are dropped.
    pub fn menu_text(&self, asset: &str) -> Result<BTreeMap<i32, String>, String> {
        use tantalus_assets::pc::mes::MesToken;
        let mes = self.read_mes(&format!("embeddedasset/text/{}/{asset}", self.language))?;
        Ok(mes
            .entries
            .iter()
            .map(|entry| {
                let mut text = String::new();
                for token in &entry.tokens {
                    match token {
                        MesToken::Text { text: part } => text.push_str(part),
                        MesToken::Tag(tag)
                            if matches!(tag.code.as_str(), "CharacterName" | "Party") =>
                        {
                            text.push_str(tag_name(tag.params.first().map_or("", String::as_str)));
                        }
                        _ => {}
                    }
                }
                let lines: Vec<&str> = text.lines().map(str::trim).collect();
                (entry.id, lines.join("\n").trim().to_owned())
            })
            .collect())
    }

    /// The battle text of battle `battle` (`FF9TextTool.GetBattleText`,
    /// `Battle/<id>.mes`): the enemy type names, then the attack names.
    pub fn battle_text(&self, battle: i32) -> Result<Vec<String>, String> {
        use tantalus_assets::pc::mes::MesToken;
        let mes = self.read_mes(&format!(
            "embeddedasset/text/{}/battle/{battle}",
            self.language
        ))?;
        Ok(mes
            .entries
            .iter()
            .map(|entry| {
                let name: String = entry
                    .tokens
                    .iter()
                    .filter_map(|token| match token {
                        MesToken::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                name.trim().to_owned()
            })
            .collect())
    }

    /// `[SIGL]` values and choice texts for one field map, or why none were
    /// loaded.
    pub fn info(&self, map: i32) -> Result<FieldTextInfo, String> {
        use tantalus_assets::pc::mes::MesToken;
        let zone = self
            .zones
            .get(&map)
            .ok_or_else(|| format!("map {map} has no eventIDToMESID entry"))?;
        let key = format!("embeddedasset/text/{}/field/{zone}", self.language);
        let mes = self.read_mes(&key)?;
        let mut info = FieldTextInfo::default();
        for entry in &mes.entries {
            let Ok(id) = u16::try_from(entry.id) else {
                continue;
            };
            let plain: String = entry
                .tokens
                .iter()
                .filter_map(|token| match token {
                    MesToken::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            info.plain.insert(id, plain);
            info.layouts.insert(id, text_layout(&entry.tokens));
            info.entries.insert(id, entry.clone());
            if entry
                .tokens
                .iter()
                .any(|token| matches!(token, MesToken::Tag(tag) if tag.code == "Choice"))
            {
                info.choices.insert(id);
            }
            if entry
                .tokens
                .iter()
                .any(|token| matches!(token, MesToken::Tag(tag) if tag.code == "PreChooseMask"))
            {
                info.masked_choices.insert(id);
            }
            let values: Vec<i32> = entry
                .tokens
                .iter()
                .filter_map(|token| match token {
                    MesToken::Tag(tag) if tag.code == "Signal" => tag.params.first()?.parse().ok(),
                    // `DialogBoxSymbols`: both increase tags raise
                    // `OnSignal(-1)`, which adds one to `gMesSignal`.
                    MesToken::Tag(tag)
                        if tag.code == "IncreaseSignal" || tag.code == "IncreaseSignalEx" =>
                    {
                        Some(-1)
                    }
                    _ => None,
                })
                .collect();
            if !values.is_empty() {
                info.signals.insert(id, values);
            }
        }
        Ok(info)
    }
}

/// `EventEngineUtils.eventIDToMESID` entries (`{map, zone},`), read from the
/// Memoria source after the dictionary's declaration.
pub fn parse_mes_map(source: &str) -> BTreeMap<i32, i32> {
    let Some(start) = source.find("eventIDToMESID") else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for line in source[start..].lines().skip(1) {
        let line = line.trim();
        if line.starts_with("};") {
            break;
        }
        let Some(body) = line.strip_prefix('{') else {
            continue;
        };
        let mut parts = body.trim_end_matches(',').trim_end_matches('}').split(',');
        if let (Some(Ok(map_no)), Some(Ok(zone))) = (
            parts.next().map(|part| part.trim().parse()),
            parts.next().map(|part| part.trim().parse()),
        ) {
            map.insert(map_no, zone);
        }
    }
    map
}

/// `EventEngineUtils.eventIDToFBGID` entries (`{map, "FBG_..."},`), read
/// from the Memoria source after the dictionary's declaration.
pub fn parse_background_map(source: &str) -> BTreeMap<i32, String> {
    let Some(start) = source.find("eventIDToFBGID") else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for line in source[start..].lines().skip(1) {
        let line = line.trim();
        if line.starts_with("};") {
            break;
        }
        let Some(body) = line.strip_prefix('{') else {
            continue;
        };
        let Some((id, rest)) = body.split_once(',') else {
            continue;
        };
        let Ok(id) = id.trim().parse::<i32>() else {
            continue;
        };
        if let Some(name) = rest.split('"').nth(1) {
            map.insert(id, name.to_owned());
        }
    }
    map
}

/// Finds the field bundle that registers `name` and loads its walkmesh.
pub fn load_navigation(
    bundles: &[PathBuf],
    name: &str,
) -> Result<tantalus_contracts::FieldNavigationMesh, String> {
    for bundle in bundles {
        if !bundle.exists() {
            continue;
        }
        match tantalus_assets::pc::bundled_field::load_field_navigation(bundle, name) {
            Ok(Some(mesh)) => return Ok(mesh),
            Ok(None) => {}
            Err(error) => return Err(format!("{}: {error}", bundle.display())),
        }
    }
    Err(format!("no field bundle registers `{name}`"))
}

/// The field's cameras (`BGSCENE_DEF.cameraList`), from the first bundle that registers `name`.
pub fn load_cameras(
    bundles: &[PathBuf],
    name: &str,
) -> Result<Vec<tantalus_contracts::LegacyFieldCamera>, String> {
    for bundle in bundles {
        if !bundle.exists() {
            continue;
        }
        match tantalus_assets::pc::bundled_field::load_field_cameras(bundle, name) {
            Ok(Some(cameras)) => return Ok(cameras),
            Ok(None) => {}
            Err(error) => return Err(format!("{}: {error}", bundle.display())),
        }
    }
    Err(format!("no field bundle registers `{name}`"))
}

/// The field's tile animations in their post-load state and its camera
/// count, from the first bundle that registers `name`.
pub fn load_tile_animations(
    bundles: &[PathBuf],
    name: &str,
) -> Result<(Vec<tantalus_game::field::tile_animation::TileAnimation>, u8), String> {
    for bundle in bundles {
        if !bundle.exists() {
            continue;
        }
        match tantalus_assets::pc::bundled_field::load_field_animations(bundle, name) {
            Ok(Some((animations, cameras))) => {
                let animations = animations
                    .into_iter()
                    .map(|animation| {
                        tantalus_game::field::tile_animation::TileAnimation::from_file(
                            animation.camera,
                            animation.frames,
                        )
                    })
                    .collect();
                return Ok((animations, u8::try_from(cameras).unwrap_or(u8::MAX)));
            }
            Ok(None) => {}
            Err(error) => return Err(format!("{}: {error}", bundle.display())),
        }
    }
    Err(format!("no field bundle registers `{name}`"))
}

/// `LocationNameImporter.LoadInternal`: `id:name` lines; `[..]` and `{..}` codes removed
/// (`FF9TextTool.RemoveOpCode`); a later line for the same id wins.
pub fn parse_location_names(text: &str) -> BTreeMap<i32, String> {
    let mut names = BTreeMap::new();
    for line in text.split('\n') {
        let line = line.replace('\r', "");
        let Some((id, name)) = line.split_once(':') else {
            continue;
        };
        let Ok(id) = id.trim().parse::<i32>() else {
            continue;
        };
        names.insert(id, remove_op_codes(name));
    }
    names
}

/// `FF9TextTool.RemoveOpCode`: drops every `[..]` and `{..}` run.
fn remove_op_codes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut close = None;
    for c in text.chars() {
        match close {
            Some(end) if c == end => close = None,
            Some(_) => {}
            None if c == '[' => close = Some(']'),
            None if c == '{' => close = Some('}'),
            None => out.push(c),
        }
    }
    out
}

/// `Localization.txt`'s `KEY,English(US),...` rows (quoted fields may hold line breaks) as
/// plain text for `language` (`us`, `uk`, ...); see [`FieldText::ui_text`].
pub fn parse_ui_text(csv: &str, language: &str) -> BTreeMap<String, String> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let (mut row, mut field, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = csv.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    let column = rows
        .iter()
        .find(|row| row.first().is_some_and(|key| key == "Symbol"))
        .and_then(|row| {
            row.iter()
                .position(|symbol| symbol.eq_ignore_ascii_case(language))
        })
        .unwrap_or(1);
    rows.iter()
        .filter_map(|row| Some((row.first()?.clone(), plain_ui_text(row.get(column)?))))
        .collect()
}

/// A UI text without its tags: `\n` breaks the line, a left/right pair of button tags reads
/// "Left/Right", other button tags read as the button, everything else in brackets goes.
fn plain_ui_text(text: &str) -> String {
    let text = text
        .replace("\\n", "\n")
        .replace('\u{2b9}', "'")
        .replace("[DBTN=LEFT] [DBTN=RIGHT]", "[DBTN=LEFT][DBTN=RIGHT]")
        .replace("[DBTN=LEFT][DBTN=RIGHT]", "Left/Right");
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find(']') else {
            rest = "";
            break;
        };
        let tag = &rest[start + 1..start + end];
        if let Some(("CBTN" | "DBTN", name)) = tag.split_once('=') {
            let name = name.to_ascii_lowercase();
            let mut chars = name.chars();
            if let Some(first) = chars.next() {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
            }
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    out.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use tantalus_assets::pc::mes::tokenize;

    #[test]
    fn location_names_drop_their_codes() {
        let names = parse_location_names(
            "300:[STRT=22,1]Ice Cavern/Entrance[ENDN]\r\n301:{W40}Ice Path\nnot a line\n",
        );
        assert_eq!(
            names.get(&300).map(String::as_str),
            Some("Ice Cavern/Entrance")
        );
        assert_eq!(names.get(&301).map(String::as_str), Some("Ice Path"));
        assert_eq!(names.len(), 2);
    }

    #[test]
    fn layout_reads_choices_size_position_and_names() {
        let tokens =
            tokenize("[STRT=120,3][MPOS=40,60][ZDNE]: Ready?\n[CHOO=0,0]Yes\nNo[PAGE]later");
        let layout = text_layout(&tokens);
        assert_eq!(layout.size, Some((120, 3)));
        assert_eq!(layout.position, Some((40, 60)));
        assert_eq!(layout.rows, ["Zidane: Ready?", "Yes", "No"]);
        assert_eq!(layout.choice_row, Some(1));
    }

    #[test]
    fn layout_drops_codes_it_does_not_draw() {
        let layout = text_layout(&tokenize("[IMME][C8B040]Hi[TIME=1] there[WAIT=30]"));
        assert_eq!(layout.rows, ["Hi there"]);
        assert_eq!(layout.choice_row, None);
    }
}

#[cfg(test)]
mod ui_text_tests {
    use super::*;

    #[test]
    fn the_ui_table_reads_a_language_column_and_plain_help_text() {
        let csv = "KEY,English(US),English(UK),Japanese\nSymbol,US,UK,JP\nName,English,English,x\n\
                   CursorHelpPC,Press [DBTN=LEFT][DBTN=RIGHT] to set the cursor mode.\\nChoose Memory.,b,c\n\
                   MovementHelpPC,\"Press [DBTN=LEFT] [DBTN=RIGHT] to set your character\u{2b9}s\\nmovement. Hold [CBTN=CIRCLE], ok\",b,c\n";
        let us = parse_ui_text(csv, "us");
        assert_eq!(
            us["CursorHelpPC"],
            "Press Left/Right to set the cursor mode.\nChoose Memory."
        );
        assert_eq!(
            us["MovementHelpPC"],
            "Press Left/Right to set your character's\nmovement. Hold Circle, ok"
        );
        assert_eq!(parse_ui_text(csv, "uk")["CursorHelpPC"], "b");
    }

    #[test]
    fn the_real_config_texts_load_from_the_install() {
        let (Some(data), Some(memoria)) = (
            std::env::var_os("FFIX_GAME_DATA"),
            std::env::var_os("FFIX_MEMORIA"),
        ) else {
            return;
        };
        let source = std::fs::read_to_string(
            Path::new(&memoria).join("Assembly-CSharp/Global/Event/Engine/EventEngineUtils.cs"),
        )
        .unwrap();
        let text = FieldText::open(Path::new(&data), &source, "us".to_owned()).unwrap();
        let table = text.ui_text().unwrap();
        assert_eq!(table["Movement"], "Movement");
        assert_eq!(table["Run"], "Run");
        assert!(table["CursorHelpPC"].starts_with("Press Left/Right to set the cursor mode."));
        assert!(table["MovementHelpPC"].contains("Hold down Circle"));
    }
}
