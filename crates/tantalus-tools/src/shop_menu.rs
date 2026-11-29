//! The shop screen a field script opens with `MENU(2, shop)` (`ShopUI`,
//! `Global/ShopUI.cs`): Buy and Sell, the equipment comparison for the
//! party, and the synthesis list. The rules are the legacy trade functions
//! run through the field shop bridge; this file is the state machine and the
//! frame the window draws.

use std::path::Path;

use tantalus_game::FieldWorld;
use tantalus_game::field::shop::{inventory_from_world, with_shop_inventory};
use tantalus_legacy::shop::{
    Recipe, ShopKind, ShopTable, buy, can_synthesize, item_enabled, max_buy_count, max_sell_count,
    max_synth_count, sell, shop_kind, synthesis_list, synthesize,
};

use crate::field_menu::{MenuFrame, MenuTables, grid_step, step};

mod layout;
use crate::play::pad;

/// Lines of the grocery and sell lists, and of the weapon and synthesis list (`ShopUI.
/// UpdateUserInterface`: 8 lines, reduced to 65% for the weapon list).
const LIST_ROWS_ITEM: usize = 8;
const LIST_ROWS_WEAPON: usize = 5;
const COMMANDS: [&str; 3] = ["Buy", "Sell", "Exit"];

/// Shop assortments and synthesis recipes (`ShopItems.csv`, `Synthesis.csv`).
#[derive(Debug, Clone, Default)]
pub struct ShopTables {
    pub shops: ShopTable,
    pub recipes: Vec<Recipe>,
}

fn rows(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines()
        .map(|line| line.trim_start_matches('\u{feff}'))
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| line.split(';').collect())
}

fn ints(text: &str) -> Vec<i32> {
    text.split(',')
        .filter_map(|part| part.trim().parse().ok())
        .collect()
}

impl ShopTables {
    /// Reads the tables of the user's install (`StreamingAssets/Data/Items`, which Memoria's
    /// patcher writes there and `ff9buy` / `ff9mix` load), or Memoria's own export of the same
    /// files under the reference root when the install has none (an unpatched game keeps them
    /// in `Assembly-CSharp` instead, which is not read).
    pub fn load_installed(streaming_assets: &Path, memoria: &Path) -> Result<Self, String> {
        let items = streaming_assets.join("Data/Items");
        if items.join("ShopItems.csv").is_file() && items.join("Synthesis.csv").is_file() {
            return Self::load_dir(&items);
        }
        Self::load(memoria)
    }

    /// Reads the tables under the Memoria data root.
    pub fn load(memoria: &Path) -> Result<Self, String> {
        Self::load_dir(&memoria.join("Memoria.Patcher/StreamingAssets/Data/Items"))
    }

    fn load_dir(items: &Path) -> Result<Self, String> {
        let read = |name: &str| {
            std::fs::read(items.join(name))
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .map_err(|error| format!("cannot read {name}: {error}"))
        };
        let mut tables = Self::default();
        for row in rows(&read("ShopItems.csv")?) {
            let Some(id) = row.get(1).and_then(|id| id.trim().parse::<i32>().ok()) else {
                continue;
            };
            let list = ints(row.get(2).copied().unwrap_or(""))
                .into_iter()
                .filter_map(|item| u16::try_from(item).ok())
                .collect();
            tables.shops.shops.insert(id, list);
        }
        for row in rows(&read("Synthesis.csv")?) {
            let number = |index: usize| row.get(index).and_then(|v| v.trim().parse::<i64>().ok());
            let (Some(id), Some(price), Some(result)) = (number(1), number(3), number(4)) else {
                continue;
            };
            tables.recipes.push(Recipe {
                id: id as i32,
                shops: ints(row.get(2).copied().unwrap_or("")),
                price: price.max(0) as u32,
                result: u16::try_from(result).unwrap_or(255),
                ingredients: ints(row.get(5).copied().unwrap_or(""))
                    .into_iter()
                    .filter_map(|item| u16::try_from(item).ok())
                    .collect(),
            });
        }
        Ok(tables)
    }
}

/// One line of the buy list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    item: u16,
    price: u32,
    /// `Some` for a synthesis row.
    recipe: Option<i32>,
    enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Command(usize),
    Buy(usize),
    Sell(usize),
    /// The quantity dialog over the list the player came from.
    Count {
        sell: bool,
        row: usize,
        count: i32,
        max: i32,
    },
}

/// Party members the comparison shows at once (`charInfoHud`).
const COMPARE_WIDTH: usize = 4;

/// The open shop.
#[derive(Debug, Clone)]
pub struct ShopMenu {
    id: i32,
    kind: ShopKind,
    screen: Screen,
    /// First party member shown in the comparison (`availableCharaStart`).
    chara_start: usize,
    /// Counts presses; a client redraws when it changes.
    pub revision: u64,
    /// Set when the last press was refused (the game plays the refusal sound).
    pub refused: bool,
}

impl ShopMenu {
    /// Opens shop `id` (`ShopUI.Show`): synthesis shops go straight to the
    /// list, the others start on the Buy / Sell / Exit command.
    pub fn new(id: i32, tables: &MenuTables, shops: &ShopTables) -> Self {
        let kind = shop_kind(&tables.db, &shops.shops, &shops.recipes, id);
        Self {
            id,
            kind,
            screen: if kind == ShopKind::Synthesis {
                Screen::Buy(0)
            } else {
                Screen::Command(0)
            },
            chara_start: 0,
            revision: 0,
            refused: false,
        }
    }

    /// The buy list: the shop's goods, then its recipes.
    fn entries(&self, world: &FieldWorld, tables: &MenuTables, shops: &ShopTables) -> Vec<Entry> {
        let inventory = inventory_from_world(world);
        let mut list = Vec::new();
        if self.kind != ShopKind::Synthesis {
            for &item in shops.shops.shops.get(&self.id).into_iter().flatten() {
                let price = tables.db.get(item).map_or(0, |data| data.price);
                list.push(Entry {
                    item,
                    price,
                    recipe: None,
                    enabled: item_enabled(&tables.db, &inventory, world.gil, item),
                });
            }
        }
        if self.kind != ShopKind::Item {
            for recipe in synthesis_list(&shops.recipes, self.id) {
                list.push(Entry {
                    item: recipe.result,
                    price: recipe.price,
                    recipe: Some(recipe.id),
                    enabled: can_synthesize(&inventory, world.gil, recipe),
                });
            }
        }
        list
    }

    /// What the player holds, in inventory order, with whether it sells.
    fn sell_rows(&self, world: &FieldWorld, tables: &MenuTables) -> Vec<(u16, i32, bool)> {
        inventory_from_world(world)
            .held()
            .map(|slot| {
                let sells = tables
                    .db
                    .get(slot.id)
                    .is_some_and(|data| data.selling_price >= 0);
                (slot.id, i32::from(slot.count), sells)
            })
            .collect()
    }

    /// One pad press (edge bits). False when the shop closed.
    pub fn press(
        &mut self,
        pressed: i32,
        world: &mut FieldWorld,
        tables: &MenuTables,
        shops: &ShopTables,
    ) -> bool {
        self.revision += 1;
        let confirm = pressed & (pad::CONFIRM | pad::CIRCLE) != 0;
        let cancel = pressed & (pad::CANCEL | pad::CROSS) != 0;
        // `ShopUI.OnKeyLeftTrigger` / `OnKeyRightTrigger`: L1 and R1 slide the
        // four-wide window over the party in the comparison.
        if matches!(self.screen, Screen::Buy(_)) {
            if pressed & pad::L1 != 0 && self.chara_start > 0 {
                self.chara_start -= 1;
            } else if pressed & pad::R1 != 0 && self.chara_start + COMPARE_WIDTH < world.party.len()
            {
                self.chara_start += 1;
            }
        }
        match self.screen {
            Screen::Command(cursor) => {
                let cursor = step(cursor, COMMANDS.len(), pressed);
                self.screen = Screen::Command(cursor);
                if cancel {
                    return false;
                }
                if confirm {
                    match cursor {
                        0 => self.screen = Screen::Buy(0),
                        1 if !self.sell_rows(world, tables).is_empty() => {
                            self.screen = Screen::Sell(0);
                        }
                        1 => self.refused = true,
                        _ => return false,
                    }
                }
            }
            Screen::Buy(cursor) => {
                let entries = self.entries(world, tables, shops);
                let cursor = step(cursor, entries.len(), pressed);
                self.screen = Screen::Buy(cursor);
                if cancel {
                    if self.kind == ShopKind::Synthesis {
                        return false;
                    }
                    self.screen = Screen::Command(0);
                } else if confirm {
                    let max = entries.get(cursor).and_then(|entry| {
                        let inventory = inventory_from_world(world);
                        match entry.recipe {
                            Some(id) => shops
                                .recipes
                                .iter()
                                .find(|recipe| recipe.id == id)
                                .and_then(|recipe| max_synth_count(&inventory, world.gil, recipe)),
                            None => max_buy_count(&tables.db, &inventory, world.gil, entry.item),
                        }
                    });
                    match max {
                        Some(max) if max > 0 => {
                            self.screen = Screen::Count {
                                sell: false,
                                row: cursor,
                                count: 1,
                                max,
                            };
                        }
                        _ => self.refused = true,
                    }
                }
            }
            Screen::Sell(cursor) => {
                let rows = self.sell_rows(world, tables);
                let cursor = grid_step(cursor, rows.len(), pressed);
                self.screen = Screen::Sell(cursor);
                if cancel || rows.is_empty() {
                    self.screen = Screen::Command(1);
                } else if confirm {
                    let (item, _, sells) = rows[cursor];
                    let max = max_sell_count(&inventory_from_world(world), item);
                    if sells && max > 0 {
                        self.screen = Screen::Count {
                            sell: true,
                            row: cursor,
                            count: 1,
                            max,
                        };
                    } else {
                        self.refused = true;
                    }
                }
            }
            Screen::Count {
                sell: selling,
                row,
                count,
                max,
            } => {
                // Left and right change the count by 1, down and up by 10.
                let mut count = count;
                if pressed & pad::RIGHT != 0 {
                    count += 1;
                } else if pressed & pad::LEFT != 0 {
                    count -= 1;
                } else if pressed & pad::UP != 0 {
                    count += 10;
                } else if pressed & pad::DOWN != 0 {
                    count -= 10;
                }
                let count = count.clamp(1, max);
                let list = if selling {
                    Screen::Sell(row)
                } else {
                    Screen::Buy(row)
                };
                if cancel {
                    self.screen = list;
                } else if confirm {
                    if self.finish(selling, row, count, world, tables, shops) {
                        self.screen = list;
                    } else {
                        self.refused = true;
                    }
                } else {
                    self.screen = Screen::Count {
                        sell: selling,
                        row,
                        count,
                        max,
                    };
                }
            }
        }
        true
    }

    /// Carries out the trade the quantity dialog confirmed.
    fn finish(
        &self,
        selling: bool,
        row: usize,
        count: i32,
        world: &mut FieldWorld,
        tables: &MenuTables,
        shops: &ShopTables,
    ) -> bool {
        if selling {
            let Some(&(item, _, _)) = self.sell_rows(world, tables).get(row) else {
                return false;
            };
            return with_shop_inventory(world, |inventory, gil| {
                sell(&tables.db, inventory, gil, item, count)
            })
            .is_ok();
        }
        let Some(entry) = self.entries(world, tables, shops).get(row).copied() else {
            return false;
        };
        match entry.recipe {
            Some(recipe) => with_shop_inventory(world, |inventory, gil| {
                synthesize(inventory, gil, &shops.recipes, self.id, recipe, count)
            })
            .is_ok(),
            None => with_shop_inventory(world, |inventory, gil| {
                buy(
                    &tables.db,
                    &shops.shops,
                    inventory,
                    gil,
                    self.id,
                    entry.item,
                    count,
                )
            })
            .is_ok(),
        }
    }

    /// How many of `item` the party wears (`ff9item.FF9Item_GetEquipCount`).
    fn worn(world: &FieldWorld, item: u16) -> usize {
        world
            .party
            .iter()
            .map(|member| {
                world
                    .equipped(*member)
                    .iter()
                    .filter(|slot| **slot == Some(item))
                    .count()
            })
            .sum()
    }

    /// What to draw now (`ShopUI`; see `layout.rs`).
    pub fn frame(&self, world: &FieldWorld, tables: &MenuTables, shops: &ShopTables) -> MenuFrame {
        self.layout(world, tables, shops)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_menu::MenuArt;
    use tantalus_legacy::shop::data::item_type;
    use tantalus_legacy::shop::{ItemData, StatBonus};

    fn item(price: u32, kind: u8, equip: u64, power: Option<i32>) -> ItemData {
        ItemData {
            price,
            selling_price: (price / 2) as i32,
            equip,
            kind,
            sort: 0.0,
            eq_lv: 0.0,
            bonus: 0,
            ability: vec![],
            weapon_power: power,
            armor: None,
        }
    }

    /// Shop 1 sells a dagger (id 1) and a mage rod (id 2); shop 32 mixes a
    /// sword (id 7) from a dagger and a rod; item 236 is a potion.
    fn setup() -> (MenuTables, ShopTables, FieldWorld) {
        let mut tables = MenuTables::default();
        tables.db.bonuses.push(StatBonus::default());
        tables
            .db
            .items
            .insert(1, item(100, item_type::WEAPON, 1 << 11, Some(12)));
        tables
            .db
            .items
            .insert(2, item(300, item_type::WEAPON, 1 << 10, Some(30)));
        tables
            .db
            .items
            .insert(7, item(0, item_type::WEAPON, 1 << 11, Some(20)));
        tables
            .db
            .items
            .insert(236, item(50, item_type::ITEM | item_type::USABLE, 0, None));
        tables.item_names.insert(1, "Dagger".into());
        let mut shops = ShopTables::default();
        shops.shops.shops.insert(1, vec![1, 2, 236]);
        shops.recipes.push(Recipe {
            id: 0,
            shops: vec![1, 32],
            price: 40,
            result: 7,
            ingredients: vec![1, 236],
        });
        let mut world = FieldWorld::new();
        world.party = vec![0];
        world.gil = 1000;
        (tables, shops, world)
    }

    fn texts_of(frame: &MenuFrame) -> Vec<String> {
        frame
            .windows
            .iter()
            .flat_map(|window| window.texts.iter().map(|text| text.text.clone()))
            .collect()
    }

    fn press(
        shop: &mut ShopMenu,
        keys: &[i32],
        world: &mut FieldWorld,
        tables: &MenuTables,
        shops: &ShopTables,
    ) {
        for key in keys {
            shop.press(*key, world, tables, shops);
        }
    }

    fn faces(
        shop: &ShopMenu,
        world: &FieldWorld,
        t: &MenuTables,
        s: &ShopTables,
    ) -> Vec<(i32, bool)> {
        shop.frame(world, t, s)
            .images
            .iter()
            .filter_map(|image| match image.art {
                MenuArt::Face { character, dim } => Some((character, dim)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn buying_takes_gil_and_selling_pays_half() {
        let (tables, shops, mut world) = setup();
        let mut shop = ShopMenu::new(1, &tables, &shops);
        // Buy, the dagger, then three of them.
        let keys = [pad::CONFIRM, pad::CONFIRM, pad::RIGHT, pad::RIGHT];
        press(&mut shop, &keys, &mut world, &tables, &shops);
        assert!(texts_of(&shop.frame(&world, &tables, &shops)).contains(&"x3".to_string()));
        shop.press(pad::CONFIRM, &mut world, &tables, &shops);
        assert_eq!(world.items.get(&1), Some(&3));
        assert_eq!(world.gil, 700);
        // Back to the command, Sell, the dagger, two of them: 50 each.
        let keys = [
            pad::CANCEL,
            pad::DOWN,
            pad::CONFIRM,
            pad::CONFIRM,
            pad::RIGHT,
        ];
        press(&mut shop, &keys, &mut world, &tables, &shops);
        shop.press(pad::CONFIRM, &mut world, &tables, &shops);
        assert_eq!(world.items.get(&1), Some(&1));
        assert_eq!(world.gil, 800);
    }

    #[test]
    fn the_count_stops_at_99_held_and_at_the_gil() {
        let (tables, shops, mut world) = setup();
        world.items.insert(236, 98);
        world.gil = 120;
        let mut shop = ShopMenu::new(1, &tables, &shops);
        // The potion (third good) can only add one more to the stack of 98.
        let keys = [pad::CONFIRM, pad::DOWN, pad::DOWN, pad::CONFIRM, pad::UP];
        press(&mut shop, &keys, &mut world, &tables, &shops);
        shop.press(pad::CONFIRM, &mut world, &tables, &shops);
        assert_eq!(world.items.get(&236), Some(&99));
        assert_eq!(world.gil, 70);
        // A full stack refuses.
        shop.press(pad::CONFIRM, &mut world, &tables, &shops);
        assert!(shop.refused);
        // The rod at 300 is out of reach with 70 gil.
        shop.refused = false;
        press(
            &mut shop,
            &[pad::UP, pad::CONFIRM],
            &mut world,
            &tables,
            &shops,
        );
        assert!(shop.refused);
        // 120 gil buys at most two potions at 50.
        world.gil = 120;
        world.items.insert(236, 0);
        let mut shop = ShopMenu::new(1, &tables, &shops);
        let keys = [
            pad::CONFIRM,
            pad::DOWN,
            pad::DOWN,
            pad::CONFIRM,
            pad::UP,
            pad::UP,
        ];
        press(&mut shop, &keys, &mut world, &tables, &shops);
        shop.press(pad::CONFIRM, &mut world, &tables, &shops);
        assert_eq!((world.items.get(&236), world.gil), (Some(&2), 20));
    }

    #[test]
    fn l1_and_r1_slide_the_party_panel_over_a_big_party() {
        let (tables, shops, mut world) = setup();
        world.party = vec![0, 1, 2, 3, 4];
        let mut shop = ShopMenu::new(1, &tables, &shops);
        shop.press(pad::CONFIRM, &mut world, &tables, &shops);
        shop.press(pad::L1, &mut world, &tables, &shops);
        assert_eq!(shop.chara_start, 0, "L1 stops at the first member");
        shop.press(pad::R1, &mut world, &tables, &shops);
        assert_eq!(shop.chara_start, 1);
        shop.press(pad::R1, &mut world, &tables, &shops);
        assert_eq!(shop.chara_start, 1, "R1 stops when the last is shown");
        assert_eq!(faces(&shop, &world, &tables, &shops).len(), 4);
    }

    #[test]
    fn the_party_panel_shows_who_can_equip_and_the_change() {
        let (tables, shops, mut world) = setup();
        world.party = vec![0, 1];
        world.equip(0, 0, Some(1));
        let mut shop = ShopMenu::new(1, &tables, &shops);
        // The dagger is for member 0 only; the rod, the next row, only for member 1.
        shop.press(pad::CONFIRM, &mut world, &tables, &shops);
        let seen = faces(&shop, &world, &tables, &shops);
        assert_eq!(seen, vec![(0, false), (1, true)]);
        shop.press(pad::DOWN, &mut world, &tables, &shops);
        let seen = faces(&shop, &world, &tables, &shops);
        assert_eq!(seen, vec![(0, true), (1, false)]);
        // Member 1 holds nothing: the rod's power 30 is a gain of 30.
        let texts = texts_of(&shop.frame(&world, &tables, &shops));
        assert!(texts.contains(&"30".to_string()) && texts.contains(&"+30".to_string()));
        // The potion has no party panel.
        shop.press(pad::DOWN, &mut world, &tables, &shops);
        assert!(faces(&shop, &world, &tables, &shops).is_empty());
    }

    #[test]
    fn rows_carry_icons_and_the_help_of_the_item() {
        let (mut tables, shops, mut world) = setup();
        tables.item_icons.insert(1, (3, 7));
        tables.item_help.insert(1, "A small blade.".into());
        let mut shop = ShopMenu::new(1, &tables, &shops);
        shop.press(pad::CONFIRM, &mut world, &tables, &shops);
        let frame = shop.frame(&world, &tables, &shops);
        let icon = |image: &crate::field_menu::MenuImage| {
            matches!(
                image.art,
                MenuArt::Icon {
                    shape: 3,
                    color: 7,
                    ..
                }
            )
        };
        assert!(frame.images.iter().any(icon));
        assert!(texts_of(&frame).contains(&"A small blade.".to_string()));
        // A recipe shows its ingredients as held over needed.
        let keys = [pad::DOWN, pad::DOWN, pad::DOWN];
        press(&mut shop, &keys, &mut world, &tables, &shops);
        assert!(texts_of(&shop.frame(&world, &tables, &shops)).contains(&"0/1".to_string()));
    }

    #[test]
    fn a_recipe_uses_its_ingredients_and_the_gil() {
        let (tables, shops, mut world) = setup();
        world.items.insert(1, 1);
        world.items.insert(236, 1);
        let mut shop = ShopMenu::new(1, &tables, &shops);
        shop.press(pad::CONFIRM, &mut world, &tables, &shops);
        // The recipe follows the three goods.
        let keys = [pad::DOWN, pad::DOWN, pad::DOWN, pad::CONFIRM, pad::CONFIRM];
        press(&mut shop, &keys, &mut world, &tables, &shops);
        assert_eq!(world.items.get(&7), Some(&1));
        assert_eq!(world.items.get(&1), None);
        assert_eq!(world.gil, 960);
        // Without the ingredients it is refused and nothing changes.
        shop.press(pad::CONFIRM, &mut world, &tables, &shops);
        assert!(shop.refused);
        assert_eq!((world.items.get(&7), world.gil), (Some(&1), 960));
    }

    #[test]
    fn exit_and_cancel_close_the_shop() {
        let (tables, shops, mut world) = setup();
        let mut shop = ShopMenu::new(1, &tables, &shops);
        assert!(!shop.press(pad::CANCEL, &mut world, &tables, &shops));
        let mut shop = ShopMenu::new(1, &tables, &shops);
        shop.press(pad::UP, &mut world, &tables, &shops);
        assert!(!shop.press(pad::CONFIRM, &mut world, &tables, &shops));
    }
}
