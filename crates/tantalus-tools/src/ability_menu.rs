//! The tables and the character rules behind the Abilities screen of the field main menu.
//!
//! The screen itself (layout, cursor, field use) is `field_menu/abilities.rs`, after
//! `AbilityUI`. This file loads the ability tables from the Memoria CSVs, builds the
//! [`MenuCharacter`] the screen, Equip and Status read from the real world, and holds the world's
//! `FF9FEqp_UpdateSA` provider and the trace's `--auto-gear` stand-in. The rules are the legacy
//! `menu::ability` core.

use std::collections::BTreeMap;
use std::path::Path;

use tantalus_game::FieldWorld;
use tantalus_legacy::battle::rewards::PaEntry;
use tantalus_legacy::menu::ability::{
    AbilityContext, AbilityType, ActionInfo, active_index, check_sa_type, equipped_abilities,
    is_support, max_capacity, play_update, support_index, toggle_support, update_sa,
};
use tantalus_legacy::menu::{MenuCharacter, MenuConfig, SupportRow, SupportTable};

/// Ability tables, loaded once.
#[derive(Debug, Clone, Default)]
pub struct AbilityTables {
    /// Character id -> learnable abilities with their AP goals
    /// (`Characters/Abilities/<preset>.csv`).
    pub learnable: BTreeMap<i32, Vec<PaEntry>>,
    /// Gem costs (`AbilityGems.csv`).
    pub support: SupportTable,
    /// `Actions.csv` rows by ability id: MP and menu flag bits.
    pub actions: Vec<ActionInfo>,
    /// Action id -> the field script, power and target type of the abilities the menu can use
    /// (`Actions.csv` `Type & 1`: `SFieldCalculator.FieldCalcMain` runs `ScriptId`).
    pub field_actions: BTreeMap<i32, FieldAction>,
    /// `FF9TextTool.ActionAbilityHelpDescription` / `SupportAbilityHelpDescription`
    /// (`Ability/aa_help`, `Ability/sa_help`) by action id and support index.
    pub active_help: BTreeMap<i32, String>,
    pub support_help: BTreeMap<i32, String>,
    /// `FF9TextTool.CommandName` (`Command/com_name`) by command id.
    pub command_names: BTreeMap<i32, String>,
    /// Character id -> command ids of its command set, regular ones first and then the Trance
    /// ones (`CommandSets.csv`, `CharacterCommandSet.GetRegular` / `GetTrance`).
    pub command_sets: BTreeMap<i32, ([i32; 6], [i32; 6])>,
    /// Command id -> the battle abilities it holds (`Commands.csv`,
    /// `CharacterCommand.EnumerateAbilities`).
    pub commands: BTreeMap<i32, Vec<i32>>,
    pub active_names: BTreeMap<i32, String>,
    pub support_names: BTreeMap<i32, String>,
    /// Character id -> new-game parameters (`CharacterParameters.csv`), for save files.
    pub defaults: BTreeMap<i32, CharacterDefaults>,
}

/// What the field calculator needs of one ability (`Actions.csv` `ScriptId`, `Power`, `Targets`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FieldAction {
    pub script: i32,
    pub power: i32,
    /// `TargetType` (`Targets` text such as `ManyAny(3)`).
    pub target: u8,
}

/// One row of `CharacterParameters.csv` (`Id;DefaultRow;DefaultWinPose;DefaultCategory;
/// DefaultCommandSet`): what a character's record starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CharacterDefaults {
    pub row: u8,
    pub win_pose: u8,
    pub category: u8,
    /// `CharacterPresetId`: the menu and ability preset.
    pub menu_type: u8,
}

/// `CharacterPresetId` names, which are the ability file names.
const PRESET_FILES: [&str; 16] = [
    "Zidane", "Vivi", "Garnet", "Steiner", "Freya", "Quina", "Eiko", "Amarant", "Cinna1", "Cinna2",
    "Marcus1", "Marcus2", "Blank1", "Blank2", "Beatrix1", "Beatrix2",
];

fn rows(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines()
        .map(|line| line.trim_start_matches('\u{feff}'))
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| line.split(';').collect())
}

fn int(row: &[&str], index: usize) -> Option<i32> {
    row.get(index)?.trim().parse().ok()
}

/// `0`, `AA:x` (x) or `SA:x` (192 + x).
fn ability_id(text: &str) -> Option<i32> {
    let text = text.trim();
    if let Some(id) = text.strip_prefix("AA:") {
        return id.trim().parse().ok();
    }
    if let Some(id) = text.strip_prefix("SA:") {
        return id.trim().parse::<i32>().ok().map(|id| id + 192);
    }
    text.parse().ok()
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

impl AbilityTables {
    /// Reads the tables under the Memoria data root.
    pub fn load(
        data: &Path,
        active_names: BTreeMap<i32, String>,
        support_names: BTreeMap<i32, String>,
    ) -> Result<Self, String> {
        let characters = data.join("Characters");
        let mut presets = BTreeMap::new();
        let mut defaults = BTreeMap::new();
        for row in rows(&read(&characters.join("CharacterParameters.csv"))?) {
            if let (Some(id), Some(preset)) = (int(&row, 0), int(&row, 4)) {
                presets.insert(id, preset);
                let byte = |index| int(&row, index).unwrap_or(0) as u8;
                defaults.insert(
                    id,
                    CharacterDefaults {
                        row: byte(1),
                        win_pose: byte(2),
                        category: byte(3),
                        menu_type: preset as u8,
                    },
                );
            }
        }
        let mut by_preset: BTreeMap<i32, Vec<PaEntry>> = BTreeMap::new();
        for (preset, name) in PRESET_FILES.iter().enumerate() {
            let Ok(text) = read(&characters.join("Abilities").join(format!("{name}.csv"))) else {
                continue;
            };
            let list = rows(&text)
                .filter_map(|row| {
                    Some(PaEntry {
                        id: ability_id(row.first()?)?,
                        max_ap: int(&row, 1)?,
                    })
                })
                .collect();
            by_preset.insert(preset as i32, list);
        }
        let learnable = presets
            .iter()
            .filter_map(|(character, preset)| Some((*character, by_preset.get(preset)?.clone())))
            .collect();
        // Comment;Id;Gems;BoostedVersion(s)
        let mut support = SupportTable::default();
        for row in rows(&read(&characters.join("Abilities/AbilityGems.csv"))?) {
            let Some(id) = int(&row, 1).and_then(|id| usize::try_from(id).ok()) else {
                continue;
            };
            if support.rows.len() <= id {
                support.rows.resize(id + 1, SupportRow::default());
            }
            support.rows[id] = SupportRow {
                gems: int(&row, 2).unwrap_or(0),
                boosted: row
                    .get(3)
                    .map(|list| {
                        list.split(',')
                            .filter_map(|v| v.trim().parse().ok())
                            .collect()
                    })
                    .unwrap_or_default(),
            };
        }
        // Comment;Id;Display;Targets;DefaultAlly;ForDead;DefaultDead;DefaultCamera;
        // AnimationId;AnimationId2;ScriptId;Power;Elements;Rate;Category;AddStatus;MP;Type
        let mut actions = Vec::new();
        let mut field_actions = BTreeMap::new();
        for row in rows(&read(&data.join("Battle/Actions.csv"))?) {
            let Some(id) = int(&row, 1).and_then(|id| usize::try_from(id).ok()) else {
                continue;
            };
            if actions.len() <= id {
                actions.resize(id + 1, ActionInfo::default());
            }
            actions[id] = ActionInfo {
                mp: int(&row, 16).unwrap_or(0),
                kind: int(&row, 17).unwrap_or(0) as u8,
            };
            if actions[id].kind & 1 != 0 {
                // `Targets` is `Name(number)`.
                let target = row
                    .get(3)
                    .and_then(|text| text.split('(').nth(1))
                    .and_then(|text| text.trim_end_matches(')').trim().parse().ok())
                    .unwrap_or(0);
                field_actions.insert(
                    id as i32,
                    FieldAction {
                        script: int(&row, 10).unwrap_or(0),
                        power: int(&row, 11).unwrap_or(0),
                        target,
                    },
                );
            }
        }
        // Id;Attack;Defend;First;Second;Item;Change;TranceAttack;TranceDefend;TranceFirst;
        // TranceSecond;TranceItem;TranceChange
        let mut sets_by_preset = BTreeMap::new();
        for row in rows(&read(&characters.join("CommandSets.csv"))?) {
            let Some(id) = int(&row, 0) else { continue };
            let command = |index| int(&row, index).unwrap_or(0);
            sets_by_preset.insert(
                id,
                (
                    [1, 2, 3, 4, 5, 6].map(command),
                    [7, 8, 9, 10, 11, 12].map(command),
                ),
            );
        }
        let command_sets = presets
            .iter()
            .filter_map(|(character, preset)| Some((*character, *sets_by_preset.get(preset)?)))
            .collect();
        // Id;Type;Ability;Abilities
        let mut commands = BTreeMap::new();
        for row in rows(&read(&characters.join("Commands.csv"))?) {
            let Some(id) = int(&row, 0) else { continue };
            let list: Vec<i32> = row
                .get(3)
                .map(|text| {
                    text.split(',')
                        .filter_map(|v| v.split('#').next()?.trim().parse().ok())
                        .collect()
                })
                .unwrap_or_default();
            let list = if list.is_empty() {
                int(&row, 2).into_iter().collect()
            } else {
                list
            };
            commands.insert(id, list);
        }
        Ok(Self {
            learnable,
            support,
            actions,
            field_actions,
            active_help: BTreeMap::new(),
            support_help: BTreeMap::new(),
            command_names: BTreeMap::new(),
            command_sets,
            commands,
            active_names,
            support_names,
            defaults,
        })
    }

    /// The command whose list holds the ability (`AbilityUI.GetCommand`): the character's regular
    /// command set first, then its Trance one, and its name (`FF9TextTool.CommandName`); empty
    /// when no command holds it. `BattleCommandHelper.Patch` is not applied.
    pub fn command_name(&self, member: i32, ability: i32) -> String {
        let Some(action) = active_index(ability) else {
            return String::new();
        };
        let Some((regular, trance)) = self.command_sets.get(&member) else {
            return String::new();
        };
        regular
            .iter()
            .chain(trance)
            .find(|command| {
                self.commands
                    .get(command)
                    .is_some_and(|list| list.contains(&action))
            })
            .and_then(|command| self.command_names.get(command))
            .cloned()
            .unwrap_or_default()
    }

    /// The ability's name (`FF9TextTool.ActionAbilityName` or `SupportAbilityName`).
    pub fn name(&self, id: i32) -> String {
        if is_support(id) {
            let index = support_index(id).unwrap_or(0);
            self.support_names
                .get(&index)
                .cloned()
                .unwrap_or_else(|| format!("Support {index}"))
        } else {
            self.active_names
                .get(&active_index(id).unwrap_or(0))
                .cloned()
                .unwrap_or_else(|| format!("Ability {id}"))
        }
    }
}

/// The character as the ability rules see them, from the world.
pub fn menu_character(
    world: &FieldWorld,
    tables: &crate::field_menu::MenuTables,
    member: i32,
) -> MenuCharacter {
    let mut ch = tables.character(world, member);
    ch.learnable = tables
        .abilities
        .learnable
        .get(&member)
        .cloned()
        .unwrap_or_default();
    let progress = world.ability_pa.get(&member);
    let learned = world.learned_abilities.get(&member);
    ch.pa = ch
        .learnable
        .iter()
        .map(|entry| {
            if learned.is_some_and(|set| set.contains(&entry.id)) {
                entry.max_ap
            } else {
                progress
                    .and_then(|map| map.get(&entry.id))
                    .copied()
                    .unwrap_or(0)
            }
        })
        .collect();
    ch.enabled = world
        .support_enabled
        .get(&member)
        .cloned()
        .unwrap_or_default();
    let level = tables.level(world.character_exp.get(&member).copied().unwrap_or(0)) as i32;
    let gems = tables.base.get(&member).map_or(0, |base| base.gems as i32);
    ch.max_capa = max_capacity(gems, level, 0);
    ch.basis_capa = ch.max_capa;
    if let Some(stat) = world.character_stats.get(&member) {
        ch.cur_hp = stat.current_hp.max(0) as u32;
        ch.cur_mp = stat.current_mp.max(0) as u32;
    }
    play_update(&mut ch, &tables.abilities.support, MenuConfig::default());
    ch
}

/// The world's `FF9FEqp_UpdateSA` provider ([`FieldWorld::refresh_support`],
/// run after `JOIN`): [`update_sa`] on the character as the menu sees it.
pub fn support_refresh(
    tables: std::sync::Arc<crate::field_menu::MenuTables>,
) -> tantalus_game::field::world::SupportRefresh {
    std::sync::Arc::new(move |world, member| {
        let mut ch = menu_character(world, &tables, member);
        update_sa(
            &mut ch,
            &tables.db,
            &tables.abilities.support,
            MenuConfig::default(),
        );
        Some(ch.enabled)
    })
}

/// The support abilities the trace stand-in switches on, best first
/// (`SupportAbility` indexes): Auto-Life, Auto-Regen, Auto-Haste, the status
/// guards (Jelly, Locomotion, Insomniac, Clear Headed, Antibody, Body Temp,
/// Bright Eyes, Loudmouth), HP+ and MP+, then the attack and spell boosts.
/// Auto-Reflect (it bounces the party's own cures) and Healer (its attacks
/// heal the enemy) are never picked.
pub const STAND_IN_SUPPORT: [i32; 52] = [
    4, 3, 2, 53, 57, 48, 58, 49, 40, 50, 51, 6, 5, 8, 7, 56, 27, 36, 11, 9, 12, 33, 34, 35, 44, 43,
    29, 28, 21, 13, 14, 15, 16, 17, 18, 19, 20, 25, 54, 52, 39, 59, 60, 61, 41, 42, 32, 30, 31, 37,
    38, 1,
];

/// `--auto-gear` (a trace stand-in, not game behavior): switches on, as a
/// player would in the Ability menu, every support ability `member` can
/// use in [`STAND_IN_SUPPORT`] order while the magic stones last
/// ([`toggle_support`]). Returns the abilities it switched on.
pub fn auto_support(
    world: &mut FieldWorld,
    tables: &crate::field_menu::MenuTables,
    member: i32,
) -> Vec<i32> {
    let mut ch = menu_character(world, tables, member);
    let eqp = equipped_abilities(&tables.db, &ch.equip);
    let ctx = AbilityContext::default();
    let table = &tables.abilities.support;
    let mut enabled = Vec::new();
    for sa in STAND_IN_SUPPORT {
        if ch.enabled.contains(&sa) {
            continue;
        }
        let id = tantalus_legacy::menu::ability::support_ability_id(sa);
        if check_sa_type(&ch, table, &ctx, &eqp, id) == AbilityType::Enable
            && toggle_support(&mut ch, table, &ctx, &eqp, id).is_ok()
        {
            enabled.push(sa);
        }
    }
    if !enabled.is_empty() {
        world.support_enabled.insert(member, ch.enabled.clone());
        world.update_character_max(member);
    }
    enabled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stand_in_support_list_skips_reflect_and_healer_once_each() {
        let mut seen = std::collections::BTreeSet::new();
        for sa in STAND_IN_SUPPORT {
            assert!(seen.insert(sa), "SA {sa} twice");
            assert!((0..64).contains(&sa));
        }
        // Auto-Reflect bounces the party's cures; Healer's hits heal the foe.
        assert!(!seen.contains(&0) && !seen.contains(&24));
        // Auto-Life first, then Auto-Regen.
        assert_eq!(STAND_IN_SUPPORT[..2], [4, 3]);
    }
    use crate::field_menu::MenuTables;
    use tantalus_game::field::world::CharacterStats;
    use tantalus_game::new_game::BaseStats;

    fn tables() -> MenuTables {
        let mut tables = MenuTables {
            exp: vec![0, 16, 47],
            ..MenuTables::default()
        };
        tables.base.insert(
            0,
            BaseStats {
                speed: 20,
                strength: 20,
                magic: 18,
                spirit: 20,
                gems: 10,
            },
        );
        let table = &mut tables.abilities;
        // Ability 1 (Cure) and support ability 1 (id 193, 6 stones).
        table.learnable.insert(
            0,
            vec![
                PaEntry { id: 1, max_ap: 30 },
                PaEntry {
                    id: 193,
                    max_ap: 20,
                },
            ],
        );
        table.actions = vec![ActionInfo::default(), ActionInfo { mp: 6, kind: 1 }];
        table.support.rows = vec![
            SupportRow::default(),
            SupportRow {
                gems: 6,
                boosted: vec![],
            },
        ];
        tables
    }

    fn world() -> FieldWorld {
        let mut world = FieldWorld::new();
        world.party = vec![0];
        world.character_stats.insert(
            0,
            CharacterStats {
                current_hp: 10,
                max_hp: 100,
                current_mp: 20,
                max_mp: 20,
            },
        );
        world.apply_ap(0, 1, 30, 30);
        world.apply_ap(0, 193, 20, 20);
        world
    }

    #[test]
    fn stat_growth_follows_the_level_table() {
        let (tables, mut world) = (tables(), world());
        // Level 3 (47 EXP): speed +0, strength +0, magic +0, spirit +0.
        world.character_exp.insert(0, 47);
        let at_3 = tables.character(&world, 0).basis;
        assert_eq!(at_3, [20, 20, 18, 20]);
        // 99 EXP is still level 3 in this short table; use a long one.
        let mut long = tables;
        long.exp = (0..99).map(|level| level * 100).collect();
        world.character_exp.insert(0, 9800);
        // Level 99: speed +9, strength +29, magic +29, spirit +14.
        assert_eq!(long.character(&world, 0).basis, [29, 49, 47, 34]);
    }

    /// `JOIN` runs `FF9FEqp_UpdateSA` after the new gear (`EventEngine.DoEventCode.cs`
    /// JOIN, `ff9feqp.cs:26`): an enabled support ability that no equipped item grants
    /// and that is not learned is switched off; a learned one or one the gear grants stays.
    #[test]
    fn join_drops_a_support_ability_the_new_gear_does_not_grant() {
        use tantalus_game::field::world::EquipmentSets;
        use tantalus_legacy::shop::data::ItemData;
        let mut tables = tables();
        tables.db.items.insert(
            40,
            ItemData {
                price: 0,
                selling_price: 0,
                equip: !0,
                kind: 128,
                sort: 0.0,
                eq_lv: 0.0,
                bonus: 0,
                ability: vec![193],
                weapon_power: Some(10),
                armor: None,
            },
        );
        let tables = std::sync::Arc::new(tables);
        let mut world = world();
        world.ability_pa.get_mut(&0).unwrap().insert(193, 5);
        world.learned_abilities.get_mut(&0).unwrap().remove(&193);
        world.support_refresh = Some(support_refresh(tables.clone()));
        let mut sets = EquipmentSets::default();
        sets.sets.insert(1, [40, -1, -1, -1, -1]);
        sets.sets.insert(2, [41, -1, -1, -1, -1]);
        world.equipment_sets = Some(std::sync::Arc::new(sets));
        let join = |world: &mut FieldWorld, set: u8| {
            use tantalus_contracts::{EntityId, Tick};
            use tantalus_game::{FieldHost, FieldScene};
            let mut scene = FieldScene::new();
            let code = [0xfe, 0, 0, 0, set, 255, 255, 4];
            let program = tantalus_legacy::decode_program(&code).unwrap();
            scene.add_entry(EntityId::new(1), program).unwrap();
            scene
                .step(Tick::new(0), &mut FieldHost::new(world))
                .unwrap();
        };
        world.support_enabled.insert(0, vec![1]);
        // Set 1's weapon grants SA 1 (ability 193): it stays on.
        join(&mut world, 1);
        assert_eq!(world.support_enabled[&0], vec![1]);
        // Set 2's weapon does not, and 5 of 20 AP is not learned: off.
        join(&mut world, 2);
        assert!(world.support_enabled[&0].is_empty());
        // Learned, it stays on whatever the gear.
        world.apply_ap(0, 193, 20, 20);
        world.support_enabled.insert(0, vec![1]);
        join(&mut world, 2);
        assert_eq!(world.support_enabled[&0], vec![1]);
    }
}
