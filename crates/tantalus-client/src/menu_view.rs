//! Draws the field main menu ([`tantalus_tools::field_menu`]) over the
//! field with the game's font and window art.
//!
//! Each menu window is one picture from `DialogAssets::render_window`, laid
//! out in PSX pixels like a dialog window. The pictures are rebuilt when the
//! menu's revision changes.

/// `new Color(1f, 1f, 1f, 0.5882353f)` in `ShopUI.DisplayCharacterInfo`.
const FACE_DIM: f32 = 0.588_235_3;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use std::collections::HashMap;
use tantalus_assets::pc::dialog_render::{
    BORDER_PADDING, DEFAULT_TEXT_COLOR, DialogAssets, RESOURCE_X_MULTIPLIER, RESOURCE_Y_MULTIPLIER,
    WindowText,
};

use tantalus_tools::field_menu::{MenuArt, MenuFrame, Tint};
use tantalus_tools::play::PlayGame;

use crate::dialog_view::{FRAME, PSX, TEXELS, WINDOW_Z, downscale};

/// What the menu view has on screen.
#[derive(Default)]
pub struct MenuView {
    root: Option<Entity>,
    revision: Option<u64>,
    assets: Option<Option<DialogAssets>>,
    /// The skin's hand cursor and its size in PSX pixels.
    hand: Option<Option<(Handle<Image>, Vec2)>>,
    /// Portraits by character id, with their pixel size.
    faces: Option<FaceArt>,
    /// Item icons by (shape, color), with their pixel size.
    icons: Option<IconArt>,
    /// Tetra Master cards drawn for the Card screen.
    cards: Option<CardImages>,
}

/// A card picture by `card_key`.
type CardPictures = HashMap<[u8; 8], (Handle<Image>, Vec2)>;

/// The Tetra Master card pictures the Card screen shows, made once per card and stack role.
struct CardImages {
    /// None when the install's card art did not load.
    art: Option<crate::card_view::CardArt>,
    made: CardPictures,
}

type FaceArt = HashMap<i32, (Handle<Image>, Vec2)>;
type IconArt = HashMap<(u8, u8), (Handle<Image>, Vec2)>;

fn color(tint: Tint) -> [f32; 4] {
    let [r, g, b, a] = DEFAULT_TEXT_COLOR;
    match tint {
        Tint::White => [r, g, b, a],
        Tint::Dim => [0.45, 0.45, 0.5, 1.0],
        Tint::Yellow => [0.96, 0.82, 0.4, 1.0],
        Tint::Green => [0.45, 0.95, 0.5, 1.0],
        Tint::Red => [1.0, 0.45, 0.4, 1.0],
        Tint::Cyan => [0.45, 0.9, 0.95, 1.0],
        Tint::Magenta => [0.95, 0.5, 0.9, 1.0],
    }
}

/// Draws the open menu of `game`, or removes the drawing when it closed.
pub fn sync_menu(world: &mut World, game: &PlayGame) {
    let mut view = world.remove_non_send::<MenuView>().unwrap_or_default();
    // The Config screen's Window Color (`FF9UIDataTool.WindowAtlas`): new window art.
    if crate::ui_skin::set_window_type(game.world().settings.win_type) && view.assets.is_some() {
        view.assets = None;
        view.revision = None;
    }
    // The world script's windows (the moogle's) draw as a frame when no screen is up.
    let shown = game.menu_frame().or_else(|| game.world_dialog_frame());
    let revision = shown.as_ref().map(|(revision, _)| *revision);
    // The topmost 2D camera: the field's, or the world map's frame camera over it.
    let mut cameras =
        world.query_filtered::<(Entity, &Camera, Option<&RenderLayers>), With<Camera2d>>();
    let top = cameras
        .iter(world)
        .max_by_key(|(_, camera, _)| camera.order)
        .map(|(entity, _, layers)| (entity, layers.cloned()));
    let camera = top.as_ref().map(|(entity, _)| *entity);
    let layers = top.and_then(|(_, layers)| layers);
    let attached = match (view.root, camera) {
        (Some(root), Some(camera)) => world
            .get::<ChildOf>(root)
            .is_some_and(|parent| parent.parent() == camera),
        _ => view.root.is_none(),
    };
    if attached && view.revision == revision {
        world.insert_non_send(view);
        return;
    }
    if let Some(root) = view.root.take()
        && let Ok(entity) = world.get_entity_mut(root)
    {
        entity.despawn();
    }
    view.revision = revision;
    if let (Some((_, frame)), Some(camera)) = (shown, camera) {
        if view.assets.is_none() {
            view.assets = Some(match crate::ui_skin::dialog_assets(game.game_data()) {
                Ok(assets) => Some(assets),
                Err(error) => {
                    println!("!! menu font and window art: {error}");
                    None
                }
            });
        }
        if view.hand.is_none() {
            let mut images = world.resource_mut::<Assets<Image>>();
            view.hand = Some(crate::dialog_view::load_hand(game.game_data(), &mut images));
        }
        if view.faces.is_none() && !frame.images.is_empty() {
            let mut images = world.resource_mut::<Assets<Image>>();
            view.faces = Some(load_faces(game.game_data(), &mut images));
        }
        if view.icons.is_none()
            && frame
                .images
                .iter()
                .any(|image| matches!(image.art, MenuArt::Icon { .. }))
        {
            let mut images = world.resource_mut::<Assets<Image>>();
            view.icons = Some(load_icons(game.game_data(), &mut images));
        }
        if frame
            .images
            .iter()
            .any(|image| matches!(image.art, MenuArt::Card { .. }))
        {
            let mut images = world.resource_mut::<Assets<Image>>();
            let cards = view.cards.get_or_insert_with(|| CardImages {
                art: crate::card_view::CardArt::load(game.game_data())
                    .map_err(|error| println!("!! card art: {error}"))
                    .ok(),
                made: HashMap::new(),
            });
            cards.make_missing(&frame, &mut images);
        }
        if let Some(Some(assets)) = view.assets.as_ref() {
            // The world map's camera sits with its frame picture at z 0; draw in front of it.
            let z = if layers.is_some() { 10.0 } else { WINDOW_Z };
            let root = world
                .spawn((
                    Transform::from_xyz(0.0, 0.0, z),
                    Visibility::default(),
                    ChildOf(camera),
                ))
                .id();
            let art = Art {
                hand: view.hand.clone().flatten(),
                faces: view.faces.as_ref(),
                icons: view.icons.as_ref(),
                cards: view.cards.as_ref().map(|cards| &cards.made),
            };
            spawn_frame(world, assets, root, &frame, layers.as_ref(), &art);
            view.root = Some(root);
        }
    }
    world.insert_non_send(view);
}

/// The pictures a menu frame can draw besides its windows.
struct Art<'a> {
    hand: Option<(Handle<Image>, Vec2)>,
    faces: Option<&'a FaceArt>,
    icons: Option<&'a IconArt>,
    cards: Option<&'a CardPictures>,
}

fn spawn_frame(
    world: &mut World,
    assets: &DialogAssets,
    root: Entity,
    frame: &MenuFrame,
    layers: Option<&RenderLayers>,
    art: &Art,
) {
    let layers = layers.cloned().unwrap_or_default();
    // PSX (320x224, y down) -> frame (320x240) -> camera-local (y up).
    let frame_y_offset = (FRAME.y - PSX.y) / 2.0;
    let local =
        |x: f32, y: f32| Vec3::new(x - FRAME.x / 2.0, FRAME.y / 2.0 - (y + frame_y_offset), 0.0);
    let border = Vec2::splat(BORDER_PADDING as f32) / RESOURCE_X_MULTIPLIER;
    for (index, menu_window) in frame.windows.iter().enumerate() {
        let texts: Vec<WindowText> = menu_window
            .texts
            .iter()
            .map(|run| WindowText {
                x: run.x * RESOURCE_X_MULTIPLIER,
                y: run.y * RESOURCE_Y_MULTIPLIER,
                text: run.text.clone(),
                color: color(run.tint),
                right: run.right,
            })
            .collect();
        let picture = assets.render_window(
            (menu_window.w * RESOURCE_X_MULTIPLIER).round() as i32,
            (menu_window.h * RESOURCE_Y_MULTIPLIER).round() as i32,
            &texts,
        );
        let step = RESOURCE_X_MULTIPLIER / TEXELS;
        let (width, height) = (
            ((picture.width as f32 / step).round() as usize).max(1),
            ((picture.height as f32 / (RESOURCE_Y_MULTIPLIER / TEXELS)).round() as usize).max(1),
        );
        let data = downscale(&picture.rgba, picture.width, picture.height, width, height);
        let mut image = Image::new(
            Extent3d {
                width: width as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        image.sampler = ImageSampler::linear();
        let handle = world.resource_mut::<Assets<Image>>().add(image);
        world.spawn((
            Sprite {
                image: handle,
                custom_size: Some(Vec2::new(width as f32, height as f32) / TEXELS),
                ..default()
            },
            Anchor::TOP_LEFT,
            Transform::from_translation(
                local(menu_window.x - border.x, menu_window.y - border.y)
                    + Vec3::Z * (index as f32 * 0.1),
            ),
            layers.clone(),
            ChildOf(root),
        ));
    }
    let over = frame.windows.len() as f32 * 0.1 + 1.0;
    for (index, image) in frame.images.iter().enumerate() {
        match image.art {
            // A portrait the member cannot use is drawn at alpha 0.5882353 (`ShopUI.DisplayCharacterInfo`).
            MenuArt::Face { character, dim } => {
                let Some((handle, size)) = art.faces.and_then(|faces| faces.get(&character)) else {
                    continue;
                };
                let shown = fit(*size, image.w, image.h);
                // Centered in its box.
                let x = image.x + (image.w - shown.x) / 2.0;
                let y = image.y + (image.h - shown.y) / 2.0;
                world.spawn((
                    Sprite {
                        image: handle.clone(),
                        custom_size: Some(shown),
                        color: Color::srgba(1.0, 1.0, 1.0, if dim { FACE_DIM } else { 1.0 }),
                        ..default()
                    },
                    Anchor::TOP_LEFT,
                    Transform::from_translation(
                        local(x, y) + Vec3::Z * (over + index as f32 * 0.01),
                    ),
                    layers.clone(),
                    ChildOf(root),
                ));
            }
            MenuArt::Bar { fill, tint } => {
                // A dark trough with the fill over it (`UISlider` background and foreground).
                let z = over + index as f32 * 0.01;
                let fill = fill.clamp(0.0, 1.0);
                world.spawn((
                    Sprite::from_color(
                        Color::srgba(0.0, 0.0, 0.0, 0.85),
                        Vec2::new(image.w, image.h),
                    ),
                    Anchor::TOP_LEFT,
                    Transform::from_translation(local(image.x, image.y) + Vec3::Z * z),
                    layers.clone(),
                    ChildOf(root),
                ));
                if fill > 0.0 {
                    let [r, g, b, _] = color(tint);
                    world.spawn((
                        Sprite::from_color(
                            Color::srgb(r, g, b),
                            Vec2::new((image.w - 2.0) * fill, image.h - 2.0),
                        ),
                        Anchor::TOP_LEFT,
                        Transform::from_translation(
                            local(image.x + 1.0, image.y + 1.0) + Vec3::Z * (z + 0.005),
                        ),
                        layers.clone(),
                        ChildOf(root),
                    ));
                }
            }
            MenuArt::Swatch { rgb, lit, count } => {
                let z = over + index as f32 * 0.01;
                let [r, g, b] = rgb.map(|channel| f32::from(channel) / 255.0);
                let mut tile = |x: f32, y: f32, w: f32, h: f32, color: Color, z: f32| {
                    world.spawn((
                        Sprite::from_color(color, Vec2::new(w, h)),
                        Anchor::TOP_LEFT,
                        Transform::from_translation(local(x, y) + Vec3::Z * z),
                        layers.clone(),
                        ChildOf(root),
                    ));
                };
                if lit {
                    tile(
                        image.x - 1.0,
                        image.y - 1.0,
                        image.w + 2.0,
                        image.h + 2.0,
                        Color::WHITE,
                        z - 0.004,
                    );
                }
                tile(image.x, image.y, image.w, image.h, Color::srgb(r, g, b), z);
                if count > 1 {
                    // The copy count in 3 by 5 pixel digits, two pixels a dot.
                    let digits = count.to_string();
                    let width = digits.len() as f32 * 8.0 - 2.0;
                    let mut left = image.x + (image.w - width) / 2.0;
                    let top = image.y + (image.h - 10.0) / 2.0;
                    for digit in digits.bytes() {
                        for (row, bits) in
                            PIXEL_DIGITS[usize::from(digit - b'0')].iter().enumerate()
                        {
                            for column in 0..3 {
                                if bits >> (2 - column) & 1 != 0 {
                                    tile(
                                        left + column as f32 * 2.0,
                                        top + row as f32 * 2.0,
                                        2.0,
                                        2.0,
                                        Color::srgb(0.06, 0.06, 0.16),
                                        z + 0.002,
                                    );
                                }
                            }
                        }
                        left += 8.0;
                    }
                }
            }
            MenuArt::Card { record, sub } => {
                let Some((handle, size)) = art
                    .cards
                    .and_then(|cards| cards.get(&card_key(&record, sub)))
                else {
                    continue;
                };
                let shown = fit(*size, image.w, image.h);
                world.spawn((
                    Sprite {
                        image: handle.clone(),
                        custom_size: Some(shown),
                        ..default()
                    },
                    Anchor::TOP_LEFT,
                    Transform::from_translation(
                        local(image.x, image.y) + Vec3::Z * (over + index as f32 * 0.01),
                    ),
                    layers.clone(),
                    ChildOf(root),
                ));
            }
            MenuArt::Icon { shape, color, dim } => {
                let Some((handle, size)) = art.icons.and_then(|icons| icons.get(&(shape, color)))
                else {
                    continue;
                };
                let shown = fit(*size, image.w, image.h);
                let x = image.x + (image.w - shown.x) / 2.0;
                let y = image.y + (image.h - shown.y) / 2.0;
                world.spawn((
                    Sprite {
                        image: handle.clone(),
                        custom_size: Some(shown),
                        color: Color::srgba(1.0, 1.0, 1.0, if dim { 0.5 } else { 1.0 }),
                        ..default()
                    },
                    Anchor::TOP_LEFT,
                    Transform::from_translation(
                        local(x, y) + Vec3::Z * (over + index as f32 * 0.01),
                    ),
                    layers.clone(),
                    ChildOf(root),
                ));
            }
        }
    }
    let pointers: Vec<(f32, f32)> = frame
        .pointer
        .into_iter()
        .chain(frame.more_pointers.iter().copied())
        .collect();
    for (x, y) in pointers {
        let layers = layers.clone();
        match art.hand.clone() {
            // The hand's center at the pointer.
            Some((hand, size)) => {
                world.spawn((
                    Sprite {
                        image: hand,
                        custom_size: Some(size),
                        ..default()
                    },
                    Anchor::CENTER,
                    Transform::from_translation(local(x, y) + Vec3::Z * 5.0),
                    layers,
                    ChildOf(root),
                ));
            }
            // A diamond stands in for the hand without the art.
            None => {
                world.spawn((
                    Sprite::from_color(Color::srgb(1.0, 0.95, 0.6), Vec2::splat(5.0)),
                    Transform::from_translation(local(x, y) + Vec3::Z * 5.0)
                        .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4)),
                    layers,
                    ChildOf(root),
                ));
            }
        }
    }
}

/// 3 by 5 pixel digits, one row a byte (bit 2 the left dot).
const PIXEL_DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// The key of a card picture: its stats and whether it is a copy behind.
fn card_key(record: &tantalus_game::cards::CardRecord, sub: bool) -> [u8; 8] {
    [
        record.id,
        record.atk,
        record.kind,
        record.pdef,
        record.mdef,
        record.arrow,
        u8::from(sub),
        0,
    ]
}

impl CardImages {
    /// Draws each card of `frame` not made yet with the game's card art (`CardArt::card`).
    fn make_missing(&mut self, frame: &MenuFrame, images: &mut Assets<Image>) {
        let Some(art) = &self.art else {
            return;
        };
        for image in &frame.images {
            let MenuArt::Card { record, sub } = image.art else {
                continue;
            };
            let key = card_key(&record, sub);
            if self.made.contains_key(&key) {
                continue;
            }
            let card = record.to_card();
            // The art is drawn on black and on white; the difference is its alpha.
            let draw = |clear: u8| {
                let mut canvas = crate::battle_raster::Frame::new(
                    CARD_PIXELS.0,
                    CARD_PIXELS.1,
                    [clear, clear, clear, 255],
                );
                let size = (CARD_PIXELS.0 as i32, CARD_PIXELS.1 as i32);
                if sub {
                    art.card_plain(&mut canvas, &card, 0, (0, 0), size);
                } else {
                    art.card(&mut canvas, &card, 0, (0, 0), size);
                }
                canvas.rgba
            };
            let (dark, light) = (draw(0), draw(255));
            let mut rgba = Vec::with_capacity(dark.len());
            for (dark, light) in dark.chunks_exact(4).zip(light.chunks_exact(4)) {
                let alpha = 255 - (i32::from(light[0]) - i32::from(dark[0])).clamp(0, 255);
                let color = |at: usize| {
                    if alpha == 0 {
                        0
                    } else {
                        (i32::from(dark[at]) * 255 / alpha).clamp(0, 255) as u8
                    }
                };
                rgba.extend_from_slice(&[color(0), color(1), color(2), alpha as u8]);
            }
            let mut picture = Image::new(
                Extent3d {
                    width: CARD_PIXELS.0,
                    height: CARD_PIXELS.1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                rgba,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            );
            picture.sampler = ImageSampler::linear();
            self.made.insert(
                key,
                (
                    images.add(picture),
                    Vec2::new(CARD_PIXELS.0 as f32, CARD_PIXELS.1 as f32),
                ),
            );
        }
    }
}

/// A card picture's size: the art's own (204 by 248).
const CARD_PIXELS: (u32, u32) = (204, 248);

/// The skin's portraits (`ui_skin::faces`) as images by character id.
fn load_faces(game_data: &std::path::Path, images: &mut Assets<Image>) -> FaceArt {
    crate::ui_skin::faces(game_data)
        .into_iter()
        .map(|(character, face)| {
            let size = Vec2::new(face.width as f32, face.height as f32);
            let mut image = Image::new(
                Extent3d {
                    width: face.width as u32,
                    height: face.height as u32,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                face.rgba,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            );
            image.sampler = ImageSampler::linear();
            (character, (images.add(image), size))
        })
        .collect()
}

/// The skin's item icons (`ui_skin::item_icons`) as images by (shape, color).
fn load_icons(game_data: &std::path::Path, images: &mut Assets<Image>) -> IconArt {
    crate::ui_skin::item_icons(game_data)
        .into_iter()
        .map(|(key, icon)| {
            let size = Vec2::new(icon.width as f32, icon.height as f32);
            let mut image = Image::new(
                Extent3d {
                    width: icon.width as u32,
                    height: icon.height as u32,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                icon.rgba,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            );
            image.sampler = ImageSampler::linear();
            (key, (images.add(image), size))
        })
        .collect()
}

/// `w` by `h` fitted to the box `bw` by `bh`, keeping the picture's shape.
fn fit(size: Vec2, bw: f32, bh: f32) -> Vec2 {
    let scale = (bw / size.x.max(1.0)).min(bh / size.y.max(1.0));
    size * scale
}
