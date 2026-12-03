//! The Config screen, laid out after `ConfigUI`
//! (`Assembly-CSharp/Global/Config/ConfigUI.cs`).
//!
//! * Rows (`ConfigUI.Awake`): `Awake` puts the Sound Volume, Music Volume and Movie Volume sliders
//!   at the top of the prefab's list (`CreateVolumeSlider`, sibling indexes 0 to 2) and the ATB
//!   Mode slider at sibling index 9 (`CreateATBModeSlider`), after Battle Camera; it destroys the
//!   Sound and Sound Effects rows. The prefab's own order is not in the source; it is taken as
//!   the `Configurator` enum order (Controller, Cursor, ATB, Battle Camera, Skip Battle Camera,
//!   Movement, Field Message, Battle Speed, Here Icon, Window Color, Vibration).
//! * A choice row shows both choices; the chosen one is bright (`0.784`) and the other dim
//!   (`0.392`) (`setConfigValue`). Left or right toggles it (`OnKeyChoice`: `(value + 1) % 2`);
//!   confirm does nothing on a setting row.
//! * A slider row moves one step per arrow: 21 stops for a volume (`CreateVolumeSlider`), 4 for
//!   ATB Mode, 7 for Field Message and 3 for Battle Speed. The volume rows show their value;
//!   the ATB Mode row shows `ATBModeNormal`, `ATBModeFast`, `ATBModeTurnBased` or
//!   `ATBModeDynamic` as its label; Field Message and Battle Speed show a Slow and a Fast end.
//! * The help line is the row's `<Name>HelpPC` text (`DisplayHelp`), read from the install's
//!   `Localization` table; a row with none there (the volumes, ATB Mode) gets a typed line.
//! * Not here: the Controller row and its custom key panel, the tutorial, Title Screen and Quit
//!   Game buttons, the booster panel (`Configuration.Cheats`), Voice Volume and Auto Text
//!   (`Configuration.VoiceActing`, off by default), and the slide tweens.

use tantalus_game::FieldWorld;
use tantalus_legacy::party_menu::config::{Configurator, nudge_slider, slider_from_atb_mode};

use super::items::wrap;
use super::{MenuArt, MenuFrame, MenuImage, MenuTables, ROW, Tint, at, step, window};
use crate::play::pad;
use crate::system_menu::Exit;

/// How a row is edited and drawn.
#[derive(Clone, Copy)]
enum Kind {
    /// A volume slider (`CreateVolumeSlider`): 21 stops, the value shown as a number.
    Volume,
    /// The ATB Mode slider (`CreateATBModeSlider`): 4 stops, the mode named in the label.
    AtbMode,
    /// A slider with a Slow and a Fast end (`GOConfigSliderMinMax`) and this many stops.
    Speed(u32),
    /// A toggle: the two choices' localization keys and typed fallbacks, value 0 then 1.
    Choice([(&'static str, &'static str); 2]),
}

struct Row {
    id: Configurator,
    /// `UILocalize.key` of the label and its typed fallback.
    label: (&'static str, &'static str),
    /// The key of the help text, `<name>HelpPC`, if the game has one for the row.
    help: Option<&'static str>,
    /// The typed help for a row the table has none for.
    fallback_help: &'static str,
    kind: Kind,
}

const OFF_ON: [(&str, &str); 2] = [("Off", "Off"), ("On", "On")];
const ON_OFF: [(&str, &str); 2] = [("On", "On"), ("Off", "Off")];

/// The rows top to bottom (see the module header for the order).
const ROWS: [Row; 13] = [
    Row {
        id: Configurator::SoundVolume,
        label: ("SoundVolume", "Sound Volume"),
        help: None,
        fallback_help: "Press Left/Right to set the sound\neffects volume.",
        kind: Kind::Volume,
    },
    Row {
        id: Configurator::MusicVolume,
        label: ("MusicVolume", "Music Volume"),
        help: None,
        fallback_help: "Press Left/Right to set the music volume.",
        kind: Kind::Volume,
    },
    Row {
        id: Configurator::MovieVolume,
        label: ("MovieVolume", "Movie Volume"),
        help: None,
        fallback_help: "Press Left/Right to set the volume of\nthe cutscene movies.",
        kind: Kind::Volume,
    },
    Row {
        id: Configurator::Cursor,
        label: ("Cursor", "Cursor"),
        help: Some("CursorHelpPC"),
        fallback_help: "",
        kind: Kind::Choice([("Initial", "Initial"), ("Memory", "Memory")]),
    },
    Row {
        id: Configurator::Atb,
        label: ("Atb", "ATB"),
        help: Some("AtbHelpPC"),
        fallback_help: "",
        kind: Kind::Choice([("Active", "Active"), ("Wait", "Wait")]),
    },
    Row {
        id: Configurator::BattleCamera,
        label: ("BattleCamera", "Battle Camera"),
        help: Some("BattleCameraHelpPC"),
        fallback_help: "",
        kind: Kind::Choice([("AutoBattleCamera", "Auto"), ("FixedBattleCamera", "Fixed")]),
    },
    Row {
        id: Configurator::AtbMode,
        label: ("ATBModeNormal", "ATB: Normal"),
        help: None,
        fallback_help: "Press Left/Right to set how the battle\nclock runs: Normal, Fast, Turn-Based.",
        kind: Kind::AtbMode,
    },
    Row {
        id: Configurator::SkipBattleCamera,
        label: ("SkipBattleCamera", "Skip Battle Camera"),
        help: Some("SkipBattleCameraHelpPC"),
        fallback_help: "",
        kind: Kind::Choice(OFF_ON),
    },
    Row {
        id: Configurator::Movement,
        label: ("Movement", "Movement"),
        help: Some("MovementHelpPC"),
        fallback_help: "",
        kind: Kind::Choice([("Walk", "Walk"), ("Run", "Run")]),
    },
    Row {
        id: Configurator::FieldMessage,
        label: ("FieldMessage", "Field Message"),
        help: Some("FieldMessageHelpPC"),
        fallback_help: "",
        kind: Kind::Speed(7),
    },
    Row {
        id: Configurator::BattleSpeed,
        label: ("BattleSpeed", "Battle Speed"),
        help: Some("BattleSpeedHelpPC"),
        fallback_help: "",
        kind: Kind::Speed(3),
    },
    Row {
        id: Configurator::HereIcon,
        label: ("HereIcon", "HERE Icon"),
        help: Some("HereIconHelpPC"),
        fallback_help: "",
        kind: Kind::Choice(ON_OFF),
    },
    Row {
        id: Configurator::WindowColor,
        label: ("WindowColor", "Window Color"),
        help: Some("WindowColorHelpPC"),
        fallback_help: "",
        kind: Kind::Choice([("Gray", "Gray"), ("Blue", "Blue")]),
    },
];

/// Vibration is the last row; kept apart so the table above stays one screen.
const VIBRATION: Row = Row {
    id: Configurator::Vibration,
    label: ("Vibration", "Vibration"),
    help: Some("VibrationHelpPC"),
    fallback_help: "",
    kind: Kind::Choice(ON_OFF),
};

/// Rows on the screen, Vibration included.
const ROW_COUNT: usize = ROWS.len() + 1;
/// Rows the list shows at once (`ConfigList`'s `VisibleItem`).
const VISIBLE: usize = 8;
const HELP_LINES: usize = 4;
/// Letters that fit one help line of the window.
const HELP_CHARS: usize = 44;

const LEFT_X: f32 = 6.0;
const FULL_W: f32 = 308.0;
const HELP_Y: f32 = 8.0;
const LIST_Y: f32 = HELP_Y + HELP_LINES as f32 * ROW + 6.0 + 4.0;
/// Text offsets inside the list window.
const LABEL_X: f32 = 24.0;
const BAR_X: f32 = 170.0;
const BAR_W: f32 = 80.0;
const CHOICE_X: [f32; 2] = [172.0, 236.0];
const HAND_GAP: f32 = 13.0;
/// The scroll bar's column, right of the text.
const SCROLL_X: f32 = FULL_W - 9.0;

fn row(index: usize) -> &'static Row {
    ROWS.get(index).unwrap_or(&VIBRATION)
}

/// Slider step of one arrow press (one stop of the prefab's `UISlider.numberOfSteps`).
fn slider_step(kind: Kind) -> f32 {
    match kind {
        Kind::Volume => 1.0 / 20.0,
        Kind::AtbMode => 1.0 / 3.0,
        Kind::Speed(stops) => 1.0 / (stops - 1) as f32,
        Kind::Choice(_) => 1.0,
    }
}

/// The Config screen cursor.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigState {
    cursor: usize,
    /// Set when Vibration was switched on (`ConfigUI` starts a test rumble then).
    pub rumble: bool,
}

impl ConfigState {
    /// The settings row's value as a slider position or a choice, `None` for a missing row.
    fn value(world: &FieldWorld, id: Configurator) -> f32 {
        world.settings.to_legacy().ui_value(id).unwrap_or(0.0)
    }

    pub fn press(&mut self, pressed: i32, world: &mut FieldWorld) -> Exit {
        self.cursor = step(self.cursor, ROW_COUNT, pressed);
        if pressed & (pad::CANCEL | pad::CROSS) != 0 {
            return Exit::Back;
        }
        let right = pressed & pad::RIGHT != 0;
        if pressed & (pad::LEFT | pad::RIGHT) == 0 {
            return Exit::Stay;
        }
        let current = row(self.cursor);
        let value = Self::value(world, current.id);
        let new = match current.kind {
            Kind::Choice(_) => 1.0 - value.clamp(0.0, 1.0).round(),
            kind => {
                let new = nudge_slider(value, slider_step(kind), right);
                if matches!(kind, Kind::AtbMode) {
                    // `(Int32)(value * 3)` truncates: land on the stop, not under it.
                    ((new * 3.0).round() / 3.0 + 0.01).min(1.0)
                } else {
                    new
                }
            }
        };
        let mut settings = world.settings.to_legacy();
        settings.set_ui_value(current.id, new);
        let vibrating = current.id == Configurator::Vibration
            && settings.cfg.vibe == tantalus_legacy::party_menu::config::VIBE_ON;
        world.settings = settings.into();
        if vibrating && value != new {
            self.rumble = true;
        }
        Exit::Stay
    }

    /// The first row shown: the list follows the hand down (`SnapDragScrollView`).
    fn top(&self) -> usize {
        self.cursor
            .saturating_sub(VISIBLE - 1)
            .min(ROW_COUNT - VISIBLE)
    }

    pub fn frame(&self, frame: &mut MenuFrame, world: &FieldWorld, tables: &MenuTables) {
        let top = self.top();
        let settings = world.settings.to_legacy();
        let say = |key: &str, fallback: &str| {
            tables
                .ui_text
                .get(key)
                .filter(|text| !text.is_empty())
                .cloned()
                .unwrap_or_else(|| fallback.to_owned())
        };

        // The help line of the row under the hand (`DisplayHelp`).
        let current = row(self.cursor);
        let help = match current.help {
            Some(key) => say(key, current.fallback_help),
            None => current.fallback_help.to_owned(),
        };
        let texts = wrap(&help, HELP_CHARS)
            .into_iter()
            .take(HELP_LINES)
            .enumerate()
            .map(|(line, text)| at(6.0, line as f32 * ROW, text, Tint::White, false))
            .collect();
        frame
            .windows
            .push(window(LEFT_X, HELP_Y, FULL_W, HELP_LINES as f32, texts));

        // The list.
        let mut texts = Vec::new();
        for index in top..(top + VISIBLE).min(ROW_COUNT) {
            let entry = row(index);
            let y = (index - top) as f32 * ROW;
            let value = settings.ui_value(entry.id).unwrap_or(0.0);
            let bar_y = LIST_Y + 3.0 + y + 3.0;
            let mut bar = |fill: f32| {
                frame.images.push(MenuImage {
                    x: LEFT_X + BAR_X,
                    y: bar_y + 2.0,
                    w: BAR_W,
                    h: 6.0,
                    art: MenuArt::Bar {
                        fill,
                        tint: Tint::Cyan,
                    },
                });
            };
            match entry.kind {
                Kind::Volume => {
                    texts.push(at(
                        LABEL_X,
                        y,
                        say(entry.label.0, entry.label.1),
                        Tint::White,
                        false,
                    ));
                    bar(value);
                    texts.push(at(
                        FULL_W - 14.0,
                        y,
                        format!("{}", (value * 20.0).round() as i32 * 5),
                        Tint::White,
                        true,
                    ));
                }
                Kind::AtbMode => {
                    // `l.key = ((ATBMode)(value * 3)).ToString()`: the mode is the label.
                    let mode = atb_mode_key(
                        (slider_from_atb_mode(settings.ini.atb_mode) * 3.0).round() as i32,
                    );
                    texts.push(at(LABEL_X, y, say(mode.0, mode.1), Tint::White, false));
                    bar(value);
                }
                Kind::Speed(_) => {
                    texts.push(at(
                        LABEL_X,
                        y,
                        say(entry.label.0, entry.label.1),
                        Tint::White,
                        false,
                    ));
                    bar(value);
                }
                Kind::Choice(choices) => {
                    texts.push(at(
                        LABEL_X,
                        y,
                        say(entry.label.0, entry.label.1),
                        Tint::White,
                        false,
                    ));
                    for (slot, (key, fallback)) in choices.iter().enumerate() {
                        let chosen = (value.round() as usize).min(1) == slot;
                        texts.push(at(
                            CHOICE_X[slot],
                            y,
                            say(key, fallback),
                            if chosen { Tint::White } else { Tint::Dim },
                            false,
                        ));
                    }
                }
            }
            if matches!(entry.kind, Kind::Speed(_)) {
                // The Slow and Fast ends of the slider (`GOConfigSliderMinMax`).
                texts.push(at(BAR_X - 6.0, y, say("Slow", "Slow"), Tint::White, true));
                texts.push(at(
                    BAR_X + BAR_W + 6.0,
                    y,
                    say("Fast", "Fast"),
                    Tint::White,
                    false,
                ));
            }
        }
        frame
            .windows
            .push(window(LEFT_X, LIST_Y, FULL_W, VISIBLE as f32, texts));

        // The scroll bar (`ScrollButton`): a trough and the part in view.
        let track_y = LIST_Y + 3.0;
        let track_h = VISIBLE as f32 * ROW;
        frame.images.push(MenuImage {
            x: LEFT_X + SCROLL_X,
            y: track_y,
            w: 5.0,
            h: track_h,
            art: MenuArt::Bar {
                fill: 0.0,
                tint: Tint::Dim,
            },
        });
        let thumb_h = track_h * VISIBLE as f32 / ROW_COUNT as f32;
        let thumb_y = track_y + (track_h - thumb_h) * top as f32 / (ROW_COUNT - VISIBLE) as f32;
        frame.images.push(MenuImage {
            x: LEFT_X + SCROLL_X,
            y: thumb_y,
            w: 5.0,
            h: thumb_h,
            art: MenuArt::Bar {
                fill: 1.0,
                tint: Tint::Dim,
            },
        });

        frame.pointer = Some((
            LEFT_X + LABEL_X - HAND_GAP,
            LIST_Y + 3.0 + ((self.cursor - top) as f32 + 0.5) * ROW,
        ));
    }
}

/// `ConfigUI.ATBMode` names and their typed fallbacks (`Localization.cs`).
fn atb_mode_key(mode: i32) -> (&'static str, &'static str) {
    match mode {
        0 => ("ATBModeNormal", "ATB: Normal"),
        1 => ("ATBModeFast", "ATB: Fast"),
        2 => ("ATBModeTurnBased", "ATB: Turn-Based"),
        _ => ("ATBModeDynamic", "ATB: Dynamic"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tantalus_game::field::GameSettings;

    fn world() -> FieldWorld {
        FieldWorld::new()
    }

    fn row_of(id: Configurator) -> usize {
        (0..ROW_COUNT).find(|&i| row(i).id == id).unwrap()
    }

    /// Moves the cursor onto a row, then presses `button` once.
    fn press_on(state: &mut ConfigState, world: &mut FieldWorld, id: Configurator, button: i32) {
        let want = row_of(id);
        while state.cursor != want {
            state.press(pad::DOWN, world);
        }
        state.press(button, world);
    }

    #[test]
    fn arrows_edit_the_settings_and_confirm_does_not() {
        let mut world = world();
        let mut state = ConfigState::default();
        // A volume steps 5 per press (21 stops).
        state.press(pad::DOWN, &mut world);
        state.press(pad::LEFT, &mut world);
        state.press(pad::LEFT, &mut world);
        assert_eq!(world.settings.music_volume, 90);
        // A choice toggles either way and not on confirm (`OnKeyChoice`).
        press_on(&mut state, &mut world, Configurator::Cursor, pad::CONFIRM);
        assert_eq!(world.settings.cursor, 0);
        press_on(&mut state, &mut world, Configurator::Cursor, pad::RIGHT);
        assert_eq!(world.settings.cursor, 1);
        press_on(&mut state, &mut world, Configurator::Movement, pad::LEFT);
        assert_eq!(world.settings.move_, 0);
        // ATB Mode walks its four stops: Normal, Fast, Turn-based, Dynamic (stored as 5).
        for want in [1, 2, 5, 5] {
            press_on(&mut state, &mut world, Configurator::AtbMode, pad::RIGHT);
            assert_eq!(world.settings.atb_mode, want);
        }
        press_on(&mut state, &mut world, Configurator::AtbMode, pad::LEFT);
        assert_eq!(world.settings.atb_mode, 2);
        assert_eq!(state.press(pad::CANCEL, &mut world), Exit::Back);
    }

    #[test]
    fn settings_survive_a_save_and_an_old_save_loads_with_defaults() {
        let mut world = world();
        let mut state = ConfigState::default();
        press_on(
            &mut state,
            &mut world,
            Configurator::WindowColor,
            pad::RIGHT,
        );
        press_on(&mut state, &mut world, Configurator::Vibration, pad::RIGHT);
        press_on(&mut state, &mut world, Configurator::MovieVolume, pad::LEFT);
        press_on(&mut state, &mut world, Configurator::AtbMode, pad::RIGHT);
        let text = serde_json::to_string(&world).unwrap();
        let back: FieldWorld = serde_json::from_str(&text).unwrap();
        assert_eq!(back.settings, world.settings);
        assert_eq!(
            (
                back.settings.win_type,
                back.settings.vibe,
                back.settings.movie_volume,
                back.settings.atb_mode
            ),
            (1, 1, 95, 1)
        );
        // A save from before the Config screen carried these: no block, the new-game values.
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("settings");
        let old: FieldWorld = serde_json::from_value(value).unwrap();
        assert_eq!(old.settings, GameSettings::default());
        // A block that predates a field keeps that field's default.
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let block = value["settings"].as_object_mut().unwrap();
        block.remove("movie_volume");
        block.remove("atb_mode");
        let part: FieldWorld = serde_json::from_value(value).unwrap();
        assert_eq!(part.settings.win_type, 1);
        assert_eq!(
            part.settings.movie_volume,
            GameSettings::default().movie_volume
        );
        assert_eq!(part.settings.atb_mode, 0);
    }

    #[test]
    fn switching_vibration_on_asks_for_a_test_rumble() {
        let mut world = world();
        let mut state = ConfigState::default();
        // On is value 0 (`FF9CFG_VIBE_ON`) and the default: the first press turns it off.
        press_on(&mut state, &mut world, Configurator::Vibration, pad::RIGHT);
        assert_eq!(world.settings.vibe, 1);
        assert!(!state.rumble);
        state.press(pad::LEFT, &mut world);
        assert_eq!(world.settings.vibe, 0);
        assert!(state.rumble);
    }

    #[test]
    fn the_screen_scrolls_with_the_hand_and_shows_the_rows_help() {
        let mut world = world();
        let mut state = ConfigState::default();
        let mut tables = MenuTables::default();
        tables
            .ui_text
            .insert("CursorHelpPC".into(), "Cursor help.".into());
        let mut frame = MenuFrame::default();
        state.frame(&mut frame, &world, &tables);
        // Music Volume row's typed help, then the list of 8.
        assert_eq!(frame.windows.len(), 2);
        assert_eq!(state.top(), 0);
        let want = row_of(Configurator::Cursor);
        while state.cursor != want {
            state.press(pad::DOWN, &mut world);
        }
        let mut frame = MenuFrame::default();
        state.frame(&mut frame, &world, &tables);
        assert!(
            frame.windows[0]
                .texts
                .iter()
                .any(|t| t.text == "Cursor help.")
        );
        // Up from the first row wraps to the last, which scrolls the list to the end; every
        // row's hand stays inside the list window.
        for _ in 0..=want {
            state.press(pad::UP, &mut world);
        }
        assert_eq!(state.cursor, ROW_COUNT - 1);
        for _ in 0..ROW_COUNT {
            state.press(pad::DOWN, &mut world);
            let mut frame = MenuFrame::default();
            state.frame(&mut frame, &world, &tables);
            let (_, y) = frame.pointer.unwrap();
            assert!(y > LIST_Y && y < LIST_Y + VISIBLE as f32 * ROW + 6.0, "{y}");
        }
        assert_eq!(
            (state.cursor, state.top()),
            (ROW_COUNT - 1, ROW_COUNT - VISIBLE)
        );
    }
}
