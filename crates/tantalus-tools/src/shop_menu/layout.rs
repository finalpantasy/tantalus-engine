//! The frame of the shop screens, after Memoria's `ShopUI` (`Global/ShopUI.cs`). One list per
//! shop type: the item list of a grocery (`DisplayItem`, eight lines), the weapon and synthesis
//! list (`DisplayWeapon`, five lines, `UpdateUserInterface` reduces the line count to 65%), and
//! the two-column sell list (`DisplaySellItem`). Each cell is an icon (`FF9UIDataTool.DisplayItem`),
//! the name and the price or the count, gray when it cannot be bought; the item under the cursor
//! sends its help text to the help bar (`Button.Help.Text = FF9TextTool.ItemHelpDescription`).
//!
//! Placement of the windows is by eye in PSX pixels (the prefab was not measured), the way the
//! Equip and Items screens are laid out. The title, the gil and count labels follow
//! `DisplayHelpPanel` and `DisplayInfo`; the party panel follows `DisplayCharacterInfo`
//! (`charInfoHud`); the quantity dialog follows `DisplayConfirmDialog`.

use tantalus_game::FieldWorld;
use tantalus_game::field::shop::inventory_from_world;
use tantalus_legacy::shop::{
    Recipe, ShopComparison, ShopKind, equip_mask_from_char_id, equip_part_of, shop_comparison,
};

use super::{
    COMMANDS, COMPARE_WIDTH, Entry, LIST_ROWS_ITEM, LIST_ROWS_WEAPON, Screen, ShopMenu, ShopTables,
};
use crate::field_menu::{
    MenuArt, MenuFrame, MenuImage, MenuTables, ROW, Tint, at, icon_at, window, wrap,
};

const LEFT_X: f32 = 6.0;
const FULL_W: f32 = 308.0;
const HEAD_Y: f32 = 3.0;
const HEAD_ROWS: f32 = 3.0;
const CMD_W: f32 = 80.0;
const CMD_TEXT_X: f32 = 20.0;
const HAND_GAP: f32 = 13.0;
const BODY_Y: f32 = 54.0;
const LIST_W: f32 = 196.0;
const SIDE_X: f32 = 206.0;
const SIDE_W: f32 = 108.0;
const HELP_Y: f32 = 188.0;
const HELP_LINES: usize = 2;
const HELP_CHARS: usize = 40;
/// Under the five-line list: the ingredients and the weapon shop's quantity dialog.
const LOW_Y: f32 = 134.0;
/// A cell's hand, icon and name positions from its left edge (as the Equip list).
const CELL_HAND: f32 = 8.0;
const CELL_ICON: f32 = 16.0;
const CELL_NAME: f32 = 34.0;
/// The sell list's cells (as the Items list).
const SELL_CELL_W: f32 = 154.0;
const SELL_HAND: f32 = 8.0;
const SELL_ICON: f32 = 20.0;
const SELL_NAME: f32 = 38.0;
const SELL_COUNT: f32 = 150.0;
const SELL_LETTERS: usize = 14;
const NAME_LETTERS: usize = 16;
/// One member's band of the party panel and the portrait inside it.
const MEMBER_H: f32 = 28.0;
const FACE: f32 = 26.0;

fn clip(text: String, letters: usize) -> String {
    text.chars().take(letters).collect()
}

fn lit(on: bool) -> Tint {
    if on { Tint::White } else { Tint::Dim }
}

/// The icon of `id` in a window whose body starts at (`wx`, `wy`), at `x` and `y` inside it.
#[allow(clippy::too_many_arguments)]
fn cell_icon(
    frame: &mut MenuFrame,
    tables: &MenuTables,
    id: u16,
    wx: f32,
    wy: f32,
    x: f32,
    y: f32,
    dim: bool,
) {
    icon_at(frame, tables, id, wx + x, wy + 3.0 + y);
    if dim
        && let Some(MenuImage {
            art: MenuArt::Icon { dim, .. },
            ..
        }) = frame.images.last_mut()
    {
        *dim = true;
    }
}

/// The first line of a list on screen when the cursor is on `index`.
fn first_line(index: usize, per_line: usize, lines: usize) -> usize {
    (index / per_line).saturating_sub(lines - 1)
}

/// The help of the commands and the quantity dialog (`BuyHelp`, `SellHelp`, `SynthHelp`,
/// `*QtyHelp` of the game's localization table; the table is not among the install's text
/// files, so the wording is by eye).
fn command_help(screen: Screen, kind: ShopKind, recipe: bool) -> &'static str {
    match screen {
        Screen::Command(0) => "Buy items.",
        Screen::Command(1) => "Sell items you hold.",
        Screen::Command(_) => "Leave the shop.",
        Screen::Count { sell: true, .. } => "How many to sell? Left/Right: 1, Up/Down: 10.",
        Screen::Count { .. } if recipe => "How many to synthesize? Left/Right: 1, Up/Down: 10.",
        Screen::Count { .. } => "How many to buy? Left/Right: 1, Up/Down: 10.",
        _ if kind == ShopKind::Synthesis => "Choose an item to synthesize.",
        _ => "",
    }
}

impl ShopMenu {
    /// What to draw now.
    pub(super) fn layout(
        &self,
        world: &FieldWorld,
        tables: &MenuTables,
        shops: &ShopTables,
    ) -> MenuFrame {
        let mut frame = MenuFrame::default();
        // The list the cursor is in, the row under it and the quantity open.
        let (selling, cursor, counting) = match self.screen {
            Screen::Command(_) => (false, None, None),
            Screen::Buy(cursor) => (false, Some(cursor), None),
            Screen::Sell(cursor) => (true, Some(cursor), None),
            Screen::Count {
                sell, row, count, ..
            } => (sell, Some(row), Some(count)),
        };
        // The Sell command shows the sell list behind its cursor.
        let selling_list = selling || matches!(self.screen, Screen::Command(1));
        let entries = self.entries(world, tables, shops);
        let held = self.sell_rows(world, tables);
        let entry = cursor
            .filter(|_| !selling)
            .and_then(|cursor| entries.get(cursor).copied());
        let shown = if selling {
            cursor.and_then(|cursor| held.get(cursor)).map(|row| row.0)
        } else {
            entry.map(|entry| entry.item)
        };
        let recipe = entry
            .and_then(|entry| entry.recipe)
            .and_then(|id| shops.recipes.iter().find(|recipe| recipe.id == id));
        let has_commands = self.kind != ShopKind::Synthesis;
        let compact = self.kind != ShopKind::Item;

        if has_commands {
            self.commands(&mut frame);
        }
        self.header(&mut frame, world, tables, shops, shown, entry, has_commands);
        if selling_list {
            self.sell_list(&mut frame, tables, &held, cursor.filter(|_| selling));
        } else {
            let rows = if compact {
                LIST_ROWS_WEAPON
            } else {
                LIST_ROWS_ITEM
            };
            self.buy_list(&mut frame, tables, &entries, cursor, rows);
        }
        if compact
            && !selling_list
            && let Some(item) = shown
        {
            self.party_panel(&mut frame, world, tables, item);
        }
        if let (Some(recipe), None) = (recipe, counting) {
            ingredients(&mut frame, world, tables, recipe);
        }
        if let Some(count) = counting {
            let shape = Dialog {
                selling,
                count,
                compact,
            };
            self.dialog(&mut frame, world, tables, &entries, &held, cursor, shape);
        }
        // The help bar: the hovered item's text, or the command's.
        let help = match shown {
            Some(id) if counting.is_none() => tables
                .item_help
                .get(&i32::from(id))
                .cloned()
                .unwrap_or_default(),
            _ => command_help(self.screen, self.kind, recipe.is_some()).to_string(),
        };
        let texts = wrap(&help, HELP_CHARS)
            .into_iter()
            .take(HELP_LINES)
            .enumerate()
            .map(|(row, line)| at(6.0, row as f32 * ROW, line, Tint::White, false))
            .collect();
        frame
            .windows
            .push(window(LEFT_X, HELP_Y, FULL_W, HELP_LINES as f32, texts));
        frame
    }

    /// `ShopUI.SubMenu`: Buy, Sell, Exit.
    fn commands(&self, frame: &mut MenuFrame) {
        let picked = match self.screen {
            Screen::Command(command) => command,
            Screen::Sell(_) | Screen::Count { sell: true, .. } => 1,
            _ => 0,
        };
        let active = matches!(self.screen, Screen::Command(_));
        let texts = COMMANDS
            .iter()
            .enumerate()
            .map(|(index, label)| {
                at(
                    CMD_TEXT_X,
                    index as f32 * ROW,
                    *label,
                    lit(active || picked == index),
                    false,
                )
            })
            .collect();
        frame
            .windows
            .push(window(LEFT_X, HEAD_Y, CMD_W, HEAD_ROWS, texts));
        if let Screen::Command(command) = self.screen {
            frame.pointer = Some((
                LEFT_X + CMD_TEXT_X - HAND_GAP,
                HEAD_Y + 3.0 + (command as f32 + 0.5) * ROW,
            ));
        }
    }

    /// The title, the gil, and the count held and worn of the item under the cursor
    /// (`DisplayHelpPanel`, `DisplayInfo`).
    #[allow(clippy::too_many_arguments)]
    fn header(
        &self,
        frame: &mut MenuFrame,
        world: &FieldWorld,
        tables: &MenuTables,
        shops: &ShopTables,
        shown: Option<u16>,
        entry: Option<Entry>,
        has_commands: bool,
    ) {
        let (x, w) = if has_commands {
            (LEFT_X + CMD_W + 4.0, FULL_W - CMD_W - 4.0)
        } else {
            (LEFT_X, FULL_W)
        };
        // `ShopUI.InitializeData`: a weapon list that also sells goods is a grocery.
        let grocery = shops
            .shops
            .shops
            .get(&self.id)
            .into_iter()
            .flatten()
            .any(|item| equip_part_of(&tables.db, *item).is_none());
        let title = if self.kind == ShopKind::Synthesis || entry.is_some_and(|e| e.recipe.is_some())
        {
            "Synthesis Shop"
        } else if self.kind == ShopKind::Item || grocery {
            "Item Shop"
        } else {
            "Weapon Shop"
        };
        let owned = shown.map_or(0, |item| inventory_from_world(world).count(item));
        let mut texts = vec![
            at(8.0, 0.0, title, Tint::Yellow, false),
            at(8.0, ROW, "Gil", Tint::Yellow, false),
            at(w - 120.0, ROW, world.gil.to_string(), Tint::White, true),
            at(w - 108.0, ROW, "Owned", Tint::Yellow, false),
            at(w - 8.0, ROW, owned.to_string(), Tint::White, true),
        ];
        if self.kind != ShopKind::Item {
            // Gray unless the item is equipment (`weaponEquipLabel.color`).
            let equipment = shown.is_some_and(|item| equip_part_of(&tables.db, item).is_some());
            let worn = shown.map_or(0, |item| Self::worn(world, item));
            texts.push(at(w - 108.0, 2.0 * ROW, "Worn", lit(equipment), false));
            texts.push(at(
                w - 8.0,
                2.0 * ROW,
                worn.to_string(),
                lit(equipment),
                true,
            ));
        }
        frame.windows.push(window(x, HEAD_Y, w, HEAD_ROWS, texts));
    }

    /// The buy list: icon, name and price, gray when it cannot be bought.
    fn buy_list(
        &self,
        frame: &mut MenuFrame,
        tables: &MenuTables,
        entries: &[Entry],
        cursor: Option<usize>,
        rows: usize,
    ) {
        let top = first_line(cursor.unwrap_or(0), 1, rows).min(entries.len().saturating_sub(rows));
        let mut texts = Vec::new();
        for (line, entry) in entries.iter().skip(top).take(rows).enumerate() {
            let y = line as f32 * ROW;
            let tint = lit(entry.enabled);
            let name = clip(tables.item_name(entry.item), NAME_LETTERS);
            texts.push(at(CELL_NAME, y, name, tint, false));
            texts.push(at(LIST_W - 8.0, y, entry.price.to_string(), tint, true));
            cell_icon(
                frame,
                tables,
                entry.item,
                LEFT_X,
                BODY_Y,
                CELL_ICON,
                y,
                !entry.enabled,
            );
        }
        frame
            .windows
            .push(window(LEFT_X, BODY_Y, LIST_W, rows as f32, texts));
        if let Some(cursor) = cursor {
            frame.pointer = Some((
                LEFT_X + CELL_HAND,
                BODY_Y + 3.0 + ((cursor - top) as f32 + 0.5) * ROW,
            ));
        }
    }

    /// The sell list: two columns of icon, name and count (`DisplaySellItem`).
    fn sell_list(
        &self,
        frame: &mut MenuFrame,
        tables: &MenuTables,
        held: &[(u16, i32, bool)],
        cursor: Option<usize>,
    ) {
        let first = first_line(cursor.unwrap_or(0), 2, LIST_ROWS_ITEM);
        let mut texts = Vec::new();
        for (index, (item, count, sells)) in held.iter().enumerate() {
            let (line, column) = (index / 2, index % 2);
            if line < first || line >= first + LIST_ROWS_ITEM {
                continue;
            }
            let y = (line - first) as f32 * ROW;
            let x = column as f32 * SELL_CELL_W;
            let tint = lit(*sells);
            let name = clip(tables.item_name(*item), SELL_LETTERS);
            texts.push(at(x + SELL_NAME, y, name, tint, false));
            texts.push(at(x + SELL_COUNT, y, count.to_string(), tint, true));
            cell_icon(
                frame,
                tables,
                *item,
                LEFT_X,
                BODY_Y,
                x + SELL_ICON,
                y,
                !*sells,
            );
        }
        frame
            .windows
            .push(window(LEFT_X, BODY_Y, FULL_W, LIST_ROWS_ITEM as f32, texts));
        if let Some(cursor) = cursor {
            let (line, column) = (cursor / 2, cursor % 2);
            frame.pointer = Some((
                LEFT_X + column as f32 * SELL_CELL_W + SELL_HAND,
                BODY_Y + 3.0 + ((line - first) as f32 + 0.5) * ROW,
            ));
        }
    }

    /// Who can equip the item and what it changes (`DisplayCharacterInfo`): the portrait of
    /// each member (half transparent when the item is not for them), the new rating and under
    /// it the change, green when higher and red when lower.
    fn party_panel(
        &self,
        frame: &mut MenuFrame,
        world: &FieldWorld,
        tables: &MenuTables,
        item: u16,
    ) {
        let Some(part) = equip_part_of(&tables.db, item) else {
            return;
        };
        let caption = if part == 0 { "Attack" } else { "Defense" };
        let mut texts = vec![at(8.0, 0.0, caption, Tint::Yellow, false)];
        if world.party.len() > COMPARE_WIDTH {
            // `UpdateNavigateCharacterTooltip`: L1 and R1 page through the party.
            texts.push(at(SIDE_W - 8.0, 0.0, "L1 R1", Tint::Cyan, true));
        }
        let faces_y = BODY_Y + 3.0 + ROW;
        for (slot, member) in world
            .party
            .iter()
            .skip(self.chara_start)
            .take(COMPARE_WIDTH)
            .enumerate()
        {
            let character = tables.character(world, *member);
            let mask = equip_mask_from_char_id(*member as u32);
            let Some(compare) = shop_comparison(&tables.db, item, mask, &character.equip) else {
                break;
            };
            let y = ROW + slot as f32 * MEMBER_H;
            frame.images.push(MenuImage {
                x: SIDE_X + 4.0,
                y: faces_y + slot as f32 * MEMBER_H,
                w: FACE,
                h: FACE,
                art: MenuArt::Face {
                    character: *member,
                    dim: !compare.can_equip,
                },
            });
            if compare.can_equip {
                let (value, change) = rating_texts(&compare);
                texts.push(at(SIDE_W - 8.0, y, value.0, value.1, true));
                if let Some((text, tint)) = change {
                    texts.push(at(SIDE_W - 8.0, y + ROW, text, tint, true));
                }
            }
        }
        let rows = 1.0 + MEMBER_H * COMPARE_WIDTH as f32 / ROW;
        frame
            .windows
            .push(window(SIDE_X, BODY_Y, SIDE_W, rows, texts));
    }

    /// The quantity dialog (`DisplayConfirmDialog`): the item, the count and the price. A sale
    /// takes the header's place and adds the gil, count held and worn (`InfoDialog`).
    #[allow(clippy::too_many_arguments)]
    fn dialog(
        &self,
        frame: &mut MenuFrame,
        world: &FieldWorld,
        tables: &MenuTables,
        entries: &[Entry],
        held: &[(u16, i32, bool)],
        cursor: Option<usize>,
        shape: Dialog,
    ) {
        let Some(cursor) = cursor else { return };
        let Dialog {
            selling,
            count,
            compact,
        } = shape;
        let (item, unit, verb) = if selling {
            let Some(&(item, _, _)) = held.get(cursor) else {
                return;
            };
            let price = tables
                .db
                .get(item)
                .map_or(0, |data| data.selling_price.max(0) as u32);
            (item, price, "Sell")
        } else {
            let Some(entry) = entries.get(cursor) else {
                return;
            };
            let verb = if entry.recipe.is_some() { "Mix" } else { "Buy" };
            (entry.item, entry.price, verb)
        };
        let total = (unit * count.max(0) as u32).to_string();
        let name = tables.item_name(item);
        if selling {
            let owned = inventory_from_world(world).count(item);
            let mut texts = vec![
                at(CELL_NAME, 0.0, clip(name, 24), Tint::White, false),
                at(8.0, ROW, verb, Tint::Yellow, false),
                at(72.0, ROW, format!("x{count}"), Tint::Yellow, false),
                at(FULL_W - 8.0, ROW, total, Tint::White, true),
                at(8.0, 2.0 * ROW, "Gil", Tint::Yellow, false),
                at(112.0, 2.0 * ROW, world.gil.to_string(), Tint::White, true),
                at(128.0, 2.0 * ROW, "Owned", Tint::Yellow, false),
                at(212.0, 2.0 * ROW, owned.to_string(), Tint::White, true),
            ];
            if equip_part_of(&tables.db, item).is_some() {
                let worn = Self::worn(world, item).to_string();
                texts.push(at(228.0, 2.0 * ROW, "Worn", Tint::Yellow, false));
                texts.push(at(FULL_W - 8.0, 2.0 * ROW, worn, Tint::White, true));
            }
            frame
                .windows
                .push(window(LEFT_X, HEAD_Y, FULL_W, HEAD_ROWS, texts));
            cell_icon(frame, tables, item, LEFT_X, HEAD_Y, CELL_ICON, 0.0, false);
        } else if compact {
            let texts = vec![
                at(CELL_NAME, 0.0, clip(name, NAME_LETTERS), Tint::White, false),
                at(8.0, ROW, verb, Tint::Yellow, false),
                at(72.0, ROW, format!("x{count}"), Tint::Yellow, false),
                at(LIST_W - 8.0, ROW, total, Tint::White, true),
            ];
            frame
                .windows
                .push(window(LEFT_X, LOW_Y, LIST_W, 2.0, texts));
            cell_icon(frame, tables, item, LEFT_X, LOW_Y, CELL_ICON, 0.0, false);
        } else {
            let texts = vec![
                at(CELL_NAME - 12.0, 0.0, clip(name, 10), Tint::White, false),
                at(8.0, ROW, verb, Tint::Yellow, false),
                at(SIDE_W - 8.0, ROW, format!("x{count}"), Tint::Yellow, true),
                at(SIDE_W - 8.0, 2.0 * ROW, total, Tint::White, true),
            ];
            frame
                .windows
                .push(window(SIDE_X, BODY_Y, SIDE_W, 3.0, texts));
            cell_icon(frame, tables, item, SIDE_X, BODY_Y, 4.0, 0.0, false);
        }
    }
}

/// What the quantity dialog is for.
#[derive(Clone, Copy)]
struct Dialog {
    selling: bool,
    count: i32,
    /// A weapon or synthesis list (five lines) rather than the grocery's.
    compact: bool,
}

/// The party panel's two lines of a member who can wear the item: the new rating, and its
/// change. An accessory shows `???` with no change (`DisplayCharacterInfo`, `equipPart == 4`).
fn rating_texts(compare: &ShopComparison) -> ((String, Tint), Option<(String, Tint)>) {
    if compare.hidden {
        return (("???".to_string(), Tint::White), None);
    }
    let delta = compare.new_rating - compare.old_rating;
    let now = compare.new_rating.to_string();
    match delta.cmp(&0) {
        std::cmp::Ordering::Greater => {
            ((now, Tint::Green), Some((format!("+{delta}"), Tint::Green)))
        }
        std::cmp::Ordering::Less => ((now, Tint::Red), Some((delta.to_string(), Tint::Red))),
        std::cmp::Ordering::Equal => ((now, Tint::White), None),
    }
}

/// The ingredients of the recipe under the cursor (`RequiredItemPanel`,
/// `FF9UIDataTool.DisplayMultipleItems`): icon, name, and held over needed, red when short.
fn ingredients(frame: &mut MenuFrame, world: &FieldWorld, tables: &MenuTables, recipe: &Recipe) {
    let inventory = inventory_from_world(world);
    let counts = recipe.ingredient_counts();
    let mut texts = Vec::new();
    for (line, (item, need)) in counts.iter().take(3).enumerate() {
        let y = line as f32 * ROW;
        let have = inventory.count(*item);
        let short = have < *need;
        let tint = if short { Tint::Red } else { Tint::White };
        let name = clip(tables.item_name(*item), NAME_LETTERS);
        texts.push(at(CELL_NAME, y, name, tint, false));
        texts.push(at(LIST_W - 8.0, y, format!("{have}/{need}"), tint, true));
        cell_icon(frame, tables, *item, LEFT_X, LOW_Y, CELL_ICON, y, short);
    }
    let rows = counts.len().clamp(1, 3);
    frame
        .windows
        .push(window(LEFT_X, LOW_Y, LIST_W, rows as f32, texts));
}
