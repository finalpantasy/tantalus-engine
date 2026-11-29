//! The Abilities screen after Memoria's `AbilityUI` (`Global/AbilityUI.cs`): a character header
//! (portrait, name, level, HP and MP) with the command row Use / Equip (`SubMenu`), the two-column
//! list of active abilities (`DisplayAA`, `DisplayAADetail`: name and MP cost) or of support
//! abilities (`DisplaySA`, `DisplaySADetail`: stone marker, name and stone cost), the ability info
//! panel (`AbilityInfoHUD`: the AP bar and the worn items that teach the ability, set by
//! `SetAbilityInfo`), the command name of an active ability (`DisplayCommandName`), the magic
//! stones left (`MagicStonePanel`), the help line of the hovered ability and the target party
//! panel (`DisplayTarget`).
//!
//! The rules live in the legacy `menu::ability` core (`CheckAAType`, `CheckSAType`,
//! `toggle_support`, ...) driven on the real world by `ability_menu::menu_character`: the AP
//! progress, the learned abilities, the worn gear, the enabled support abilities
//! (`FieldWorld::support_enabled`, which battle, Equip, Status and saves read) and the current HP
//! and MP. L1 and R1 switch member on the command row (`OnKeyLeftBumper`), Square there opens
//! Equip (`OnKeySpecial`) and on a support row switches the whole boosted chain.
//!
//! Using an ability follows `OnKeyConfirm` on the target group: `SFieldCalculator.FieldCalcMain`
//! runs the action's field script for each target, and when any worked the caster pays the MP
//! (`GetMp`). Scripts done: 10 Magic Recovery (Cure, Cura, Curaga: `SetupSpellHeal`,
//! `ApplyConcentrate`, `ApplyMultiTarget`, `HealHp`) and 13 Revive (Life, Full-Life:
//! `ReviveSpell`). Script 12 (Panacea, Stona, Esuna) cures statuses, which the field world does
//! not track, so it never works here.
//!
//! Placement of the windows is by eye in PSX pixels (the prefab was not measured). Differences:
//! the list shows only the rows the game draws (it keeps blank cells for hidden abilities), the
//! stone icons are small gauges (lit when the ability is on), the command help lines are worded
//! here (the game reads its localization), the header and help windows are not drawn while the
//! target panel is up, `TargetType.Self` is not special-cased (no menu ability has it).

use super::equip::{
    BODY_Y, FULL_W, HEAD_Y, LEFT_X, ap_label, header_face, header_texts, icon_at, neighbor,
};
use super::items::{grid_step, panel_x_for, target_panel, wrap};
use super::*;
use crate::ability_menu::{FieldAction, menu_character};
use tantalus_legacy::menu::ability::{
    AbilityContext, AbilityLists, AbilityType, EquippedAbilities, SubMenuAccess, ability_lists,
    active_index, ap_bar, check_aa_type, check_sa_type, equipped_abilities, first_active_row,
    has_ap, mp_cost, sub_menu_enabled, support_ability_id, support_index, support_row_display,
    toggle_support, toggle_support_special,
};
use tantalus_legacy::party_menu::item::can_toggle_multi;

/// `AbilityUI.SubMenu`: Use, Equip.
const COMMANDS: [&str; 2] = ["Use", "Equip"];
const COMMAND_X: [f32; 2] = [186.0, 244.0];
/// Where the command name or the magic stones sit under the command row.
const INFO_X: f32 = 186.0;
const INFO_RIGHT: f32 = 294.0;
const LIST_ROWS: usize = 6;
const LIST_H: f32 = LIST_ROWS as f32 * ROW + 6.0;
const CELL_W: f32 = 154.0;
const CELL_HAND: f32 = 8.0;
const CELL_NAME: f32 = 20.0;
const CELL_STONE: f32 = 18.0;
const CELL_STONE_NAME: f32 = 32.0;
const CELL_NUMBER: f32 = 140.0;
const STONE_W: f32 = 10.0;
const STONE_H: f32 = 6.0;
const INFO_Y: f32 = BODY_Y + LIST_H + 3.0;
const AP_BAR_X: f32 = 32.0;
const AP_BAR_W: f32 = 92.0;
const AP_LABEL_RIGHT: f32 = 174.0;
const GEAR_X: f32 = 184.0;
const EQUIP_ICON_X: f32 = 216.0;
const EQUIP_ICON_STEP: f32 = 16.0;
/// The help line sits under the one-row info panel and holds three lines.
const HELP_Y_ABILITY: f32 = INFO_Y + ROW + 6.0 + 3.0;
const BAR_H: f32 = 5.0;
const HELP_LINES: usize = 3;
const HELP_CHARS: usize = 40;
/// `FF9FABIL_EVENT_NOMAGIC` and `battle.GARNET_SUMMON_FLAG` (`gEventGlobal` indexes).
const EVENT_NOMAGIC: usize = 227;
const EVENT_GARNET_SUMMON: usize = 18;
/// `SupportAbility.Concentrate`.
const CONCENTRATE: i32 = 33;
/// Field scripts of `SFieldCalculator.DefaultFieldScript`.
const SCRIPT_RECOVERY: i32 = 10;
const SCRIPT_REVIVE: i32 = 13;

/// Which group has the cursor (`ButtonGroupState.ActiveGroup`: `SubMenuGroupButton`,
/// `ActionAbilityGroupButton` / `SupportAbilityGroupButton`, `TargetGroupButton`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Focus {
    Command,
    List,
    Target {
        ability: i32,
        cursor: usize,
        multi: bool,
        can_multi: bool,
    },
}

/// The Abilities screen's position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AbilityState {
    pub(super) member: i32,
    /// `currentSubMenu`: 0 Use (active abilities), 1 Equip (support abilities).
    pub(super) command: usize,
    pub(super) focus: Focus,
    /// The list cell under the hand.
    pub(super) cursor: usize,
}

impl AbilityState {
    pub(super) fn new(member: i32) -> Self {
        Self {
            member,
            command: 0,
            focus: Focus::Command,
            cursor: 0,
        }
    }

    fn support(&self) -> bool {
        self.command == 1
    }
}

/// One drawn row of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) id: i32,
    pub(super) ty: AbilityType,
}

/// What `AbilityUI` reads of the world besides the character: `gEventGlobal[18]` and `[227]`.
fn flag(world: &FieldWorld, index: usize) -> bool {
    world
        .global_memory
        .bytes()
        .get(index)
        .is_some_and(|byte| *byte != 0)
}

fn context(world: &FieldWorld) -> AbilityContext {
    AbilityContext {
        garnet_summon_flag: flag(world, EVENT_GARNET_SUMMON),
        ..AbilityContext::default()
    }
}

/// Everything one pass over a member reads: the character, the gear's abilities and the lists.
struct Sheet {
    ch: tantalus_legacy::menu::MenuCharacter,
    eqp: EquippedAbilities,
    lists: AbilityLists,
    ctx: AbilityContext,
}

fn sheet(world: &FieldWorld, tables: &MenuTables, member: i32) -> Sheet {
    let ch = menu_character(world, tables, member);
    Sheet {
        eqp: equipped_abilities(&tables.db, &ch.equip),
        lists: ability_lists(&ch, &tables.abilities.support),
        ctx: context(world),
        ch,
    }
}

impl Sheet {
    /// The rows of the Use or the Equip list in the game's order (`aaIdList`, `saIdList`); rows
    /// the game leaves blank (`NoDraw`) are dropped.
    fn rows(&self, tables: &MenuTables, support: bool) -> Vec<Row> {
        let table = &tables.abilities;
        let (ids, kind) = if support {
            (&self.lists.support, true)
        } else {
            (&self.lists.active, false)
        };
        ids.iter()
            .map(|id| Row {
                id: *id,
                ty: if kind {
                    check_sa_type(&self.ch, &table.support, &self.ctx, &self.eqp, *id)
                } else {
                    check_aa_type(&self.ch, &self.ctx, &self.eqp, &table.actions, *id)
                },
            })
            .filter(|row| row.ty != AbilityType::NoDraw)
            .collect()
    }

    /// `isAAEnable` and `isSAEnable` (`InitialData`).
    fn enabled(&self, world: &FieldWorld) -> (bool, bool) {
        let access = SubMenuAccess {
            no_magic_event: flag(world, EVENT_NOMAGIC),
            ..SubMenuAccess::default()
        };
        sub_menu_enabled(&self.ch, &self.lists, &access)
    }
}

/// The rows of one member's list.
#[cfg(test)]
fn list_rows(world: &FieldWorld, tables: &MenuTables, member: i32, support: bool) -> Vec<Row> {
    sheet(world, tables, member).rows(tables, support)
}

fn field_action(tables: &MenuTables, ability: i32) -> Option<FieldAction> {
    tables
        .abilities
        .field_actions
        .get(&active_index(ability)?)
        .copied()
}

/// The MP an active ability costs (`GetMp`; `garnet` is the summon flag, `gEventGlobal[18]`).
fn cost_with(tables: &MenuTables, garnet: bool, ability: i32) -> i32 {
    active_index(ability)
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| tables.abilities.actions.get(i))
        .map_or(0, |info| mp_cost(info, garnet))
}

fn cost_of(tables: &MenuTables, world: &FieldWorld, ability: i32) -> i32 {
    cost_with(tables, flag(world, EVENT_GARNET_SUMMON), ability)
}

/// `FieldCalculator.ApplyRecover` and `ApplyMpRecover` need no more than the world's stats.
fn apply_to(
    world: &mut FieldWorld,
    tables: &MenuTables,
    caster: i32,
    action: FieldAction,
    target: i32,
    divided: bool,
    seed: u32,
) -> bool {
    let Some(hurt) = world.character_stats.get(&target).copied() else {
        return false;
    };
    let concentrate = menu_character(world, tables, caster).is_enabled(CONCENTRATE);
    let recover = match action.script {
        // `CanBeHealed(true, false)`: alive and not at full HP.
        SCRIPT_RECOVERY if hurt.current_hp > 0 && hurt.current_hp < hurt.max_hp => {
            let ch = menu_character(world, tables, caster);
            let level = tables.level(world.character_exp.get(&caster).copied().unwrap_or(0)) as i32;
            let magic = stats(&tables.db, ch.basis, &ch.equip).mgc;
            // `SetupSpellHeal`: Comn.random16() % (1 + (level + magic >> 3)).
            let mut attack = magic + (seed as i32) % (1 + ((level + magic) >> 3));
            if concentrate {
                attack = (attack * 3) >> 1;
            }
            if divided {
                attack /= 2;
            }
            action.power * attack
        }
        // `CanBeRevived`: knocked out. `ReviveSpell`.
        SCRIPT_REVIVE if hurt.current_hp <= 0 => {
            let ch = tables.character(world, target);
            let spirit = stats(&tables.db, ch.basis, &ch.equip).wpr;
            hurt.max_hp * (spirit + action.power) / if concentrate { 50 } else { 100 }
        }
        _ => return false,
    };
    if let Some(stat) = world.character_stats.get_mut(&target) {
        stat.current_hp = (stat.current_hp + recover).clamp(0, stat.max_hp);
    }
    true
}

/// `OnKeyConfirm` on the target group: the ability on one member, or on every member while
/// `multi` (`Cursor` 1: the many-target types divide). When any worked the caster pays the MP.
/// Returns whether any worked.
pub(super) fn use_ability(
    world: &mut FieldWorld,
    tables: &MenuTables,
    caster: i32,
    ability: i32,
    targets: &[i32],
    multi: bool,
    seed: u32,
) -> bool {
    let Some(action) = field_action(tables, ability) else {
        return false;
    };
    let cost = cost_of(tables, world, ability);
    if world
        .character_stats
        .get(&caster)
        .is_none_or(|stat| stat.current_mp < cost)
    {
        return false;
    }
    let divided = multi && (3..=5).contains(&action.target);
    let mut worked = false;
    for (index, target) in targets.iter().enumerate() {
        let salt = seed.wrapping_add(index as u32 * 7);
        worked |= apply_to(world, tables, caster, action, *target, divided, salt);
    }
    if worked && let Some(stat) = world.character_stats.get_mut(&caster) {
        stat.current_mp = (stat.current_mp - cost).max(0);
    }
    worked
}

/// A support ability confirmed (`toggle` runs `toggle_support` or the Square variant): the new
/// switches go to the world, which battle, Equip and the save read, and `FF9Play_Update` runs
/// (HP+ and MP+ change the maximums). Returns whether the game accepted it.
fn change_support(
    world: &mut FieldWorld,
    tables: &MenuTables,
    member: i32,
    id: i32,
    special: bool,
) -> bool {
    let mut sheet = sheet(world, tables, member);
    let table = &tables.abilities.support;
    let result = if special {
        toggle_support_special(&mut sheet.ch, table, &sheet.ctx, &sheet.eqp, id)
    } else {
        toggle_support(&mut sheet.ch, table, &sheet.ctx, &sheet.eqp, id)
    };
    if result.is_err() {
        return false;
    }
    world
        .support_enabled
        .insert(member, sheet.ch.enabled.clone());
    world.update_character_max(member);
    true
}

impl FieldMenu {
    pub(super) fn press_abilities(
        &mut self,
        mut st: AbilityState,
        pressed: i32,
        world: &mut FieldWorld,
        tables: &MenuTables,
    ) {
        let confirm = pressed & (pad::CONFIRM | pad::CIRCLE) != 0;
        let cancel = pressed & (pad::CANCEL | pad::CROSS) != 0;
        let party = world.party.len().min(4);
        let arrows = pressed & (pad::UP | pad::DOWN | pad::LEFT | pad::RIGHT) != 0;
        match st.focus {
            Focus::Command => {
                let (use_on, equip_on) = sheet(world, tables, st.member).enabled(world);
                if arrows {
                    // `OnItemSelect`: hovering the other command shows its list.
                    st.command = 1 - st.command;
                    st.cursor = 0;
                }
                // `OnKeyLeftBumper` / `OnKeyRightBumper`: only with more than one member.
                if party > 1 && pressed & (pad::L1 | pad::R1) != 0 {
                    st.member = neighbor(world, st.member, pressed & pad::R1 != 0);
                    st.cursor = 0;
                }
                if pressed & pad::SQUARE != 0 {
                    // `OnKeySpecial`: straight to the Equip screen of the same member.
                    self.screen = Screen::Equip(EquipState::open(st.member));
                    return;
                }
                if cancel {
                    self.screen = Screen::Member {
                        pick: Pick::Abilities,
                        cursor: world
                            .party
                            .iter()
                            .position(|id| *id == st.member)
                            .unwrap_or(0),
                    };
                    return;
                }
                if confirm {
                    // The list opens on its first usable row (`firstActiveAbility`).
                    let sheet = sheet(world, tables, st.member);
                    let allowed = if st.support() { equip_on } else { use_on };
                    if allowed {
                        let rows = sheet.rows(tables, st.support());
                        let types: Vec<AbilityType> = rows.iter().map(|row| row.ty).collect();
                        st.cursor = first_active_row(&types, st.support());
                        st.focus = Focus::List;
                    } else {
                        self.refused = true;
                    }
                }
            }
            Focus::List => {
                let sheet = sheet(world, tables, st.member);
                let rows = sheet.rows(tables, st.support());
                st.cursor = grid_step(st.cursor, rows.len(), pressed);
                if cancel {
                    st.focus = Focus::Command;
                } else if confirm || pressed & pad::SQUARE != 0 {
                    let special = !confirm;
                    match rows.get(st.cursor).copied() {
                        Some(row) if st.support() => {
                            if !change_support(world, tables, st.member, row.id, special) {
                                self.refused = true;
                            }
                        }
                        Some(row) if confirm && row.ty == AbilityType::Enable => {
                            if let Some(action) = field_action(tables, row.id) {
                                let target = action.target;
                                let all = matches!(target, 6..=8 | 12);
                                st.focus = Focus::Target {
                                    ability: row.id,
                                    cursor: 0,
                                    multi: all,
                                    can_multi: can_toggle_multi(target, party),
                                };
                            } else {
                                self.refused = true;
                            }
                        }
                        Some(_) if confirm => self.refused = true,
                        _ => {}
                    }
                }
            }
            Focus::Target {
                ability,
                cursor,
                multi,
                can_multi,
            } => {
                let moved = if multi {
                    cursor
                } else {
                    step(cursor, party, pressed)
                };
                // `ToggleMultipleTarget` on L1 or R1.
                let now_multi = if pressed & (pad::L1 | pad::R1) != 0 && can_multi {
                    !multi
                } else {
                    multi
                };
                st.focus = Focus::Target {
                    ability,
                    cursor: moved,
                    multi: now_multi,
                    can_multi,
                };
                if cancel {
                    st.focus = Focus::List;
                } else if confirm {
                    let seed = (self.revision as u32).wrapping_mul(2_654_435_761) >> 24;
                    let targets: Vec<i32> = if multi {
                        world.party.iter().take(4).copied().collect()
                    } else {
                        world.party.get(moved).copied().into_iter().collect()
                    };
                    if use_ability(world, tables, st.member, ability, &targets, multi, seed) {
                        // The caster cannot pay again: back to the list
                        // (`caster.cur.mp < mpCost`).
                        let mp = world
                            .character_stats
                            .get(&st.member)
                            .map_or(0, |stat| stat.current_mp);
                        if mp < cost_of(tables, world, ability) {
                            st.focus = Focus::List;
                        }
                    } else {
                        self.refused = true;
                    }
                }
            }
        }
        self.screen = Screen::Abilities(st);
    }
}

/// The header window: portrait, name, level, HP, MP, the command row, and under it the command
/// of the hovered ability (`CommandPanel`) or the magic stones (`MagicStonePanel`).
fn header(
    st: &AbilityState,
    sheet: &Sheet,
    world: &FieldWorld,
    tables: &MenuTables,
    row: Option<Row>,
    frame: &mut MenuFrame,
) {
    let mut texts = header_texts(world, tables, st.member);
    let (use_on, equip_on) = sheet.enabled(world);
    for (index, label) in COMMANDS.iter().enumerate() {
        let on = if index == 0 { use_on } else { equip_on };
        let tint = if !on {
            Tint::Dim
        } else if index == st.command {
            Tint::Yellow
        } else {
            Tint::White
        };
        texts.push(at(COMMAND_X[index], 0.0, *label, tint, false));
    }
    if st.support() {
        texts.push(at(INFO_X, ROW, "Stones", Tint::Yellow, false));
        texts.push(at(
            INFO_RIGHT,
            ROW,
            format!("{}/{}", sheet.ch.cur_capa, sheet.ch.max_capa),
            Tint::White,
            true,
        ));
    } else if st.focus != Focus::Command
        && let Some(row) = row
        && row.ty != AbilityType::NoDraw
    {
        let name = tables.abilities.command_name(st.member, row.id);
        texts.push(at(INFO_X, ROW, name, Tint::White, false));
    }
    frame
        .windows
        .push(window(LEFT_X, HEAD_Y, FULL_W, 3.0, texts));
    frame.images.push(header_face(world, st.member));
}

/// The cells of the list; under the target panel (`covered`, absolute x range) a name is cut or
/// left out, the windows being see-through.
fn list_window(
    st: &AbilityState,
    sheet: &Sheet,
    rows: &[Row],
    tables: &MenuTables,
    covered: Option<(f32, f32)>,
    frame: &mut MenuFrame,
) {
    let table = &tables.abilities;
    let first = (st.cursor / 2).saturating_sub(LIST_ROWS - 1);
    let mut texts = Vec::new();
    let clear = |from: f32, to: f32| covered.is_none_or(|(a, b)| to <= a || from >= b);
    if rows.is_empty() {
        texts.push(at(CELL_NAME, 0.0, "Nothing here", Tint::Dim, false));
    }
    for (index, row) in rows.iter().enumerate() {
        let (line, column) = (index / 2, index % 2);
        if line < first || line >= first + LIST_ROWS {
            continue;
        }
        let x = column as f32 * CELL_W;
        let y = (line - first) as f32 * ROW;
        let (name, number, tint, name_x) = if st.support() {
            let sa = support_index(row.id).unwrap_or(0);
            let (shown, cost) = support_row_display(&sheet.ch, &table.support, sa, row.ty);
            // `DisplaySADetail`: gray when it cannot be had or changed, white otherwise.
            let tint = match row.ty {
                AbilityType::CantSpell | AbilityType::CantDisable => Tint::Dim,
                _ => Tint::White,
            };
            let lit = matches!(row.ty, AbilityType::Selected | AbilityType::CantDisable);
            if clear(LEFT_X + x + CELL_STONE, LEFT_X + x + CELL_STONE + STONE_W) {
                frame.images.push(MenuImage {
                    x: LEFT_X + x + CELL_STONE,
                    y: BODY_Y + 3.0 + y + 4.0,
                    w: STONE_W,
                    h: STONE_H,
                    art: MenuArt::Bar {
                        fill: if lit { 1.0 } else { 0.0 },
                        tint: if row.ty == AbilityType::CantDisable {
                            Tint::Yellow
                        } else {
                            Tint::Green
                        },
                    },
                });
            }
            (
                table.name(support_ability_id(shown)),
                cost.to_string(),
                tint,
                CELL_STONE_NAME,
            )
        } else {
            let mp = cost_with(tables, sheet.ctx.garnet_summon_flag, row.id);
            // `DisplayAADetail`: the cost is blank when 0; gray when it cannot be used now.
            let tint = if row.ty == AbilityType::Enable {
                Tint::White
            } else {
                Tint::Dim
            };
            (
                table.name(row.id),
                if mp != 0 {
                    mp.to_string()
                } else {
                    String::new()
                },
                tint,
                CELL_NAME,
            )
        };
        // The letters that fit before the cost, and before the panel.
        let right_edge = x + CELL_NUMBER - 24.0;
        let mut room = ((right_edge - x - name_x) / 7.0).max(0.0) as usize;
        if let Some((start, _)) = covered {
            let to_panel = start - LEFT_X - x - name_x;
            if to_panel < right_edge - x - name_x {
                room = room.min((to_panel / 7.0).max(0.0) as usize);
            }
        }
        let name: String = name.chars().take(room).collect();
        if !name.is_empty() {
            texts.push(at(x + name_x, y, name, tint, false));
        }
        if !number.is_empty() && clear(LEFT_X + x + CELL_NUMBER - 24.0, LEFT_X + x + CELL_NUMBER) {
            texts.push(at(x + CELL_NUMBER, y, number, tint, true));
        }
    }
    frame
        .windows
        .push(window(LEFT_X, BODY_Y, FULL_W, LIST_ROWS as f32, texts));
    if covered.is_none() {
        let line = st.cursor / 2 - first;
        let column = st.cursor % 2;
        if st.focus == Focus::List {
            frame.pointer = Some((
                LEFT_X + column as f32 * CELL_W + CELL_HAND,
                BODY_Y + 3.0 + (line as f32 + 0.5) * ROW,
            ));
        }
    }
}

/// `AbilityInfoHUD`: the AP bar of the hovered ability (`DisplayAPBar`, the number hidden for an
/// action ability of type bit 2) and the icons of the worn items that teach it
/// (`equipmentPartInAbilityDict`).
fn info_window(sheet: &Sheet, row: Row, tables: &MenuTables, frame: &mut MenuFrame) {
    let mut texts = vec![at(8.0, 0.0, "AP", Tint::Yellow, false)];
    let show_text = if row.id < 192 {
        active_index(row.id)
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| tables.abilities.actions.get(i))
            .is_none_or(|info| info.kind & 2 == 0)
    } else {
        true
    };
    if has_ap(&sheet.ch)
        && let Some(bar) = ap_bar(&sheet.ch, row.id, show_text)
    {
        frame.images.push(MenuImage {
            x: LEFT_X + AP_BAR_X,
            y: INFO_Y + 3.0 + 4.0,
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
            texts.push(ap_label(&bar, AP_LABEL_RIGHT, 0.0));
        }
    }
    texts.push(at(GEAR_X, 0.0, "Gear", Tint::Yellow, false));
    if let (Some(mask), Some(items)) = (sheet.eqp.parts.get(&row.id), sheet.eqp.items.get(&row.id))
    {
        let mut slot = 0.0;
        for (part, item) in items.iter().enumerate() {
            if mask & (1 << part) != 0 {
                icon_at(
                    frame,
                    tables,
                    *item,
                    LEFT_X + EQUIP_ICON_X + slot * EQUIP_ICON_STEP,
                    INFO_Y + 3.0,
                );
                slot += 1.0;
            }
        }
    }
    frame
        .windows
        .push(window(LEFT_X, INFO_Y, FULL_W, 1.0, texts));
}

/// The help line: the install's text for the hovered ability (`Button.Help.Text`), or the command
/// help while the hand is on the command row (wording by eye).
fn help_text(
    st: &AbilityState,
    sheet: &Sheet,
    row: Option<Row>,
    tables: &MenuTables,
    party: usize,
    world: &FieldWorld,
) -> String {
    let table = &tables.abilities;
    if st.focus == Focus::Command {
        let (use_on, equip_on) = sheet.enabled(world);
        let command = match (st.command, use_on, equip_on) {
            (0, true, _) => "Use an ability.",
            (0, false, _) => "No ability can be used now.",
            (_, _, true) => "Switch support abilities on or off.",
            _ => "This character has no support abilities.",
        };
        let keys = if party > 1 {
            "L1/R1: character. Square: equipment."
        } else {
            "Square: equipment."
        };
        return format!("{command} {keys}");
    }
    let Some(row) = row else {
        return String::new();
    };
    if st.support() {
        let sa = support_index(row.id).unwrap_or(0);
        // The help of the version shown (`DisplaySADetail` reassigns `supportId`).
        let (shown, _) = support_row_display(&sheet.ch, &table.support, sa, row.ty);
        table.support_help.get(&shown).cloned().unwrap_or_default()
    } else {
        active_index(row.id)
            .and_then(|index| table.active_help.get(&index))
            .cloned()
            .unwrap_or_default()
    }
}

pub(super) fn abilities_frame(
    st: &AbilityState,
    frame: &mut MenuFrame,
    world: &FieldWorld,
    tables: &MenuTables,
) {
    let sheet = sheet(world, tables, st.member);
    let rows = sheet.rows(tables, st.support());
    let row = rows.get(st.cursor).copied();
    if let Focus::Target { cursor, multi, .. } = st.focus {
        // The panel covers one side: a left-column ability slides it in from the right.
        let panel_x = panel_x_for(st.cursor);
        list_window(
            st,
            &sheet,
            &rows,
            tables,
            Some((panel_x, panel_x + PARTY_W)),
            frame,
        );
        target_panel(frame, world, tables, panel_x, multi, cursor);
        return;
    }
    // On the command row the list shown is the hovered command's, with nothing under the hand.
    let hovered = if st.focus == Focus::Command {
        None
    } else {
        row
    };
    header(st, &sheet, world, tables, hovered, frame);
    list_window(st, &sheet, &rows, tables, None, frame);
    if let Some(row) = hovered {
        info_window(&sheet, row, tables, frame);
    }
    let help = help_text(st, &sheet, hovered, tables, world.party.len(), world);
    let texts = wrap(&help, HELP_CHARS)
        .into_iter()
        .take(HELP_LINES)
        .enumerate()
        .map(|(line, text)| at(6.0, line as f32 * ROW, text, Tint::White, false))
        .collect();
    frame.windows.push(window(
        LEFT_X,
        HELP_Y_ABILITY,
        FULL_W,
        HELP_LINES as f32,
        texts,
    ));
    if st.focus == Focus::Command {
        frame.pointer = Some((
            LEFT_X + COMMAND_X[st.command] - HAND_GAP,
            HEAD_Y + 3.0 + 0.5 * ROW,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tantalus_game::field::world::CharacterStats;
    use tantalus_legacy::battle::rewards::PaEntry;
    use tantalus_legacy::menu::SupportRow;
    use tantalus_legacy::menu::ability::ActionInfo;
    use tantalus_legacy::shop::StatBonus;
    use tantalus_legacy::shop::data::{ItemData, item_type};

    const CURE: i32 = 1;
    const LIFE: i32 = 2;
    const FIRE: i32 = 3;
    /// Support abilities 1 and 2 (ids 193 and 194), 6 stones each of 10.
    const SA_ONE: i32 = 193;
    const SA_TWO: i32 = 194;

    fn tables() -> MenuTables {
        let mut tables = MenuTables {
            exp: vec![0, 100, 300],
            ..MenuTables::default()
        };
        tables.db.bonuses.push(StatBonus::default());
        // Item 40: a weapon that teaches Life and the second support ability.
        tables.db.items.insert(
            40,
            ItemData {
                price: 0,
                selling_price: 0,
                equip: !0,
                kind: item_type::WEAPON,
                sort: 0.0,
                eq_lv: 1.0,
                bonus: 0,
                ability: vec![LIFE, SA_TWO],
                weapon_power: Some(10),
                armor: None,
            },
        );
        tables.item_icons.insert(40, (2, 3));
        tables.base.insert(
            0,
            tantalus_game::new_game::BaseStats {
                speed: 20,
                strength: 20,
                magic: 18,
                spirit: 20,
                gems: 10,
            },
        );
        tables.base.insert(
            1,
            tantalus_game::new_game::BaseStats {
                speed: 20,
                strength: 20,
                magic: 18,
                spirit: 20,
                gems: 10,
            },
        );
        let table = &mut tables.abilities;
        table.active_names.extend([
            (CURE, "Cure".to_string()),
            (LIFE, "Life".to_string()),
            (FIRE, "Fire".to_string()),
        ]);
        table.support_names.extend([
            (1, "Auto-Reflect".to_string()),
            (2, "Auto-Float".to_string()),
        ]);
        table.active_help.insert(CURE, "Restores HP.".into());
        table.support_help.insert(1, "Reflects spells.".into());
        table.command_names.insert(7, "Wht Mag".into());
        table.command_sets.insert(0, ([0, 0, 7, 0, 0, 0], [0; 6]));
        table.commands.insert(7, vec![CURE, LIFE]);
        table.actions = vec![
            ActionInfo::default(),
            ActionInfo { mp: 6, kind: 1 },
            ActionInfo { mp: 8, kind: 1 },
            ActionInfo { mp: 4, kind: 0 },
        ];
        table.field_actions.insert(
            CURE,
            FieldAction {
                script: SCRIPT_RECOVERY,
                power: 16,
                target: 3,
            },
        );
        table.field_actions.insert(
            LIFE,
            FieldAction {
                script: SCRIPT_REVIVE,
                power: 5,
                target: 1,
            },
        );
        let entry = |id, max_ap| PaEntry { id, max_ap };
        table.learnable.insert(
            0,
            vec![
                entry(CURE, 30),
                entry(LIFE, 20),
                entry(FIRE, 50),
                entry(SA_ONE, 20),
                entry(SA_TWO, 20),
            ],
        );
        let stones = |gems| SupportRow {
            gems,
            boosted: vec![],
        };
        table.support.rows = vec![stones(0), stones(6), stones(6)];
        tables
    }

    fn world() -> FieldWorld {
        let mut world = FieldWorld::new();
        world.party = vec![0, 1];
        for (id, hp, mp) in [(0, 10, 20), (1, 0, 20)] {
            world.character_stats.insert(
                id,
                CharacterStats {
                    current_hp: hp,
                    max_hp: 1000,
                    current_mp: mp,
                    max_mp: 30,
                },
            );
        }
        // Cure is learned; Life (5 of 20) is still being learned, from the worn weapon; Fire
        // (10 of 50) is neither learned nor worn.
        world.apply_ap(0, CURE, 30, 30);
        world.apply_ap(0, LIFE, 20, 5);
        world.apply_ap(0, FIRE, 50, 10);
        world.apply_ap(0, SA_ONE, 20, 20);
        world.apply_ap(0, SA_TWO, 20, 3);
        world.equip(0, 0, Some(40));
        world
    }

    fn open(world: &mut FieldWorld, tables: &MenuTables) -> FieldMenu {
        let mut menu = FieldMenu::new();
        menu.screen = Screen::Member {
            pick: Pick::Abilities,
            cursor: 0,
        };
        menu.press(pad::CONFIRM, world, tables);
        assert!(matches!(menu.screen, Screen::Abilities(_)));
        menu
    }

    fn state(menu: &FieldMenu) -> AbilityState {
        match &menu.screen {
            Screen::Abilities(st) => st.clone(),
            other => panic!("not on Abilities: {other:?}"),
        }
    }

    fn texts(frame: &MenuFrame) -> Vec<String> {
        frame
            .windows
            .iter()
            .flat_map(|window| window.texts.iter().map(|text| text.text.clone()))
            .collect()
    }

    #[test]
    fn the_list_has_the_learned_rows_and_the_gear_rows_still_being_learned() {
        let (mut world, tables) = (world(), tables());
        let rows = list_rows(&world, &tables, 0, false);
        let ids: Vec<i32> = rows.iter().map(|row| row.id).collect();
        // Preset order; Fire is hidden (not learned, not worn).
        assert_eq!(ids, vec![CURE, LIFE]);
        assert!(rows.iter().all(|row| row.ty == AbilityType::Enable));
        // Life, being learned from the gear, shows its AP progress in the info panel.
        let mut menu = open(&mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::RIGHT, &mut world, &tables);
        assert_eq!(state(&menu).cursor, 1);
        let frame = menu.frame(&world, &tables);
        assert!(texts(&frame).contains(&"5/20".to_string()));
        assert!(frame.images.iter().any(|image| matches!(
            image.art,
            MenuArt::Bar { fill, .. } if (fill - 0.25).abs() < 1e-6
        )));
        // The worn weapon's icon is in the info panel.
        assert!(frame.images.iter().any(|image| matches!(
            image.art,
            MenuArt::Icon {
                shape: 2,
                color: 3,
                ..
            }
        )));
        // Without the weapon the row goes (it is not learned).
        world.equip(0, 0, None);
        let ids: Vec<i32> = list_rows(&world, &tables, 0, false)
            .iter()
            .map(|row| row.id)
            .collect();
        assert_eq!(ids, vec![CURE]);
    }

    #[test]
    fn a_row_the_caster_cannot_afford_or_cannot_use_on_the_field_is_gray() {
        let (mut world, mut tables) = (world(), tables());
        world.character_stats.get_mut(&0).unwrap().current_mp = 7;
        let types: Vec<AbilityType> = list_rows(&world, &tables, 0, false)
            .iter()
            .map(|row| row.ty)
            .collect();
        // 7 MP pays Cure (6) and not Life (8).
        assert_eq!(types, vec![AbilityType::Enable, AbilityType::CantSpell]);
        // An ability without the menu bit is gray whatever the MP.
        tables.abilities.actions[1].kind = 0;
        assert_eq!(
            list_rows(&world, &tables, 0, false)[0].ty,
            AbilityType::CantSpell
        );
    }

    #[test]
    fn the_command_row_the_command_name_and_the_help_come_from_the_tables() {
        let (mut world, tables) = (world(), tables());
        let mut menu = open(&mut world, &tables);
        let all = texts(&menu.frame(&world, &tables));
        assert!(all.contains(&"Use".to_string()) && all.contains(&"Equip".to_string()));
        assert!(all.iter().any(|text| text.starts_with("Use an ability.")));
        menu.press(pad::CONFIRM, &mut world, &tables);
        let all = texts(&menu.frame(&world, &tables));
        assert!(all.contains(&"Wht Mag".to_string()), "{all:?}");
        assert!(all.contains(&"Restores HP.".to_string()));
        assert!(all.contains(&"6".to_string()));
    }

    #[test]
    fn the_bumpers_switch_member_and_square_opens_equip_from_the_command_row() {
        let (mut world, tables) = (world(), tables());
        let mut menu = open(&mut world, &tables);
        menu.press(pad::R1, &mut world, &tables);
        assert_eq!(state(&menu).member, 1);
        menu.press(pad::L1, &mut world, &tables);
        assert_eq!(state(&menu).member, 0);
        // On a list the bumpers do nothing.
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::R1, &mut world, &tables);
        assert_eq!(state(&menu).member, 0);
        menu.press(pad::CANCEL, &mut world, &tables);
        menu.press(pad::SQUARE, &mut world, &tables);
        assert!(matches!(menu.screen, Screen::Equip(_)));
    }

    #[test]
    fn cure_heals_the_target_and_costs_the_caster_mp() {
        let (mut world, tables) = (world(), tables());
        let mut menu = open(&mut world, &tables);
        // Use, Cure, then the first member.
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert!(matches!(state(&menu).focus, Focus::Target { .. }));
        menu.press(pad::CONFIRM, &mut world, &tables);
        let stat = world.character_stats[&0];
        assert_eq!(stat.current_mp, 14);
        assert!(stat.current_hp > 10);
        assert!(!menu.refused);
        // The panel shows the new HP.
        let all = texts(&menu.frame(&world, &tables));
        assert!(all.contains(&stat.current_hp.to_string()), "{all:?}");
    }

    #[test]
    fn a_cure_on_a_full_or_knocked_out_member_is_refused_and_costs_nothing() {
        let (mut world, tables) = (world(), tables());
        world.character_stats.get_mut(&0).unwrap().current_hp = 1000;
        let mut menu = open(&mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert!(menu.refused);
        assert_eq!(world.character_stats[&0].current_mp, 20);
        // Member 1 is knocked out: Cure does not raise it.
        menu.press(pad::DOWN, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(world.character_stats[&1].current_hp, 0);
        assert_eq!(world.character_stats[&0].current_mp, 20);
    }

    #[test]
    fn life_raises_a_knocked_out_member_by_the_revive_formula() {
        let (mut world, tables) = (world(), tables());
        let mut menu = open(&mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        // Life is the second row.
        menu.press(pad::RIGHT, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::DOWN, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        // `max.hp * (spirit + power) / 100`: 1000 * (20 + 5) / 100.
        let revived = world.character_stats[&1];
        assert_eq!(revived.current_hp, 250);
        assert_eq!(world.character_stats[&0].current_mp, 12);
        assert!(!menu.refused);
    }

    #[test]
    fn the_target_panel_closes_when_the_caster_can_no_longer_pay() {
        let (mut world, tables) = (world(), tables());
        world.character_stats.get_mut(&0).unwrap().current_mp = 6;
        let mut menu = open(&mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(world.character_stats[&0].current_mp, 0);
        assert_eq!(state(&menu).focus, Focus::List);
        // Cure is gray now and does not open the panel.
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(state(&menu).focus, Focus::List);
        assert!(menu.refused);
    }

    #[test]
    fn many_target_cure_heals_every_member_and_divides_the_power() {
        let (mut world, tables) = (world(), tables());
        world.character_stats.get_mut(&1).unwrap().current_hp = 5;
        let one = {
            let mut copy = world.clone();
            assert!(use_ability(&mut copy, &tables, 0, CURE, &[1], false, 3));
            copy.character_stats[&1].current_hp - 5
        };
        assert!(use_ability(&mut world, &tables, 0, CURE, &[0, 1], true, 3));
        // Half the attack per member, one MP payment.
        let divided = world.character_stats[&1].current_hp - 5;
        assert!(divided < one && divided > one / 3, "{divided} {one}");
        assert_eq!(world.character_stats[&0].current_mp, 14);
    }

    #[test]
    fn a_support_ability_takes_and_returns_stones_against_the_budget() {
        let (mut world, tables) = (world(), tables());
        let mut menu = open(&mut world, &tables);
        // Equip, then the list: Auto-Reflect (learned) and Auto-Float (worn, still learning).
        menu.press(pad::RIGHT, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(list_rows(&world, &tables, 0, true).len(), 2);
        let ch = menu_character(&world, &tables, 0);
        assert_eq!((ch.cur_capa, ch.max_capa), (10, 10));
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(world.support_enabled[&0], vec![1]);
        assert_eq!(menu_character(&world, &tables, 0).cur_capa, 4);
        // The second costs 6 of the 4 left: refused, nothing changes.
        menu.press(pad::RIGHT, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert!(menu.refused);
        assert_eq!(world.support_enabled[&0], vec![1]);
        // The stones show in the header, and the row of the one on is lit.
        let frame = menu.frame(&world, &tables);
        assert!(texts(&frame).contains(&"4/10".to_string()));
        assert!(frame.images.iter().any(|image| matches!(
            image.art,
            MenuArt::Bar {
                fill: 1.0,
                tint: Tint::Green
            }
        )));
        // Unequipping the first gives its stones back and the second now fits.
        menu.press(pad::LEFT, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert!(world.support_enabled[&0].is_empty());
        assert_eq!(menu_character(&world, &tables, 0).cur_capa, 10);
        menu.press(pad::RIGHT, &mut world, &tables);
        menu.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(world.support_enabled[&0], vec![2]);
    }

    #[test]
    fn battle_reads_the_support_ability_the_menu_switched_on() {
        let (mut world, tables) = (world(), tables());
        assert!(change_support(&mut world, &tables, 0, SA_ONE, false));
        // `FieldWorld::support_enabled` holds the `SupportAbility` indexes the battle reads.
        assert_eq!(world.support_enabled.get(&0), Some(&vec![1]));
        assert!(change_support(&mut world, &tables, 0, SA_ONE, false));
        assert_eq!(world.support_enabled.get(&0), Some(&Vec::new()));
    }

    #[test]
    fn the_switches_and_the_stones_survive_a_save_and_load() {
        let (mut world, tables) = (world(), tables());
        assert!(change_support(&mut world, &tables, 0, SA_ONE, false));
        let dir = std::env::temp_dir().join(format!("tantalus-abilities-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let save = crate::play_save::PlaySave {
            format: crate::play_save::SAVE_FORMAT,
            map: 704,
            position: None,
            ticks: 0,
            world: world.for_save(),
            place: None,
        };
        crate::play_save::write(&dir, 1, &save).expect("write");
        let loaded = crate::play_save::read(&dir, 1)
            .expect("read")
            .expect("slot exists");
        let _ = std::fs::remove_dir_all(&dir);
        let restored = loaded.world;
        assert_eq!(restored.support_enabled[&0], vec![1]);
        let (before, after) = (
            menu_character(&world, &tables, 0),
            menu_character(&restored, &tables, 0),
        );
        assert_eq!((after.cur_capa, after.enabled.clone()), (4, vec![1]));
        assert_eq!(after.pa, before.pa);
        // The list reads the same, with the row still lit.
        assert_eq!(
            list_rows(&restored, &tables, 0, true),
            list_rows(&world, &tables, 0, true)
        );
        assert_eq!(
            list_rows(&restored, &tables, 0, true)[0].ty,
            AbilityType::Selected
        );
    }

    #[test]
    fn the_real_tables_and_texts_load_from_the_install() {
        let (Some(data), Some(memoria)) = (
            std::env::var_os("FFIX_GAME_DATA"),
            std::env::var_os("FFIX_MEMORIA"),
        ) else {
            return;
        };
        let memoria = std::path::Path::new(&memoria);
        let source = std::fs::read_to_string(
            memoria.join("Assembly-CSharp/Global/Event/Engine/EventEngineUtils.cs"),
        )
        .unwrap();
        let text = crate::field_data::FieldText::open(
            std::path::Path::new(&data),
            &source,
            "us".to_owned(),
        )
        .unwrap();
        let mut table = crate::ability_menu::AbilityTables::load(
            &memoria.join("Memoria.Patcher/StreamingAssets/Data"),
            text.names("ability/aa_name").unwrap(),
            text.names("ability/sa_name").unwrap(),
        )
        .unwrap();
        table.active_help = text.menu_text("ability/aa_help").unwrap();
        table.support_help = text.menu_text("ability/sa_help").unwrap();
        table.command_names = text.names("command/com_name").unwrap();
        // Cure, Life and Esuna are the field scripts 10, 13 and 12; Cure hits many allies.
        let cure = table.field_actions[&1];
        assert_eq!((cure.script, cure.power, cure.target), (10, 16, 3));
        assert_eq!(table.field_actions[&5].script, 13);
        assert_eq!(table.field_actions[&10].script, 12);
        assert!(table.active_help[&1].starts_with("Restores HP"));
        assert!(!table.support_help[&1].is_empty());
        // Garnet's Cure is held by her White Magic command.
        assert_eq!(table.command_name(2, 1), "Wht Mag");
    }
}
