//! The game's point lights (`docs/rendering.md`, "Point lights"): small
//! coloured lights that some effects, and the heroes in a dark level, give
//! off. Every frame the game empties its list (13 at most; a fourteenth
//! pushes out the oldest) and the frame's effects fill it again; each
//! vertex then adds, for each light within its range,
//! min(1, N·D × strength × (1 − |D|² / range²) / |D|²) × the light's colour
//! (D from the vertex to the light) to its lighting, prelit or not.
//!
//! Here the lights go to every [`LevelMaterial`] through one storage buffer
//! ([`POINT_LIGHTS`]) that `level.wgsl` reads per pixel. The buffer asset is
//! made once and never changed (a changed one is a new GPU buffer the
//! materials' bind groups wouldn't see); the frame's lights are written into
//! it in the render world.
//!
//! Stand-ins: the game lights per vertex in the object's space, from the 12
//! lights nearest the object; this lights per pixel from all of them.
//!
//! [`LevelMaterial`]: crate::level_material::LevelMaterial

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::BufferUsages;
use bevy::render::renderer::RenderQueue;
use bevy::render::storage::{GpuShaderStorageBuffer, ShaderStorageBuffer};
use bevy::render::{Render, RenderApp, RenderSystems};

use crate::party::Party;
use crate::player::Player;

/// The lights' buffer, shared by every level material.
pub const POINT_LIGHTS: Handle<ShaderStorageBuffer> = uuid_handle!("4c7e2f61-9b0d-4a8e-b3f5-6d21c08e7a94");

/// The game's pool of lights.
pub const MAX_LIGHTS: usize = 13;

/// The buffer: a header (x: the count), then two `vec4`s a light.
const FLOATS: usize = 4 * (1 + 2 * MAX_LIGHTS);

/// Light colours are in the game's units (1.0 = 0x80, the PS2's full
/// strength); the shader's lighting is in bytes / 255.
const COLOUR_SCALE: f32 = 128.0 / 255.0;

/// Effects' lights: strength 2 (× the scene's light scale, 1), 1 above the
/// effect.
pub const EFFECT_STRENGTH: f32 = 2.0;
pub const EFFECT_LIFT: f32 = 1.0;

/// A monster's bomb: red, reach 5 (its missile record's light).
pub const BOMB_LIGHT: Light = Light { colour: Vec3::new(2.0, 0.0, 0.0), range: 5.0, strength: EFFECT_STRENGTH, lift: EFFECT_LIFT };

/// A hero's light in a dark level (level flag 8): reach 20, strength 10,
/// 10 above the hero's top point, in the hero's colour.
const HERO_RANGE: f32 = 20.0;
const HERO_STRENGTH: f32 = 10.0;
const HERO_LIFT: f32 = 10.0;
/// The top point above the feet (`PDAT +0x50`: 4.4 for the classes).
const TOP_POINT: f32 = 4.4;
/// By colour: yellow, blue, red, green.
const HERO_COLOURS: [(&str, Vec3); 4] = [
    ("YEL", Vec3::new(2.0, 2.0, 1.5)),
    ("BLU", Vec3::new(1.5, 1.5, 2.0)),
    ("RED", Vec3::new(2.0, 1.5, 1.5)),
    ("GRE", Vec3::new(1.5, 2.0, 1.5)),
];

pub struct PointLightsPlugin;

impl Plugin for PointLightsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PointLights>()
            .init_resource::<DarkLevel>()
            .add_plugins(ExtractResourcePlugin::<PointLights>::default())
            .add_systems(First, clear)
            .add_systems(
                PostUpdate,
                (lights_on_entities, heroes_in_the_dark, report).chain().after(bevy::transform::TransformSystems::Propagate),
            );
        if let Some(mut buffers) = app.world_mut().get_resource_mut::<Assets<ShaderStorageBuffer>>() {
            let mut buffer = ShaderStorageBuffer::with_size(FLOATS * 4, RenderAssetUsages::RENDER_WORLD);
            buffer.buffer_description.usage |= BufferUsages::COPY_DST;
            let _ = buffers.insert(&POINT_LIGHTS, buffer);
        }
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(Render, upload.in_set(RenderSystems::PrepareResources));
        }
    }
}

/// A light, as an effect gives it off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// In the game's units (1.0 = full).
    pub colour: Vec3,
    /// Nothing at or past it.
    pub range: f32,
    pub strength: f32,
    /// How far above the thing it's put.
    pub lift: f32,
}

/// An entity that gives off a light while it exists.
#[derive(Component, Clone, Copy, Debug)]
pub struct GivesLight(pub Light);

/// Whether this level is a dark one (`LEVL +0x00` flag 8: `levelS5`).
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct DarkLevel(pub bool);

/// This frame's lights, oldest first.
#[derive(Resource, Clone, Default, Debug, ExtractResource)]
pub struct PointLights {
    lights: Vec<(Vec3, Light)>,
}

impl PointLights {
    /// Adds a light at `at` (before its lift); a full pool loses its
    /// oldest, as the game's does.
    pub fn add(&mut self, at: Vec3, light: Light) {
        if light.range <= 0.0 {
            return;
        }
        if self.lights.len() == MAX_LIGHTS {
            self.lights.remove(0);
        }
        self.lights.push((at + Vec3::Y * light.lift, light));
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lights.len()
    }

    /// The buffer's contents: the count, then for each light its place and
    /// 1 / range², and its colour (in the shader's units) and strength.
    pub fn packed(&self) -> [f32; FLOATS] {
        let mut out = [0.0; FLOATS];
        out[0] = self.lights.len() as f32;
        for (i, (at, l)) in self.lights.iter().enumerate() {
            let base = 4 + 8 * i;
            let colour = l.colour * COLOUR_SCALE;
            out[base..base + 8].copy_from_slice(&[
                at.x,
                at.y,
                at.z,
                1.0 / (l.range * l.range),
                colour.x,
                colour.y,
                colour.z,
                l.strength,
            ]);
        }
        out
    }
}

/// What one light adds at a point with unit normal `n` (the shader's sum,
/// for tests): min(1, N·D × strength × (1 − k|D|²) / |D|²) × colour.
#[cfg(test)]
fn lit_by(at: Vec3, n: Vec3, light_at: Vec3, light: &Light) -> Vec3 {
    let d = light_at - at;
    let dd = d.dot(d).max(1e-6);
    let nd = n.dot(d);
    let fall = 1.0 - dd / (light.range * light.range);
    if nd <= 0.0 || fall <= 0.0 {
        return Vec3::ZERO;
    }
    (nd * light.strength * fall / dd).min(1.0) * light.colour
}

fn clear(mut lights: ResMut<PointLights>) {
    lights.lights.clear();
}

fn lights_on_entities(mut lights: ResMut<PointLights>, givers: Query<(&GlobalTransform, &GivesLight)>) {
    for (g, l) in &givers {
        lights.add(g.translation(), l.0);
    }
}

/// In a dark level each hero carries a light in their colour.
fn heroes_in_the_dark(
    dark: Res<DarkLevel>,
    party: Res<Party>,
    mut lights: ResMut<PointLights>,
    heroes: Query<(&GlobalTransform, &Player)>,
) {
    if !dark.0 {
        return;
    }
    for (g, p) in &heroes {
        let Some(choice) = party.choice(p.slot) else { continue };
        let colour = choice.variant.get(..3).map(str::to_ascii_uppercase).unwrap_or_default();
        let Some(&(_, c)) = HERO_COLOURS.iter().find(|(name, _)| *name == colour) else { continue };
        let light = Light { colour: c, range: HERO_RANGE, strength: HERO_STRENGTH, lift: TOP_POINT + HERO_LIFT };
        lights.add(g.translation(), light);
    }
}

/// Logs the count whenever it changes (`RUST_LOG=gdl_game::point_lights=info`).
fn report(lights: Res<PointLights>, mut last: Local<usize>) {
    let n = lights.lights.len();
    if n != *last {
        *last = n;
        let first = lights.lights.first().map(|(at, l)| (*at, l.colour, l.range));
        info!("point lights: {n} (first {first:?})");
    }
}

fn upload(
    lights: Res<PointLights>,
    buffers: Res<RenderAssets<GpuShaderStorageBuffer>>,
    queue: Res<RenderQueue>,
    mut seen: Local<Option<bool>>,
) {
    let found = buffers.get(&POINT_LIGHTS);
    if *seen != Some(found.is_some()) {
        *seen = Some(found.is_some());
        if found.is_some() {
            info!("point lights: the buffer is on the GPU");
        } else {
            warn!("point lights: the buffer isn't on the GPU (yet)");
        }
    }
    let Some(buffer) = found else { return };
    let bytes: Vec<u8> = lights.packed().iter().flat_map(|f| f.to_le_bytes()).collect();
    queue.write_buffer(&buffer.buffer, 0, &bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_pool_loses_its_oldest() {
        let mut lights = PointLights::default();
        for i in 0..MAX_LIGHTS + 2 {
            lights.add(Vec3::X * i as f32, BOMB_LIGHT);
        }
        assert_eq!(lights.len(), MAX_LIGHTS);
        assert_eq!(lights.lights[0].0, Vec3::new(2.0, EFFECT_LIFT, 0.0));
        let packed = lights.packed();
        assert_eq!(packed[0], MAX_LIGHTS as f32);
        assert_eq!(packed[7], 1.0 / 25.0);
    }

    #[test]
    fn light_falls_off_to_nothing_at_its_range() {
        let up = Vec3::Y;
        let l = Light { colour: Vec3::ONE, range: 5.0, strength: 2.0, lift: 0.0 };
        // Straight overhead at 1: 1 × 2 × (1 − 1/25) / 1, capped at 1.
        assert_eq!(lit_by(Vec3::ZERO, up, Vec3::Y, &l), Vec3::ONE);
        // At 4: 4 × 2 × (1 − 16/25) / 16 = 0.18.
        assert!((lit_by(Vec3::ZERO, up, Vec3::Y * 4.0, &l).x - 0.18).abs() < 1e-5);
        assert_eq!(lit_by(Vec3::ZERO, up, Vec3::Y * 5.0, &l), Vec3::ZERO);
        // Behind the surface: nothing.
        assert_eq!(lit_by(Vec3::ZERO, up, -Vec3::Y, &l), Vec3::ZERO);
    }
}
