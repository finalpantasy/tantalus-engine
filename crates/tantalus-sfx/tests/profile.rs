//! Profiling run: plays every effect headless through the path the battle
//! view uses (`SfxRuntime::play`, then `EffectRun::step`: the translated
//! plugin with the `BattleHost`, and the render list) and writes the cost of
//! every frame against the 16.7 ms frame of 60 fps. With the `instrument`
//! feature it also writes the time per translated function.
//!
//! Run (one build profile at a time; `TANTALUS_SFX_FROM`/`TO` pick effects,
//! `TANTALUS_SFX_REPEAT` runs each effect that many times and keeps the
//! fastest time of every frame, `TANTALUS_SFX_OVERRIDES` sets the override
//! mask, `TANTALUS_SFX_PROFILE_OUT` names the output directory):
//!   cargo test -p tantalus-sfx --test profile -- --ignored --nocapture
//!   cargo test -p tantalus-sfx --release --test profile -- --ignored --nocapture
//!   cargo test -p tantalus-sfx --features instrument --test profile -- --ignored --nocapture

mod common;

use std::fmt::Write as _;
use std::time::Instant;
use tantalus_sfx::SfxRuntime;

const FRAME_MS: f64 = 1000.0 / 60.0;
const MAX_FRAMES: usize = 900;

fn env<T: std::str::FromStr>(name: &str) -> Option<T> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

/// The build this test runs in, for the report.
fn build() -> String {
    format!(
        "debug-assertions {}, avx2 {}, instrument {}, overrides {:#x}",
        cfg!(debug_assertions),
        cfg!(target_feature = "avx2"),
        cfg!(feature = "instrument"),
        overrides()
    )
}

fn overrides() -> u64 {
    std::env::var("TANTALUS_SFX_OVERRIDES")
        .ok()
        .and_then(|v| u64::from_str_radix(v.trim_start_matches("0x"), 16).ok())
        .unwrap_or(tantalus_sfx::plugin::overrides::ALL)
}

struct EffectTime {
    id: i32,
    start_ms: f64,
    /// The fastest time of each frame over the repeats.
    frames_ms: Vec<f64>,
}

fn play(runtime: &SfxRuntime, id: i32, bytes: &[u8]) -> (f64, Vec<f64>) {
    let setup = common::runtime_setup();
    let camera = common::runtime_camera();
    let started = Instant::now();
    let Some(mut run) = runtime.play(id, bytes, &setup) else {
        return (0.0, Vec::new());
    };
    let start_ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut frames = Vec::new();
    while frames.len() < MAX_FRAMES {
        let at = Instant::now();
        let list = run.step(&camera);
        let ms = at.elapsed().as_secs_f64() * 1000.0;
        if list.is_none() {
            break;
        }
        std::hint::black_box(list);
        frames.push(ms);
    }
    (start_ms, frames)
}

#[test]
#[ignore = "profiling run; needs the game data"]
fn profile_every_effect() {
    let mut runtime =
        SfxRuntime::new(std::fs::read(common::dll()).expect("dll")).expect("plugin image");
    runtime.overrides = overrides();
    let repeat: usize = env("TANTALUS_SFX_REPEAT").unwrap_or(1).max(1);
    let effects = common::effects();
    #[cfg(feature = "instrument")]
    tantalus_sfx::plugin::instrument::reset();
    let wall = Instant::now();
    let mut times = Vec::new();
    for (id, bytes) in &effects {
        let mut best: Option<EffectTime> = None;
        for _ in 0..repeat {
            let (start_ms, frames_ms) = play(&runtime, *id, bytes);
            best = Some(match best {
                None => EffectTime {
                    id: *id,
                    start_ms,
                    frames_ms,
                },
                Some(mut best) => {
                    best.start_ms = best.start_ms.min(start_ms);
                    for (b, f) in best.frames_ms.iter_mut().zip(&frames_ms) {
                        *b = b.min(*f);
                    }
                    best
                }
            });
        }
        times.push(best.expect("one run"));
    }
    let wall_s = wall.elapsed().as_secs_f64();

    let mut report = String::new();
    let mut table =
        String::from("effect\tframes\tstart_ms\tmean_ms\tmax_ms\tmax_frame\ttotal_ms\n");
    let (mut all_frames, mut all_ms, mut over) = (0usize, 0.0f64, Vec::new());
    let mut worst = (0.0f64, 0i32, 0usize);
    let mut by_mean: Vec<(f64, i32)> = Vec::new();
    for t in &times {
        let total: f64 = t.frames_ms.iter().sum();
        let (max_at, max) = t
            .frames_ms
            .iter()
            .copied()
            .enumerate()
            .fold((0, 0.0f64), |a, (i, v)| if v > a.1 { (i, v) } else { a });
        let mean = if t.frames_ms.is_empty() {
            0.0
        } else {
            total / t.frames_ms.len() as f64
        };
        writeln!(
            table,
            "{}\t{}\t{:.3}\t{:.4}\t{:.4}\t{}\t{:.2}",
            t.id,
            t.frames_ms.len(),
            t.start_ms,
            mean,
            max,
            max_at + 1,
            total
        )
        .unwrap();
        all_frames += t.frames_ms.len();
        all_ms += total;
        if max > worst.0 {
            worst = (max, t.id, max_at + 1);
        }
        if max > FRAME_MS {
            over.push(t.id);
        }
        by_mean.push((mean, t.id));
    }
    by_mean.sort_by(|a, b| b.0.total_cmp(&a.0));
    writeln!(report, "build: {}", build()).unwrap();
    writeln!(
        report,
        "{} effects, {} frames, {repeat} run(s) each (fastest time per frame kept), wall {wall_s:.1} s",
        times.len(),
        all_frames
    )
    .unwrap();
    writeln!(
        report,
        "frame cost: mean {:.4} ms ({:.2}% of a {FRAME_MS:.1} ms frame); worst {:.3} ms ({:.1}%) in effect {} frame {}",
        all_ms / all_frames.max(1) as f64,
        100.0 * all_ms / all_frames.max(1) as f64 / FRAME_MS,
        worst.0,
        100.0 * worst.0 / FRAME_MS,
        worst.1,
        worst.2
    )
    .unwrap();
    writeln!(report, "effects with a frame over 16.7 ms: {over:?}").unwrap();
    writeln!(report, "highest mean frame cost:").unwrap();
    for (mean, id) in by_mean.iter().take(10) {
        writeln!(report, "  effect {id}: {mean:.4} ms").unwrap();
    }

    #[cfg(feature = "instrument")]
    let functions = {
        use tantalus_sfx::plugin::instrument;
        let counts = instrument::counts();
        let rate = instrument::ticks_per_second();
        let ms = |ticks: u64| ticks as f64 * 1000.0 / rate;
        // Overrides keep the translated name: merge by name.
        let mut merged: std::collections::BTreeMap<&str, (u64, u64, u64)> = Default::default();
        for f in &counts.functions {
            let e = merged.entry(f.name).or_default();
            e.0 += f.calls;
            e.1 += f.total;
            e.2 += f.own;
        }
        let mut rows: Vec<_> = merged.into_iter().collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.1.2));
        let all_own: u64 = rows.iter().map(|r| r.1.2).sum();
        // The interpreter proper: its loop, the opcode step and its helpers
        // (what an ahead-of-time translation of the scripts would replace);
        // GTE commands and native calls stay either way.
        let interp: u64 = rows
            .iter()
            .filter(|r| {
                r.0.starts_with("PsxInterpreterRun") && !r.0.starts_with("PsxInterpreterRunGte")
                    || matches!(
                        r.0,
                        "PsxGetGpr" | "PsxSetGpr" | "PsxGetCallArg" | "PsxGetCallArgPtr"
                    )
            })
            .map(|r| r.1.2)
            .sum();
        writeln!(
            report,
            "instrumented time in translated functions: {:.1} ms; interpreter (loop, step, helpers): {:.1} ms = {:.1}%",
            ms(all_own),
            ms(interp),
            100.0 * interp as f64 / all_own.max(1) as f64
        )
        .unwrap();
        writeln!(report, "top 20 functions by own time:").unwrap();
        let mut tsv = String::from("function\tcalls\town_ms\ttotal_ms\town_pct\n");
        for (name, (calls, total, own)) in &rows {
            writeln!(
                tsv,
                "{name}\t{calls}\t{:.3}\t{:.3}\t{:.2}",
                ms(*own),
                ms(*total),
                100.0 * *own as f64 / all_own.max(1) as f64
            )
            .unwrap();
        }
        for (name, (calls, total, own)) in rows.iter().take(20) {
            writeln!(
                report,
                "  {name:<40} {calls:>11} calls  own {:>9.1} ms ({:>5.2}%)  total {:>9.1} ms",
                ms(*own),
                100.0 * *own as f64 / all_own.max(1) as f64,
                ms(*total)
            )
            .unwrap();
        }
        tsv
    };
    #[cfg(not(feature = "instrument"))]
    let functions = String::new();

    print!("{report}");
    let out = std::env::var_os("TANTALUS_SFX_PROFILE_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("../../local/sfx-profile"));
    let tag = std::env::var("TANTALUS_SFX_PROFILE_TAG").unwrap_or_else(|_| "run".into());
    std::fs::create_dir_all(&out).expect("output directory");
    std::fs::write(out.join(format!("{tag}-summary.txt")), &report).expect("write");
    std::fs::write(out.join(format!("{tag}-effects.tsv")), &table).expect("write");
    if !functions.is_empty() {
        std::fs::write(out.join(format!("{tag}-functions.tsv")), &functions).expect("write");
    }
}
