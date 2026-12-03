//! The field menu's Order, Card and Config screens.
//!
//! * Order (`MainMenuUI.ToggleOrder`): pick a slot, then another to swap the two
//!   members, or the same slot again to flip that member between the front and
//!   back row. The party order is `FieldWorld::party`, the rows are
//!   `FieldWorld::back_row`; a battle reads both. Stand-in: only slots that hold
//!   a member can be picked (the world keeps no empty slots between members).
//! * Config (`ConfigUI`) moved to `field_menu/config.rs`.
//! * Card (`CardUI`): the Tetra Master collection, with the collector's points and the
//!   win, lose and draw counts the card games keep (`tantalus_game::cards`).

use tantalus_game::FieldWorld;
use tantalus_legacy::party_menu::main_menu::{OrderMember, toggle_order};

use crate::field_menu::{MenuFrame, MenuTables, MenuText, ROW, Tint, step, window};
use crate::play::pad;

/// Outcome of a press on one of these screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Stay,
    Back,
}

fn text(x: f32, row: f32, value: impl Into<String>, tint: Tint) -> MenuText {
    MenuText {
        x,
        y: row * ROW,
        text: value.into(),
        tint,
        right: false,
    }
}

fn right(x: f32, row: f32, value: impl Into<String>, tint: Tint) -> MenuText {
    MenuText {
        right: true,
        ..text(x, row, value, tint)
    }
}

// --- Order ------------------------------------------------------------------------------

/// The Order screen: the cursor slot and the first slot picked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OrderState {
    cursor: usize,
    first: Option<usize>,
}

impl OrderState {
    pub fn press(&mut self, pressed: i32, world: &mut FieldWorld) -> Exit {
        let len = world.party.len().min(4);
        self.cursor = step(self.cursor, len, pressed);
        if pressed & (pad::CANCEL | pad::CROSS) != 0 {
            if self.first.take().is_some() {
                return Exit::Stay;
            }
            return Exit::Back;
        }
        if pressed & (pad::CONFIRM | pad::CIRCLE) != 0 && len > 0 {
            match self.first {
                None => self.first = Some(self.cursor),
                Some(first) => {
                    self.first = None;
                    apply_order(world, first, self.cursor);
                }
            }
        }
        Exit::Stay
    }

    pub fn frame(&self, frame: &mut MenuFrame, world: &FieldWorld) {
        let mut texts = Vec::new();
        for (slot, member) in world.party.iter().take(4).enumerate() {
            let tint = if self.first == Some(slot) {
                Tint::Yellow
            } else {
                Tint::White
            };
            let row = if world.back_row.contains(member) {
                "Back"
            } else {
                "Front"
            };
            texts.push(text(
                12.0,
                slot as f32,
                crate::name_menu::display_name(world, *member),
                tint,
            ));
            texts.push(right(172.0, slot as f32, row, tint));
        }
        frame.windows.push(window(
            8.0,
            8.0,
            184.0,
            world.party.len().min(4) as f32,
            texts,
        ));
        let help = match self.first {
            None => "Pick a member to move or to change rows.",
            Some(_) => "Pick the slot to swap with, or the same member to change rows.",
        };
        frame.windows.push(window(
            8.0,
            8.0 + 4.0 * ROW + 12.0,
            304.0,
            1.0,
            vec![text(8.0, 0.0, help, Tint::White)],
        ));
        frame.pointer = Some((10.0, 8.0 + 3.0 + (self.cursor as f32 + 0.5) * ROW));
    }
}

/// Runs `toggle_order` on the world's party and rows.
fn apply_order(world: &mut FieldWorld, current: usize, target: usize) {
    let mut slots: [Option<OrderMember>; 4] = [None; 4];
    for (slot, member) in world.party.iter().take(4).enumerate() {
        slots[slot] = Some(OrderMember {
            id: u8::try_from(*member).unwrap_or(0),
            row: u8::from(!world.back_row.contains(member)),
        });
    }
    if toggle_order(&mut slots, current, target).is_err() {
        return;
    }
    let rest: Vec<i32> = world.party.iter().skip(4).copied().collect();
    world.party = slots
        .iter()
        .flatten()
        .map(|member| i32::from(member.id))
        .chain(rest)
        .collect();
    for member in slots.iter().flatten() {
        let id = i32::from(member.id);
        // The legacy record's row is 0 for the back row, as in the battle.
        if member.row == 0 {
            world.back_row.insert(id);
        } else {
            world.back_row.remove(&id);
        }
    }
}

// --- Card -------------------------------------------------------------------------------

/// `TetraMasterCardId` count.
pub const CARD_KINDS: usize = 100;
const CARD_VISIBLE: usize = 9;

/// Cards owned of one kind.
fn owned(world: &FieldWorld, id: usize) -> usize {
    world
        .cards
        .iter()
        .filter(|card| usize::try_from(**card) == Ok(id))
        .count()
}

/// Collector points (`tantalus_game::cards::collector_points`).
pub fn collector_points(world: &FieldWorld) -> i32 {
    tantalus_game::cards::collector_points(world)
}

/// `MiniGame_GetCollectorLevel`.
pub fn collector_level(points: i32) -> usize {
    tantalus_game::cards::collector_level(points)
}

/// The Card screen: the card kind under the cursor and which copy is shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardState {
    cursor: usize,
    copy: usize,
}

impl CardState {
    pub fn press(&mut self, pressed: i32, world: &FieldWorld) -> Exit {
        if pressed & (pad::CANCEL | pad::CROSS) != 0 {
            return Exit::Back;
        }
        let before = self.cursor;
        self.cursor = step(self.cursor, CARD_KINDS, pressed);
        if self.cursor != before {
            self.copy = 0;
        }
        let count = owned(world, self.cursor);
        if count > 1 {
            if pressed & pad::LEFT != 0 {
                self.copy = (self.copy + count - 1) % count;
            } else if pressed & pad::RIGHT != 0 {
                self.copy = (self.copy + 1) % count;
            }
        }
        Exit::Stay
    }

    pub fn frame(&self, frame: &mut MenuFrame, world: &FieldWorld, tables: &MenuTables) {
        let points = collector_points(world);
        let level = collector_level(points);
        let class = tables
            .card_levels
            .get(&(level as i32))
            .cloned()
            .unwrap_or_default();
        frame.windows.push(window(
            8.0,
            8.0,
            304.0,
            2.0,
            vec![
                text(
                    8.0,
                    0.0,
                    format!("Level {level}   {points} points"),
                    Tint::White,
                ),
                right(292.0, 0.0, class, Tint::Yellow),
                text(
                    8.0,
                    1.0,
                    format!(
                        "Win {}   Lose {}   Draw {}",
                        world.card_stats.win, world.card_stats.lose, world.card_stats.draw
                    ),
                    Tint::White,
                ),
            ],
        ));
        let top = self
            .cursor
            .saturating_sub(CARD_VISIBLE - 1)
            .min(CARD_KINDS - CARD_VISIBLE);
        let mut texts = Vec::new();
        for id in top..top + CARD_VISIBLE {
            let line = (id - top) as f32;
            let count = owned(world, id);
            let label = if count > 0 {
                tables
                    .card_names
                    .get(&(id as i32))
                    .cloned()
                    .unwrap_or_default()
            } else {
                "-----".to_owned()
            };
            let tint = if count > 0 { Tint::White } else { Tint::Dim };
            texts.push(text(12.0, line, format!("{:>3} {label}", id + 1), tint));
            if count > 1 {
                texts.push(right(172.0, line, format!("x{count}"), Tint::Yellow));
            }
        }
        let list_top = 8.0 + 2.0 * ROW + 12.0;
        frame
            .windows
            .push(window(8.0, list_top, 184.0, CARD_VISIBLE as f32, texts));
        let count = owned(world, self.cursor);
        let mut detail = vec![
            text(8.0, 0.0, "Cards", Tint::White),
            right(100.0, 0.0, world.cards.len().to_string(), Tint::Yellow),
            text(8.0, 1.0, "Types", Tint::White),
            right(
                100.0,
                1.0,
                (0..CARD_KINDS)
                    .filter(|id| owned(world, *id) > 0)
                    .count()
                    .to_string(),
                Tint::Yellow,
            ),
        ];
        if count > 0 {
            detail.push(text(
                8.0,
                3.0,
                tables
                    .card_names
                    .get(&(self.cursor as i32))
                    .cloned()
                    .unwrap_or_default(),
                Tint::White,
            ));
            if count > 1 {
                detail.push(text(
                    8.0,
                    4.0,
                    format!("{} / {count}", self.copy + 1),
                    Tint::Yellow,
                ));
            }
        }
        frame
            .windows
            .push(window(196.0, list_top, 116.0, CARD_VISIBLE as f32, detail));
        frame.pointer = Some((
            10.0,
            list_top + 3.0 + ((self.cursor - top) as f32 + 0.5) * ROW,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> FieldWorld {
        let mut world = FieldWorld::new();
        world.party = vec![0, 1, 2];
        world
    }

    #[test]
    fn swapping_moves_the_member_and_the_same_slot_twice_flips_the_row() {
        let mut world = world();
        let mut order = OrderState::default();
        // Pick slot 0, move down, pick slot 1: they swap.
        order.press(pad::CONFIRM, &mut world);
        order.press(pad::DOWN, &mut world);
        order.press(pad::CONFIRM, &mut world);
        assert_eq!(world.party, vec![1, 0, 2]);
        // The same slot twice: the member goes to the back row, then returns.
        order.press(pad::CONFIRM, &mut world);
        order.press(pad::CONFIRM, &mut world);
        assert!(world.back_row.contains(&0));
        order.press(pad::CONFIRM, &mut world);
        order.press(pad::CONFIRM, &mut world);
        assert!(world.back_row.is_empty());
        // Cancel drops a pick first, then leaves.
        order.press(pad::CONFIRM, &mut world);
        assert_eq!(order.press(pad::CANCEL, &mut world), Exit::Stay);
        assert_eq!(order.press(pad::CANCEL, &mut world), Exit::Back);
    }

    #[test]
    fn the_card_list_counts_kinds_and_copies() {
        let mut world = world();
        world.cards = vec![3, 3, 7];
        let mut tables = MenuTables::default();
        tables.card_names.insert(3, "Goblin".to_owned());
        let mut card = CardState::default();
        for _ in 0..3 {
            card.press(pad::DOWN, &world);
        }
        card.press(pad::RIGHT, &world);
        let mut frame = MenuFrame::default();
        card.frame(&mut frame, &world, &tables);
        let all: Vec<&str> = frame
            .windows
            .iter()
            .flat_map(|w| w.texts.iter().map(|t| t.text.as_str()))
            .collect();
        assert!(all.iter().any(|t| t.contains("Goblin")));
        assert!(all.contains(&"x2"));
        assert!(all.contains(&"2 / 2"));
        assert_eq!(collector_points(&world), 20);
        assert_eq!(collector_level(0), 0);
        assert_eq!(collector_level(300), 1);
    }

    /// Runs only with `FFIX_GAME_DATA` (the install's `FF9_Data`) and `FFIX_MEMORIA` set.
    #[test]
    fn the_real_card_names_and_classes_load() {
        let (Some(data), Some(memoria)) = (
            std::env::var_os("FFIX_GAME_DATA"),
            std::env::var_os("FFIX_MEMORIA"),
        ) else {
            return;
        };
        let source = std::fs::read_to_string(
            std::path::Path::new(&memoria)
                .join("Assembly-CSharp/Global/Event/Engine/EventEngineUtils.cs"),
        )
        .unwrap();
        let text = crate::field_data::FieldText::open(
            std::path::Path::new(&data),
            &source,
            "us".to_owned(),
        )
        .unwrap();
        let names = text.names("etc/minista").unwrap();
        let levels = text.names("etc/card").unwrap();
        println!(
            "CARDS {} {:?} {:?}",
            names.len(),
            names.get(&0),
            names.get(&99)
        );
        println!("LEVELS {} {:?}", levels.len(), levels.get(&0));
        assert!(names.len() >= 100);
        assert!(!levels.is_empty());
    }
}
