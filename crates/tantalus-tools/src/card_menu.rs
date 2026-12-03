//! The field menu's Card screen (`Global/Card/CardUI.cs`): the Tetra Master collection as a
//! grid of the 100 card slots, the collector's points and class, the win, lose and draw
//! counts, the card under the cursor with its art, stats and copy number, and the discard
//! dialog.
//!
//! * Grid (`CardUI.DisplayCardList`): one tile per card kind, colored by the kind's category
//!   (`CardIcon.GetCardAttribute`), an empty slot when none is held, the copy count on a tile
//!   that holds more than one; `Cards` and `Types` above it (`MiniGame_GetAllCardCount`,
//!   `MiniGame_GetCardKindCount`).
//! * Info (`DisplayInfo`): collector points and class (`MiniGame_GetPlayerPoints`,
//!   `MiniGame_GetCollectorLevel`, `FF9TextTool.CardLevelName`), win, lose and draw.
//! * Detail (`DisplayCardDetail`, `FF9UIDataTool.DisplayCard`): the card art, its arrows, attack,
//!   type and defenses (also as A, T, P and M beside it: attack, type, physical and magical
//!   defense, the card's own digits); with several copies L1 and R1 page through them
//!   (`OnKeyLeftBumper`, `OnKeyRightBumper`) and up to four more cards show behind it.
//! * Discard (`OnKeyConfirm`, `DiscardSelectedCard`, `QuadMistDatabase.MiniGame_AwayCard`):
//!   Confirm on a held card opens the dialog with Cancel selected; the shown copy is removed.
//!   The game has no minimum: any held card can go. The Auto button is a Memoria option,
//!   off by default, and is not here.
//!
//! Where the game's layout is a prefab the install does not give (positions, the 10 by 10
//! shape of the grid, the help wording) the numbers here are by eye.

use std::collections::BTreeMap;

use tantalus_game::FieldWorld;
use tantalus_game::cards::{CardRecord, collector_level, collector_points as points_of};

use crate::field_menu::{MenuArt, MenuFrame, MenuImage, MenuTables, MenuText, ROW, Tint, window};
use crate::play::pad;
use crate::system_menu::Exit;

/// `CardPool.TOTAL_CARDS`.
pub const CARD_KINDS: usize = 100;
const COLUMNS: usize = 10;
const ROWS: usize = CARD_KINDS / COLUMNS;

// Layout in PSX pixels from the frame's top left.
const GRID_X: f32 = 6.0;
const GRID_Y: f32 = 3.0;
const GRID_W: f32 = 186.0;
const GRID_ROWS: f32 = 12.0;
/// The first tile (inside the grid window, under its header row).
const TILE_X: f32 = GRID_X + 8.0;
const TILE_Y: f32 = GRID_Y + 3.0 + ROW + 2.0;
const TILE_W: f32 = 17.0;
const TILE_H: f32 = 15.0;
const SIDE_X: f32 = 196.0;
const SIDE_W: f32 = 118.0;
const INFO_ROWS: f32 = 6.0;
const DETAIL_Y: f32 = GRID_Y + INFO_ROWS * ROW + 6.0 + 3.0;
const DETAIL_ROWS: f32 = 8.0;
const HELP_Y: f32 = GRID_Y + GRID_ROWS * ROW + 6.0 + 5.0;
const ART_W: f32 = 56.0;
const ART_H: f32 = 68.0;

/// What a card kind is (`CardIcon.GetCardAttribute`, the `card_type*` icon family).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Monster,
    Summon,
    Weapon,
    Ship,
    Animal,
    Castle,
    Mystery,
}

/// `CardIcon.GetCardAttribute` with the `MAXID_*` limits.
pub fn category(id: usize) -> Category {
    match id {
        0..=55 => Category::Monster,
        56..=69 => Category::Summon,
        70..=79 => Category::Weapon,
        80..=87 => Category::Ship,
        88..=92 => Category::Animal,
        93..=94 => Category::Castle,
        _ => Category::Mystery,
    }
}

impl Category {
    fn rgb(self) -> [u8; 3] {
        match self {
            Category::Monster => [200, 70, 60],
            Category::Summon => [170, 90, 210],
            Category::Weapon => [90, 170, 220],
            Category::Ship => [70, 110, 220],
            Category::Animal => [90, 200, 100],
            Category::Castle => [220, 190, 80],
            Category::Mystery => [200, 200, 200],
        }
    }
}

/// Cards held of each kind (`CardUI.FF9FCard_Build`); an id past the last kind is ignored.
pub fn counts(world: &FieldWorld) -> [usize; CARD_KINDS] {
    let mut counts = [0; CARD_KINDS];
    for id in &world.cards {
        if let Some(slot) = counts.get_mut(*id as usize) {
            *slot += 1;
        }
    }
    counts
}

/// `MiniGame_GetCardKindCount`.
pub fn kinds_held(world: &FieldWorld) -> usize {
    counts(world).iter().filter(|count| **count > 0).count()
}

/// Gives every held card its stats (a card the collection holds without them gets them as
/// `CardPool.CreateQuadMistCard` makes them), so the detail view has something to show.
pub fn ensure_records(world: &mut FieldWorld, tables: &MenuTables) {
    if let Some(card_tables) = &tables.card_tables
        && world.card_records.len() != world.cards.len()
    {
        tantalus_game::cards::collection(world, card_tables);
    }
}

/// Index in `world.cards` of the `offset`-th held card of kind `id`
/// (`MiniGame_GetCardInfoPtr`).
fn nth_of_kind(world: &FieldWorld, id: usize, offset: usize) -> Option<usize> {
    world
        .cards
        .iter()
        .enumerate()
        .filter(|(_, card)| **card as usize == id)
        .nth(offset)
        .map(|(index, _)| index)
}

/// The stats of the `offset`-th held card of kind `id`.
pub fn record_of(world: &FieldWorld, id: usize, offset: usize) -> Option<CardRecord> {
    let index = nth_of_kind(world, id, offset)?;
    world.card_records.get(index).copied()
}

/// `MiniGame_AwayCard`: removes the `offset`-th held card of kind `id` and its stats. The game
/// keeps no minimum; false when there is no such card.
pub fn discard(world: &mut FieldWorld, id: usize, offset: usize) -> bool {
    let Some(index) = nth_of_kind(world, id, offset) else {
        return false;
    };
    world.cards.remove(index);
    if index < world.card_records.len() {
        world.card_records.remove(index);
    }
    true
}

/// `MiniGame_GetPlayerPoints`.
pub fn collector_points(world: &FieldWorld) -> i32 {
    points_of(world)
}

/// The Card screen: the card kind under the cursor, the copy shown of each kind, and the
/// discard dialog when open (the choice under its cursor: 0 discard, 1 cancel).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardState {
    cursor: usize,
    offsets: BTreeMap<usize, usize>,
    dialog: Option<usize>,
}

impl CardState {
    /// `CardUI.currentCardId`.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The copy shown of the card under the cursor (`offset[currentCardId]`).
    pub fn copy(&self) -> usize {
        self.offsets.get(&self.cursor).copied().unwrap_or(0)
    }

    pub fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    pub fn press(&mut self, pressed: i32, world: &mut FieldWorld, tables: &MenuTables) -> Exit {
        ensure_records(world, tables);
        let held = counts(world)[self.cursor];
        if let Some(choice) = self.dialog {
            if pressed & (pad::CANCEL | pad::CROSS) != 0 {
                self.dialog = None;
            } else if pressed & pad::CONFIRM != 0 {
                if choice == 0 && held > 0 {
                    discard(world, self.cursor, self.copy());
                    // `offset = Math.Min(offset, count - 1)`.
                    let left = held - 1;
                    let kept = self.copy().min(left.saturating_sub(1));
                    self.offsets.insert(self.cursor, kept);
                }
                self.dialog = None;
            } else if pressed & (pad::UP | pad::DOWN | pad::LEFT | pad::RIGHT) != 0 {
                self.dialog = Some(1 - choice);
            }
            return Exit::Stay;
        }
        if pressed & (pad::CANCEL | pad::CROSS) != 0 {
            return Exit::Back;
        }
        let (row, column) = (self.cursor / COLUMNS, self.cursor % COLUMNS);
        if pressed & pad::UP != 0 {
            self.cursor = (row + ROWS - 1) % ROWS * COLUMNS + column;
        } else if pressed & pad::DOWN != 0 {
            self.cursor = (row + 1) % ROWS * COLUMNS + column;
        } else if pressed & pad::LEFT != 0 {
            self.cursor = row * COLUMNS + (column + COLUMNS - 1) % COLUMNS;
        } else if pressed & pad::RIGHT != 0 {
            self.cursor = row * COLUMNS + (column + 1) % COLUMNS;
        }
        let held = counts(world)[self.cursor];
        if held > 1 {
            let copy = self.copy();
            if pressed & pad::L1 != 0 {
                self.offsets.insert(self.cursor, (copy + held - 1) % held);
            } else if pressed & pad::R1 != 0 {
                self.offsets.insert(self.cursor, (copy + 1) % held);
            }
        }
        // `OnKeyConfirm`: the dialog opens on a held card, with Cancel selected.
        if pressed & pad::CONFIRM != 0 && held > 0 {
            self.dialog = Some(1);
        }
        Exit::Stay
    }

    pub fn frame(&self, frame: &mut MenuFrame, world: &FieldWorld, tables: &MenuTables) {
        let held = counts(world);
        let name = |id: usize| {
            tables
                .card_names
                .get(&(id as i32))
                .cloned()
                .unwrap_or_else(|| format!("Card {}", id + 1))
        };
        self.info(frame, world, tables);
        if let Some(choice) = self.dialog {
            self.dialog_window(frame, choice, held[self.cursor], &name(self.cursor));
        } else {
            self.grid(frame, world, &held);
        }
        self.detail(frame, world, &held, &name(self.cursor));
        let help = match (self.dialog.is_some(), held[self.cursor]) {
            (true, _) => vec!["Discard the card?", "Cancel keeps it."],
            (false, 0) => vec!["Cards you win show", "here."],
            (false, 1) => vec!["Confirm: discard."],
            (false, _) => vec!["L1/R1: next copy.", "Confirm: discard."],
        };
        let lines = help.len() as f32;
        frame.windows.push(window(
            GRID_X,
            HELP_Y,
            GRID_W,
            2.0_f32.max(lines),
            help.iter()
                .enumerate()
                .map(|(line, text)| text_at(8.0, line as f32, *text, Tint::White))
                .collect(),
        ));
    }

    /// `Cards` and `Types` and the 100 tiles.
    fn grid(&self, frame: &mut MenuFrame, world: &FieldWorld, held: &[usize; CARD_KINDS]) {
        let texts = vec![
            text_at(8.0, 0.0, "Cards", Tint::White),
            right_at(90.0, 0.0, world.cards.len().to_string(), Tint::Yellow),
            text_at(98.0, 0.0, "Types", Tint::White),
            right_at(
                GRID_W - 8.0,
                0.0,
                kinds_held(world).to_string(),
                Tint::Yellow,
            ),
        ];
        frame
            .windows
            .push(window(GRID_X, GRID_Y, GRID_W, GRID_ROWS, texts));
        for (id, count) in held.iter().enumerate() {
            let rgb = if *count > 0 {
                category(id).rgb()
            } else {
                [38, 42, 72]
            };
            frame.images.push(MenuImage {
                x: TILE_X + (id % COLUMNS) as f32 * TILE_W,
                y: TILE_Y + (id / COLUMNS) as f32 * TILE_H,
                w: TILE_W - 2.0,
                h: TILE_H - 2.0,
                art: MenuArt::Swatch {
                    rgb,
                    lit: id == self.cursor,
                    count: (*count).min(99) as u8,
                },
            });
        }
    }

    /// The discard dialog, in the grid's place.
    fn dialog_window(&self, frame: &mut MenuFrame, choice: usize, held: usize, name: &str) {
        let texts = vec![
            text_at(8.0, 0.0, "Discard this card?", Tint::White),
            text_at(8.0, 1.5, name, Tint::Yellow),
            right_at(
                GRID_W - 8.0,
                1.5,
                format!("{} / {held}", self.copy() + 1),
                Tint::White,
            ),
            text_at(36.0, 3.5, "Discard", Tint::White),
            text_at(36.0, 4.5, "Cancel", Tint::White),
        ];
        frame
            .windows
            .push(window(GRID_X, GRID_Y, GRID_W, GRID_ROWS, texts));
        frame.pointer = Some((
            GRID_X + 16.0,
            GRID_Y + 3.0 + (3.5 + choice as f32 + 0.5) * ROW,
        ));
    }

    /// Collector points and class, and the record of the card games.
    fn info(&self, frame: &mut MenuFrame, world: &FieldWorld, tables: &MenuTables) {
        let points = collector_points(world);
        let level = collector_level(points);
        let class = tables
            .card_levels
            .get(&(level as i32))
            .cloned()
            .unwrap_or_default();
        let stats = &world.card_stats;
        let row = |line: f32, label: &str, value: String| {
            [
                text_at(8.0, line, label, Tint::White),
                right_at(SIDE_W - 8.0, line, value, Tint::Yellow),
            ]
        };
        let mut texts = vec![text_at(8.0, 0.0, class, Tint::Cyan)];
        texts.extend(row(1.0, "Level", level.to_string()));
        texts.extend(row(2.0, "Points", points.to_string()));
        texts.extend(row(3.0, "Win", stats.win.min(99_999).to_string()));
        texts.extend(row(4.0, "Lose", stats.lose.min(99_999).to_string()));
        texts.extend(row(5.0, "Draw", stats.draw.min(99_999).to_string()));
        frame
            .windows
            .push(window(SIDE_X, GRID_Y, SIDE_W, INFO_ROWS, texts));
    }

    /// The card under the cursor: art, stats, name and which copy.
    fn detail(
        &self,
        frame: &mut MenuFrame,
        world: &FieldWorld,
        held: &[usize; CARD_KINDS],
        name: &str,
    ) {
        let count = held[self.cursor];
        let mut texts = Vec::new();
        if count > 0 {
            let art_x = SIDE_X + 8.0;
            let art_y = DETAIL_Y + 3.0 + 3.0;
            if let Some(record) = record_of(world, self.cursor, self.copy()) {
                // The copies behind (`cardDetailHudList[1..5]`, the sub cards): their edges.
                let first = record_of(world, self.cursor, 0).unwrap_or(record);
                let behind = count.min(5) - 1;
                for layer in (1..=behind).rev() {
                    frame.images.push(MenuImage {
                        x: art_x + 4.0 * layer as f32,
                        y: art_y - 2.0 * layer as f32,
                        w: ART_W,
                        h: ART_H,
                        art: MenuArt::Card {
                            record: first,
                            sub: true,
                        },
                    });
                }
                frame.images.push(MenuImage {
                    x: art_x,
                    y: art_y,
                    w: ART_W,
                    h: ART_H,
                    art: MenuArt::Card { record, sub: false },
                });
                let kind = ["P", "M", "X", "A"][usize::from(record.kind.min(3))];
                let stat = |line: f32, label: &str, value: String| {
                    [
                        text_at(ART_W + 24.0, line, label, Tint::White),
                        right_at(SIDE_W - 8.0, line, value, Tint::Yellow),
                    ]
                };
                texts.extend(stat(0.0, "A", hex(record.atk)));
                texts.extend(stat(1.0, "T", kind.to_owned()));
                texts.extend(stat(2.0, "P", hex(record.pdef)));
                texts.extend(stat(3.0, "M", hex(record.mdef)));
            }
            let below = ART_H + 8.0;
            texts.push(MenuText {
                x: 8.0,
                y: below,
                text: name.to_owned(),
                tint: Tint::White,
                right: false,
            });
            if count > 1 {
                texts.push(MenuText {
                    x: 8.0,
                    y: below + ROW,
                    text: "L1".to_owned(),
                    tint: Tint::Cyan,
                    right: false,
                });
                texts.push(MenuText {
                    x: SIDE_W - 32.0,
                    y: below + ROW,
                    text: format!("{} / {count}", self.copy() + 1),
                    tint: Tint::Yellow,
                    right: true,
                });
                texts.push(MenuText {
                    x: SIDE_W - 8.0,
                    y: below + ROW,
                    text: "R1".to_owned(),
                    tint: Tint::Cyan,
                    right: true,
                });
            }
        }
        frame
            .windows
            .push(window(SIDE_X, DETAIL_Y, SIDE_W, DETAIL_ROWS, texts));
    }
}

/// The digit a stat shows on the card: the byte's high nibble in hex (`card.atk >> 4`).
fn hex(value: u8) -> String {
    format!("{:X}", value >> 4)
}

fn text_at(x: f32, row: f32, value: impl Into<String>, tint: Tint) -> MenuText {
    MenuText {
        x,
        y: row * ROW,
        text: value.into(),
        tint,
        right: false,
    }
}

fn right_at(x: f32, row: f32, value: impl Into<String>, tint: Tint) -> MenuText {
    MenuText {
        right: true,
        ..text_at(x, row, value, tint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world_with(cards: &[u32]) -> FieldWorld {
        let mut world = FieldWorld::new();
        world.party = vec![0, 1, 2];
        world.cards = cards.to_vec();
        world
    }

    fn record(id: u8, kind: u8, arrow: u8) -> CardRecord {
        CardRecord {
            id,
            atk: 0x70,
            kind,
            pdef: 0x30,
            mdef: 0x50,
            cpoint: 0,
            arrow,
        }
    }

    #[test]
    fn the_collection_counts_copies_and_kinds() {
        let world = world_with(&[3, 3, 7, 99, 150]);
        let held = counts(&world);
        assert_eq!((held[3], held[7], held[99]), (2, 1, 1));
        // Five cards in the stock, one of them past the last kind and not in the grid.
        assert_eq!(held.iter().sum::<usize>(), 4);
        assert_eq!(kinds_held(&world), 3);
        assert_eq!(category(55), Category::Monster);
        assert_eq!(category(56), Category::Summon);
        assert_eq!(category(94), Category::Castle);
        assert_eq!(category(95), Category::Mystery);
    }

    #[test]
    fn collector_points_are_ten_a_kind_five_an_arrow_pattern_and_the_type_worth() {
        let mut world = world_with(&[3, 3, 7]);
        world.card_records = vec![record(3, 0, 0x81), record(3, 3, 0x81), record(7, 2, 0x0F)];
        // Three records: kinds 2 x 10, patterns 0x81 and 0x0F 2 x 5, an assault 2 and a flexible 1.
        assert_eq!(collector_points(&world), 20 + 10 + 2 + 1);
        assert_eq!(collector_level(collector_points(&world)), 0);
        world.card_records.clear();
        // Without records only the kinds count.
        assert_eq!(collector_points(&world), 20);
    }

    #[test]
    fn discard_removes_the_shown_copy_and_its_stats() {
        let mut world = world_with(&[3, 7, 3, 3]);
        world.card_records = vec![
            record(3, 0, 1),
            record(7, 0, 2),
            record(3, 1, 4),
            record(3, 2, 8),
        ];
        // The second copy of kind 3 (offset 1) is the one at index 2.
        assert!(discard(&mut world, 3, 1));
        assert_eq!(world.cards, vec![3, 7, 3]);
        assert_eq!(world.card_records[2].arrow, 8);
        assert_eq!(world.card_records.len(), 3);
        // No copy at offset 5, and none of kind 50: nothing goes.
        assert!(!discard(&mut world, 3, 5));
        assert!(!discard(&mut world, 50, 0));
        assert_eq!(world.cards.len(), 3);
        // There is no minimum: the last copy of a kind goes too.
        assert!(discard(&mut world, 7, 0));
        assert_eq!(counts(&world)[7], 0);
    }

    #[test]
    fn the_dialog_opens_on_a_held_card_with_cancel_and_discards_on_confirm() {
        let tables = MenuTables::default();
        let mut world = world_with(&[1, 1]);
        world.card_records = vec![record(1, 0, 1), record(1, 0, 2)];
        let mut state = CardState::default();
        // Slot 0 is empty: Confirm does nothing.
        state.press(pad::CONFIRM, &mut world, &tables);
        assert!(!state.dialog_open());
        state.press(pad::RIGHT, &mut world, &tables);
        assert_eq!((state.cursor(), state.copy()), (1, 0));
        // Two copies on slot 1: R1 shows the second.
        state.press(pad::R1, &mut world, &tables);
        assert_eq!(state.copy(), 1);
        // Confirm on Cancel keeps the card.
        state.press(pad::CONFIRM, &mut world, &tables);
        assert!(state.dialog_open());
        state.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(world.cards.len(), 2);
        // Open again, move to Discard, confirm: the second copy goes and the shown copy
        // clamps to the one left.
        state.press(pad::CONFIRM, &mut world, &tables);
        state.press(pad::UP, &mut world, &tables);
        state.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(world.cards, vec![1]);
        assert_eq!(world.card_records[0].arrow, 1);
        assert_eq!(state.copy(), 0);
        assert!(!state.dialog_open());
        // Cancel leaves the screen, and in the dialog only closes it.
        assert_eq!(state.press(pad::CANCEL, &mut world, &tables), Exit::Back);
        state.press(pad::CONFIRM, &mut world, &tables);
        assert_eq!(state.press(pad::CANCEL, &mut world, &tables), Exit::Stay);
        assert!(!state.dialog_open());
    }

    #[test]
    fn the_cursor_wraps_in_the_ten_by_ten_grid() {
        let tables = MenuTables::default();
        let mut world = world_with(&[]);
        let mut state = CardState::default();
        state.press(pad::LEFT, &mut world, &tables);
        assert_eq!(state.cursor(), 9);
        state.press(pad::UP, &mut world, &tables);
        assert_eq!(state.cursor(), 99);
        state.press(pad::DOWN, &mut world, &tables);
        assert_eq!(state.cursor(), 9);
    }

    #[test]
    fn the_frame_shows_counts_the_card_and_the_points() {
        let mut tables = MenuTables::default();
        tables.card_names.insert(3, "Goblin".to_owned());
        let mut world = world_with(&[3, 3, 7]);
        world.card_records = vec![record(3, 0, 0x81), record(3, 1, 2), record(7, 0, 4)];
        let mut state = CardState::default();
        for _ in 0..3 {
            state.press(pad::RIGHT, &mut world, &tables);
        }
        state.press(pad::R1, &mut world, &tables);
        let mut frame = MenuFrame::default();
        state.frame(&mut frame, &world, &tables);
        let all: Vec<&str> = frame
            .windows
            .iter()
            .flat_map(|w| w.texts.iter().map(|t| t.text.as_str()))
            .collect();
        assert!(all.contains(&"Goblin"));
        assert!(all.contains(&"2 / 2"));
        assert!(all.contains(&"2"));
        // 100 tiles, the held two-copy one marked with its count, plus the card and one behind.
        let tiles: Vec<_> = frame
            .images
            .iter()
            .filter_map(|image| match image.art {
                MenuArt::Swatch { count, lit, .. } => Some((count, lit)),
                _ => None,
            })
            .collect();
        assert_eq!(tiles.len(), CARD_KINDS);
        assert_eq!(tiles[3], (2, true));
        assert_eq!(tiles[7], (1, false));
        let cards: Vec<_> = frame
            .images
            .iter()
            .filter_map(|image| match image.art {
                MenuArt::Card { record, sub } => Some((record.arrow, sub)),
                _ => None,
            })
            .collect();
        // The second copy shows, with the first behind it.
        assert_eq!(cards, vec![(0x81, true), (2, false)]);
    }
}
