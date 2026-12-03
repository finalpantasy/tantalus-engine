//! Shared by the DLL comparison tests.
#![allow(dead_code)]

use tantalus_sfx::{INIT_PARAM_SIZE, REQUEST_SIZE};

pub fn install() -> std::path::PathBuf {
    std::env::var_os("TANTALUS_FF9").map_or_else(
        || std::path::PathBuf::from("E:/SteamLibrary/steamapps/common/FINAL FANTASY IX"),
        std::path::PathBuf::from,
    )
}

/// `SpecialEffects/ef<id>` from `resources.assets`.
pub fn effect_bytes(id: i32) -> Vec<u8> {
    use tantalus_assets::pc::serialized_inventory::StandaloneSerialized;
    let mut file = StandaloneSerialized::open(&install().join("x64/FF9_Data/resources.assets"))
        .expect("assets");
    let name = format!("ef{id:03}");
    // The short effects (Player_Attack 100-118, SFX_Attack 313 and on) have
    // no package: the game passes a null buffer (`SFX.PlaySFX`).
    let Some((_, object)) = file
        .text_assets()
        .expect("text assets")
        .into_iter()
        .find(|(asset, _)| *asset == name)
    else {
        return Vec::new();
    };
    file.read_text_asset(&object).expect("read").script
}

/// Zidane (btl_id 1, serial 0) against one enemy (btl_id 0x10), as
/// `SFX.InitBattleParty` fills it.
pub fn init_param() -> [u8; INIT_PARAM_SIZE] {
    let mut param = [0u8; INIT_PARAM_SIZE];
    for (slot, (player, btl_id)) in [(0usize, (1u8, 1u16)), (4, (0, 0x10))] {
        let at = 8 + slot * tantalus_sfx::BTL_DATA_INIT_SIZE;
        param[at] = player;
        param[at + 1] = slot as u8 & 3;
        param[at + 8..at + 12].copy_from_slice(&200i32.to_le_bytes());
        param[at + 12..at + 16].copy_from_slice(&200i32.to_le_bytes());
        param[at + 16..at + 20].copy_from_slice(&400i32.to_le_bytes());
        param[at + 20..at + 22].copy_from_slice(&btl_id.to_le_bytes());
    }
    // Identity camera.
    let cam = 8 + 8 * tantalus_sfx::BTL_DATA_INIT_SIZE;
    for i in [0usize, 4, 8] {
        param[cam + 2 * i..cam + 2 * i + 2].copy_from_slice(&4096i16.to_le_bytes());
    }
    param
}

/// Caster 1 on target 0x10.
pub fn request() -> [u8; REQUEST_SIZE] {
    let mut request = [0u8; REQUEST_SIZE];
    request[0..2].copy_from_slice(&1u16.to_le_bytes());
    request[4..6].copy_from_slice(&1u16.to_le_bytes());
    request[8..10].copy_from_slice(&0x10u16.to_le_bytes());
    request[56] = 1;
    request
}

pub fn dll() -> std::path::PathBuf {
    install().join("x64/FF9_Data/Plugins/FF9SpecialEffectPlugin.dll")
}

/// Every effect the game plays, in order (`TANTALUS_SFX_FROM`..`TANTALUS_SFX_TO`, default all):
/// each `ef<id>` package, and the short effects that have none
/// (`SFXData.IsShortSpecialEffect`), as the `plugin` sweep walks them. With the bytes.
pub fn effects() -> Vec<(i32, Vec<u8>)> {
    use tantalus_assets::pc::serialized_inventory::StandaloneSerialized;
    let range = |name: &str, default: i32| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let mut file = StandaloneSerialized::open(&install().join("x64/FF9_Data/resources.assets"))
        .expect("assets");
    let assets = file.text_assets().expect("text assets");
    let mut out = Vec::new();
    for id in range("TANTALUS_SFX_FROM", 0)..range("TANTALUS_SFX_TO", 512) {
        let short =
            (100..=118).contains(&id) || (313..=376).contains(&id) || (461..=485).contains(&id);
        let name = format!("ef{id:03}");
        match assets.iter().find(|(asset, _)| *asset == name) {
            Some((_, object)) => out.push((id, file.read_text_asset(object).expect("read").script)),
            None if short => out.push((id, Vec::new())),
            None => {}
        }
    }
    out
}

/// The battle view's setup for a test run: Zidane (btl_id 1) casting on one
/// enemy (btl_id 0x10), as `SfxRuntime::load_effect` stages it.
pub fn runtime_setup() -> tantalus_sfx::player::Setup {
    let unit = |btl_id: u16, player: bool, z: i16| tantalus_sfx::player::Unit {
        btl_id,
        player,
        slot: 0,
        serial: 0,
        position: [0, 0, z],
        base: [0, 0, z],
        yaw: 0,
        height: 400,
        radius: 200,
        geo_radius: 200,
        tar_bone: 0,
        bones: Default::default(),
        motion_frames: Default::default(),
    };
    tantalus_sfx::player::Setup {
        units: vec![unit(1, true, 1000), unit(0x10, false, -1000)],
        caster: 0,
        targets: vec![1],
        item: false,
        args: [0; 3],
        put: [0, 0],
    }
}

/// The identity camera at distance 300.
pub fn runtime_camera() -> tantalus_assets::pc::battle_camera::PsxCamera {
    tantalus_assets::pc::battle_camera::PsxCamera {
        rotation: [[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]],
        translation: [0, 0, 0],
        h: 300,
    }
}
