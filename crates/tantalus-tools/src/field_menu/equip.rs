//! The Equip screen after Memoria's `EquipUI` (`Global/EquipUI.cs`): a character header (portrait,
//! name, level, HP and MP) with the command row (Equip / Optimize / Off,
//! `EquipUI.SubMenu`), the five slots with item icons, the candidate list of a slot
//! (`DisplayInventory`), the stat panel with the current and the new value
//! (`DisplayParameter`), the help line of the hovered item (`DisplayHelp`) and the abilities the
//! hovered item teaches (`DisplayEquiptmentInfo`, `DisplayAbilityState`).
//!
//! The rules live in `tantalus_legacy::menu::equip`; this module drives them on the real world:
//! the inventory stacks, the worn gear (`FieldWorld::equipment`), the enabled support abilities
//! and the maximum HP and MP all change together, so the battle, the Status screen and the
//! saves see the result. Placement of the windows is by eye in PSX pixels (the prefab was not
//! measured). Not modeled: the maximum HP and MP preview, the 3-second paging of items with more
//! than three abilities (vanilla items hold three), the item `use_condition`, the localized
//! command help lines.

use super::*;
use crate::ability_menu::menu_character;
use tantalus_game::field::shop::apply_inventory_to_world;
use tantalus_legacy::menu::MenuConfig;
use tantalus_legacy::menu::ability::{ApBar, ap_bar, has_ap};
use tantalus_legacy::menu::equip::{
    equip_for_ability_learning, equip_from_list, equip_strongest, unequip_slot,
};
use tantalus_legacy::shop::{EquipError, Inventory, can_equip, equip_candidates};

/// `EquipUI.SubMenu`: Equip, Optimize, Off.
const COMMANDS: [&str; 3] = ["Equip", "Optimize", "Off"];
/// The Optimize button reads "Ability" while the learning variant is chosen
/// (`ChangeBestItemsButtonBehaviour`, the PC build holds Shift for it).
const LEARN_LABEL: &str = "Ability";
/// The commands stand in a column: the hand beside one would cover its neighbor in a row.
const COMMAND_X: f32 = 186.0;
const CAPTION_X: f32 = 230.0;
/// `EquipUI` captions of the five parts (`WeaponCaption`, `HeadCaption`, `WristCaption`,
/// `ArmorCaption`, `AccessoryCaption`).
const CAPTIONS: [&str; 5] = ["Weapon", "Head", "Wrist", "Armor", "Accessory"];

pub(super) const LEFT_X: f32 = 6.0;
pub(super) const FULL_W: f32 = 308.0;
pub(super) const HEAD_Y: f32 = 3.0;
pub(super) const BODY_Y: f32 = 53.0;
pub(super) const LEFT_W: f32 = 168.0;
pub(super) const STATS_X: f32 = 178.0;
pub(super) const STATS_W: f32 = 136.0;
const ABILITY_Y: f32 = 132.0;
const ABILITY_ROWS: usize = 3;
pub(super) const HELP_Y: f32 = 188.0;
const HELP_LINES: usize = 2;
const HELP_CHARS: usize = 40;
/// Rows of the slot list and of the candidate list.
const LIST_ROWS: usize = 5;
const CELL_HAND: f32 = 8.0;
pub(super) const CELL_ICON: f32 = 16.0;
pub(super) const CELL_NAME: f32 = 34.0;
const CELL_COUNT: f32 = 162.0;
const ICON_SIZE: f32 = 14.0;
/// Letters of an item name that fit beside the icon.
const NAME_LETTERS: usize = 16;

/// Which group has the cursor (`ButtonGroupState.ActiveGroup`: `SubMenuGroupButton`,
/// `EquipmentGroupButton`, `InventoryGroupButton`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    Command,
    Slot,
    List,
}

/// The Equip screen's position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EquipState {
    pub(super) member: i32,
    /// `currentMenu`: 0 Equip, 1 Optimize, 2 Off.
    command: usize,
    focus: Focus,
    /// `currentEquipPart`.
    slot: usize,
    /// `currentItemIndex` in the candidate list.
    cursor: usize,
    /// `_equipForAbilityLearning`: Optimize equips for learning abilities.
    learn: bool,
}

impl EquipState {
    pub(super) fn open(member: i32) -> Self {
        Self {
            member,
            command: 0,
            focus: Focus::Command,
            slot: 0,
            cursor: 0,
            learn: false,
        }
    }
}

/// One row of the candidate list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Candidate {
    pub id: u16,
    pub count: i32,
}

/// The candidate list of a slot (`EquipUI.DisplayInventory`): held items the character can wear
/// there, ordered by `eq_lv` then id, with the stack counts.
pub(super) fn candidates(
    world: &FieldWorld,
    tables: &MenuTables,
    member: i32,
    slot: usize,
) -> Vec<Candidate> {
    let character = tables.character(world, member);
    let inventory = inventory_from_world(world);
    equip_candidates(&tables.db, &inventory, character.equip_mask(), slot)
        .into_iter()
        .filter(|id| can_equip(&tables.db, *id, character.equip_mask(), slot))
        .map(|id| Candidate {
            id,
            count: world.items.get(&i32::from(id)).copied().unwrap_or(0),
        })
        .collect()
}

/// Runs an equipment change on the character as the ability rules see them, then writes the
/// result back: the inventory stacks, the worn gear, the enabled support abilities (those the
/// new gear no longer grants go off, `FF9FEqp_UpdatePlayer`) and the maximum HP and MP.
fn change<R>(
    world: &mut FieldWorld,
    tables: &MenuTables,
    member: i32,
    act: impl FnOnce(&mut Inventory, &mut MenuCharacter) -> R,
) -> R {
    let mut inventory = inventory_from_world(world);
    let mut character = menu_character(world, tables, member);
    let before = character.equip;
    let out = act(&mut inventory, &mut character);
    apply_inventory_to_world(&inventory, world);
    for (slot, was) in before.iter().enumerate() {
        if character.equip[slot] != *was {
            let item = character.equip[slot];
            world.equip(member, slot, (item != NO_ITEM).then_some(item));
        }
    }
    let enabled_before = world.support_enabled.get(&member).cloned();
    if enabled_before.as_ref() != Some(&character.enabled)
        && (enabled_before.is_some() || !character.enabled.is_empty())
    {
        world
            .support_enabled
            .insert(member, character.enabled.clone());
    }
    world.update_character_max(member);
    out
}

/// Equip confirm on a candidate (`OnKeyConfirmInventoryGroupButton`): the old piece goes back to
/// the inventory, the new one comes out.
pub(super) fn equip_item_in(
    world: &mut FieldWorld,
    tables: &MenuTables,
    member: i32,
    slot: usize,
    item: u16,
) -> Result<(), EquipError> {
    let table = &tables.abilities.support;
    change(world, tables, member, |inventory, character| {
        equip_from_list(
            &tables.db,
            inventory,
            character,
            table,
            MenuConfig::default(),
            slot,
            item,
        )
        .map(|_| ())
    })
}

/// Off confirm (`OnKeyConfirmEquipmentGroupButton`): never the weapon, nothing for an empty
/// slot. `Ok(true)` when a piece came off.
pub(super) fn remove_from(
    world: &mut FieldWorld,
    tables: &MenuTables,
    member: i32,
    slot: usize,
) -> Result<bool, EquipError> {
    let table = &tables.abilities.support;
    change(world, tables, member, |inventory, character| {
        unequip_slot(
            &tables.db,
            inventory,
            character,
            table,
            MenuConfig::default(),
            slot,
        )
        .map(|report| report.changed[slot])
    })
}

/// Optimize (`EquipStrongest`), or with `learn` the Shift variant (`EquipForAbilityLearning`).
/// Returns whether anything changed.
pub(super) fn optimize(
    world: &mut FieldWorld,
    tables: &MenuTables,
    member: i32,
    learn: bool,
) -> bool {
    let table = &tables.abilities.support;
    change(world, tables, member, |inventory, character| {
        let report = if learn {
            equip_for_ability_learning(
                &tables.db,
                inventory,
                character,
                table,
                MenuConfig::default(),
            )
        } else {
            equip_strongest(
                &tables.db,
                inventory,
                character,
                table,
                MenuConfig::default(),
            )
        };
        report.any_changed()
    })
}

/// The neighbor in the party (`ff9play.FF9Play_GetPrev` / `FF9Play_GetNext`), wrapping.
pub(super) fn neighbor(world: &FieldWorld, member: i32, forward: bool) -> i32 {
    let party: Vec<i32> = world.party.iter().take(4).copied().collect();
    let Some(at) = party.iter().position(|id| *id == member) else {
        return member;
    };
    let len = party.len();
    party[if forward {
        (at + 1) % len
    } else {
        (at + len - 1) % len
    }]
}

/// The item the cursor is on, for the help line, the abilities and the stat preview: the worn
/// piece with the cursor on a slot, the candidate in the list.
fn hovered(st: &EquipState, world: &FieldWorld, tables: &MenuTables) -> Option<u16> {
    match st.focus {
        Focus::Command => None,
        Focus::Slot => world.equipped(st.member)[st.slot],
        Focus::List => candidates(world, tables, st.member, st.slot)
            .get(st.cursor)
            .map(|candidate| candidate.id),
    }
}

impl FieldMenu {
    pub(super) fn press_equip(
        &mut self,
        mut st: EquipState,
        pressed: i32,
        world: &mut FieldWorld,
        tables: &MenuTables,
    ) {
        let confirm = pressed & (pad::CONFIRM | pad::CIRCLE) != 0;
        let cancel = pressed & (pad::CANCEL | pad::CROSS) != 0;
        // `OnKeyLeftBumper` / `OnKeyRightBumper`: only on the command row and the slots.
        if matches!(st.focus, Focus::Command | Focus::Slot) && world.party.len() > 1 {
            let forward = pressed & pad::R1 != 0;
            if forward || pressed & pad::L1 != 0 {
                st.member = neighbor(world, st.member, forward);
            }
        }
        match st.focus {
            Focus::Command => {
                if pressed & (pad::LEFT | pad::UP) != 0 {
                    st.command = (st.command + COMMANDS.len() - 1) % COMMANDS.len();
                } else if pressed & (pad::RIGHT | pad::DOWN) != 0 {
                    st.command = (st.command + 1) % COMMANDS.len();
                }
                // The PC build's Shift swaps Optimize for the learning variant.
                if pressed & (pad::L2 | pad::R2) != 0 {
                    st.learn = !st.learn;
                }
                if pressed & pad::SQUARE != 0 {
                    // `OnKeySpecial`: straight to the Abilities screen of the same member.
                    self.screen = Screen::Abilities(AbilityState::new(st.member));
                    return;
                }
                if cancel {
                    self.screen = Screen::Member {
                        pick: Pick::Equip,
                        cursor: world
                            .party
                            .iter()
                            .position(|id| *id == st.member)
                            .unwrap_or(0),
                    };
                    return;
                }
                if confirm {
                    if st.command == 1 {
                        optimize(world, tables, st.member, st.learn);
                    } else {
                        st.focus = Focus::Slot;
                    }
                }
            }
            Focus::Slot => {
                st.slot = step(st.slot, 5, pressed);
                if cancel {
                    st.focus = Focus::Command;
                } else if confirm {
                    if st.command == 2 {
                        match remove_from(world, tables, st.member, st.slot) {
                            Ok(true) => {}
                            // The weapon slot, or a slot that holds nothing.
                            _ => self.refused = true,
                        }
                    } else {
                        st.focus = Focus::List;
                        st.cursor = 0;
                    }
                }
            }
            Focus::List => {
                let list = candidates(world, tables, st.member, st.slot);
                st.cursor = step(st.cursor, list.len(), pressed);
                if cancel {
                    st.focus = Focus::Slot;
                } else if confirm {
                    match list.get(st.cursor) {
                        // The `NoItem` placeholder row of an empty list.
                        None => self.refused = true,
                        Some(candidate) => {
                            if equip_item_in(world, tables, st.member, st.slot, candidate.id)
                                .is_ok()
                            {
                                st.focus = Focus::Slot;
                            } else {
                                self.refused = true;
                            }
                        }
                    }
                }
            }
        }
        self.screen = Screen::Equip(st);
    }
}

/// The stat panel: the current value of each stat, and while an item or Off is hovered the new
/// value to its right, green when higher and red when lower (`DisplayParameter`).
fn stats_window(st: &EquipState, world: &FieldWorld, tables: &MenuTables) -> MenuWindow {
    let character = tables.character(world, st.member);
    let now = tantalus_legacy::menu::equip::stat_array(&stats(
        &tables.db,
        character.basis,
        &character.equip,
    ));
    let change = match st.focus {
        Focus::List => hovered(st, world, tables).map(PreviewChange::Item),
        Focus::Slot if st.command == 2 => Some(PreviewChange::Off),
        _ => None,
    };
    let preview = change.and_then(|change| preview_stats(&tables.db, &character, st.slot, change));
    let mut texts = Vec::new();
    for (row, name) in STAT_NAMES.iter().enumerate() {
        let y = row as f32 * ROW;
        texts.push(at(6.0, y, *name, Tint::Yellow, false));
        texts.push(at(86.0, y, now[row].to_string(), Tint::White, true));
        if let Some(preview) = &preview {
            let tint = match preview.trend[row] {
                Trend::Up => Tint::Green,
                Trend::Down => Tint::Red,
                Trend::Same => Tint::White,
            };
            texts.push(at(128.0, y, preview.preview[row].to_string(), tint, true));
        }
    }
    window(STATS_X, BODY_Y, STATS_W, STAT_NAMES.len() as f32, texts)
}

/// Name, level, HP and MP beside the portrait, and the command row.
fn header(st: &EquipState, world: &FieldWorld, tables: &MenuTables, frame: &mut MenuFrame) {
    let member = st.member;
    let mut texts = header_texts(world, tables, member);
    for (index, label) in COMMANDS.iter().enumerate() {
        let label = if index == 1 && st.learn {
            LEARN_LABEL
        } else {
            label
        };
        let tint = if index == st.command {
            Tint::Yellow
        } else {
            Tint::White
        };
        let tint = if st.focus == Focus::Command || index == st.command {
            tint
        } else {
            Tint::Dim
        };
        texts.push(at(COMMAND_X, index as f32 * ROW, label, tint, false));
    }
    if st.focus != Focus::Command {
        // `selectedCaption`: the part the cursor is on.
        texts.push(at(CAPTION_X, 0.0, CAPTIONS[st.slot], Tint::Yellow, false));
    }
    frame
        .windows
        .push(window(LEFT_X, HEAD_Y, FULL_W, 3.0, texts));
    frame.images.push(header_face(world, member));
}

/// The header's name, `LV`, HP and MP (`FF9UIDataTool.DisplayCharacterDetail`), shared by the
/// Equip and Status screens; positions are in the header window.
pub(super) fn header_texts(world: &FieldWorld, tables: &MenuTables, member: i32) -> Vec<MenuText> {
    let level = tables.level(world.character_exp.get(&member).copied().unwrap_or(0));
    let (hp, max_hp, mp, max_mp) = world
        .character_stats
        .get(&member)
        .map_or((0, 0, 0, 0), |s| {
            (s.current_hp, s.max_hp, s.current_mp, s.max_mp)
        });
    let (hp_tint, mp_tint) = point_tints(hp, max_hp, mp, max_mp);
    let mut texts = vec![
        at(
            48.0,
            0.0,
            crate::name_menu::display_name(world, member),
            Tint::White,
            false,
        ),
        at(110.0, 0.0, "LV", Tint::Yellow, false),
        at(148.0, 0.0, level.to_string(), Tint::White, true),
    ];
    let points = [("HP", hp, max_hp, hp_tint), ("MP", mp, max_mp, mp_tint)];
    for (row, (label, now, max, tint)) in points.into_iter().enumerate() {
        let y = 14.0 + row as f32 * 14.0;
        texts.push(at(48.0, y, label, Tint::Yellow, false));
        texts.push(at(112.0, y, now.to_string(), tint, true));
        texts.push(at(116.0, y, "/", Tint::White, false));
        texts.push(at(148.0, y, max.to_string(), Tint::White, true));
    }
    texts
}

/// The portrait in the header window, half transparent at 0 HP.
pub(super) fn header_face(world: &FieldWorld, member: i32) -> MenuImage {
    let hp = world
        .character_stats
        .get(&member)
        .map_or(0, |s| s.current_hp);
    MenuImage {
        x: LEFT_X + 4.0,
        y: HEAD_Y + 3.0,
        w: FACE_SIZE,
        h: FACE_SIZE,
        art: MenuArt::Face {
            character: member,
            dim: hp == 0,
        },
    }
}

/// An item icon in the left column at `y`, shared with the Status screen.
pub(crate) fn icon_at(frame: &mut MenuFrame, tables: &MenuTables, id: u16, x: f32, y: f32) {
    let (shape, color) = tables.item_icons.get(&id).copied().unwrap_or((0, 0));
    frame.images.push(MenuImage {
        x,
        y,
        w: ICON_SIZE,
        h: ICON_SIZE,
        art: MenuArt::Icon {
            shape,
            color,
            dim: false,
        },
    });
}

fn icon(frame: &mut MenuFrame, tables: &MenuTables, id: u16, y: f32) {
    icon_at(frame, tables, id, LEFT_X + CELL_ICON, y);
}

pub(super) fn short(name: String) -> String {
    name.chars().take(NAME_LETTERS).collect()
}

/// The five slots with icons and names (`DisplayEquipment`); the weapon is grayed in Off, which
/// cannot take it off.
fn slots_window(st: &EquipState, world: &FieldWorld, tables: &MenuTables, frame: &mut MenuFrame) {
    let worn = world.equipped(st.member);
    let mut texts = Vec::new();
    for (row, item) in worn.iter().enumerate() {
        let y = row as f32 * ROW;
        let gray = st.command == 2 && row == 0;
        match item {
            Some(id) => {
                let tint = if gray { Tint::Dim } else { Tint::White };
                texts.push(at(CELL_NAME, y, short(tables.item_name(*id)), tint, false));
                icon(frame, tables, *id, BODY_Y + 3.0 + y);
            }
            None => texts.push(at(
                CELL_NAME,
                y,
                format!("- {} -", CAPTIONS[row]),
                Tint::Dim,
                false,
            )),
        }
    }
    frame
        .windows
        .push(window(LEFT_X, BODY_Y, LEFT_W, LIST_ROWS as f32, texts));
}

/// The candidate list (`DisplayInventoryInfo`): icon, name and stack count.
fn list_window(st: &EquipState, list: &[Candidate], tables: &MenuTables, frame: &mut MenuFrame) {
    let top = st.cursor.saturating_sub(LIST_ROWS - 1);
    let mut texts = Vec::new();
    for (row, candidate) in list.iter().skip(top).take(LIST_ROWS).enumerate() {
        let y = row as f32 * ROW;
        texts.push(at(
            CELL_NAME,
            y,
            short(tables.item_name(candidate.id)),
            Tint::White,
            false,
        ));
        texts.push(at(
            CELL_COUNT,
            y,
            candidate.count.to_string(),
            Tint::White,
            true,
        ));
        icon(frame, tables, candidate.id, BODY_Y + 3.0 + y);
    }
    frame
        .windows
        .push(window(LEFT_X, BODY_Y, LEFT_W, LIST_ROWS as f32, texts));
}

/// The abilities of the hovered item (`DisplayAbilityState`): the name, gray when the character
/// cannot learn it, and the AP progress of one it can (`Master` once learned). Without AP at all
/// (`FF9Abil_HasAp`) every name is gray.
fn ability_window(
    item: Option<u16>,
    world: &FieldWorld,
    tables: &MenuTables,
    member: i32,
) -> MenuWindow {
    let character = menu_character(world, tables, member);
    let has_ap = has_ap(&character);
    let mut texts = Vec::new();
    let abilities = item
        .and_then(|id| tables.db.get(id))
        .map(|data| data.ability.clone())
        .unwrap_or_default();
    for (row, id) in abilities
        .iter()
        .copied()
        .filter(|id| *id != 0)
        .take(ABILITY_ROWS)
        .enumerate()
    {
        let y = row as f32 * ROW;
        let bar = if has_ap {
            ap_bar(&character, id, true)
        } else {
            None
        };
        let tint = if bar.is_some() {
            Tint::White
        } else {
            Tint::Dim
        };
        texts.push(at(
            8.0,
            y,
            tables
                .abilities
                .name(id)
                .chars()
                .take(16)
                .collect::<String>(),
            tint,
            false,
        ));
        if let Some(bar) = bar {
            texts.push(ap_label(&bar, 160.0, y));
        }
    }
    window(LEFT_X, ABILITY_Y, LEFT_W, ABILITY_ROWS as f32, texts)
}

/// The AP progress of an ability (`DisplayAPBar`): `cur/max`, or `Master` once learned.
pub(super) fn ap_label(bar: &ApBar, x: f32, y: f32) -> MenuText {
    if bar.complete {
        at(x, y, "Master", Tint::Green, true)
    } else {
        at(x, y, format!("{}/{}", bar.cur, bar.max), Tint::Yellow, true)
    }
}

/// The command help while no item is hovered; wording by eye, the game reads it from its
/// localization table.
fn command_help(st: &EquipState, party: usize) -> String {
    let command = match st.command {
        0 => "Change equipment.",
        1 if st.learn => "Equip the gear that teaches abilities.",
        1 => "Equip the strongest gear.",
        _ => "Take off equipment.",
    };
    let keys = if party > 1 {
        "L1/R1: character. Square: abilities."
    } else {
        "Square: abilities."
    };
    format!("{command} {keys}")
}

pub(super) fn equip_frame(
    st: &EquipState,
    frame: &mut MenuFrame,
    world: &FieldWorld,
    tables: &MenuTables,
) {
    header(st, world, tables, frame);
    let list = candidates(world, tables, st.member, st.slot);
    if st.focus == Focus::List {
        list_window(st, &list, tables, frame);
    } else {
        slots_window(st, world, tables, frame);
    }
    frame.windows.push(stats_window(st, world, tables));
    let item = hovered(st, world, tables);
    frame
        .windows
        .push(ability_window(item, world, tables, st.member));
    let help = match (st.focus, item) {
        (Focus::Command, _) => command_help(st, world.party.len()),
        (_, Some(id)) => tables
            .item_help
            .get(&i32::from(id))
            .cloned()
            .unwrap_or_default(),
        _ => String::new(),
    };
    let texts = items::wrap(&help, HELP_CHARS)
        .into_iter()
        .take(HELP_LINES)
        .enumerate()
        .map(|(row, line)| at(6.0, row as f32 * ROW, line, Tint::White, false))
        .collect();
    frame
        .windows
        .push(window(LEFT_X, HELP_Y, FULL_W, HELP_LINES as f32, texts));
    frame.pointer = Some(match st.focus {
        Focus::Command => (
            LEFT_X + COMMAND_X - HAND_GAP,
            HEAD_Y + 3.0 + (st.command as f32 + 0.5) * ROW,
        ),
        Focus::Slot => (
            LEFT_X + CELL_HAND,
            BODY_Y + 3.0 + (st.slot as f32 + 0.5) * ROW,
        ),
        Focus::List => {
            let top = st.cursor.saturating_sub(LIST_ROWS - 1);
            (
                LEFT_X + CELL_HAND,
                BODY_Y + 3.0 + ((st.cursor - top) as f32 + 0.5) * ROW,
            )
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tantalus_game::field::world::CharacterStats;
    use tantalus_legacy::battle::rewards::PaEntry;
    use tantalus_legacy::shop::data::{ArmorData, ItemData, item_type};

    const ZIDANE: u64 = 1 << 11;
    const VIVI: u64 = 1 << 10;
    const ALL: u64 = !0;

    fn gear(tables: &mut MenuTables, id: u16, kind: u8, equip: u64, level: f32, name: &str) {
        let weapon = kind == item_type::WEAPON;
        tables.db.items.insert(
            id,
            ItemData {
                price: 0,
                selling_price: 0,
                equip,
                kind,
                sort: 0.0,
                eq_lv: level,
                bonus: 0,
                ability: vec![],
                weapon_power: weapon.then_some(10 + id as i32),
                armor: (!weapon).then_some(ArmorData {
                    p_def: id as i32,
                    p_ev: 0,
                    m_def: 0,
                    m_ev: 0,
                }),
            },
        );
        tables.item_names.insert(i32::from(id), name.into());
    }

    fn tables() -> MenuTables {
        let mut tables = MenuTables::default();
        tables.db.bonuses.push(StatBonus::default());
        gear(&mut tables, 1, item_type::WEAPON, ZIDANE, 1.0, "Dagger");
        gear(
            &mut tables,
            2,
            item_type::WEAPON,
            ZIDANE,
            2.0,
            "Mage Masher",
        );
        gear(&mut tables, 3, item_type::WEAPON, VIVI, 9.0, "Rod");
        gear(&mut tables, 10, item_type::HELMET, ALL, 3.0, "Bronze Helm");
        gear(&mut tables, 11, item_type::HELMET, ALL, 1.0, "Hat");
        gear(&mut tables, 12, item_type::ARMOR, ZIDANE, 1.0, "Vest");
        // Mage Masher teaches a support ability (193) and adds strength.
        tables.db.items.get_mut(&2).unwrap().ability = vec![193];
        tables.db.items.get_mut(&2).unwrap().bonus = 1;
        tables.db.bonuses.push(StatBonus {
            dex: 0,
            str_: 2,
            mgc: 0,
            wpr: 0,
        });
        tables.item_help.insert(2, "A mage blade.".into());
        tables
            .abilities
            .support_names
            .insert(1, "Auto-Reflect".into());
        tables.abilities.learnable.insert(
            0,
            vec![PaEntry {
                id: 193,
                max_ap: 20,
            }],
        );
        tables
    }

    fn world() -> FieldWorld {
        let mut world = FieldWorld::new();
        world.party = vec![0, 1];
        for id in [0, 1] {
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
        world.items.insert(2, 1);
        world.items.insert(3, 1);
        world.items.insert(10, 1);
        world.items.insert(11, 2);
        world.items.insert(12, 1);
        world
    }

    fn ids(list: &[Candidate]) -> Vec<u16> {
        list.iter().map(|candidate| candidate.id).collect()
    }

    fn open(world: &mut FieldWorld, tables: &MenuTables) -> FieldMenu {
        let mut menu = FieldMenu::new();
        menu.screen = Screen::Member {
            pick: Pick::Equip,
            cursor: 0,
        };
        menu.press(pad::CONFIRM, world, tables);
        assert!(matches!(menu.screen, Screen::Equip(_)));
        menu
    }

    fn stat_texts(frame: &MenuFrame) -> &[MenuText] {
        &frame
            .windows
            .iter()
            .find(|w| w.x == STATS_X && w.y == BODY_Y)
            .unwrap()
            .texts
    }

    #[test]
    fn the_candidate_list_holds_what_this_character_can_wear_in_eq_level_order() {
        let (tables, world) = (tables(), world());
        // Weapons: the Rod is Vivi's; the worn dagger is not in the stacks.
        assert_eq!(ids(&candidates(&world, &tables, 0, 0)), vec![2]);
        assert_eq!(ids(&candidates(&world, &tables, 1, 0)), vec![3]);
        // Helmets: both, the lower `eq_lv` first, with their stack counts.
        let helmets = candidates(&world, &tables, 0, 1);
        assert_eq!(ids(&helmets), vec![11, 10]);
        assert_eq!(helmets[0].count, 2);
        // The vest is Zidane's armor; Vivi cannot wear it; nothing fits a wrist.
        assert_eq!(ids(&candidates(&world, &tables, 0, 3)), vec![12]);
        assert!(candidates(&world, &tables, 1, 3).is_empty());
        assert!(candidates(&world, &tables, 0, 2).is_empty());
    }

    #[test]
    fn the_stat_panel_shows_current_and_new_values_with_up_and_down_colors() {
        let (tables, mut world) = (tables(), world());
        let mut menu = open(&mut world, &tables);
        // Equip, weapon slot: the Mage Masher is hovered, strength and attack go up.
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        let frame = menu.frame(&world, &tables);
        let new: Vec<&MenuText> = stat_texts(&frame).iter().filter(|t| t.x == 128.0).collect();
        assert_eq!(new.len(), 9);
        assert!(new.iter().any(|t| t.tint == Tint::Green));
        assert!(new.iter().all(|t| t.tint != Tint::Red));
        // Off on a worn helmet: the defense falls.
        equip_item_in(&mut world, &tables, 0, 1, 10).unwrap();
        let mut menu = open(&mut world, &tables);
        menu.press(pad::LEFT, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::DOWN, &mut world, &tables);
        let frame = menu.frame(&world, &tables);
        let defense = stat_texts(&frame)
            .iter()
            .find(|t| t.x == 128.0 && t.tint == Tint::Red)
            .expect("a falling stat");
        assert_eq!(defense.text, "0");
    }

    #[test]
    fn equipping_moves_the_old_piece_and_the_new_one_through_the_inventory() {
        let (tables, mut world) = (tables(), world());
        equip_item_in(&mut world, &tables, 0, 0, 2).unwrap();
        assert_eq!(world.equipped(0)[0], Some(2));
        assert_eq!(world.items.get(&1), Some(&1), "the dagger came back");
        assert_eq!(world.items.get(&2), None, "the masher left the stacks");
        // A piece Zidane cannot wear is refused and nothing moves.
        let before = world.clone();
        assert!(equip_item_in(&mut world, &tables, 0, 0, 3).is_err());
        assert_eq!(world, before);
        // Back again.
        equip_item_in(&mut world, &tables, 0, 0, 1).unwrap();
        assert_eq!(world.equipped(0)[0], Some(1));
        assert_eq!(world.items.get(&2), Some(&1));
        assert_eq!(world.items.get(&1), None);
    }

    #[test]
    fn remove_takes_a_piece_off_but_never_the_weapon() {
        let (tables, mut world) = (tables(), world());
        equip_item_in(&mut world, &tables, 0, 1, 10).unwrap();
        assert_eq!(world.items.get(&10), None);
        assert_eq!(remove_from(&mut world, &tables, 0, 1), Ok(true));
        assert_eq!(world.equipped(0)[1], None);
        assert_eq!(world.items.get(&10), Some(&1), "the helm is held again");
        // An empty slot: nothing changes.
        assert_eq!(remove_from(&mut world, &tables, 0, 1), Ok(false));
        // The weapon: refused, still worn.
        let before = world.clone();
        assert_eq!(
            remove_from(&mut world, &tables, 0, 0),
            Err(EquipError::WeaponSlot)
        );
        assert_eq!(world, before);
        assert_eq!(world.equipped(0)[0], Some(1));
    }

    #[test]
    fn the_off_command_refuses_the_weapon_and_removes_the_rest_from_the_screen() {
        let (tables, mut world) = (tables(), world());
        equip_item_in(&mut world, &tables, 0, 1, 10).unwrap();
        let mut menu = open(&mut world, &tables);
        // Off, then the weapon slot: refused.
        menu.press(pad::LEFT, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert!(menu.refused);
        assert_eq!(world.equipped(0)[0], Some(1));
        // The helmet slot: off.
        menu.press(pad::DOWN, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(world.equipped(0)[1], None);
        assert_eq!(world.items.get(&10), Some(&1));
    }

    #[test]
    fn optimize_wears_the_highest_level_pieces_and_returns_the_old_ones() {
        let (tables, mut world) = (tables(), world());
        equip_item_in(&mut world, &tables, 0, 1, 11).unwrap();
        assert!(optimize(&mut world, &tables, 0, false));
        let worn = world.equipped(0);
        // `EquipStrongest`: the Mage Masher over the dagger, the Bronze Helm over the Hat, the
        // Vest in the empty armor slot; nothing fits the empty wrist and accessory slots.
        assert_eq!(worn, [Some(2), Some(10), None, Some(12), None]);
        assert_eq!(world.items.get(&1), Some(&1));
        assert_eq!(world.items.get(&11), Some(&2));
        assert_eq!(world.items.get(&3), Some(&1), "the Rod is not Zidane's");
        // Already the strongest: nothing changes.
        assert!(!optimize(&mut world, &tables, 0, false));
    }

    #[test]
    fn the_optimize_command_runs_on_confirm_and_the_bumpers_switch_member() {
        let (tables, mut world) = (tables(), world());
        let mut menu = open(&mut world, &tables);
        menu.press(pad::RIGHT, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(world.equipped(0)[0], Some(2));
        menu.press(pad::R1, &mut world, &tables);
        let Screen::Equip(st) = &menu.screen else {
            panic!("still on the equip screen");
        };
        assert_eq!(st.member, 1);
        menu.press(pad::L1, &mut world, &tables);
        let Screen::Equip(st) = &menu.screen else {
            panic!("still on the equip screen");
        };
        assert_eq!(st.member, 0);
    }

    #[test]
    fn the_hovered_item_shows_its_help_and_the_abilities_it_teaches() {
        let (tables, mut world) = (tables(), world());
        world.ability_pa.entry(0).or_default().insert(193, 5);
        let mut menu = open(&mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        let frame = menu.frame(&world, &tables);
        let ability = frame
            .windows
            .iter()
            .find(|w| w.y == ABILITY_Y)
            .expect("the ability window");
        assert!(ability.texts.iter().any(|t| t.text == "Auto-Reflect"));
        assert!(ability.texts.iter().any(|t| t.text == "5/20"));
        let help = frame.windows.iter().find(|w| w.y == HELP_Y).unwrap();
        assert!(help.texts.iter().any(|t| t.text == "A mage blade."));
        // Back on the slot, the worn dagger teaches nothing.
        menu.press(pad::CANCEL, &mut world, &tables);
        let frame = menu.frame(&world, &tables);
        let ability = frame.windows.iter().find(|w| w.y == ABILITY_Y).unwrap();
        assert!(ability.texts.is_empty());
    }

    #[test]
    fn a_support_ability_the_old_gear_gave_goes_off_with_it() {
        let (tables, mut world) = (tables(), world());
        equip_item_in(&mut world, &tables, 0, 0, 2).unwrap();
        world.ability_pa.entry(0).or_default().insert(193, 5);
        world.support_enabled.insert(0, vec![1]);
        equip_item_in(&mut world, &tables, 0, 0, 1).unwrap();
        assert!(world.support_enabled[&0].is_empty());
    }

    #[test]
    fn the_worn_gear_and_the_stacks_survive_a_save() {
        let (tables, mut world) = (tables(), world());
        optimize(&mut world, &tables, 0, false);
        let dir = std::env::temp_dir().join(format!("tantalus-equip-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let save = crate::play_save::PlaySave {
            format: crate::play_save::SAVE_FORMAT,
            map: 704,
            position: None,
            ticks: 0,
            world: world.for_save(),
            place: None,
        };
        crate::play_save::write(&dir, 1, &save).unwrap();
        let loaded = crate::play_save::read(&dir, 1).unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded.world.equipped(0), world.equipped(0));
        assert_eq!(loaded.world.items, world.items);
    }

    #[test]
    fn square_leaves_for_the_abilities_screen_and_cancel_climbs_back_out() {
        let (tables, mut world) = (tables(), world());
        let mut menu = open(&mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CANCEL, &mut world, &tables);
        menu.press(pad::CANCEL, &mut world, &tables);
        assert!(matches!(menu.screen, Screen::Member { .. }));
        let mut menu = open(&mut world, &tables);
        menu.press(pad::SQUARE, &mut world, &tables);
        assert!(matches!(menu.screen, Screen::Abilities(_)));
    }
}
