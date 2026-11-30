//! World particle systems (`docs/rendering.md`, "Particle-system nodes"):
//! the torch flames, smoke, pool fires, mist, embers and fireflies that
//! a level's `…PSYS<letter>…` nodes give off.
//!
//! Each node runs the level's particle record with its letter
//! (`gdl_formats::psys`), laid over the built-in preset the record names.
//! Particles leave the node's origin at the record's rate, within its
//! spray cone around its direction, at its speed, from anywhere in its
//! start box; they rise (or fall) by the record's buoyancy. Every particle
//! lives the record's two lives in turn, its keys running from the first
//! to the second over the first life and from the third to the fourth over
//! the second (the library's key setup). They're drawn as
//! camera-facing squares of the record's texture, additively when the
//! record says so. The maths is the game's (`docs/rendering.md`, "The
//! particle maths").
//!
//! Effects carry particle systems too (atree node kind 4: the blood
//! sprays): [`spawn_burst`] runs one where a blow lands, giving off
//! particles for the record's first time and gone after its second.
//!
//! An emitter gives off particles through two timed phases (the record's
//! two times), its rate running from the first rate to the second over the
//! first phase and from the third to the fourth over the second, then
//! stops; an effect's burst is gone once its last particle has died.
//!
//! Stand-ins: the game's library keeps particles in packed rings and works
//! them out from shared tables of start points and directions its
//! emitters' callbacks fill; this simulates each particle directly from
//! the record's values instead. The world's systems (999 s phases on the
//! presets) give off their first rate for good; an effect's scale scales
//! its particles' sizes and speeds; the start box is laid along the world's
//! axes, not the emitter's; the unnamed fields (word 0x24, the counts) and
//! the start delay aren't used, and trigger-switched emitters always run.

use gdl_formats::detmath::Det;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use gdl_formats::psys::{ParticleRecord, fields};

use crate::level_material::LevelMaterial;

pub struct ParticlesPlugin;

impl Plugin for ParticlesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, simulate.before(bevy::transform::TransformSystems::Propagate));
    }
}

/// A particle system's working values, in world units and seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// The two lives every particle lives in turn, s (whole 30 Hz frames,
    /// as the game keeps them).
    pub life: [f32; 2],
    /// Half-angle of the spray cone, radians (π: all round).
    pub spread: f32,
    pub direction: Vec3,
    /// Size of the box particles start in (they start within ± half of it).
    pub jitter: Vec3,
    /// Particles a second: the first phase's start and end, the second's.
    pub rates: [f32; 4],
    /// How much the rate varies (0–1).
    pub rate_jitter: f32,
    /// Upward acceleration, units/s² (the record's buoyancy × −64: the game
    /// moves a particle by buoyancy × −32/900 × age², age in frames).
    pub rise: f32,
    /// Start speed, units a second.
    pub speed: f32,
    /// Colour keys (linear 0–1 RGB) and alpha keys over the particle's life.
    pub colours: [[f32; 3]; 4],
    pub alphas: [f32; 4],
    /// Size keys (the square's width), units.
    pub sizes: [f32; 4],
    pub additive: bool,
    /// The two emitting phases' lengths, s (whole frames; the first at
    /// least one; endless when the record's is negative).
    pub times: [f32; 2],
}

/// Flag bit that makes a system draw additively.
const ADDITIVE_FLAG: u32 = 0x80;
/// The game turns the buoyancy into −32/900 per frame² and moves a
/// particle by that × age² (not half of it), age in 30 Hz frames: −32
/// units × s² per unit, an acceleration of −64.
const RISE_SCALE: f32 = -64.0;
/// The library's clock: whole frames, 30 a second (its counter steps by
/// the frame time over 10,000,000, which is two video fields).
const FRAMES: f32 = 30.0;

/// The built-in presets (the table the game's parameter routine starts
/// from when a record's field bit 1 is set), by id: life, spread (degrees,
/// full cone), rate, rate jitter (per cent), buoyancy, speed, colour keys,
/// size keys, flags.
#[allow(clippy::type_complexity)]
const PRESETS: [([f32; 2], f32, f32, f32, f32, f32, [u32; 4], [f32; 4], u32); 8] = [
    ([0.4, 0.4], 360.0, 100.0, 0.0, 0.0, 10.0, [0xFFFF_0000, 0xFF00_00FF, 0xFF00_00FF, 0x0000_00FF], [0.1, 1.0, 1.0, 0.1], 0x800),
    ([10.0, 5.0], 0.0, 1.0, 1.0, 0.0, 15.0, [0xFFFF_FFFF; 4], [1.0; 4], 0x800),
    ([0.4, 0.3], 20.0, 60.0, 0.0, 0.0, 15.0, [0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF, 0x00FF_FFFF], [0.3; 4], 0x800),
    ([1.0, 5.0], 40.0, 7.0, 0.0, 0.0, 3.0, [0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF, 0x00FF_FFFF], [1.0, 3.0, 3.0, 7.0], 0x800),
    ([0.4, 0.4], 360.0, 100.0, 0.0, 0.0, 10.0, [0xFFFF_0000, 0xFF00_00FF, 0xFF00_00FF, 0x0000_00FF], [0.1, 1.0, 1.0, 0.1], 0x808),
    ([10.0, 5.0], 0.0, 1.0, 1.0, 0.0, 45.0, [0xFFFF_FFFF; 4], [1.0; 4], 0x808),
    ([1.0, 0.0], 20.0, 60.0, 0.0, 0.0, 30.0, [0xFFFF_FFFF; 4], [0.3; 4], 0x808),
    ([1.0, 5.0], 360.0, 7.0, 0.0, -0.1, 3.0, [0xFFFF_FFFF; 4], [1.0, 3.0, 3.0, 7.0], 0x808),
];

fn spread_radians(degrees: f32) -> f32 {
    // The game: under 0 or 359 and up is all round; under 1 straight;
    // otherwise π × degrees / 360 (the half-angle of a full cone).
    if !(0.0..359.0).contains(&degrees) {
        std::f32::consts::PI
    } else if degrees < 1.0 {
        0.0
    } else {
        std::f32::consts::PI * degrees / 360.0
    }
}

fn colour(word: u32) -> [f32; 3] {
    let c = |shift: u32| ((word >> shift) & 0xFF) as f32 / 255.0;
    [c(16), c(8), c(0)]
}

fn alpha(word: u32) -> f32 {
    (word >> 24) as f32 / 255.0
}

impl Params {
    /// A record laid over its preset.
    pub fn of(r: &ParticleRecord) -> Self {
        let preset = PRESETS[usize::try_from(r.preset).unwrap_or(0).min(PRESETS.len() - 1)];
        let (life, spread, rate, rate_jitter, rise, speed, cols, sizes, flags) = preset;
        let mut p = Params {
            life,
            spread: spread_radians(spread),
            direction: Vec3::Y,
            jitter: Vec3::ZERO,
            rates: [rate; 4],
            rate_jitter: rate_jitter * 0.01,
            rise: rise * RISE_SCALE,
            speed,
            colours: cols.map(colour),
            alphas: cols.map(alpha),
            sizes,
            additive: flags & ADDITIVE_FLAG != 0,
            times: [999.0, 999.0],
        };
        let w = |i: usize| f32::from_bits(r.words[i]);
        if r.has(fields::EMIT_TIMES) {
            p.times = [w(8), w(9)];
        }
        if r.has(fields::LIFE) {
            p.life = [w(10), w(11)];
        }
        if r.has(fields::SPREAD) {
            p.spread = spread_radians(w(14));
        }
        if r.has(fields::DIRECTION) {
            p.direction = Vec3::new(w(0x18), w(0x19), w(0x1A)).normalize_or(Vec3::Y);
        }
        if r.has(fields::ACCEL) {
            p.jitter = Vec3::new(w(0x1B), w(0x1C), w(0x1D));
        }
        if r.has(fields::SPEEDS) {
            p.rates = [w(0x1E), w(0x1F), w(0x20), w(0x21)];
        }
        if r.has(fields::DRAG) {
            p.rate_jitter = w(0x22) * 0.01;
        }
        if r.has(fields::SPIN) {
            p.rise = w(0x23) * RISE_SCALE;
        }
        if r.has(fields::SPEED_C) {
            p.speed = w(0x25);
        }
        let keys = r.colour_keys();
        if r.has(fields::COLOURS) {
            p.colours = keys.map(colour);
        }
        if r.has(fields::ALPHAS) {
            p.alphas = keys.map(alpha);
        }
        if r.has(fields::SIZES) {
            p.sizes = r.size_keys();
        }
        if r.flag_mask & ADDITIVE_FLAG != 0 {
            p.additive = r.flag_values & ADDITIVE_FLAG != 0;
        }
        // The library keeps the lives as bytes of frames: the first at
        // least one.
        let frames = |s: f32, least: f32| (s * FRAMES).floor().clamp(least, 255.0) / FRAMES;
        p.life = [frames(p.life[0], 1.0), frames(p.life[1], 0.0)];
        // The phases as shorts of frames; a negative time repeats for good.
        let phase = |s: f32, least: f32| if s < 0.0 { f32::INFINITY } else { (s * FRAMES).floor().clamp(least, 65535.0) / FRAMES };
        p.times = [phase(p.times[0], 1.0), phase(p.times[1], 0.0)];
        p
    }

    /// Particles a second `t` s into an effect's burst (the two phases'
    /// ramps, nothing after them), or for good for a world system (its
    /// first rate).
    pub fn rate_at(&self, t: Option<f32>) -> f32 {
        let [a, b] = self.times;
        let ramp = |from: f32, to: f32, f: f32| from + (to - from) * f.clamp(0.0, 1.0);
        match t {
            None => self.rates[0],
            Some(t) if t < a => ramp(self.rates[0], self.rates[1], if a.is_finite() { t / a } else { 0.0 }),
            Some(t) if t < a + b => ramp(self.rates[2], self.rates[3], if b.is_finite() { (t - a) / b } else { 0.0 }),
            Some(_) => 0.0,
        }
    }

    /// How long every particle lives.
    pub fn lifetime(&self) -> f32 {
        self.life[0] + self.life[1]
    }

    /// These values for an effect drawn at `scale`: sizes, speeds and
    /// the start box scale with it.
    /// An effect's emitter for an effect lasting `life` seconds: it gives
    /// off particles no longer than the effect lasts, and is gone once
    /// those have died. (Records without their own times would otherwise
    /// run the library's 999 s: `POWERUPS`' gem sparkles kept going.)
    /// Stand-in: the emitters belong to the effect's model, which the
    /// effect's slot frees at its end; whether the game's last particles
    /// finish or vanish with it isn't traced — here they finish.
    pub fn within(mut self, life: f32) -> Self {
        self.times[0] = self.times[0].min(life);
        self.times[1] = self.times[1].min((life - self.times[0]).max(0.0));
        self
    }

    pub fn scaled(mut self, scale: f32) -> Self {
        self.sizes = self.sizes.map(|s| s * scale);
        self.speed *= scale;
        self.rise *= scale;
        self.jitter *= scale;
        self
    }

    /// The material its particles are drawn with.
    pub fn material(&self, image: Option<Handle<Image>>, materials: &mut Assets<LevelMaterial>) -> Handle<LevelMaterial> {
        let mode = if self.additive { AlphaMode::Add } else { AlphaMode::Blend };
        materials.add(LevelMaterial::new(image, None, mode).with_depth(true, false).drawn_last())
    }

    /// The most particles alive at once.
    fn capacity(&self) -> usize {
        let most = self.rates.iter().copied().fold(0.0, f32::max);
        ((most * self.lifetime()).ceil() as usize + 4).min(512)
    }
}

/// A key at `age` (s) of a particle living `life`: the first key to the
/// second over the first life, the third to the fourth over the second
/// (the library's key setup); a life of nothing holds its starting key.
fn keyed<T: Copy + std::ops::Mul<f32, Output = T> + std::ops::Add<Output = T>>(keys: [T; 4], age: f32, life: [f32; 2]) -> T {
    let ramp = |a: T, b: T, f: f32| a * (1.0 - f) + b * f;
    if age < life[0] {
        ramp(keys[0], keys[1], age / life[0])
    } else if life[1] > 0.0 {
        ramp(keys[2], keys[3], ((age - life[0]) / life[1]).min(1.0))
    } else {
        keys[2]
    }
}

struct Particle {
    position: Vec3,
    velocity: Vec3,
    age: f32,
    life: f32,
}

/// A running particle system: its mesh is rebuilt every frame from its
/// particles, facing the camera.
#[derive(Component)]
pub struct Emitter {
    params: Params,
    origin: Vec3,
    particles: Vec<Particle>,
    /// Particles owed to the rate, carried between frames.
    owed: f32,
    rng: u32,
    mesh: Handle<Mesh>,
    /// An effect's burst: seconds since it started (the world's systems
    /// run for good).
    burst: Option<f32>,
    /// Gives off particles (an item's system only while its item is
    /// out: a fire spout's flame); the ones already out live on.
    active: bool,
}

impl Emitter {
    fn random(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x & 0xFF_FFFF) as f32 / 0x100_0000 as f32
    }

    fn spawn(&mut self) {
        let p = &self.params;
        let (dir, spread, jitter, speed, life) = (p.direction, p.spread, p.jitter, p.speed, p.lifetime());
        let velocity = if spread >= std::f32::consts::PI {
            // All round: a random point of a small cube, made a unit
            // direction.
            let c = Vec3::new(self.random() - 0.5, self.random() - 0.5, self.random() - 0.5);
            let len = c.length();
            (if len > 0.0 { c / len } else { c }) * speed
        } else if spread <= 0.0 {
            dir * speed
        } else {
            // In the cone: turned off the axis by an even share of the
            // spread, round it at any angle, about two sides the game builds
            // from the frame's velocity without making them unit length, so
            // a slow spray is narrower one way ([`cone_sides`]).
            let v = dir * (speed / FRAMES);
            let (a, b) = cone_sides(v);
            let off = spread * self.random();
            let mut round = std::f32::consts::PI * self.random();
            if self.random() < 0.5 {
                round = -round;
            }
            (v * off.dcos() + (b * round.dsin() + a * round.dcos()) * off.dsin()) * FRAMES
        };
        // Anywhere in the start box, centred.
        let j = Vec3::new(self.random() - 0.5, self.random() - 0.5, self.random() - 0.5) * jitter;
        self.particles.push(Particle { position: self.origin + j, velocity, age: 0.0, life: life.max(0.01) });
    }
}

/// The two sides of a spray cone about `v` (a velocity per frame), as the
/// library builds them: v rotated a quarter turn and its cross with that,
/// neither made unit length (the second is |v| times the first's).
fn cone_sides(v: Vec3) -> (Vec3, Vec3) {
    if v.x.abs() < 0.1 && v.y.abs() < 0.1 && v.z != 0.0 {
        (Vec3::new(-v.z, 0.0, v.x), Vec3::new(v.y * v.x, -(v.x * v.x + v.z * v.z), v.y * v.z))
    } else {
        (Vec3::new(v.y, -v.x, 0.0), Vec3::new(v.z * v.x, v.z * v.y, -(v.y * v.y + v.x * v.x)))
    }
}

/// Makes the emitters for a level's `PSYS` nodes: `emitters` is (node
/// name, world origin); `texture` finds a texture by name.
pub fn spawn_emitters(
    records: &[ParticleRecord],
    emitters: impl IntoIterator<Item = (String, Vec3)>,
    mut texture: impl FnMut(&str) -> Option<Handle<Image>>,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<LevelMaterial>,
) -> usize {
    let mut made = 0;
    let mut looks: std::collections::HashMap<u8, Option<(Params, Handle<LevelMaterial>)>> = Default::default();
    for (i, (name, origin)) in emitters.into_iter().enumerate() {
        let Some(letter) = name.find("PSYS").and_then(|at| name.as_bytes().get(at + 4).copied()) else { continue };
        let look = looks.entry(letter).or_insert_with(|| {
            let r = records.iter().find(|r| r.letter == letter)?;
            let params = Params::of(r);
            let image = texture(&r.texture());
            let mode = if params.additive { AlphaMode::Add } else { AlphaMode::Blend };
            let material = materials.add(LevelMaterial::new(image, None, mode).with_depth(true, false).drawn_last());
            Some((params, material))
        });
        let Some((params, material)) = look.clone() else {
            debug!("no particle record for {name}");
            continue;
        };
        trace!("particle system {name} at {origin}");
        let mesh = meshes.add(empty_mesh());
        commands.spawn((
            Emitter {
                particles: Vec::with_capacity(params.capacity()),
                params,
                origin,
                owed: 0.0,
                rng: 0x9E37_79B9 ^ (i as u32).wrapping_mul(0x85EB_CA6B),
                mesh: mesh.clone(),
                burst: None,
                active: true,
            },
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::IDENTITY,
            Visibility::default(),
            bevy::camera::visibility::NoFrustumCulling,
            // The mesh starts empty, so give it room: particles stay within
            // a few tens of units of their emitter.
            bevy::camera::primitives::Aabb::from_min_max(origin - Vec3::splat(40.0), origin + Vec3::splat(40.0)),
            crate::world::LevelEntity,
        ));
        made += 1;
    }
    made
}

/// An effect's particle system at `origin`, spraying about `direction`
/// (`params` already scaled): it gives off particles for its first time
/// and is gone after its second.
pub fn spawn_burst(
    params: Params,
    material: Handle<LevelMaterial>,
    origin: Vec3,
    direction: Vec3,
    seed: u32,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
) {
    let mesh = meshes.add(empty_mesh());
    let params = Params { direction: direction.normalize_or(params.direction), ..params };
    commands.spawn((
        Emitter {
            particles: Vec::with_capacity(params.capacity()),
            params,
            origin,
            owed: 0.0,
            rng: 0x9E37_79B9 ^ seed.wrapping_mul(0x85EB_CA6B) | 1,
            mesh: mesh.clone(),
            burst: Some(0.0),
            active: true,
        },
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::IDENTITY,
        Visibility::default(),
        bevy::camera::visibility::NoFrustumCulling,
        bevy::camera::primitives::Aabb::from_min_max(origin - Vec3::splat(10.0), origin + Vec3::splat(10.0)),
        crate::world::LevelEntity,
    ));
}

/// An item's particle system (its atree's kind-4 node: a fire spout's
/// flame). Drawn in world space like the others; its owner moves it with
/// the item's node and switches it with the item's action
/// ([`Emitter::follow`]). It starts off.
pub fn spawn_item_emitter(
    params: Params,
    material: Handle<LevelMaterial>,
    seed: u32,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
) -> Entity {
    let mesh = meshes.add(empty_mesh());
    commands
        .spawn((
            Emitter {
                particles: Vec::with_capacity(params.capacity()),
                params,
                origin: Vec3::ZERO,
                owed: 0.0,
                rng: 0x9E37_79B9 ^ seed.wrapping_mul(0x85EB_CA6B) | 1,
                mesh: mesh.clone(),
                burst: None,
                active: false,
            },
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::IDENTITY,
            Visibility::default(),
            bevy::camera::visibility::NoFrustumCulling,
            crate::world::LevelEntity,
        ))
        .id()
}

impl Emitter {
    /// Moves an item's system to its node (`origin`, spraying along
    /// `direction`) and turns it on or off.
    pub fn follow(&mut self, origin: Vec3, direction: Vec3, active: bool) {
        self.origin = origin;
        self.params.direction = direction.normalize_or(self.params.direction);
        self.active = active;
    }

    /// Its values (for logs).
    pub fn params(&self) -> &Params {
        &self.params
    }

    /// How many particles are out, and the highest one's height above
    /// the origin (for logs: a fire spout's column).
    pub fn heights(&self) -> Vec<f32> {
        let mut h: Vec<f32> = self.particles.iter().map(|p| p.position.y - self.origin.y).collect();
        h.sort_by(f32::total_cmp);
        h
    }

    pub fn reach(&self) -> (usize, f32) {
        let top = self.particles.iter().map(|p| p.position.y - self.origin.y).fold(0.0, f32::max);
        (self.particles.len(), top)
    }
}

fn empty_mesh() -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, Vec::<[f32; 2]>::new())
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, Vec::<[f32; 4]>::new())
        .with_inserted_indices(Indices::U32(Vec::new()))
}

/// Emits, moves and ages every particle, then rebuilds each emitter's
/// camera-facing squares.
#[allow(clippy::type_complexity)]
fn simulate(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    cameras: Query<(&Camera, &GlobalTransform), Or<(With<crate::camera::FlyCamera>, With<crate::first_person::PersonalCamera>)>>,
    mut emitters: Query<(Entity, &mut Emitter, &mut Transform)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let dt = time.delta_secs().min(0.1);
    let Some((_, cam)) = cameras.iter().find(|(c, _)| c.is_active) else { return };
    let (right, up) = (cam.right().as_vec3(), cam.up().as_vec3());
    let mut logged = false;
    for (entity, mut e, mut place) in &mut emitters {
        let t = time.elapsed_secs();
        if !logged && (t % 10.0) < dt && t > 1.0 {
            logged = true;
            trace!(
                "emitter at {} has {} particles; {:?}",
                e.origin,
                e.particles.len(),
                e.particles.first().map(|p| (p.position, p.age, p.life))
            );
        }
        let e = &mut *e;
        // An effect's burst gives off particles through its two phases and
        // is gone once its last particle has died.
        let rate = match e.burst.as_mut() {
            None => e.params.rate_at(None),
            Some(age) => {
                *age += dt;
                let over = *age >= e.params.times[0] + e.params.times[1];
                if over && e.particles.is_empty() {
                    debug!("burst at {} gone after {:.2} s", e.origin, *age);
                    commands.entity(entity).try_despawn();
                    continue;
                }
                e.params.rate_at(Some(*age))
            }
        };
        let emitting = e.active && rate > 0.0;
        // Emit.
        if dt > 0.0 && emitting {
            let jitter = e.params.rate_jitter;
            let wobble = if jitter > 0.0 { 1.0 + jitter * (2.0 * e.random() - 1.0) } else { 1.0 };
            e.owed += rate * wobble * dt;
            let cap = e.params.capacity();
            while e.owed >= 1.0 {
                e.owed -= 1.0;
                if e.particles.len() < cap {
                    e.spawn();
                }
            }
        }
        // Move and age.
        let rise = e.params.rise;
        for p in &mut e.particles {
            p.velocity.y += rise * dt;
            p.position += p.velocity * dt;
            p.age += dt;
        }
        e.particles.retain(|p| p.age < p.life);

        // Draw. The entity stands at the emitter and its squares are built
        // around it: the renderer sorts see-through things by where their
        // entity is, and an entity left at the world's origin was drawn
        // before (so under) the blended floor layers nearer the camera — a
        // fire spout's flame lost under its floor.
        place.translation = e.origin;
        let Some(mesh) = meshes.get_mut(&e.mesh) else { continue };
        let n = e.particles.len();
        let mut positions = Vec::with_capacity(n * 4);
        let mut colours = Vec::with_capacity(n * 4);
        let mut uvs = Vec::with_capacity(n * 4);
        let mut indices = Vec::with_capacity(n * 12);
        for p in &e.particles {
            let (age, life) = (p.age, e.params.life);
            let half = 0.5 * keyed(e.params.sizes, age, life);
            let c = keyed(e.params.colours.map(Vec3::from), age, life);
            let a = keyed(e.params.alphas, age, life);
            let base = positions.len() as u32;
            for (sx, sy, u, v) in [(-1.0, -1.0, 0.0, 1.0), (1.0, -1.0, 1.0, 1.0), (1.0, 1.0, 1.0, 0.0), (-1.0, 1.0, 0.0, 0.0)] {
                positions.push((p.position - e.origin + (right * sx + up * sy) * half).to_array());
                // Raw 0–1 values: the level shader multiplies them in gamma
                // space like the game's vertex colours (× 2 there, so half).
                colours.push([0.5 * c.x, 0.5 * c.y, 0.5 * c.z, a]);
                uvs.push([u, v]);
            }
            // Both windings: the level material culls back faces.
            indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            indices.extend([base, base + 2, base + 1, base, base + 3, base + 2]);
        }
        let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
        mesh.insert_indices(Indices::U32(indices));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_run_over_the_two_lives() {
        // The fire spout's alphas over 7 + 4 frames: whole, then fading.
        let life = [7.0 / 30.0, 4.0 / 30.0];
        let k = [1.0, 1.0, 1.0, 0.0];
        assert_eq!(keyed(k, 0.0, life), 1.0);
        assert_eq!(keyed(k, 0.2, life), 1.0);
        assert!((keyed(k, 9.0 / 30.0, life) - 0.5).abs() < 1e-5);
        assert_eq!(keyed(k, 11.0 / 30.0, life), 0.0);
        // Sizes 1 → 2 over the first life, then from 3.
        assert!((keyed([1.0, 2.0, 3.0, 4.0], 3.5 / 30.0, life) - 1.5).abs() < 1e-5);
        assert_eq!(keyed([1.0, 2.0, 3.0, 4.0], 7.0 / 30.0, life), 3.0);
    }

    #[test]
    fn an_effects_emitter_ends_with_it() {
        // A record without its own times (the gem sparkles): the library's
        // 999 s, cut to the effect's life; the burst is gone once its last
        // particles (lives 0.35 + 0.75, kept as 10 + 22 frames) have died.
        let mut r = vec![0u8; gdl_formats::psys::RECORD_LEN];
        r[16..20].copy_from_slice(&fields::LIFE.to_le_bytes());
        r[40..44].copy_from_slice(&0.35f32.to_le_bytes());
        r[44..48].copy_from_slice(&0.75f32.to_le_bytes());
        let p = Params::of(&ParticleRecord::parse(&r).unwrap());
        assert_eq!(p.times, [999.0, 999.0]);
        // Cut to the effect's life: the first phase fills it.
        assert_eq!(p.clone().within(1.5).times, [1.5, 0.0]);
        // Its own shorter times stand.
        let mut q = Params::of(&ParticleRecord::parse(&r).unwrap());
        q.times = [0.1, 0.5];
        assert_eq!(q.within(1.5).times, [0.1, 0.5]);
    }

    #[test]
    fn the_rate_ramps_through_the_two_phases() {
        // levelB1's water drops: 1 s at 800 → 400, then 1 s at 400 → 0.
        let p = Params { rates: [800.0, 400.0, 400.0, 0.0], times: [1.0, 1.0], ..Params::of(&ParticleRecord::parse(&vec![0u8; gdl_formats::psys::RECORD_LEN]).unwrap()) };
        assert_eq!(p.rate_at(Some(0.0)), 800.0);
        assert!((p.rate_at(Some(0.5)) - 600.0).abs() < 1e-3);
        assert!((p.rate_at(Some(1.5)) - 200.0).abs() < 1e-3);
        assert_eq!(p.rate_at(Some(2.0)), 0.0);
        assert_eq!(p.rate_at(None), 800.0, "the world's systems keep their first rate");
    }

    #[test]
    fn a_slow_upward_cone_is_narrower_along_z() {
        // Straight up at half a unit a frame: the sides are along X at 0.5
        // and along Z at 0.25 (0.5²), as the library leaves them.
        let (a, b) = cone_sides(Vec3::new(0.0, 0.5, 0.0));
        assert_eq!(a, Vec3::new(0.5, 0.0, 0.0));
        assert_eq!(b, Vec3::new(0.0, 0.0, -0.25));
    }

    #[test]
    fn spread_is_half_the_cone() {
        assert!((spread_radians(80.0) - 80f32.to_radians() / 2.0).abs() < 1e-5);
        assert_eq!(spread_radians(360.0), std::f32::consts::PI);
        assert_eq!(spread_radians(0.5), 0.0);
    }
}
