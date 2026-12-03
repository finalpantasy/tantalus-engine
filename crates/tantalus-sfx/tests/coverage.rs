//! Coverage of the PS1 effect runtime: plays every effect (all packages and
//! the short effects, as the oracle sweep walks them) through the battle
//! view's path (`SfxRuntime::play`, `EffectRun::step`, the `BattleHost`) and
//! fails on anything the port does not implement:
//!
//! - an interpreter opcode (`PsxInterpreterRunStep`) that has no handler in
//!   the translation and is not one of the DLL's own no-op groups;
//! - a native call (`SfxScriptDispatch`) outside the call table;
//! - a GTE command the translation does not implement (the DLL asserts);
//! - a host callback the `BattleHost` leaves at its default answer and that
//!   `SFX.BattleCallback` answers otherwise;
//! - any panic (a fault, an assertion, a call to an untranslated function).
//!
//! The handled sets are read from `generated.rs` itself, so a regenerate is
//! checked as it is. It also lists the opcodes of every decoded script word
//! (code and the data kept inside code blocks). Writes the lists to
//! `TANTALUS_SFX_COVERAGE_OUT` (default `local/sfx-profile/coverage.txt`).
//! Run: `cargo test -p tantalus-sfx --features instrument --test coverage -- --ignored --nocapture`.
#![cfg(feature = "instrument")]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Mutex;
use tantalus_sfx::SfxRuntime;
use tantalus_sfx::plugin::instrument;

const GENERATED: &str = include_str!("../src/plugin/generated.rs");
const MAX_FRAMES: usize = 900;

/// The translated body of function `name` (behind its override switch and
/// stack wrapper, when it has them).
fn body(name: &str) -> &'static str {
    let start = [
        format!("fn {name}__body("),
        format!("pub fn {name}__generated("),
        format!("pub fn {name}("),
    ]
    .iter()
    .find_map(|head| GENERATED.find(head.as_str()))
    .unwrap_or_else(|| panic!("{name} in generated.rs"));
    let rest = &GENERATED[start + 1..];
    let end = ["\n    pub fn ", "\n    fn "]
        .iter()
        .filter_map(|next| rest.find(next))
        .min()
        .map_or(GENERATED.len(), |at| start + 1 + at);
    &GENERATED[start..end]
}

/// The values of the `__t1 == <n><suffix>` arms of a translated switch.
fn arms(name: &str, suffix: &str) -> BTreeSet<i64> {
    let text = body(name);
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find("__t1 == ") {
        rest = &rest[at + 8..];
        let Some(end) = rest.find(suffix) else { break };
        let literal = &rest[..end];
        let value = match literal.strip_prefix("0x") {
            Some(hex) => i64::from_str_radix(hex, 16),
            None => literal.parse(),
        };
        if let Ok(value) = value {
            out.insert(value);
        }
    }
    out
}

/// Opcode indices the DLL itself runs as no-ops (`PsxInterpreterRunStep`
/// has no case for them, nor does the original): `nop`, the cop0/1/3 loads,
/// stores, branches, moves and commands, and `syscall` (doc table, indices
/// 0x00, 0x43-0x58, 0x5B-0x62).
fn dll_noop(index: u16) -> bool {
    index == 0 || (0x43..=0x58).contains(&index) || (0x5B..=0x62).contains(&index)
}

/// Native call numbers the DLL's `SfxScriptDispatch` has no handler for and
/// answers with `v0 = 0` (`u0106d_SfxScriptDispatch.cs`, the switch default).
const NATIVE_HOLES: [i32; 8] = [20, 27, 36, 41, 133, 194, 209, 214];

/// Host commands the `BattleHost` answers with 0, and why that is
/// `SFX.BattleCallback`'s answer too (`SFX.cs`) for the battle view. The
/// scene commands (`player::SCENE_COMMANDS`) return 0 there and are kept in
/// `Events::commands` for the view.
const DEFAULT_ANSWERS: &[(u8, &str)] = &[
    (
        8,
        "Is using Auto-Potion: 1 only while the current command is Auto-Potion",
    ),
    (
        20,
        "Status: modes 0 and 1 test statuses the units do not have; modes 2 and 3 are scene commands",
    ),
    (21, "cmd_idle: no command queued for the unit"),
    (22, "bi.slave: no unit is a linked part"),
];

/// Host queries the `BattleHost` cannot answer as `SFX.cs` does: it keeps no
/// state for them yet. Listed, not failed (see the port status in
/// `docs/ff9-special-effect-plugin.md`).
const KNOWN_GAPS: &[(u8, &str)] = &[
    (
        7,
        "geo flags (BTL_DATA.flags: GEO_FLAGS_SCALE after any geoScaleSetXYZ, GEO_FLAGS_RENDER while a mesh shows)",
    ),
    (
        10,
        "the current animation frame (evt.animFrame), which Unity advances",
    ),
];

/// One decoded script's records, read from the plugin's thread state as the
/// oracle's `decoded_scripts` reads the DLL's (`MipsDecodeAll`).
fn decoded_scripts(plugin: &tantalus_sfx::plugin::Plugin) -> Vec<(u32, u32, Vec<[u32; 4]>)> {
    let m = &plugin.m;
    let mut out = Vec::new();
    let Ok(context) = m.u64(tantalus_sfx::mem::IMAGE_BASE + 0x3678E0) else {
        return out;
    };
    if context == 0 {
        return out;
    }
    for bank in 0..2u64 {
        let thread = context + 3096 + 64 * bank;
        let (Ok(address), Ok(size), Ok(records)) =
            (m.u32(thread), m.u32(thread + 4), m.u64(thread + 24))
        else {
            continue;
        };
        if records == 0 || size == 0 || size > 1 << 20 {
            continue;
        }
        let list = (0..u64::from(size / 4))
            .filter_map(|i| {
                let at = records + 16 * i;
                Some([
                    m.u32(at).ok()?,
                    m.u32(at + 4).ok()?,
                    m.u32(at + 8).ok()?,
                    m.u32(at + 12).ok()?,
                ])
            })
            .collect();
        out.push((address, size, list));
    }
    out
}

static PANICS: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[test]
#[ignore = "plays every effect; needs the game data"]
fn every_effect_runs_only_implemented_code() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|info| {
        PANICS.lock().unwrap().push(info.to_string());
    }));

    let step_arms = arms("PsxInterpreterRunStep", "u16)");
    let gte_arms = arms("PsxInterpreterRunGteCommand", "i32)");
    let mut native_arms = BTreeSet::new();
    for name in [
        "SfxScriptDispatchOps0To63",
        "SfxScriptDispatchOps64To127",
        "SfxScriptDispatchOps128To191",
        "SfxScriptDispatchOps192To215",
    ] {
        native_arms.extend(arms(name, "i32)"));
    }
    assert!(step_arms.len() > 60 && gte_arms.len() >= 6 && native_arms.len() > 200);

    let runtime =
        SfxRuntime::new(std::fs::read(common::dll()).expect("dll")).expect("plugin image");
    let setup = common::runtime_setup();
    let camera = common::runtime_camera();
    let effects = common::effects();

    // Each item: total count and the effects that reach it.
    #[derive(Default)]
    struct Seen {
        count: u64,
        effects: BTreeSet<i32>,
    }
    let mut opcodes: BTreeMap<u16, Seen> = BTreeMap::new();
    let mut native: BTreeMap<i32, Seen> = BTreeMap::new();
    let mut gte: BTreeMap<i32, Seen> = BTreeMap::new();
    let mut callbacks: BTreeMap<u8, Seen> = BTreeMap::new();
    let mut unanswered: BTreeMap<u8, Seen> = BTreeMap::new();
    let mut decoded: BTreeMap<u16, u64> = BTreeMap::new();
    let mut panics: Vec<(i32, String)> = Vec::new();
    let (mut scripts, mut frames) = (BTreeSet::new(), 0usize);

    for (id, bytes) in &effects {
        instrument::reset();
        PANICS.lock().unwrap().clear();
        let mut run = runtime.play(*id, bytes, &setup).expect("effect starts");
        for _ in 0..MAX_FRAMES {
            for (address, size, records) in decoded_scripts(run.plugin()) {
                if scripts.insert((*id, address, size)) {
                    for record in records {
                        *decoded.entry(record[0] as u16).or_default() += 1;
                    }
                }
            }
            if run.step(&camera).is_none() {
                break;
            }
            frames += 1;
        }
        for message in PANICS.lock().unwrap().drain(..) {
            panics.push((*id, message));
        }
        let counts = instrument::counts();
        let add = |seen: &mut Seen, count: u64| {
            seen.count += count;
            seen.effects.insert(*id);
        };
        for (k, v) in counts.opcodes {
            add(opcodes.entry(k).or_default(), v);
        }
        for (k, v) in counts.native {
            add(native.entry(k).or_default(), v);
        }
        for (k, v) in counts.gte {
            add(gte.entry(k).or_default(), v);
        }
        for (k, v) in counts.callbacks {
            add(callbacks.entry(k).or_default(), v);
        }
        for (k, v) in run.unanswered() {
            add(unanswered.entry(k).or_default(), u64::from(v));
        }
    }
    std::panic::set_hook(previous);

    let first = |seen: &Seen| {
        let list: Vec<_> = seen.effects.iter().take(8).collect();
        format!("{} effects, e.g. {list:?}", seen.effects.len())
    };
    let mut report = String::new();
    let mut failures = Vec::new();
    let mut gaps = Vec::new();
    writeln!(
        report,
        "{} effects, {frames} frames, {} decoded scripts",
        effects.len(),
        scripts.len()
    )
    .unwrap();

    writeln!(report, "\nopcodes run ({} distinct):", opcodes.len()).unwrap();
    for (index, seen) in &opcodes {
        let kind = if step_arms.contains(&i64::from(*index)) {
            "handled"
        } else if dll_noop(*index) {
            "DLL no-op"
        } else {
            failures.push(format!("opcode {index:#x} run ({})", first(seen)));
            "NOT IMPLEMENTED"
        };
        writeln!(
            report,
            "  {index:#04x} {kind:<15} {:>12} runs  {}",
            seen.count,
            first(seen)
        )
        .unwrap();
    }
    writeln!(report, "\nopcodes in decoded script words (code and data):").unwrap();
    for (index, count) in &decoded {
        let kind = if step_arms.contains(&i64::from(*index)) {
            "handled"
        } else if dll_noop(*index) {
            "DLL no-op"
        } else {
            "no table entry (data)"
        };
        writeln!(report, "  {index:#04x} {kind:<22} {count:>8} words").unwrap();
    }

    writeln!(report, "\nnative calls run ({} distinct):", native.len()).unwrap();
    for (call, seen) in &native {
        let kind = if native_arms.contains(&i64::from(*call)) {
            "handled"
        } else if NATIVE_HOLES.contains(call) {
            "DLL hole (v0 = 0)"
        } else {
            failures.push(format!("native call {call} ({})", first(seen)));
            "NOT IMPLEMENTED"
        };
        writeln!(
            report,
            "  {call:>3} {kind:<18} {:>10} calls  {}",
            seen.count,
            first(seen)
        )
        .unwrap();
    }

    writeln!(report, "\nGTE commands run:").unwrap();
    for (command, seen) in &gte {
        let kind = if gte_arms.contains(&i64::from(*command)) {
            "handled"
        } else {
            failures.push(format!("GTE command {command:#x} ({})", first(seen)));
            "NOT IMPLEMENTED"
        };
        writeln!(
            report,
            "  {command:#09x} {kind:<15} {:>10} runs  {}",
            seen.count,
            first(seen)
        )
        .unwrap();
    }

    writeln!(
        report,
        "\nhost callbacks made ({} distinct commands):",
        callbacks.len()
    )
    .unwrap();
    for (command, seen) in &callbacks {
        let default = unanswered.get(command);
        let scene = tantalus_sfx::player::SCENE_COMMANDS.contains(command);
        let kind = match default {
            None => "answered".to_string(),
            Some(d) => match DEFAULT_ANSWERS.iter().find(|(c, _)| c == command) {
                Some((_, why)) => format!("0 as SFX.cs ({} of the calls): {why}", d.count),
                None if scene => format!(
                    "scene command, 0 as SFX.cs, kept in Events::commands ({} of the calls)",
                    d.count
                ),
                None if KNOWN_GAPS.iter().any(|(c, _)| c == command) => {
                    let why = KNOWN_GAPS.iter().find(|(c, _)| c == command).unwrap().1;
                    gaps.push(format!("host command {command} ({}): {why}", first(d)));
                    format!("KNOWN GAP, answered 0 ({} of the calls): {why}", d.count)
                }
                None => {
                    failures.push(format!(
                        "host command {command} left at the default answer ({} of {} calls, {})",
                        d.count,
                        seen.count,
                        first(d)
                    ));
                    format!("NOT IMPLEMENTED ({} of the calls)", d.count)
                }
            },
        };
        writeln!(
            report,
            "  {command:>3} {:>9} calls  {kind}  {}",
            seen.count,
            first(seen)
        )
        .unwrap();
    }

    writeln!(report, "\npanics: {}", panics.len()).unwrap();
    for (id, message) in &panics {
        failures.push(format!("effect {id} panicked: {message}"));
        writeln!(report, "  effect {id}: {message}").unwrap();
    }
    writeln!(report, "\nknown gaps: {}", gaps.len()).unwrap();
    for gap in &gaps {
        writeln!(report, "  {gap}").unwrap();
    }
    writeln!(report, "\nfailures: {}", failures.len()).unwrap();
    for failure in &failures {
        writeln!(report, "  {failure}").unwrap();
    }
    print!("{report}");
    let out = std::env::var_os("TANTALUS_SFX_COVERAGE_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("../../local/sfx-profile/coverage.txt"));
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).expect("output directory");
    }
    std::fs::write(&out, &report).expect("write");
    assert!(
        failures.is_empty(),
        "{} unimplemented: {failures:#?}",
        failures.len()
    );
}
