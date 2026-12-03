//! A/B test of the hand overrides (`plugin::overrides`): every effect runs
//! with the translated functions only and with the overrides on, and every
//! frame's primitives, every host call and the final memory must be the same.
//! `TANTALUS_SFX_OVERRIDE_BITS=each` also runs each override alone (on every
//! eighth effect). Needs the player's DLL image and the effect packages.
//! Run: `cargo test -p tantalus-sfx --test overrides -- --ignored --nocapture`.

mod common;

use std::sync::{Arc, Mutex};
use tantalus_sfx::plugin::debug_host::{Call, DebugHost};
use tantalus_sfx::plugin::{Host, Plugin, Prim, overrides};

struct Shared(Arc<Mutex<DebugHost>>);

impl Host for Shared {
    fn callback(
        &mut self,
        memory: &mut tantalus_sfx::mem::Memory,
        code: i32,
        a0: i32,
        a1: i32,
        a2: i32,
        a3: i32,
        p: u64,
    ) -> i32 {
        self.0
            .lock()
            .unwrap()
            .callback(memory, code, a0, a1, a2, a3, p)
    }
}

#[derive(PartialEq)]
struct Run {
    frames: Vec<Vec<Prim>>,
    calls: Vec<Call>,
    memory: u64,
}

fn run(image: &tantalus_sfx::image::PluginImage, id: i32, bytes: &[u8], mask: u64) -> Run {
    let host = Arc::new(Mutex::new(DebugHost::default()));
    let mut plugin = Plugin::load(image, Box::new(Shared(host.clone()))).expect("image");
    plugin.overrides = mask;
    plugin.init_system();
    plugin.init_battle(&common::init_param());
    plugin.play(id, bytes, &common::request());
    let mut frames = Vec::new();
    while frames.len() < 900 {
        host.lock().unwrap().frame += 1;
        match plugin.frame() {
            Some(prims) => frames.push(prims),
            None => break,
        }
    }
    let calls = std::mem::take(&mut host.lock().unwrap().calls);
    Run {
        frames,
        calls,
        memory: plugin.m.digest(),
    }
}

fn first_frame_difference(a: &Run, b: &Run) -> String {
    let frame = a
        .frames
        .iter()
        .zip(&b.frames)
        .position(|(x, y)| x != y)
        .unwrap_or(a.frames.len().min(b.frames.len()));
    let call = a
        .calls
        .iter()
        .zip(&b.calls)
        .position(|(x, y)| x != y)
        .unwrap_or(a.calls.len().min(b.calls.len()));
    format!(
        "frames {}/{} first differ at {frame}; calls {}/{} first differ at {call}; memory {}",
        a.frames.len(),
        b.frames.len(),
        a.calls.len(),
        b.calls.len(),
        if a.memory == b.memory {
            "same"
        } else {
            "differs"
        }
    )
}

#[test]
#[ignore = "plays every effect twice; needs the game data"]
fn overrides_match_the_translation() {
    let image = tantalus_sfx::image::PluginImage::parse(std::fs::read(common::dll()).expect("dll"))
        .expect("pe");
    let each = std::env::var("TANTALUS_SFX_OVERRIDE_BITS").is_ok_and(|v| v == "each");
    let mut masks = vec![overrides::ALL];
    if each {
        masks.extend(overrides::BITS.iter().map(|(_, bit)| *bit));
    }
    let effects = common::effects();
    let mut differing = Vec::new();
    for (index, (id, bytes)) in effects.iter().enumerate() {
        let reference = run(&image, *id, bytes, 0);
        for (m, &mask) in masks.iter().enumerate() {
            if m > 0 && index % 8 != 0 {
                continue;
            }
            let ours = run(&image, *id, bytes, mask);
            if ours != reference {
                let line = format!(
                    "effect {id}, overrides {mask:#x}: {}",
                    first_frame_difference(&reference, &ours)
                );
                println!("{line}");
                differing.push(line);
            }
        }
    }
    println!(
        "{} effects, overrides {:?}: {} differ",
        effects.len(),
        overrides::BITS
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>(),
        differing.len()
    );
    assert!(differing.is_empty(), "{differing:#?}");
}
