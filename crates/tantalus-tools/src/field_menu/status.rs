//! The Status screen after Memoria's `StatusUI` (`Global/StatusUI.cs`).
//!
//! `StatusUI` has one page of character data and up to six ability pages that Confirm opens one
//! by one (`OnKeyConfirm`, `_currentAbilityPanelAmount`; Cancel closes them all, a second
//! Cancel leaves). It has no element or status-ailment page, so none is drawn here. The page of
//! character data (`DisplayAllCharacterInfo`) holds the header (portrait, name, level, HP, MP:
//! `DisplayCharacterDetail`), EXP and Next Lv (`_expLabel`, `_nextLvLabel`), the Trance bar
//! (`_tranceSlider`, only while `gEventGlobal[16] != 0` and `category & 16 == 0`), the nine
//! parameters (`_parameterHud`) and the five worn items with icons (`_equipmentHud`). L1 and R1
//! switch member while no ability page is open (`OnKeyLeftBumper`, `CharacterArrowPanel`).
//!
//! The numbers come from the legacy core `tantalus_legacy::party_menu::status` (the same
//! `shop::stats` the battle and the Equip screen use) over the real world; the ability rows come
//! from `menu_character`, the character the Abilities and Equip screens read, through
//! `DrawAbilityInfo`'s rule (`visible_ability_rows`).
//!
//! Placement of the windows is by eye in PSX pixels (the prefab was not measured). The game
//! slides the ability panels in side by side; here the newest opened panel is shown on its own.
//! Not drawn: the four command names of `CommandDetailPanel` (Attack, Ability 1, Ability 2,
//! Item: the command sets are not loaded for the menu), the stone icons beside abilities (a
//! support ability that is on is green, one that is off is gray), the Select help.

use super::equip::{
    BODY_Y, FULL_W, HEAD_Y, HELP_Y, LEFT_W, LEFT_X, ap_label, header_face, header_texts, icon_at,
    neighbor, short,
};
use super::*;
use crate::ability_menu::menu_character;
use tantalus_legacy::battle::rewards::{LEVEL_COUNT, LevelTables};
use tantalus_legacy::menu::ability::{
    ApBar, active_index, ap_bar, has_ap, is_active, is_support, support_index,
};
use tantalus_legacy::party_menu::status::{
    ABILITIES_PER_PAGE, ABILITY_PAGES, AbilityPanel, CancelStep, EVENT_TRANCE_GAUGE, StatusInput,
    StatusView, status_view, visible_ability_rows,
};

/// The Status screen's position: whose, and how many ability pages are open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StatusState {
    pub(super) member: i32,
    pub(super) panel: AbilityPanel,
}

impl StatusState {
    pub(super) fn open(member: i32) -> Self {
        Self {
            member,
            panel: AbilityPanel::default(),
        }
    }
}

const HEAD_ROWS: f32 = 3.0;
/// Where the header's EXP / Next Lv / Trance column starts, inside the header window.
const ETC_X: f32 = 176.0;
const ETC_VALUE_X: f32 = 296.0;
/// The Trance bar, in frame pixels.
const TRANCE_X: f32 = LEFT_X + 232.0;
const TRANCE_W: f32 = 62.0;
const BAR_H: f32 = 5.0;
const STATS_W: f32 = 136.0;
const EQUIP_X: f32 = 146.0;
const EQUIP_ICON_X: f32 = EQUIP_X + 6.0;
const EQUIP_NAME_X: f32 = 26.0;
/// The ability panel's AP bar, from the window's left edge.
const AP_BAR_X: f32 = 150.0;
const AP_BAR_W: f32 = 76.0;
const ABILITY_NAME_X: f32 = 8.0;
const HELP_ROWS: usize = 1;

/// `ff9level.CharacterLevelUps` as the legacy status core reads it, from the menu's table of
/// the experience each level starts at (padded so a short table still builds).
fn level_tables(tables: &MenuTables) -> LevelTables {
    let mut exp = tables.exp.clone();
    exp.resize(LEVEL_COUNT.max(exp.len()), u32::MAX);
    LevelTables::new(exp, vec![0; LEVEL_COUNT], vec![0; LEVEL_COUNT])
        .expect("the padded table has every level")
}

/// What `DisplayAllCharacterInfo` prints for one member, from the real world.
pub(super) fn view(world: &FieldWorld, tables: &MenuTables, member: i32) -> StatusView {
    let character = tables.character(world, member);
    let exp = world.character_exp.get(&member).copied().unwrap_or(0);
    let input = StatusInput {
        basis: character.basis,
        equip: character.equip,
        level: tables.level(exp) as u8,
        exp: exp.min(u64::from(u32::MAX)) as u32,
        // `PLAYER.category`, as the battle takes it for a party member.
        category: tantalus_legacy::battle::unit::default_player_category(member as u8).unwrap_or(0),
        trance: world.trance.get(&member).copied().unwrap_or(0),
    };
    let flag = world
        .global_memory
        .bytes()
        .get(EVENT_TRANCE_GAUGE)
        .copied()
        .unwrap_or(0);
    status_view(&tables.db, &level_tables(tables), &input, flag)
}

/// One row of an ability panel, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct AbilityLine {
    /// Row within the panel (`index % 8`): hidden abilities leave their row empty.
    pub(super) row: usize,
    pub(super) name: String,
    pub(super) tint: Tint,
    /// The AP bar of a character that earns AP (`DisplayAPBar`); its `show_text` says whether
    /// the number shows (an action ability of type bit 2 shows the bare bar).
    pub(super) ap: Option<ApBar>,
}

/// `DrawAbilityInfo` for the panel `page` (0..6) of a member.
pub(super) fn ability_lines(
    world: &FieldWorld,
    tables: &MenuTables,
    member: i32,
    page: usize,
) -> Vec<AbilityLine> {
    let character = menu_character(world, tables, member);
    let earns = has_ap(&character);
    let mut lines = Vec::new();
    for row in visible_ability_rows(&character.learnable, &character.pa) {
        if row.index / ABILITIES_PER_PAGE != page {
            continue;
        }
        let id = row.ability_id;
        // Action abilities hide the AP number when `AA_DATA.Type & 2`; support abilities
        // always show it.
        let (show_text, tint) = if is_active(id) {
            let kind = active_index(id)
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| tables.abilities.actions.get(i))
                .map_or(0, |info| info.kind);
            (kind & 2 == 0, Tint::White)
        } else {
            let on = support_index(id).is_some_and(|sa| character.is_enabled(sa));
            debug_assert!(is_support(id));
            (true, if on { Tint::Green } else { Tint::Dim })
        };
        let ap = if earns {
            ap_bar(&character, id, show_text)
        } else {
            None
        };
        lines.push(AbilityLine {
            row: row.index % ABILITIES_PER_PAGE,
            name: tables.abilities.name(id).chars().take(16).collect(),
            tint,
            ap,
        });
    }
    lines
}

impl FieldMenu {
    pub(super) fn press_status(&mut self, mut st: StatusState, pressed: i32, world: &FieldWorld) {
        let confirm = pressed & (pad::CONFIRM | pad::CIRCLE) != 0;
        let cancel = pressed & (pad::CANCEL | pad::CROSS) != 0;
        // `OnKeyLeftBumper` / `OnKeyRightBumper`: only with the arrows shown.
        if st.panel.arrows_visible(world.party.len()) {
            let forward = pressed & pad::R1 != 0;
            if forward || pressed & pad::L1 != 0 {
                st.member = neighbor(world, st.member, forward);
            }
        }
        if confirm {
            st.panel.confirm();
        } else if cancel && st.panel.cancel() == CancelStep::Exit {
            self.screen = Screen::Member {
                pick: Pick::Status,
                cursor: world
                    .party
                    .iter()
                    .position(|id| *id == st.member)
                    .unwrap_or(0),
            };
            return;
        }
        self.screen = Screen::Status(st);
    }
}

/// The header window: portrait, name, level, HP, MP, EXP, Next Lv and the Trance bar.
fn header(
    st: &StatusState,
    view: &StatusView,
    world: &FieldWorld,
    tables: &MenuTables,
    frame: &mut MenuFrame,
) {
    let mut texts = header_texts(world, tables, st.member);
    texts.push(at(ETC_X, 14.0, "EXP", Tint::Yellow, false));
    texts.push(at(
        ETC_VALUE_X,
        14.0,
        view.exp.to_string(),
        Tint::White,
        true,
    ));
    texts.push(at(ETC_X, 28.0, "Next Lv", Tint::Yellow, false));
    texts.push(at(
        ETC_VALUE_X,
        28.0,
        view.next_level.to_string(),
        Tint::White,
        true,
    ));
    if let Some(fill) = view.trance_fill {
        texts.push(at(ETC_X, 0.0, "Trance", Tint::Yellow, false));
        frame.images.push(MenuImage {
            x: TRANCE_X,
            y: HEAD_Y + 3.0 + 4.0,
            w: TRANCE_W,
            h: BAR_H,
            art: MenuArt::Bar {
                fill,
                tint: Tint::Red,
            },
        });
    }
    frame
        .windows
        .push(window(LEFT_X, HEAD_Y, FULL_W, HEAD_ROWS, texts));
    frame.images.push(header_face(world, st.member));
}

/// The nine parameters (`_parameterHud`) and the five worn items with icons.
fn page(
    view: &StatusView,
    st: &StatusState,
    world: &FieldWorld,
    tables: &MenuTables,
    frame: &mut MenuFrame,
) {
    let values = [
        view.speed,
        view.strength,
        view.magic,
        view.spirit,
        view.attack,
        view.defense,
        view.evade,
        view.magic_defense,
        view.magic_evade,
    ];
    let mut texts = Vec::new();
    for (row, name) in STAT_NAMES.iter().enumerate() {
        let y = row as f32 * ROW;
        texts.push(at(6.0, y, *name, Tint::Yellow, false));
        texts.push(at(
            STATS_W - 14.0,
            y,
            values[row].to_string(),
            Tint::White,
            true,
        ));
    }
    frame.windows.push(window(
        LEFT_X,
        BODY_Y,
        STATS_W,
        STAT_NAMES.len() as f32,
        texts,
    ));
    let mut texts = Vec::new();
    for (row, item) in world.equipped(st.member).iter().enumerate() {
        let y = row as f32 * ROW;
        match item {
            Some(id) => {
                texts.push(at(
                    EQUIP_NAME_X,
                    y,
                    short(tables.item_name(*id)),
                    Tint::White,
                    false,
                ));
                icon_at(frame, tables, *id, EQUIP_ICON_X, BODY_Y + 3.0 + y);
            }
            None => texts.push(at(EQUIP_NAME_X, y, "-", Tint::Dim, false)),
        }
    }
    frame.windows.push(window(
        EQUIP_X,
        BODY_Y,
        LEFT_W,
        SLOT_NAMES.len() as f32,
        texts,
    ));
}

/// One ability panel (`AbilityPanelList[page]`): eight rows of name, AP bar and AP number.
fn ability_panel(
    page: usize,
    st: &StatusState,
    world: &FieldWorld,
    tables: &MenuTables,
    frame: &mut MenuFrame,
) {
    let mut texts = Vec::new();
    for line in ability_lines(world, tables, st.member, page) {
        let y = line.row as f32 * ROW;
        texts.push(at(ABILITY_NAME_X, y, line.name, line.tint, false));
        if let Some(bar) = line.ap {
            frame.images.push(MenuImage {
                x: LEFT_X + AP_BAR_X,
                y: BODY_Y + 3.0 + y + 4.0,
                w: AP_BAR_W,
                h: BAR_H,
                art: MenuArt::Bar {
                    fill: bar.ratio,
                    tint: if bar.complete {
                        Tint::Green
                    } else {
                        Tint::Cyan
                    },
                },
            });
            if bar.complete || bar.show_text {
                texts.push(ap_label(&bar, ETC_VALUE_X, y));
            }
        }
    }
    frame.windows.push(window(
        LEFT_X,
        BODY_Y,
        FULL_W,
        ABILITIES_PER_PAGE as f32,
        texts,
    ));
}

/// The key hint under the panels, wording by eye (the game reads `StatusDetailHelp`).
fn hint(st: &StatusState, party: usize) -> String {
    let open = st.panel.opened;
    if open == 0 {
        if party > 1 {
            "L1/R1: character. Confirm: abilities.".into()
        } else {
            "Confirm: abilities.".into()
        }
    } else if open < ABILITY_PAGES {
        format!("Abilities {open}/{ABILITY_PAGES}. Confirm: next. Cancel: back.")
    } else {
        format!("Abilities {open}/{ABILITY_PAGES}. Confirm or Cancel: back.")
    }
}

pub(super) fn status_frame(
    st: &StatusState,
    frame: &mut MenuFrame,
    world: &FieldWorld,
    tables: &MenuTables,
) {
    let view = view(world, tables, st.member);
    header(st, &view, world, tables, frame);
    if st.panel.opened == 0 {
        page(&view, st, world, tables, frame);
    } else {
        ability_panel(usize::from(st.panel.opened) - 1, st, world, tables, frame);
    }
    frame.windows.push(window(
        LEFT_X,
        HELP_Y,
        FULL_W,
        HELP_ROWS as f32,
        vec![at(
            6.0,
            0.0,
            hint(st, world.party.len()),
            Tint::White,
            false,
        )],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tantalus_game::field::world::CharacterStats;
    use tantalus_legacy::VariableType;
    use tantalus_legacy::battle::rewards::PaEntry;
    use tantalus_legacy::menu::ability::ActionInfo;
    use tantalus_legacy::shop::data::{ArmorData, ItemData, item_type};
    use tantalus_legacy::shop::{StatBonus, stats};

    fn tables() -> MenuTables {
        let mut tables = MenuTables {
            exp: vec![0, 100, 300],
            ..MenuTables::default()
        };
        tables.db.bonuses.push(StatBonus::default());
        let item = |kind: u8| ItemData {
            price: 0,
            selling_price: 0,
            equip: !0,
            kind,
            sort: 0.0,
            eq_lv: 1.0,
            bonus: 0,
            ability: vec![],
            weapon_power: (kind == item_type::WEAPON).then_some(25),
            armor: (kind != item_type::WEAPON).then_some(ArmorData {
                p_def: 7,
                p_ev: 3,
                m_def: 2,
                m_ev: 1,
            }),
        };
        tables.db.items.insert(1, item(item_type::WEAPON));
        tables.db.items.insert(10, item(item_type::HELMET));
        tables.item_names.insert(1, "Dagger".into());
        tables.item_names.insert(10, "Hat".into());
        tables.abilities.active_names.insert(1, "Cure".into());
        tables.abilities.active_names.insert(2, "Fire".into());
        tables
            .abilities
            .support_names
            .insert(1, "Auto-Reflect".into());
        // Cure (id 1) has a bare bar (type bit 2), Fire (id 2) shows its number.
        tables.abilities.actions = vec![
            ActionInfo::default(),
            ActionInfo { mp: 4, kind: 2 },
            ActionInfo { mp: 6, kind: 1 },
        ];
        tables.abilities.learnable.insert(
            0,
            vec![
                PaEntry { id: 1, max_ap: 40 },
                PaEntry { id: 2, max_ap: 50 },
                PaEntry {
                    id: 193,
                    max_ap: 20,
                },
                PaEntry { id: 3, max_ap: 30 },
            ],
        );
        tables
    }

    fn world() -> FieldWorld {
        let mut world = FieldWorld::new();
        world.party = vec![0, 1, 2];
        for id in [0, 1, 2] {
            world.character_stats.insert(
                id,
                CharacterStats {
                    current_hp: 100,
                    max_hp: 150,
                    current_mp: 10,
                    max_mp: 20,
                },
            );
        }
        world.equip(0, 0, Some(1));
        world.equip(0, 1, Some(10));
        world.character_exp.insert(0, 150);
        world
    }

    fn open(world: &mut FieldWorld, tables: &MenuTables) -> FieldMenu {
        let mut menu = FieldMenu::new();
        menu.screen = Screen::Member {
            pick: Pick::Status,
            cursor: 0,
        };
        menu.press(pad::CONFIRM, world, tables);
        assert!(matches!(menu.screen, Screen::Status(_)));
        menu
    }

    fn state(menu: &FieldMenu) -> StatusState {
        match &menu.screen {
            Screen::Status(st) => st.clone(),
            other => panic!("not on Status: {other:?}"),
        }
    }

    #[test]
    fn confirm_opens_six_ability_pages_one_by_one_and_the_seventh_closes_them() {
        let (tables, mut world) = (tables(), world());
        let mut menu = open(&mut world, &tables);
        assert_eq!(state(&menu).panel.opened, 0);
        for page in 1..=ABILITY_PAGES {
            menu.press(pad::CONFIRM, &mut world, &tables);
            assert_eq!(state(&menu).panel.opened, page);
        }
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(state(&menu).panel.opened, 0);
    }

    #[test]
    fn cancel_closes_the_pages_first_and_leaves_on_the_second_press() {
        let (tables, mut world) = (tables(), world());
        let mut menu = open(&mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CANCEL, &mut world, &tables);
        assert_eq!(state(&menu).panel.opened, 0);
        menu.press(pad::CANCEL, &mut world, &tables);
        assert!(matches!(
            menu.screen,
            Screen::Member {
                pick: Pick::Status,
                cursor: 0
            }
        ));
    }

    #[test]
    fn the_bumpers_switch_member_only_while_no_page_is_open() {
        let (tables, mut world) = (tables(), world());
        let mut menu = open(&mut world, &tables);
        menu.press(pad::R1, &mut world, &tables);
        assert_eq!(state(&menu).member, 1);
        menu.press(pad::L1, &mut world, &tables);
        menu.press(pad::L1, &mut world, &tables);
        assert_eq!(state(&menu).member, 2, "L1 wraps from the first member");
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::R1, &mut world, &tables);
        assert_eq!(state(&menu).member, 2, "no switching with a page open");
    }

    #[test]
    fn the_page_shows_the_numbers_the_equip_screen_and_the_battle_read() {
        let (tables, world) = (tables(), world());
        let v = view(&world, &tables, 0);
        let character = tables.character(&world, 0);
        let all = stats(&tables.db, character.basis, &character.equip);
        assert_eq!(
            [v.speed, v.strength, v.magic, v.spirit],
            [all.dex, all.str_, all.mgc, all.wpr]
        );
        assert_eq!(
            [v.defense, v.evade, v.magic_defense, v.magic_evade],
            [all.p_def, all.p_ev, all.m_def, all.m_ev]
        );
        assert_eq!(v.attack, 25, "the weapon's power");
        assert_eq!((v.exp, v.next_level), (150, 150), "level 2 ends at 300");
        let mut frame = MenuFrame::default();
        status_frame(&StatusState::open(0), &mut frame, &world, &tables);
        let shown: Vec<&str> = frame
            .windows
            .iter()
            .flat_map(|w| w.texts.iter().map(|t| t.text.as_str()))
            .collect();
        for value in [
            v.attack.to_string(),
            v.defense.to_string(),
            "150".into(),
            "Dagger".into(),
            "Hat".into(),
            "Next Lv".into(),
        ] {
            assert!(shown.contains(&value.as_str()), "{value} in {shown:?}");
        }
        let icons = frame
            .images
            .iter()
            .filter(|i| matches!(i.art, MenuArt::Icon { .. }))
            .count();
        assert_eq!(icons, 2, "an icon for each worn item");
    }

    #[test]
    fn the_trance_bar_needs_the_scenario_flag_and_a_character_with_trance() {
        let (tables, mut world) = (tables(), world());
        world.trance.insert(0, 128);
        world.trance.insert(8, 128);
        assert_eq!(view(&world, &tables, 0).trance_fill, None);
        world.global_memory.set(16, VariableType::Byte, 1);
        assert_eq!(view(&world, &tables, 0).trance_fill, Some(0.5));
        let mut frame = MenuFrame::default();
        status_frame(&StatusState::open(0), &mut frame, &world, &tables);
        assert!(
            frame
                .images
                .iter()
                .any(|i| matches!(i.art, MenuArt::Bar { fill, .. } if (fill - 0.5).abs() < 1e-6))
        );
        // A guest character (category bit 16) has none.
        assert_eq!(view(&world, &tables, 8).trance_fill, None);
    }

    #[test]
    fn abilities_show_ap_progress_master_and_leave_untouched_rows_hidden() {
        let (tables, mut world) = (tables(), world());
        world.ability_pa.insert(0, [(2, 10), (193, 20)].into());
        world.learned_abilities.insert(0, [193].into());
        // Cure (id 1) has no AP yet and the last row is untouched: both hidden. Fire shows
        // 10/50; the support ability is mastered and off, so gray.
        let lines = ability_lines(&world, &tables, 0, 0);
        let rows: Vec<usize> = lines.iter().map(|l| l.row).collect();
        assert_eq!(
            rows,
            vec![1, 2],
            "rows keep their place, hidden ones leave a gap"
        );
        assert_eq!(lines[0].name, "Fire");
        let bar = lines[0].ap.unwrap();
        assert_eq!((bar.cur, bar.max, bar.complete), (10, 50, false));
        assert!((bar.ratio - 0.2).abs() < 1e-6);
        assert_eq!(lines[1].name, "Auto-Reflect");
        assert!(lines[1].ap.unwrap().complete);
        assert_eq!(lines[1].tint, Tint::Dim);
        // The support ability turned on is green.
        world.support_enabled.insert(0, vec![1]);
        assert_eq!(ability_lines(&world, &tables, 0, 0)[1].tint, Tint::Green);
        // A later page is empty.
        assert!(ability_lines(&world, &tables, 0, 1).is_empty());
    }

    #[test]
    fn an_action_ability_of_type_bit_two_shows_the_bar_without_its_number() {
        let (tables, mut world) = (tables(), world());
        world.ability_pa.insert(0, [(1, 8), (2, 10)].into());
        let lines = ability_lines(&world, &tables, 0, 0);
        assert!(!lines[0].ap.unwrap().show_text, "Cure: Type & 2");
        assert!(lines[1].ap.unwrap().show_text);
        // The panel draws a bar for each row, a number only where shown.
        let mut frame = MenuFrame::default();
        let mut st = StatusState::open(0);
        st.panel.opened = 1;
        status_frame(&st, &mut frame, &world, &tables);
        let bars = frame
            .images
            .iter()
            .filter(|i| matches!(i.art, MenuArt::Bar { .. }))
            .count();
        assert_eq!(bars, 2);
        let texts: Vec<&str> = frame.windows[1]
            .texts
            .iter()
            .map(|t| t.text.as_str())
            .collect();
        assert!(
            texts.contains(&"10/50") && !texts.contains(&"8/40"),
            "{texts:?}"
        );
    }
}
