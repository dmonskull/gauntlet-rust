//! What the hero touches: pickups, doors, locked chests, exits and
//! transporters, run the way the game's item code does it
//! (`docs/items.md`), plus the item models' own animation (powerups spin
//! and bob through their atree's looping `ACTIVE` action; doors and chests
//! play their open actions; a transporter's swirl and a force field's
//! glow are textures its actions change).
//!
//! Each tick, after the player has moved: every live item the hero
//! reaches is touched (the item type's shape and extents against the
//! hero's radius and height; secret walls by their own collision
//! triangles), blocking items push the hero back out, and at most one
//! powerup is picked up. Rock falls, sinking rocks and falling leaves the
//! hero comes near — and walls shot down — fall spinning out of the level
//! (`docs/items.md`, "Falling obstacles"). A key opens a locked chest and
//! what it holds comes out: a powerup hangs in it, growing as the lid
//! opens, till the hero walks into the open chest and takes it — and the
//! chest goes with it (`docs/items.md`, "Containers").

use gdl_formats::detmath::{Det, sync_bits};
use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use gdl_formats::anim::{Atree, Track, rotation_matrix as pose_matrix};
use gdl_formats::texmod::TexModKind;
use gdl_formats::population::{ItemClass, ItemType, PlacementParams, REALM_LETTERS, rotation_matrix};
use gdl_formats::collision::NodePose;
use gdl_formats::{CollisionTriangle, LevelCollision, LevelOrder, MoveParams};

use crate::audio::{CALL_VOLUME, HERO_LINE_VOLUME, LoopSoundAt, PlaySoundAt, QueueHeroLine};
use crate::combat::hit_kind;
use crate::character;
use crate::effects::EffectAt;
use crate::exits::ChangeLevelTo;
use crate::exits::secret_realm::{CoinTaken, SecretExitTaken, SecretReturn};
use crate::hints::{Hint, Hints, ShowHint};
use crate::mechanics::LevelNodes;
use crate::message_box::ShowMessage;
use crate::pickup_notices::PickupNotice;
use crate::level_material::LevelMaterial;
use crate::player::{Player, PlayerTick};
use crate::party::{MAX_PLAYERS, Party};
use crate::player_state::{Cry, FIELDS_PER_TICK, Heal, HurtHero, PlayerState, TimeStop, power};
use crate::quest;
use crate::population::{ContentModels, ItemRig, LevelPopulation, PlacementIndex};
use crate::world::LevelGround;

pub struct ItemsPlugin;

/// The item tick; runs after the player's.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ItemTick;

impl Plugin for ItemsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LevelItems>()
            .add_message::<GoOut>()
            .configure_sets(FixedUpdate, ItemTick.after(PlayerTick))
            .add_systems(FixedUpdate, tick.in_set(ItemTick))
            .add_systems(
                Update,
                (
                    build_items.run_if(resource_exists_and_changed::<LevelPopulation>),
                    attach_models,
                    pose_items,
                    (attach_item_emitters, drive_item_emitters).chain(),
                    show_rocks,
                    place_falling,
                    show_contents,
                )
                    .chain(),
            );
    }
}

// Item flags (the record's `+0xC4`, starting from the type's `+0x46`).
/// Activated: a door or chest opened, an exit in use.
pub const USED: u16 = 0x1;
/// A blow on a safe rock its armour swallows still takes this off.
const ROCK_LEAST_BLOW: f32 = 1.0;
/// Powerups flagged so (`+0xC4 & 0x8100`) are never held by a critter.
const HOLD_REFUSED: u16 = 0x8100;
/// How near a placed critter's spot a powerup must be for it to hold it:
/// across, and up or down.
const HOLD_ACROSS: f32 = 2.0;
const HOLD_UP: f32 = 3.0;
/// Collides even off screen (doors, exits, placements with flag bit 0).
pub const ALWAYS_ACTIVE: u16 = 0x40;
/// A locked container: a key opens it on touch.
const LOCKED: u16 = 0x10;
/// An exit the quest hasn't opened: it shows `EXIT_OFF` and goes nowhere.
pub const CLOSED: u16 = 0x8000;

/// The Pojo's special bit, and the food that poisons it (`CHICKEN`: 100).
const POJO: u32 = 0x400;
/// Skorne's horns, mask and gauntlets (special bits): one at a time.
const SKORNE: u32 = 0xF000;
const POJO_POISON: &str = "CHICKEN";
const POJO_POISON_AMOUNT: f32 = -100.0;

/// The container that explodes once opened (CHESTEXP), and the tick it
/// plays as it's set off.
pub const CHEST_EXP: i32 = 0x2C;
pub const CHEST_EXP_TICK: &str = "S_TICKY";

/// Powerup subtypes: the obelisk (never made), and the quest's pieces —
/// legendary items, scrolls, gems, gargoyle pieces.
const OBELISK: i32 = 12;
const LEGENDARY: i32 = 13;
pub(crate) const SCROLL: i32 = 14;
const GEM: i32 = 15;
const GARGOYLE_PIECE: i32 = 16;
/// Obstacle subtype: a boss level's safe rock, drawn by its stage
/// (`SAFEROCK3`…`SAFEROCK0`).
pub const SAFE_ROCK: i32 = 0x29;

/// Fields a picked-up item lingers before it's freed: 8, or 15 when a
/// player let it out (a chest's contents, and the chest with them).
const PICKUP_LINGER: i32 = 8;
const RELEASED_LINGER: i32 = 15;
/// Fields before a container's powerup can be picked up.
const CONTENTS_DELAY: i32 = 30;
/// Container subtypes: the barrel, the gold chest (its gold is its
/// amount) and the silver chest (gold in it makes it a gold chest).
const BARREL: i32 = 0x2B;
const GOLD_CHEST: i32 = 0x2F;
const SILVER_CHEST: i32 = 0x30;
/// Powerup subtypes: gold and keys; more than one key comes as the
/// `KEYRING` type.
const GOLD: i32 = 1;
const KEY: i32 = 2;
const KEY_RING: &str = "KEYRING";
/// Contents hanging in a chest are this big till it opens, growing to
/// their own size over its opening action.
const CONTENTS_SMALL: f32 = 0.2;
/// A transport takes this many fields; the hero moves when it's half done.
const TRANSPORT_FIELDS: i32 = 60;

/// Stand-ins for the player mover's collision values, the same ones
/// `player.rs` uses (not decoded yet).
const MOVER_RADIUS: f32 = 1.0;
const MOVER_STEP: f32 = 2.0;

/// The door sounds by realm id and door subtype (a `main.dol` table; empty
/// rows are realms whose doors are silent).
const DOOR_SOUNDS: [[&str; 4]; 13] = [
    ["", "", "", ""],
    ["S_GATEA4", "S_GATEA2", "S_GATEA3", "S_GATEA1"],
    ["S_GATEB1", "S_GATEB1", "S_GATEB1", "S_GATEB1"],
    ["S_GATEC1", "S_GATEC2", "S_GATEC3", "S_GATEC1"],
    ["S_GATED1", "S_GATED1", "S_GATED1", "S_GATED1"],
    ["", "", "", ""],
    ["", "", "", ""],
    ["S_GATEWOODG", "S_GATEWOODG", "S_GATEWOODG", "S_GATEMETG"],
    ["S_GATEWOODH", "S_GATEWOODH", "S_GATEWOODH", "S_GATEWOODH"],
    ["S_GATEWOODI", "S_GATEWOODI", "S_GATEWOODI", "S_GATEWOODI"],
    ["S_GATEWOODJ", "S_GATEWOODJ", "S_GATEWOODJ", "S_GATEMETJ"],
    ["S_GATEWOODK", "S_GATEWOODK", "S_GATEWOODK", "S_GATEWOODK"],
    ["", "", "", ""],
];

/// The transporter sound by realm id.
const TRANSPORT_SOUNDS: [&str; 14] = [
    "",
    "S_TRANSPORTA",
    "",
    "S_TRANSPORTC",
    "",
    "",
    "",
    "S_TRANSPORTG",
    "S_TRANSPORTH",
    "S_TRANSPORTI",
    "S_TRANSPORTJ",
    "S_TRANSPORTK",
    "S_TRANSPORTS3",
    "",
];

/// The base classes, in the game's order, whose eating sounds are in its
/// tables.
const EATERS: [&str; 8] = ["WAR", "VAL", "WIZ", "ARC", "DWF", "KNI", "SOR", "JES"];

/// An item type's collision shape (`+0x08`) and extents, placed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// 0 none, 1 upright cylinder, 2 sphere, 3 box, 4 walls (their own
    /// collision triangles, `Wall`).
    pub kind: u16,
    /// `extent[0]`: radius.
    pub radius: f32,
    /// `extent[1]`: vertical reach above and below the centre.
    pub reach: f32,
    /// `extent[2]`, `extent[3]`: box half widths along the item's X and Z.
    pub half: [f32; 2],
    pub centre: [f32; 3],
    /// The item's X and Z axes in the world.
    pub axes: [[f32; 3]; 2],
}

impl Shape {
    fn of(ty: &ItemType, position: [f32; 3], rotation: [f32; 9]) -> Self {
        // The centre offset is raised by 1 and turned with the item.
        let off = [ty.center_offset[0], ty.center_offset[1] + 1.0, ty.center_offset[2]];
        let centre = std::array::from_fn(|j| position[j] + (0..3).map(|i| off[i] * rotation[i * 3 + j]).sum::<f32>());
        Self {
            kind: u16::from_le_bytes([ty.raw[8], ty.raw[9]]),
            radius: ty.extent[0],
            reach: ty.extent[1],
            half: [ty.extent[2], ty.extent[3]],
            centre,
            axes: [[rotation[0], rotation[1], rotation[2]], [rotation[6], rotation[7], rotation[8]]],
        }
    }

    fn local(&self, p: [f32; 3]) -> [f32; 2] {
        let (dx, dz) = (p[0] - self.centre[0], p[2] - self.centre[2]);
        [dx * self.axes[0][0] + dz * self.axes[0][2], dx * self.axes[1][0] + dz * self.axes[1][2]]
    }

    /// Whether a sphere of radius `r` at `p` touches the shape (a
    /// missile, `LevelItems::rock_in_way`).
    fn touches(&self, p: [f32; 3], r: f32) -> bool {
        let reach = self.radius + r;
        let (dx, dy, dz) = (p[0] - self.centre[0], p[1] - self.centre[1], p[2] - self.centre[2]);
        let dist = dx.dhypot(dz);
        if dist > reach {
            return false;
        }
        match self.kind {
            1 => dy.abs() <= self.reach + r,
            2 => dist.dhypot(dy) <= reach,
            3 => dy.abs() <= self.reach + r && self.in_box(p, r),
            _ => false,
        }
    }

    fn in_box(&self, p: [f32; 3], r: f32) -> bool {
        let l = self.local(p);
        l[0].abs() <= self.half[0] + r && l[1].abs() <= self.half[1] + r
    }
}

/// A touch: how far the hero is from the item's edge, and where the hero
/// would be pushed back to if the item blocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub clearance: f32,
    pub out: [f32; 3],
}

/// The game's item touch test for a hero of radius `r` and half height `h`
/// moving from `from` to `to`. Pads, damage tiles, exits and transporters
/// (`pass_through`) never push back; for everything else, moving away from
/// an item already reached isn't a touch, and `out` slides the hero around
/// a round item or out of a box along its shallowest side.
pub fn contact(s: &Shape, pass_through: bool, from: [f32; 3], to: [f32; 3], r: f32, h: f32) -> Option<Contact> {
    let reach = s.radius + r;
    // The game tests from the hero's collision centre, 2.5 above `to`.
    let (dx, dy, dz) = (to[0] - s.centre[0], to[1] + HERO_CENTRE - s.centre[1], to[2] - s.centre[2]);
    if reach * reach < dx * dx + dz * dz {
        return None;
    }
    if s.kind != 2 && dy.abs() > s.reach + h {
        return None;
    }
    let dist = dx.dhypot(dz);
    if reach < dist {
        return None;
    }
    let inside = match s.kind {
        1 => true,
        2 => dist.dhypot(dy) <= reach,
        3 => s.in_box(to, r),
        _ => false,
    };
    if !inside {
        return None;
    }
    let clearance = (dist - s.radius).max(0.0);
    if pass_through {
        return Some(Contact { clearance, out: to });
    }

    // Already touching at the start (always, for a cylinder) and moving
    // away: let the hero go.
    let already = match s.kind {
        1 => true,
        3 => s.in_box(from, r),
        _ => (from[0] - s.centre[0]).dhypot(from[2] - s.centre[2]) <= reach,
    };
    let mut step = [to[0] - from[0], to[2] - from[2]];
    let mut toward = [s.centre[0] - from[0], s.centre[2] - from[2]];
    if already {
        normalize(&mut step);
        normalize(&mut toward);
        if step[0] * toward[0] + step[1] * toward[1] < 0.0 {
            return None;
        }
    }

    let out = if s.kind == 3 {
        let l = s.local(to);
        let pen = [s.half[0] + r - l[0].abs(), s.half[1] + r - l[1].abs()];
        let push = |axis: usize| {
            let d = if l[axis] <= 0.0 { -pen[axis] } else { pen[axis] };
            let a = s.axes[axis];
            [to[0] + a[0] * d, to[1] + a[1] * d, to[2] + a[2] * d]
        };
        if pen[0] < pen[1] && pen[0] > 0.0 {
            push(0)
        } else if pen[1] < pen[0] && pen[1] > 0.0 {
            push(1)
        } else {
            from
        }
    } else {
        // Slide along the tangent at the hero, on the side the move goes.
        let mut t = if step[1] * toward[0] - step[0] * toward[1] <= 0.0 {
            [toward[1], -toward[0]]
        } else {
            [-toward[1], toward[0]]
        };
        normalize(&mut t);
        let along = step[0] * t[0] + step[1] * t[1];
        [from[0] + t[0] * along, from[1], from[2] + t[1] * along]
    };
    Some(Contact { clearance, out })
}

fn normalize(v: &mut [f32; 2]) {
    let l = v[0].dhypot(v[1]);
    if l > 0.0 {
        v[0] /= l;
        v[1] /= l;
    }
}

/// An item's own collision (shape 4, the secret walls): the level's
/// collision triangles its placement names (`+0x04` first, `+0x06`
/// count), in the item's frame, and where the item stands.
struct Wall {
    triangles: Arc<[CollisionTriangle]>,
    /// Where the item is now (a shot-down one falls).
    position: [f32; 3],
    /// Row vectors: world = local · rotation + position.
    rotation: [f32; 9],
}

impl Wall {
    /// The placement's triangles, if it names any.
    fn of(collision: &LevelCollision, links: [i16; 2], position: [f32; 3], rotation: [f32; 9]) -> Option<Self> {
        let (first, count) = (usize::try_from(links[0]).ok()?, usize::try_from(links[1]).ok()?);
        let triangles: Arc<[CollisionTriangle]> = collision.triangles.get(first..first.checked_add(count)?)?.into();
        (!triangles.is_empty()).then_some(Self { triangles, position, rotation })
    }

    fn to_local(&self, p: [f32; 3]) -> [f32; 3] {
        let d = [p[0] - self.position[0], p[1] - self.position[1], p[2] - self.position[2]];
        let r = &self.rotation;
        std::array::from_fn(|i| d[0] * r[i * 3] + d[1] * r[i * 3 + 1] + d[2] * r[i * 3 + 2])
    }

    fn to_world(&self, p: [f32; 3]) -> [f32; 3] {
        let r = &self.rotation;
        std::array::from_fn(|j| self.position[j] + (0..3).map(|i| p[i] * r[i * 3 + j]).sum::<f32>())
    }

    fn direction_to_world(&self, v: [f32; 3]) -> [f32; 3] {
        let r = &self.rotation;
        std::array::from_fn(|j| (0..3).map(|i| v[i] * r[i * 3 + j]).sum::<f32>())
    }
}

/// The game's test of a hero against a shape-4 item: its collision centre
/// (`HERO_CENTRE` above the feet) swept from `from` to `to` with radius
/// `r` against the wall's triangles (front faces) in the wall's frame; the
/// nearest hit pushes the hero out along its normal, level, until it's `r`
/// from the point it touched.
fn wall_contact(w: &Wall, from: [f32; 3], to: [f32; 3], r: f32) -> Option<Contact> {
    let centre = |p: [f32; 3]| [p[0], p[1] + HERO_CENTRE, p[2]];
    let (a, b) = (w.to_local(centre(from)), w.to_local(centre(to)));
    let (dist, point, normal) = w
        .triangles
        .iter()
        .filter_map(|t| t.sweep(a, b, r).map(|(d, p)| (d, p, t.normal)))
        .min_by(|x, y| x.0.total_cmp(&y.0))?;
    let point = w.to_world(point);
    let n = w.direction_to_world(normal);
    let mut level = [n[0], n[2]];
    normalize(&mut level);
    let c = centre(to);
    let push = (point[0] - c[0]) * level[0] + (point[2] - c[2]) * level[1] + r;
    let out = if push > 0.0 { [to[0] + level[0] * push, to[1], to[2] + level[1] * push] } else { to };
    Some(Contact { clearance: dist.sqrt(), out })
}

/// The hero's collision centre above its feet (`+0x64`), where the item
/// query tests from.
const HERO_CENTRE: f32 = 2.5;

/// Obstacles that fall once set off (`docs/items.md`, "Falling
/// obstacles"): rock falls (and crumbling floors), falling leaves, the
/// boss's debris (E2; set off by the boss, not wired), walls that fall
/// once shot down, sinking rocks.
const ROCK_FALL: i32 = 0x28;
const LEAF_FALL: i32 = 0x31;
const DEBRIS: i32 = 0x33;
const SHOT_FALL: i32 = 0x34;
const ROCK_SINK: i32 = 0x35;

fn falls(subtype: i32) -> bool {
    matches!(subtype, ROCK_FALL | LEAF_FALL | SHOT_FALL | ROCK_SINK)
}

/// What a fall takes off its speed each update, and its spin (radians a
/// second, times a step of [`SPIN_STEPS`]): leaves 1 and 10°, sinking
/// rocks 2 and 1°, the rest 2 and 20°.
fn fall_rates(subtype: i32) -> (f32, f32) {
    match subtype {
        LEAF_FALL => (1.0, 10f32.to_radians()),
        ROCK_SINK => (2.0, 1f32.to_radians()),
        _ => (2.0, 20f32.to_radians()),
    }
}

/// The spin's steps; an item spins about its X by the one its slot picks
/// (`& 7`) and about its Z by the one its slot's complement picks.
const SPIN_STEPS: [f32; 8] = [-4.0, -3.0, -2.0, -1.0, 1.0, 2.0, 3.0, 4.0];
/// A falling item is gone this far below the level's kill height.
const FALL_GONE: f32 = 200.0;
/// The falls' requested volume.
const FALL_VOLUME: u8 = 0xE0;

/// A rock fall's or sinking rock's sound when it's set off, by realm id
/// (A–K = 1–11; F2 and I5 have their own).
fn rock_fall_sound(realm: usize, level: usize) -> Option<&'static str> {
    Some(match (realm, level) {
        (6, 1) => "S_ROCKBREAKF2",
        (9, 4) => "S_ICEBREAKY",
        (1, _) => "S_FALLAWAY",
        (2, _) => "S_ROCKBREAK",
        (3, _) => "S_LIMBBREAKC",
        (4, _) => "S_LIMBBREAK",
        (5, _) => "S_ROCKBREAKE",
        (6, _) => "S_ROCKBREAKF",
        (7, _) => "S_ROCKBREAKG",
        (8, _) => "S_LIMBBREAKH",
        (9, _) => "S_ICEBREAK",
        _ => return None,
    })
}

/// Falling leaves' sound, by realm id: the forest's and the ice realm's.
fn leaf_fall_sound(realm: usize) -> Option<&'static str> {
    match realm {
        4 => Some("S_LEAFBREAK"),
        9 => Some("S_WOODBREAKI"),
        _ => None,
    }
}

/// One update of a falling item (the game's obstacle update, run while
/// it's on screen or always active): it spins — its matrix taken to the
/// locator builder's angles, X and Z turned on, built again — its fall
/// speeds up, it moves; once well below the level it's gone.
fn fall(item: &mut Item, dt: f32, kill: f32) -> bool {
    let (gravity, spin) = fall_rates(item.ty.subtype);
    let slot = item.placement;
    let mut a = crate::population::locator_euler(item.rotation);
    a[0] += spin * SPIN_STEPS[slot & 7] * dt;
    a[2] += spin * SPIN_STEPS[!slot & 7] * dt;
    item.rotation = crate::population::locator_matrix(a);
    let v = item.falling.get_or_insert([0.0; 3]);
    v[1] -= gravity;
    let v = *v;
    item.position = std::array::from_fn(|i| item.position[i] + v[i] * dt);
    item.shape = Shape::of(&item.ty, item.position, item.rotation);
    if let Some(w) = item.wall.as_mut() {
        w.position = item.position;
        w.rotation = item.rotation;
    }
    item.position[1] < kill - FALL_GONE
}

/// Where an item that rides a moving floor stands relative to it: its
/// position and turn (row vectors) with the floor's node at rest.
#[derive(Clone, Copy, Debug)]
struct Ride {
    node: usize,
    position: [f32; 3],
    rotation: [f32; 9],
}

/// One placed item's run-time state (the game's `0xF0`-byte item record).
struct Item {
    placement: usize,
    ty: ItemType,
    params: PlacementParams,
    shape: Shape,
    /// `+0xC4`.
    flags: u16,
    /// `+0xC8`: the state its animation has reached; `+0xCA`: the action
    /// it's playing.
    state: usize,
    action: usize,
    /// Frame of `action`, and whether it has ended (or, looping, finished
    /// a cycle).
    frame: f32,
    done: bool,
    /// `+0xC6`, fields.
    timer: i32,
    /// `+0xE0` for powerups: amount (gold, keys...), counted down as taken.
    amount: i32,
    /// `+0xEC`: fields until a powerup can be picked up.
    delay: i32,
    /// `+0xDE` for obstacles: the placement's count — a safe rock's stage
    /// (3 whole … 0 broken; −1 not made yet).
    stage: i16,
    /// `+0xD0` hit points and `+0xCF` armour (−1: blows don't hurt it):
    /// a safe rock's are its type's × its stage, and none once broken.
    hit_points: i16,
    armor: i8,
    /// Picked up or opened for good: lingering `timer` fields, then gone.
    leaving: bool,
    gone: bool,
    /// Held by a placed critter (the game's `+0xCD` = 10): hidden and out
    /// of reach till the critter drops it.
    held: bool,
    /// A sleeping critter's statue (a golem's, a gargoyle's): it blocks,
    /// and walking into it wakes the critter (the touch handler's placed
    /// monster case).
    statue: bool,
    /// A generator broken to strength 0 (its strength byte `+0xE2`): its
    /// wreck stays but is walked through (the touch handler blocks a
    /// generator only while `+0xE2` ≠ 0, `docs/items.md`).
    spent: bool,
    atree: Option<Arc<Atree>>,
    model: Option<Entity>,
    /// A container's contents, resolved.
    contents: Option<ItemType>,
    /// Shape 4: its own collision triangles.
    wall: Option<Wall>,
    /// Where it stands and how it's turned (row vectors), and — falling —
    /// its speed (units a second).
    position: [f32; 3],
    rotation: [f32; 9],
    falling: Option<[f32; 3]>,
    /// The node of the floor the level's drop found under it, and — a
    /// moving one (flag 0x1000) — how it rides it.
    floor_node: Option<usize>,
    ride: Option<Ride>,
    /// The clip the model build started is still on (it goes round).
    first_loops: bool,
    /// A container's contents while they're in it (the game's `+0xE8`
    /// both ways): on the contents, the container (placement) they hang
    /// in; on the container, what it holds.
    inside: Option<usize>,
    holds: Option<usize>,
    /// Contents whose model has been asked for (`show_contents`).
    shown: bool,
    /// Its model has a contents node to hang what it lets out on.
    hangs: bool,
}

impl Item {
    fn class(&self) -> ItemClass {
        self.ty.class
    }

    /// A safe rock, by the item's own subtype (the placement's, else the
    /// type's).
    fn is_safe_rock(&self) -> bool {
        let own = match self.params {
            PlacementParams::Obstacle { subtype, .. } if subtype >= 1 => i32::from(subtype),
            _ => self.ty.subtype,
        };
        self.class() == ItemClass::Obstacle && own == SAFE_ROCK
    }

    /// Starts `action` of the item's atree from its first frame. A
    /// restart takes the clip's loop flag from the action again.
    fn play(&mut self, action: usize) {
        self.action = action;
        self.frame = 0.0;
        self.done = false;
        self.first_loops = false;
    }

    /// Whether the current clip goes round (the game's clip flag, anim
    /// `+0x34` = item `+0xA4`): set from the action's own flag (`+0x24`)
    /// at each start, but the model build sets it once the first clip
    /// has started, so an item's first action goes round until the item
    /// moves to another — keys, scrolls and the icons turn for good
    /// though their `ACTIVE` doesn't loop. A trigger's update clears it
    /// every frame; an exit's sets it for actions 0, 1 and 3.
    fn loops(&self, own: bool) -> bool {
        match self.class() {
            ItemClass::Trigger => false,
            ItemClass::Exit => matches!(self.action, 0 | 1 | 3),
            _ => own || self.first_loops,
        }
    }

    /// Advances the current action by `dt` seconds at its own rate.
    fn advance(&mut self, dt: f32) {
        let Some(a) = self.atree.as_ref().and_then(|t| t.actions.get(self.action)) else {
            self.done = true;
            return;
        };
        let loops = self.loops(a.loops());
        // A looping action finishing a cycle counts as its end for whatever
        // waits on it.
        let wrapped = character::advance_clip(&mut self.frame, dt, a.frames, a.rate, loops);
        if wrapped || (!loops && self.frame >= character::clip_end(a.frames)) {
            self.done = true;
        }
    }

    fn action_count(&self) -> usize {
        self.atree.as_ref().map_or(0, |t| t.actions.len())
    }
}

/// An exit the hero is taking: fields left before the level changes, and
/// whether it's a secret one.
struct Leaving {
    to: String,
    fields: i32,
    secret: bool,
}

/// A placed sound item (class 13) that plays its sound about it: the
/// placement's name is the sound, `+0x30` how far it carries at full
/// volume, `+0x34` 0 (others pick the music, not done), `+0x38` flags.
struct Ambient {
    name: String,
    at: Vec3,
    reach: f32,
    playing: bool,
}

impl Ambient {
    /// From a sound placement: its name and reach, when it's an ambient one.
    fn of(name: &str, params: &[u8; 12], at: Vec3) -> Option<Self> {
        let reach = f32::from_le_bytes(params[0..4].try_into().ok()?);
        let zone = i16::from_le_bytes([params[4], params[5]]);
        (zone == 0 && !name.is_empty()).then(|| Self { name: name.to_ascii_uppercase(), at, reach, playing: false })
    }
}

/// A transport under way.
struct Transport {
    to: [f32; 3],
    fields: i32,
}

/// What the items keep of a hero between ticks: its feet at the end of the
/// last tick, the transport under way, and the cooldown until the next
/// transporter works (set on arrival, cleared by stepping off).
#[derive(Default)]
struct HeroTouch {
    last_feet: Option<[f32; 3]>,
    transport: Option<Transport>,
    transport_cooldown: i32,
    /// Fields it has stood in an exit (the player's `+0x254`).
    in_exit: f32,
}

/// The current level's items.
#[derive(Resource, Default)]
pub struct LevelItems {
    items: Vec<Item>,
    realm: usize,
    /// The level within its realm (0 the first).
    level: usize,
    doors: usize,
    /// By slot: what the items keep of each hero between ticks.
    heroes: [HeroTouch; MAX_PLAYERS],
    leaving: Option<Leaving>,
    /// An exit has sent the party off: the level takes no more (the level
    /// change can wait on the voices while a hero still stands in it).
    left: bool,
    /// The hero stood in an open exit this tick (its flame burns).
    in_exit: bool,
    flame: bool,
    /// The placed sound items' loops, and whether this is the secret
    /// realm's first level (where they're louder).
    ambient: Vec<Ambient>,
    secret_first: bool,
    /// The level's scroll texts (`SCROLLSA1`).
    scrolls: String,
    /// Statues walked into since the critters last looked (placements).
    woken: Vec<usize>,
    /// The types letting out contents can change to: the gold chest a
    /// silver chest holding gold becomes (the level's last container type
    /// of subtype `0x2F`), and the key ring more than one key comes as.
    gold_chest: Option<ItemType>,
    key_ring: Option<ItemType>,
    /// Model swaps waiting for `show_contents` (placement, model), and
    /// monsters let out of containers waiting for `breakables.rs`.
    swaps: Vec<(usize, &'static str)>,
    let_out: Vec<(ItemType, [f32; 3])>,
    /// Which folder each level id loads, for where exits go
    /// ([`crate::exits::LevelIds`]).
    order: LevelOrder,
    /// Gold items as the level was built: a secret level's coins.
    gold: usize,
}

/// Every hero in play goes out of the level at once, to `to` (the secret
/// realm's timer, `exits/secret_realm.rs`): as through a secret exit.
#[derive(Message, Clone, Debug)]
pub struct GoOut {
    pub to: String,
}

impl LevelItems {
    /// What the machines compare online (`online.rs`): every item's state,
    /// timers and where it is.
    pub fn sync_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.items.len(), self.in_exit, self.leaving.is_some()).hash(&mut h);
        for i in &self.items {
            // One that's gone is only gone: nothing reads the rest of it
            // (and how it went — taken there, freed here by a sync point —
            // leaves it otherwise as it stood).
            if i.gone {
                (i.placement, true).hash(&mut h);
                continue;
            }
            (i.placement, i.state, i.action, sync_bits(i.frame), i.timer, i.amount, i.delay, i.stage, i.hit_points).hash(&mut h);
            (i.leaving, i.gone, i.held, i.shape.centre.map(sync_bits)).hash(&mut h);
        }
        h.finish()
    }
}

impl LevelItems {
    /// Every item as the hash takes it, a line each (for the sync log,
    /// `online.rs`: two machines' lists show which item differs).
    pub fn sync_detail(&self) -> String {
        let line = |i: &Item| {
            let c = i.shape.centre.map(|x| format!("{:08x}", sync_bits(x))).join(" ");
            format!(
                "{:x} {} state {} action {} frame {} timer {} amount {} delay {} stage {} hp {} leaving {} gone {} held {} at {c}",
                i.placement, i.ty.name, i.state, i.action, i.frame, i.timer, i.amount, i.delay, i.stage, i.hit_points, i.leaving, i.gone, i.held
            )
        };
        self.items.iter().map(line).collect::<Vec<_>>().join("; ")
    }
}

/// What the level's other item code (`mechanics.rs`, `hazards.rs`,
/// `breakables.rs`) sees of one item.
pub struct ItemView<'a> {
    /// The placement it came from; released items get numbers from
    /// [`RELEASED_BASE`] on.
    pub placement: usize,
    pub ty: &'a ItemType,
    pub params: &'a PlacementParams,
    /// Its touch shape, where it stands (floor-dropped).
    pub shape: Shape,
    /// `+0xC4`.
    pub flags: u16,
    /// `+0xC8`: the action it has reached; `+0xCA`: the one playing.
    pub state: usize,
    pub action: usize,
    /// The playing action has finished (or come round, looping).
    pub done: bool,
    /// How many actions its atree has (0 without one).
    pub actions: usize,
    /// Neither picked up, opened for good nor freed.
    pub live: bool,
    /// Its armour now (`+0xCF`: −1 blows don't hurt it).
    pub armor: i8,
    /// A safe rock that's been made (standing or broken).
    pub rock: bool,
    /// A sleeping critter's statue.
    pub statue: bool,
    /// What it holds (containers).
    pub contents: Option<&'a ItemType>,
    /// Its model, while it has one.
    pub model: Option<Entity>,
    /// The node of the floor the level's drop put it on.
    pub floor_node: Option<usize>,
}

/// Placement numbers of items released at run time start here, clear of
/// the level's own. Each is numbered by what let it out ([`Released`]):
/// online every machine gives the same item the same number, whatever
/// order its game let them out in, so a sync point can tell which is
/// which (`resync.rs`).
pub const RELEASED_BASE: usize = 1 << 20;

/// What lets an item out at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Released {
    /// A container's contents (the container's placement).
    Contents(usize),
    /// The n-th item of a boss's loot.
    Loot(usize),
    /// What a dead critter leaves (the placement its statue stood at).
    Drop(usize),
}

impl Released {
    /// The released item's placement number.
    pub fn number(self) -> usize {
        match self {
            Released::Contents(p) => RELEASED_BASE + p % RELEASED_BASE,
            Released::Loot(n) => 2 * RELEASED_BASE + n % RELEASED_BASE,
            Released::Drop(p) => 3 * RELEASED_BASE + p % RELEASED_BASE,
        }
    }
}

impl LevelItems {
    fn find(&self, placement: usize) -> Option<&Item> {
        self.items.iter().find(|i| i.placement == placement)
    }

    fn find_mut(&mut self, placement: usize) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.placement == placement)
    }

    fn view_of(item: &Item) -> ItemView<'_> {
        ItemView {
            placement: item.placement,
            ty: &item.ty,
            params: &item.params,
            shape: item.shape,
            flags: item.flags,
            state: item.state,
            action: item.action,
            done: item.done,
            actions: item.action_count(),
            live: !item.gone && !item.leaving && !item.held && item.inside.is_none(),
            armor: item.armor,
            rock: item.is_safe_rock() && item.stage >= 0,
            statue: item.statue,
            contents: item.contents.as_ref(),
            floor_node: item.floor_node,
            model: item.model,
        }
    }

    pub fn view(&self, placement: usize) -> Option<ItemView<'_>> {
        self.find(placement).map(Self::view_of)
    }

    /// The level's gold items as it was built (the game's count of them,
    /// a secret level's coins).
    pub fn gold_items(&self) -> usize {
        self.gold
    }

    /// The heroes are going out of the level.
    pub fn leaving(&self) -> bool {
        self.leaving.is_some()
    }

    /// The level's items as the party leaves through secret exit `exit`
    /// (`docs/items.md`, "The secret realm"): the placements gone — picked
    /// up, broken, destroyed, chests opened, the exit itself — and the
    /// doors open. The game keeps each item's flags.
    fn kept(&self, exit: usize) -> (Vec<usize>, Vec<usize>) {
        let own = self.items.iter().filter(|i| i.placement < RELEASED_BASE);
        let opened_chest = |i: &Item| i.class() == ItemClass::Container && (i.state > 0 || i.flags & USED != 0);
        let gone = own.clone().filter(|i| i.gone || i.leaving || i.placement == exit || opened_chest(i)).map(|i| i.placement);
        let opened = own.filter(|i| !i.gone && i.class() == ItemClass::Door && i.flags & USED != 0).map(|i| i.placement);
        (gone.collect(), opened.collect())
    }

    /// Lays a kept level's items on the level as it's built: the gone ones
    /// go (and their models as they come, `attach_models`), the opened
    /// doors open again. Returns how many of each.
    fn restore(&mut self, gone: &[usize], opened: &[usize]) -> (usize, usize) {
        let mut n = (0, 0);
        for item in &mut self.items {
            if gone.contains(&item.placement) {
                item.gone = true;
                n.0 += 1;
            } else if opened.contains(&item.placement) && item.class() == ItemClass::Door {
                item.flags |= USED;
                n.1 += 1;
            }
        }
        n
    }

    /// The items riding a moving floor (placement, the floor's node), but
    /// those falling.
    pub fn riders(&self) -> Vec<(usize, usize)> {
        self.items
            .iter()
            .filter(|i| !i.gone && i.falling.is_none() && !(falls(i.ty.subtype) && i.class() == ItemClass::Obstacle && i.flags & USED != 0))
            .filter_map(|i| i.ride.map(|r| (i.placement, r.node)))
            .collect()
    }

    /// Puts a riding item where its floor's `pose` takes it: its touch
    /// shape (and a wall's triangles) follow. Its model, position and turn
    /// (row vectors) for the caller to place the model.
    pub fn ride(&mut self, placement: usize, pose: &NodePose) -> Option<(Option<Entity>, [f32; 3], [f32; 9])> {
        let i = self.find_mut(placement)?;
        let r = i.ride?;
        i.position = pose.apply(r.position);
        // World turn = rest turn · poseᵀ (row vectors).
        let m = &pose.rotation;
        i.rotation = std::array::from_fn(|k| {
            let (row, col) = (k / 3, k % 3);
            (0..3).map(|j| r.rotation[row * 3 + j] * m[col * 3 + j]).sum()
        });
        i.shape = Shape::of(&i.ty, i.position, i.rotation);
        if let Some(w) = i.wall.as_mut() {
            w.position = i.position;
            w.rotation = i.rotation;
        }
        Some((i.model, i.position, i.rotation))
    }

    /// Every item not freed yet.
    pub fn views(&self) -> impl Iterator<Item = ItemView<'_>> {
        self.items.iter().filter(|i| !i.gone).map(Self::view_of)
    }

    /// The items a hero can't walk through as things stand — the touch
    /// handler's blocking cases, whatever the camera shows — by placement
    /// (the level walker, `walker.rs`).
    pub(crate) fn in_way(&self) -> Vec<usize> {
        self.items.iter().filter(|i| blocks(i)).map(|i| i.placement).collect()
    }

    /// Whether item `placement` stops a hero of radius `r` and half height
    /// `h` stepping from `from` to `to`: the touch test, touching nothing.
    pub(crate) fn stops_step(&self, placement: usize, from: [f32; 3], to: [f32; 3], r: f32, h: f32) -> bool {
        self.find(placement).is_some_and(|i| {
            blocks(i)
                && match &i.wall {
                    Some(w) => wall_contact(w, from, to, r).is_some(),
                    None => contact(&i.shape, false, from, to, r, h).is_some(),
                }
        })
    }

    /// Where transporter `placement` sends a hero: its partner's centre.
    pub(crate) fn transporter_to(&self, placement: usize) -> Option<[f32; 3]> {
        let PlacementParams::Transporter { destination, .. } = self.find(placement)?.params else { return None };
        self.items
            .iter()
            .find(|j| !j.gone && matches!(j.params, PlacementParams::Transporter { id, .. } if id == destination))
            .map(|j| j.shape.centre)
    }

    /// The realm id (`REALM_LETTERS`) of the level.
    pub fn realm(&self) -> usize {
        self.realm
    }

    /// Starts action `action` of the item's atree (its model follows).
    pub fn play(&mut self, placement: usize, action: usize) {
        if let Some(i) = self.find_mut(placement) {
            i.play(action);
        }
    }

    /// Sets the state its animation has reached (`+0xC8`).
    pub fn set_state(&mut self, placement: usize, state: usize) {
        if let Some(i) = self.find_mut(placement) {
            i.state = state;
        }
    }

    /// Sets flag bits (`+0xC4`): [`USED`] starts an opened door, chest or
    /// broken barrel stepping through its actions.
    pub fn set_flags(&mut self, placement: usize, flags: u16) {
        if let Some(i) = self.find_mut(placement) {
            i.flags |= flags;
        }
    }

    /// Sets what taking a powerup gives (`+0xE0`): gold blown to junk,
    /// food spoiled by gas (`breakables.rs`).
    pub fn set_amount(&mut self, placement: usize, amount: i32) {
        if let Some(i) = self.find_mut(placement) {
            i.amount = amount;
        }
    }

    /// Lets go of the item's model, for a new one to take its place: the
    /// caller despawns it and spawns the new one with the item's placement
    /// number, which binds it to the item as the level's models are
    /// (`ContentModels::spawn`).
    pub fn take_model(&mut self, placement: usize) -> Option<Entity> {
        let i = self.find_mut(placement)?;
        i.atree = None;
        i.model.take()
    }

    /// A placed golem, gargoyle or general holds the nearest powerup whose
    /// centre is within [`HOLD_ACROSS`] across and [`HOLD_UP`] up or down
    /// of its spot (the game's level-load pass): hidden and out of reach
    /// till it's dropped. Returns its placement number.
    pub fn hold_nearest(&mut self, at: [f32; 3]) -> Option<usize> {
        let near = |i: &Item| {
            let c = i.shape.centre;
            let (dx, dz) = (c[0] - at[0], c[2] - at[2]);
            (dx * dx + dz * dz).sqrt()
        };
        let item = self
            .items
            .iter_mut()
            .filter(|i| i.class() == ItemClass::Powerup && !i.gone && !i.held && i.flags & HOLD_REFUSED == 0)
            .filter(|i| near(i) < HOLD_ACROSS && (i.shape.centre[1] - at[1]).abs() < HOLD_UP)
            .min_by(|a, b| near(a).total_cmp(&near(b)))?;
        item.held = true;
        info!("item {} {} held by the critter standing on it at {at:.2?}", item.placement, item.ty.name);
        Some(item.placement)
    }

    /// Stands the item at `position` (a thrown item in flight): its touch
    /// shape goes with it. Returns its model, for the caller to move.
    pub fn place(&mut self, placement: usize, position: [f32; 3]) -> Option<Entity> {
        let i = self.find_mut(placement)?;
        i.position = position;
        i.shape = Shape::of(&i.ty, position, rotation_matrix([0.0; 3]));
        i.model
    }

    /// Its critter died at `at`: the held item is let go there (and can be
    /// picked up after `delay` fields). Returns its model, for the caller
    /// to move there and show.
    pub fn drop_held(&mut self, placement: usize, at: [f32; 3], delay: i32) -> Option<Entity> {
        let i = self.find_mut(placement)?;
        info!("item {} {} dropped by its critter at {at:.2?} (takeable in {delay} fields)", i.placement, i.ty.name);
        i.held = false;
        i.delay = delay;
        i.position = at;
        i.shape = Shape::of(&i.ty, at, rotation_matrix([0.0; 3]));
        i.model
    }

    /// The placement stands as a critter's statue (`critters.rs`).
    pub fn mark_statue(&mut self, placement: usize) {
        if let Some(i) = self.find_mut(placement) {
            i.statue = true;
        }
    }

    /// The statues walked into since the last call.
    pub fn take_woken(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.woken)
    }

    /// The nearest safe rock a missile going from `from` to `to` (its
    /// radius `radius`, kind `kind`) runs into: how far along (0..1), and
    /// its placement. Standing rocks stop every missile but magic
    /// (`0x200`); a broken one (armour −1) only an explosive one (`0x400`)
    /// — the game's item filter for missiles.
    pub fn rock_in_way(&self, from: [f32; 3], to: [f32; 3], radius: f32, kind: u32) -> Option<(f32, usize)> {
        if kind & 0x200 != 0 {
            return None;
        }
        let (a, b) = (Vec3::from(from), Vec3::from(to));
        let steps = ((b - a).length() / (0.5 * radius.max(0.25))).ceil().clamp(1.0, 64.0) as usize;
        self.items
            .iter()
            .filter(|i| i.is_safe_rock() && i.stage >= 0 && !i.gone && (i.armor >= 0 || kind & 0x400 != 0))
            .filter_map(|i| {
                (0..=steps).map(|k| k as f32 / steps as f32).find(|&t| i.shape.touches(a.lerp(b, t).to_array(), radius)).map(|t| (t, i.placement))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
    }

    /// The nearest sleeping critter's statue a missile going from `from` to
    /// `to` (its radius `radius`) runs into: how far along (0..1), and its
    /// placement. Only a missile that doesn't pass most items (the
    /// monsters', flag `0x100`) is stopped: `pass_items` false.
    pub fn statue_in_way(&self, from: [f32; 3], to: [f32; 3], radius: f32, pass_items: bool) -> Option<(f32, usize)> {
        if pass_items {
            return None;
        }
        let (a, b) = (Vec3::from(from), Vec3::from(to));
        let steps = ((b - a).length() / (0.5 * radius.max(0.25))).ceil().clamp(1.0, 64.0) as usize;
        self.items
            .iter()
            .filter(|i| i.statue && !i.gone)
            .filter_map(|i| {
                (0..=steps).map(|k| k as f32 / steps as f32).find(|&t| i.shape.touches(a.lerp(b, t).to_array(), radius)).map(|t| (t, i.placement))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
    }

    /// A blow landed on a critter's statue (the game's item damage
    /// routine, the placed monster case): it wakes.
    pub fn strike_statue(&mut self, placement: usize) {
        if self.find(placement).is_some_and(|i| i.statue && !i.gone) {
            self.woken.push(placement);
        }
    }

    /// A blow of `damage` on a safe rock (the game's item damage routine):
    /// its armour comes off, leaving at least 1 (armour −1: nothing), and
    /// that comes off its hit points; then it's restaged — 0 hit points
    /// broken (0: walked over, no armour), up to its type's 1, up to twice
    /// 2, more 3. Returns the new stage when it changed.
    pub fn hit_rock(&mut self, placement: usize, damage: f32) -> Option<i16> {
        let i = self.find_mut(placement).filter(|i| i.is_safe_rock() && i.stage >= 0)?;
        if i.armor < 0 {
            return None;
        }
        let blow = (damage - f32::from(i.armor)).max(ROCK_LEAST_BLOW);
        i.hit_points = (i.hit_points - blow.round() as i16).max(0);
        let per = i.ty.hit_points;
        let stage = match i.hit_points {
            0 => 0,
            hp if hp <= per => 1,
            hp if hp <= per.saturating_mul(2) => 2,
            _ => 3,
        };
        if stage == i.stage {
            return None;
        }
        i.stage = stage;
        if stage == 0 {
            i.armor = -1;
        }
        Some(stage)
    }

    /// Generator `placement` is broken to strength 0: its wreck stays, and
    /// is walked through from now on.
    pub fn spend_generator(&mut self, placement: usize) {
        if let Some(i) = self.find_mut(placement) {
            i.spent = true;
        }
    }

    /// Frees the item at once, model and all (the game's `+0xC4 = 0xFFFF`),
    /// and what it holds hanging in it.
    pub fn free(&mut self, placement: usize, commands: &mut Commands) {
        let Some(i) = self.find_mut(placement) else { return };
        i.gone = true;
        if let Some(m) = i.model.take() {
            commands.entity(m).try_despawn();
        }
        if let Some(held) = i.holds.take() {
            self.free(held, commands);
        }
    }

    /// A boss that makes the level's safe rocks (the yeti's boulders)
    /// starts without them: each is hidden and walked through until it's
    /// made (`docs/critters.md`, "Safe rocks"). Returns how many.
    pub fn hide_safe_rocks(&mut self) -> usize {
        let mut n = 0;
        for item in self.items.iter_mut().filter(|i| i.is_safe_rock()) {
            item.stage = -1;
            n += 1;
        }
        n
    }

    /// The level's safe rocks, in order: placement, centre, and whether it
    /// stands (hit points and a stage above 0).
    pub fn safe_rocks(&self) -> Vec<(usize, [f32; 3], bool)> {
        self.items
            .iter()
            .filter(|i| i.is_safe_rock() && !i.gone)
            .map(|i| (i.placement, i.shape.centre, i.stage > 0 && i.hit_points > 0))
            .collect()
    }

    /// A rock the boss threw down lands (docs/critters.md "Safe rocks"):
    /// shown, stage 3, three times its type's hit points, its type's armour.
    /// Returns its type's name, for its model.
    pub fn make_rock(&mut self, placement: usize) -> Option<String> {
        let i = self.find_mut(placement).filter(|i| i.is_safe_rock())?;
        i.stage = 3;
        i.hit_points = i.ty.hit_points.saturating_mul(3);
        i.armor = i.ty.armor;
        Some(i.ty.name.clone())
    }

    /// A new item of type `ty` standing at `position` (turned by the
    /// placement-style `rotation`), the way the game releases a container's
    /// contents: `amount` overrides the type's (keys take the container's
    /// count), and it can't be picked up for `delay` fields. Returns its
    /// placement number ([`Released::number`]); its model, if one was
    /// built for the level, is spawned by the caller with it
    /// ([`ContentModels::spawn`]). `None`: it's out already (online, a
    /// sync point brought it from a machine that let it out first).
    pub fn release(
        &mut self,
        from: Released,
        ty: ItemType,
        position: [f32; 3],
        rotation: [f32; 9],
        amount: Option<i32>,
        delay: i32,
    ) -> Option<usize> {
        self.release_as(from.number(), ty, position, rotation, amount, delay)
    }

    /// [`Self::release`], by the item's number.
    fn release_as(
        &mut self,
        placement: usize,
        ty: ItemType,
        position: [f32; 3],
        rotation: [f32; 9],
        amount: Option<i32>,
        delay: i32,
    ) -> Option<usize> {
        let (hit_points_of_type, armor_of_type) = (ty.hit_points, ty.armor);
        if self.find(placement).is_some() {
            return None;
        }
        let params = match ty.class {
            ItemClass::Powerup => PlacementParams::Powerup { count: amount.unwrap_or(ty.amount as i32) as i16 },
            _ => PlacementParams::None,
        };
        // Tracking pickups let out where a hero can't reach them (Mark's
        // banana inside a grave): every item let out at run time, and the
        // nearest generator or placed monster, which block the hero.
        if ty.class == ItemClass::Powerup {
            let near = self
                .items
                .iter()
                .filter(|i| !i.gone && matches!(i.class(), ItemClass::Generator | ItemClass::EnemyInfo))
                .map(|i| {
                    let (dx, dz) = (i.position[0] - position[0], i.position[2] - position[2]);
                    ((dx * dx + dz * dz).sqrt(), i.placement, i.ty.name.as_str())
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let near = near.map_or(String::from("none"), |(d, n, name)| format!("{name} {n} {d:.2} away"));
            info!("item let out: {} as {placement} at {position:.2?}; nearest blocker {near}", ty.name);
        }
        self.items.push(Item {
            placement,
            shape: Shape::of(&ty, position, rotation),
            amount: amount.unwrap_or(ty.amount as i32),
            flags: ty.flags,
            ty,
            params,
            state: 0,
            action: 0,
            frame: 0.0,
            done: false,
            timer: 0,
            delay,
            stage: 1,
            hit_points: hit_points_of_type,
            armor: armor_of_type,
            leaving: false,
            gone: false,
            held: false,
            statue: false,
            spent: false,
            atree: None,
            model: None,
            contents: None,
            wall: None,
            position,
            rotation,
            falling: None,
            floor_node: None,
            ride: None,
            first_loops: true,
            inside: None,
            holds: None,
            shown: false,
            hangs: false,
        });
        Some(placement)
    }

    /// [`Self::release`] for the tests: one more item, whatever let it out.
    #[cfg(test)]
    fn add(&mut self, ty: ItemType, position: [f32; 3], rotation: [f32; 9], amount: Option<i32>, delay: i32) -> usize {
        let from = Released::Loot(self.items.len());
        self.release(from, ty, position, rotation, amount, delay).expect("a number of its own")
    }

    /// The monsters let out of containers since the last call: their type
    /// and where (the container's centre), for `breakables.rs` to make.
    pub fn take_let_out(&mut self) -> Vec<(ItemType, [f32; 3])> {
        std::mem::take(&mut self.let_out)
    }

    /// What container `i` holds comes out, as the game lets it out when a
    /// key opens a chest (`docs/items.md`, "Containers"). A silver chest
    /// holding gold becomes the level's gold chest (its model the realm's
    /// `CHESTSG`) and a gold chest keeps the gold, both taken by walking
    /// into the open chest; more than one key comes as the key ring. A
    /// powerup hangs on the chest's contents node (its model's `NULL1`)
    /// till it's taken; one without a model to hang on is let out where
    /// the chest stands, as a barrel's is; a monster is let out there too.
    fn release_contents(&mut self, i: usize) {
        let Some(ty) = self.items[i].contents.clone() else { return };
        let chest = &self.items[i];
        let (subtype, placement, centre) = (chest.ty.subtype, chest.placement, chest.shape.centre);
        let count = match chest.params {
            PlacementParams::Container { param, .. } => i32::from(param),
            _ => 0,
        };
        let hangs = chest.hangs;
        let (position, rotation) = (chest.position, chest.rotation);
        let powerup = ty.class == ItemClass::Powerup;
        if subtype == SILVER_CHEST && powerup && ty.subtype == GOLD {
            let gold = self.gold_chest.clone();
            let chest = &mut self.items[i];
            if let Some(t) = gold {
                chest.ty = t;
            }
            chest.amount = i32::from(ty.amount);
            self.swaps.push((placement, crate::population::SILVER_GOLD_CHEST));
            return;
        }
        if subtype == GOLD_CHEST {
            self.items[i].amount = i32::from(ty.amount);
            return;
        }
        if ty.class == ItemClass::EnemyInfo {
            self.let_out.push((ty, centre));
            return;
        }
        let ty = match &self.key_ring {
            Some(ring) if powerup && ty.subtype == KEY && count > 1 => ring.clone(),
            _ => ty,
        };
        // Keys come as many as the container says (at least one), a
        // scroll as its number.
        let amount = match ty.subtype {
            KEY if powerup => Some(count.max(1)),
            SCROLL if powerup => Some(count),
            _ => None,
        };
        debug!("container {placement} lets out {} (subtype {}), count {count}, amount {amount:?}", ty.name, ty.subtype);
        let delay = if powerup { CONTENTS_DELAY } else { 0 };
        let from = Released::Contents(placement);
        if powerup && hangs {
            if let Some(new) = self.release(from, ty, centre, rotation_matrix([0.0; 3]), amount, delay) {
                if let Some(item) = self.find_mut(new) {
                    item.inside = Some(placement);
                }
                if let Some(chest) = self.find_mut(placement) {
                    chest.holds = Some(new);
                }
            }
        } else {
            self.release(from, ty, position, rotation, amount, delay);
        }
    }
}

/// Plays an item's atree actions on its model.
#[derive(Component)]
struct ItemPose {
    action: usize,
    frame: f32,
    tracks: Option<(usize, Vec<Option<Track>>)>,
    /// Each flipbook node's frame on show: (action, frame of its run; none
    /// hidden).
    shown: Vec<(usize, Option<usize>)>,
    /// The texture its actions last put in place of one of its own (the
    /// game keeps one per object), and its copies of the materials drawing
    /// that texture, by part.
    texture: Option<(u16, AssetId<Image>)>,
    copies: HashMap<Entity, Handle<LevelMaterial>>,
}

pub(crate) fn build_items(
    mut items: ResMut<LevelItems>,
    population: Res<LevelPopulation>,
    ground: Option<Res<LevelGround>>,
    nodes: Option<Res<LevelNodes>>,
    party: Res<Party>,
    ids: Option<Res<crate::exits::LevelIds>>,
    back: Option<Res<SecretReturn>>,
) {
    let pop = &population.population;
    // The items are dropped with the movers at their off heights (the
    // game runs the mover update once first), and those landing on a
    // moving node's floor (flag 0x1000) ride it.
    let starts = nodes.as_ref().map(|n| crate::mechanics::start_poses(pop, n)).unwrap_or_default();
    let dropping = ground.as_ref().map(|g| {
        let mut c = (*g.0).clone();
        for (&node, &pose) in &starts {
            c.set_pose(node, pose);
        }
        c
    });
    let realm = population
        .level
        .strip_prefix("level")
        .and_then(|s| s.chars().next())
        .and_then(|c| REALM_LETTERS.iter().find(|(l, _)| l.eq_ignore_ascii_case(&c)))
        .map_or(0, |(_, id)| *id as usize);
    let mut out = Vec::new();
    let mut ambient = Vec::new();
    for (index, placement) in pop.placements.iter().enumerate() {
        // The placements for the players in the game; the rest are hidden
        // and never touched.
        if !placement.active_for(population.players) {
            continue;
        }
        let ty = pop.resolved_type(placement).clone();
        // The tower's gems aren't placed once the town has opened.
        if ty.class == ItemClass::Powerup
            && ty.subtype == GEM
            && realm == quest::TOWER as usize
            && party.any(|s| s.quest.crystals_open(1))
        {
            continue;
        }
        // An obelisk is never made (the game frees it as it's built).
        if ty.class == ItemClass::Powerup && ty.subtype == OBELISK {
            continue;
        }
        let rotation = rotation_matrix(placement.rotation);
        let mut position = placement.position;
        // Every item is dropped onto the floor below it (4 above to 10
        // below, radius 1) and lifted 0.1 — left where it is, 0.1 up, with
        // none — unless its type keeps its height.
        let mut floor_node = None;
        let mut ride = None;
        if !ty.keeps_height() {
            match dropping.as_ref().and_then(|c| c.floor_probe(position, 4.0, -10.0, 1.0, 0).map(|h| (h, c))) {
                Some((hit, c)) => {
                    position[1] = hit.point[1] + 0.1;
                    floor_node = Some(hit.node);
                    if c.nodes[hit.node].flags & gdl_formats::collision::node_flags::MOVES != 0 {
                        let at = starts.get(&hit.node).copied().unwrap_or(NodePose::REST);
                        let m = &at.rotation;
                        ride = Some(Ride {
                            node: hit.node,
                            position: at.inverse_apply(position),
                            // Rest turn = world turn · pose (row vectors).
                            rotation: std::array::from_fn(|k| {
                                let (row, col) = (k / 3, k % 3);
                                (0..3).map(|j| rotation[row * 3 + j] * m[j * 3 + col]).sum()
                            }),
                        });
                    }
                }
                None => position[1] += 0.1,
            }
        }
        let mut flags = ty.flags;
        if placement.flags & 1 != 0 {
            flags |= ALWAYS_ACTIVE;
        }
        let params = placement.params(ty.class);
        let contents = match params {
            PlacementParams::Container { contents: Some(c), .. } if c < pop.item_types.len() => {
                Some(pop.resolve(c).clone())
            }
            _ => None,
        };
        let mut amount = ty.amount as i32;
        let stage = match params {
            PlacementParams::Obstacle { count, .. } => count,
            _ => 1,
        };
        let rock = matches!(params, PlacementParams::Obstacle { subtype, .. } if (if subtype >= 1 { i32::from(subtype) } else { ty.subtype }) == SAFE_ROCK);
        let hit_points = if rock { ty.hit_points.saturating_mul(stage.max(0)) } else { ty.hit_points };
        let armor = if rock && stage == 0 { -1 } else { ty.armor };
        match (ty.class, &params) {
            (ItemClass::Exit, _) => {
                flags = (flags & !USED) | ALWAYS_ACTIVE;
                // An exit the quest hasn't opened is shut (`quest.rs`) — in
                // the tower only: the game switches exits off as the tower
                // loads, and a realm level's own exits are always open.
                if realm == quest::TOWER as usize
                    && let PlacementParams::Exit { destination: Some(code) } = &params
                    && let Some((to_realm, to_level)) = exit_destination(code)
                    && !party.any(|s| s.exit_open(to_realm, to_level))
                {
                    flags |= CLOSED;
                }
            }
            // Keys come as many as the placement says (at least one; the
            // game shows several as the key ring).
            (ItemClass::Powerup, PlacementParams::Powerup { count }) if ty.subtype == 2 => {
                amount = (*count as i32).max(1)
            }
            // A scroll's is the page of the level's scroll texts it shows,
            // numbered from 1.
            (ItemClass::Powerup, PlacementParams::Powerup { count }) if ty.subtype == SCROLL => amount = *count as i32,
            // A sound item has no model: it stays where it's placed.
            (ItemClass::Sound, _) => {
                ambient.extend(Ambient::of(&placement.name, &placement.params, Vec3::from(placement.position)));
            }
            _ => {}
        }
        let shape = Shape::of(&ty, position, rotation);
        let wall = (shape.kind == 4)
            .then(|| ground.as_ref().and_then(|g| Wall::of(&g.0, placement.links, position, rotation)))
            .flatten();
        out.push(Item {
            placement: index,
            shape,
            ty,
            params,
            flags,
            state: 0,
            action: 0,
            frame: 0.0,
            done: false,
            timer: 0,
            amount,
            delay: 0,
            stage,
            hit_points,
            armor,
            leaving: false,
            gone: false,
            held: false,
            statue: false,
            spent: false,
            atree: None,
            model: None,
            contents,
            wall,
            position,
            rotation,
            falling: None,
            floor_node,
            ride,
            // The build starts action 0; one made used starts action 1
            // instead (unless its type steps actions, flag 4), a restart.
            first_loops: flags & USED == 0 || flags & 4 != 0,
            inside: None,
            holds: None,
            shown: false,
            hangs: false,
        });
    }
    let doors = out.iter().filter(|i| i.class() == ItemClass::Door).count();
    let shut = out.iter().filter(|i| i.flags & CLOSED != 0).count();
    info!("{}: {} items in play ({doors} doors, {shut} exits shut)", population.level, out.len());
    let scrolls = format!("SCROLLS{}", population.level.strip_prefix("level").unwrap_or_default().to_ascii_uppercase());
    if !ambient.is_empty() {
        info!("{} ambient sounds: {:?}", ambient.len(), ambient.iter().map(|a| a.name.as_str()).collect::<Vec<_>>());
    }
    // The secret realm's first level record is levelS1.
    let secret_first = population.level.eq_ignore_ascii_case(SECRET_FIRST_LEVEL);
    // The level's index in its realm: its WAD record's (`exits.rs`).
    let order = ids.map(|ids| ids.0.clone()).unwrap_or_default();
    let level = order.id(&population.level).map_or(0, |(_, index)| index as usize);
    let gold_chest = pop.item_types.iter().rev().find(|t| t.class == ItemClass::Container && t.subtype == GOLD_CHEST).cloned();
    let key_ring = pop
        .item_types
        .iter()
        .find(|t| t.name == KEY_RING && t.class == ItemClass::Powerup && t.subtype == KEY)
        .cloned();
    let gold = out.iter().filter(|i| i.class() == ItemClass::Powerup && i.ty.subtype == GOLD).count();
    *items = LevelItems { items: out, realm, level, doors, scrolls, ambient, secret_first, gold_chest, key_ring, order, gold, ..default() };
    // Back from the secret realm: the level as the party left it.
    if let Some(kept) = back.as_deref().and_then(|b| b.restoring(&population.level)) {
        let (gone, opened) = items.restore(&kept.gone, &kept.opened);
        info!("{}: as it was left, {gone} items gone and {opened} doors open", population.level);
    }
}

/// An exit's destination code (`g1`) as a realm id and level (0 the
/// first).
pub fn exit_destination(code: &str) -> Option<(u32, u32)> {
    let mut chars = code.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let digit = chars.next()?.to_digit(10)?;
    let realm = REALM_LETTERS.iter().find(|(l, _)| *l == letter)?.1;
    Some((realm, digit.checked_sub(1)?))
}

/// A model just spawned for an item: its placement, rig, where it stands,
/// and whether it's a shut exit's `EXIT_OFF`.
type NewModel<'a> = (Entity, &'a PlacementIndex, Option<&'a ItemRig>, &'a Transform, Has<ShutExitModel>);

/// Links newly spawned models to their items (and removes the models of
/// items not in a one-player game, and of those gone before the level
/// was left for the secret realm).
fn attach_models(
    mut commands: Commands,
    mut items: ResMut<LevelItems>,
    contents: Option<Res<ContentModels>>,
    models: Query<NewModel, Added<PlacementIndex>>,
) {
    for (entity, &PlacementIndex(placement), rig, transform, shut_model) in &models {
        match items.items.iter_mut().find(|i| i.placement == placement) {
            Some(item) if item.gone => commands.entity(entity).despawn(),
            // A shut exit shows `EXIT_OFF` in its place, as the game swaps
            // the model.
            Some(item) if item.flags & CLOSED != 0 && !shut_model => {
                commands.entity(entity).despawn();
                item.model = None;
                if let Some(off) = contents.as_ref().and_then(|c| c.spawn(EXIT_OFF, *transform, placement, &mut commands)) {
                    commands.entity(off).insert(ShutExitModel);
                }
            }
            Some(item) => {
                item.model = Some(entity);
                item.atree = rig.map(|r| r.atree.clone());
                item.hangs = rig.is_some_and(|r| r.atree.node_index(crate::population::CONTENTS_NODE).is_some());
                // Where the item's drop put it (with the movers at their
                // off heights); contents hang at their chest's node.
                let place = match item.inside {
                    Some(_) => Transform::from_scale(transform.scale),
                    None => Transform {
                        translation: Vec3::from(item.position),
                        rotation: Quat::from_mat3(&Mat3::from_cols_array(&item.rotation)),
                        scale: transform.scale,
                    },
                };
                commands.entity(entity).insert(place);
                let shown = vec![(0, Some(0)); rig.map_or(0, |r| r.flipbooks.len())];
                let pose = ItemPose { action: 0, frame: 0.0, tracks: None, shown, texture: None, copies: HashMap::new() };
                commands.entity(entity).insert(pose);
            }
            None => commands.entity(entity).despawn(),
        }
    }
}

/// One of an item model's particle systems: the item, the node it sprays
/// from and its direction in that node's frame.
#[derive(Component)]
struct ItemEmitter {
    placement: usize,
    bone: Entity,
    direction: Vec3,
    /// For the log: on last frame, and the most particles and the highest
    /// reach this burst.
    was_on: bool,
    most: usize,
    peak: f32,
}

/// Gives each new item model its atree's particle systems (a fire spout's
/// flame), off until [`drive_item_emitters`] turns them on.
fn attach_item_emitters(
    mut commands: Commands,
    rigs: Query<(&PlacementIndex, &ItemRig), Added<ItemRig>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for (&PlacementIndex(placement), rig) in &rigs {
        for (k, (node, params, material, direction)) in rig.particles.iter().enumerate() {
            let Some(&bone) = rig.bones.get(*node) else { continue };
            let seed = (placement as u32).wrapping_mul(31).wrapping_add(k as u32);
            let e = crate::particles::spawn_item_emitter(params.clone(), material.clone(), seed, &mut commands, &mut meshes);
            commands.entity(e).insert(ItemEmitter { placement, bone, direction: *direction, was_on: false, most: 0, peak: 0.0 });
            debug!("item {placement}: particle system on node {node}");
        }
    }
}

/// Moves each item particle system with its node and switches it with its
/// item: a damage tile's flame runs while the tile is out of its `OFF`
/// action (`ONA`, `ON`, `ONB`) — a stand-in: which actions the game's
/// system sprays in isn't traced (docs/missing-objects.md); other items'
/// systems stay off until each is checked against the original. A system
/// whose model is gone goes too.
fn drive_item_emitters(
    mut commands: Commands,
    items: Res<LevelItems>,
    bones: Query<&GlobalTransform>,
    mut emitters: Query<(Entity, &mut ItemEmitter, &mut crate::particles::Emitter)>,
) {
    for (entity, mut item_emitter, mut emitter) in &mut emitters {
        let Ok(bone) = bones.get(item_emitter.bone) else {
            commands.entity(entity).try_despawn();
            continue;
        };
        let view = items.view(item_emitter.placement);
        let out = view.as_ref().is_some_and(|v| v.live && v.ty.class == ItemClass::DamageTile && v.state != 0);
        let direction = bone.rotation() * item_emitter.direction;
        emitter.follow(bone.translation(), direction, out);
        // The log: each burst's start (where and which way) and, as it
        // ends, how many particles were out at most and how high they got.
        let (count, top) = emitter.reach();
        if out && !item_emitter.was_on {
            let p = emitter.params();
            debug!(
                "item {} flame on at {:.2} along {:.2}: speed {} life {:?} rise {} spread {:.3} rates {:?} sizes {:?} additive {}",
                item_emitter.placement, bone.translation(), direction, p.speed, p.life, p.rise, p.spread, p.rates, p.sizes, p.additive
            );
            item_emitter.most = 0;
            item_emitter.peak = 0.0;
        }
        if out && count > item_emitter.most && count >= 60 {
            let h = emitter.heights();
            let q = |f: f32| h[((h.len() - 1) as f32 * f) as usize];
            debug!(
                "item {} flame column: {} particles, heights min {:.2} q1 {:.2} median {:.2} q3 {:.2} max {:.2}",
                item_emitter.placement, h.len(), q(0.0), q(0.25), q(0.5), q(0.75), q(1.0)
            );
        }
        item_emitter.most = item_emitter.most.max(count);
        item_emitter.peak = item_emitter.peak.max(top);
        if !out && item_emitter.was_on {
            debug!("item {} flame off: at most {} particles, {:.2} high", item_emitter.placement, item_emitter.most, item_emitter.peak);
        }
        item_emitter.was_on = out;
    }
}

/// The model of a shut exit.
pub const EXIT_OFF: &str = "EXIT_OFF";

/// Marks the `EXIT_OFF` model standing in for a shut exit's own.
#[derive(Component)]
struct ShutExitModel;

/// Poses every animated item model at its item's action and frame: its
/// bones, the frame each flipbook node shows (a barrel breaking), and the
/// texture its action puts on it.
fn pose_items(
    mut commands: Commands,
    items: Res<LevelItems>,
    mut models: Query<(&ItemRig, &mut ItemPose)>,
    mut bones: Query<&mut Transform>,
    mut drawn: Query<&mut MeshMaterial3d<LevelMaterial>>,
    mut materials: ResMut<Assets<LevelMaterial>>,
) {
    for item in &items.items {
        let Some((rig, mut pose)) = item.model.and_then(|m| models.get_mut(m).ok()) else { continue };
        pose.action = item.action;
        pose.frame = item.frame;
        if let Some((binding, image)) = action_texture(item, rig)
            && pose.texture != Some((binding, image.id()))
        {
            pose.texture = Some((binding, image.id()));
            let pose = &mut *pose;
            for (part, b, shared) in &rig.texmod_parts {
                let Ok(mut material) = drawn.get_mut(*part) else { continue };
                // Another of its textures is replaced now: this one is the
                // bank's again.
                if *b != binding {
                    material.0 = shared.clone();
                    continue;
                }
                let copy = match pose.copies.get(part) {
                    Some(copy) => copy.clone(),
                    None => {
                        let Some(own) = materials.get(shared).cloned() else { continue };
                        let copy = materials.add(own);
                        pose.copies.insert(*part, copy.clone());
                        copy
                    }
                };
                if let Some(m) = materials.get_mut(&copy) {
                    m.diffuse = Some(image.clone());
                }
                material.0 = copy;
            }
        }
        for (k, (holder, node, frames, facing)) in rig.flipbooks.iter().enumerate() {
            let Some(list) = frames.get(pose.action) else { continue };
            let start = rig.atree.flipbook_entry(*node, pose.action).map_or(0, |e| e.param);
            let playing = rig.atree.actions.get(pose.action);
            let frame = playing.and_then(|a| character::flipbook_frame(a, pose.frame, start, list.len()));
            let now = (pose.action, frame);
            if pose.shown.get(k) == Some(&now) {
                continue;
            }
            if let Some(s) = pose.shown.get_mut(k) {
                *s = now;
            }
            debug!(
                "item {} flipbook {}: action {} frame {frame:?} ({} parts)",
                item.placement,
                rig.atree.nodes[*node].name,
                pose.action,
                frame.and_then(|f| list.get(f)).map_or(0, Vec::len)
            );
            commands.entity(*holder).despawn_related::<Children>();
            for p in frame.and_then(|f| list.get(f)).into_iter().flatten() {
                let e = commands.spawn((Mesh3d(p.mesh.clone()), MeshMaterial3d(p.material.clone()), ChildOf(*holder))).id();
                if let Some(b) = facing {
                    commands.entity(e).insert((*b, Transform::default()));
                }
            }
        }
        if pose.tracks.as_ref().is_none_or(|(a, _)| *a != pose.action) {
            let tracks = (0..rig.atree.nodes.len())
                .map(|n| rig.atree.clip_bone(n).and_then(|b| rig.atree.track(b, pose.action).ok().flatten()))
                .collect();
            pose.tracks = Some((pose.action, tracks));
        }
        let Some((_, tracks)) = &pose.tracks else { continue };
        for (n, &bone) in rig.bones.iter().enumerate() {
            let (Some(Some(track)), Ok(mut t)) = (tracks.get(n), bones.get_mut(bone)) else { continue };
            let p = track.sample(pose.frame);
            let m = Mat4::from_cols_array(&pose_matrix(p.rotation, track.flags));
            *t = Transform {
                translation: Vec3::from(rig.atree.nodes[n].offset) + Vec3::from(p.translation),
                rotation: Quat::from_mat4(&m),
                scale: Vec3::from(p.scale),
            };
        }
    }
}

/// The texture an item's action puts on its model: each of the action's
/// modifiers in turn sets the object's one replaced texture to its
/// flipbook's frame at the action's frame (rounded; counted from the end
/// when the action runs backwards; wrapped round a looping action), so the
/// last one listed wins (`docs/rendering.md`, "Texture animation"). None
/// when the action runs none: the last one stays.
fn action_texture(item: &Item, rig: &ItemRig) -> Option<(u16, Handle<Image>)> {
    let list = rig.texmods.as_ref()?.actions.get(item.action)?;
    let action = rig.atree.actions.get(item.action)?;
    let mut f = (item.frame + 0.5) as i32;
    if action.backwards() {
        f = i32::from(action.frames) - f - 1;
    }
    let mut shown = None;
    for (m, frames) in list {
        let length = i32::from(m.count) * m.period as i32;
        if length < f && action.params[0] != 0 && length > 1 {
            f %= length;
        }
        if let TexModKind::Frames(_) = m.kind
            && let Some(Some(image)) = frames.get(m.action_frame(f) as usize)
        {
            shown = Some((m.binding, image.clone()));
        }
    }
    shown
}

/// A safe rock not made yet (stage −1) and an item a critter holds aren't
/// drawn: their parts are hidden (the model itself follows the population
/// view).
fn show_rocks(items: Res<LevelItems>, children: Query<&Children>, mut parts: Query<&mut Visibility>) {
    for item in items.items.iter().filter(|i| i.is_safe_rock() || i.class() == ItemClass::Powerup) {
        let Some(model) = item.model else { continue };
        let hidden = item.held || item.is_safe_rock() && item.stage < 0;
        let want = if hidden { Visibility::Hidden } else { Visibility::Inherited };
        for part in children.iter_descendants(model) {
            if let Ok(mut v) = parts.get_mut(part)
                && *v != want
            {
                *v = want;
            }
        }
    }
}

/// What touching an item did to the hero.
enum Touch {
    /// Nothing more (or the item is walked through).
    Pass,
    /// The item blocks the hero.
    Block,
    /// The hero stands in an exit or on a transporter.
    Stand,
}

/// Sounds and hints a tick raises, sent when it ends.
struct Out<'a> {
    sounds: Vec<PlaySoundAt>,
    /// The hero's own lines, for the heroes' voice queue.
    voices: Vec<String>,
    /// Poison the hero has eaten, dealt as blows once the items are done.
    poison: Vec<f32>,
    hints: Vec<Hint>,
    messages: Vec<ShowMessage>,
    /// The sparkle a pickup gives off (placed at the item by its caller),
    /// and those placed.
    sparkle: Option<&'static str>,
    effects: Vec<(&'static str, [f32; 3])>,
    /// Statues walked into (placements).
    woken: Vec<usize>,
    /// The plates the pickups show over the panel (`pickup_notices.rs`).
    notices: Vec<PickupNotice>,
    seen: &'a Hints,
    /// Whose touches these are (their hints).
    slot: usize,
    /// The level's scroll texts.
    scrolls: String,
    /// Game seconds.
    now: f32,
    /// The level's realm id.
    realm: usize,
    /// Coins taken (gold in the secret realm), and a secret exit taken
    /// with the level as it's left (`exits/secret_realm.rs`).
    coins: u32,
    secret_exit: Option<SecretExitTaken>,
    /// Pickups every hero in play gets with the one who took them
    /// (subtype, amount): runestones, gems and gargoyle pieces
    /// (`docs/items.md`, "Shared pickups").
    shared: Vec<(i32, i32)>,
}

impl Out<'_> {
    /// A pickup's sound: centred, at the call's own volume.
    fn sound(&mut self, name: &str) {
        self.sound_as(name, CALL_VOLUME);
    }

    /// Centred, at `volume`.
    fn sound_as(&mut self, name: &str, volume: u8) {
        if !name.is_empty() {
            self.sounds.push(PlaySoundAt::centred(name, volume));
        }
    }

    /// Faded and panned at `at`, at the call's own volume (the chests',
    /// doors' and transporters').
    fn sound_at(&mut self, name: &str, at: [f32; 3]) {
        if !name.is_empty() {
            self.sounds.push(PlaySoundAt::faded(name, Vec3::from(at), CALL_VOLUME));
        }
    }

    /// A line of the hero's, queued in the heroes' voice queue.
    fn voice(&mut self, name: &str) {
        if !name.is_empty() {
            self.voices.push(name.into());
        }
    }

    fn hint(&mut self, hint: Hint) {
        self.hints.push(hint);
    }

    /// The pickup sparkle (`POWERUPS`) for the item just taken.
    fn sparkle(&mut self, name: &'static str) {
        self.sparkle = Some(name);
    }

    /// Places the pending sparkle at `at`.
    fn sparkle_at(&mut self, at: [f32; 3]) {
        if let Some(name) = self.sparkle.take() {
            self.effects.push((name, at));
        }
    }

    fn message(&mut self, group: &str, index: usize, voice: Option<&'static str>) {
        self.messages.push(ShowMessage { voice, ..ShowMessage::new(group, index) });
    }

    /// The plate for a pickup: its subtype and the game's value for it.
    fn notice(&mut self, subtype: i32, value: i32) {
        self.notices.push(PickupNotice { slot: 0, subtype, value });
    }
}

#[allow(clippy::too_many_arguments)]
fn tick(
    time: Res<Time>,
    mut items: ResMut<LevelItems>,
    mut party: ResMut<Party>,
    ground: Option<Res<LevelGround>>,
    mut players: Query<&mut Player>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::camera::FlyCamera>>,
    mut commands: Commands,
    (mut sounds, mut loops): (MessageWriter<PlaySoundAt>, MessageWriter<LoopSoundAt>),
    mut voices: MessageWriter<QueueHeroLine>,
    (mut hints, mut messages): (MessageWriter<ShowHint>, MessageWriter<ShowMessage>),
    seen: Res<Hints>,
    mut change: MessageWriter<ChangeLevelTo>,
    mut effects: MessageWriter<EffectAt>,
    (mut hurt, mut notices): (MessageWriter<HurtHero>, MessageWriter<PickupNotice>),
    (stop, camera, lock): (Res<TimeStop>, Option<Res<crate::play_camera::PlayCamera>>, Res<crate::online::Lockstep>),
    (mut go_out, mut coins, mut secret): (MessageReader<GoOut>, MessageWriter<CoinTaken>, MessageWriter<SecretExitTaken>),
) {
    // Eye-level presentation must not make a key at the hero's feet,
    // a door behind them, or a transporter inactive. Keep the original
    // gameplay bounds; equipment cameras never participate in touch tests.
    let personal = players.iter().any(|p| p.look.on);
    let views = (lock.on || personal).then(|| crate::monsters::game_view(camera.as_deref()));
    let drawn = cameras.iter().find(|(c, _)| c.is_active).map(|(c, t)| (c.clone(), *t));
    let cameras = Seen { camera: drawn, views };
    let dt = time.delta_secs();
    let items = &mut *items;
    let now = time.elapsed_secs();
    update_items(items, dt, &mut commands);
    // Going out: the level changes once the heroes' fields are up.
    let mut leaving = step_leaving(items, &mut change);
    // Out of time (`exits/secret_realm.rs`): every hero goes out at once,
    // as through a secret exit, touching nothing more.
    let timed_out = go_out.read().last().cloned().filter(|_| items.leaving.is_none() && !leaving);
    if let Some(GoOut { to }) = &timed_out {
        items.leaving = Some(Leaving { to: to.clone(), fields: 0, secret: true });
        leaving = true;
    }
    let new_out = |items: &LevelItems, slot: usize| Out {
        sounds: Vec::new(),
        voices: Vec::new(),
        poison: Vec::new(),
        hints: Vec::new(),
        messages: Vec::new(),
        sparkle: None,
        effects: Vec::new(),
        woken: Vec::new(),
        notices: Vec::new(),
        seen: &seen,
        slot,
        scrolls: items.scrolls.clone(),
        now,
        realm: items.realm,
        coins: 0,
        secret_exit: None,
        shared: Vec::new(),
    };
    // Each hero against the items, in slot order: the exits each living
    // hero stands in, and where they all are.
    let party_size = party.len();
    let mut order: Vec<usize> = players.iter().map(|p| p.slot).collect();
    order.sort_unstable();
    let mut stood: Vec<Vec<usize>> = Vec::new();
    let mut living = 0;
    let mut feet_all: Vec<Vec3> = Vec::new();
    let mut first_facing = None;
    for slot in order {
        let Some(mut player) = players.iter_mut().find(|p| p.slot == slot) else { continue };
        let Some(state) = party.state_mut(slot) else { continue };
        let mut out = new_out(items, slot);
        let exits_here = if leaving { None } else { run_hero(items, dt, state, ground.as_deref(), &mut player, &cameras, &mut out) };
        // A hero in an exit the others haven't reached waits for them: after
        // 6 fields, hint 0xB (only with more than one player, no level
        // change under way, and not a secret exit).
        let in_exit = exits_here.as_ref().is_some_and(|e| e.iter().any(|&i| items.items[i].ty.subtype != SECRET_EXIT));
        let waited = &mut items.heroes[slot].in_exit;
        *waited = if in_exit { *waited + FIELDS_PER_TICK as f32 } else { 0.0 };
        if *waited >= WAIT_HINT_FIELDS && party_size > 1 && !leaving {
            out.hints.push(Hint::WaitForOthers);
        }
        if state.alive {
            living += 1;
            feet_all.push(Vec3::from(player.mover.position));
            first_facing.get_or_insert(player.mover.facing);
        }
        stood.extend(exits_here);
        // Poison eaten is a poison blow on the hero, through its armour
        // powers and its reactions (the gold armour's heal comes back
        // negative); the food's own line is its only cry.
        for amount in out.poison.drain(..) {
            let taken = player.take_blow(amount, hit_kind::POISON, Vec3::ZERO);
            if taken != 0.0 {
                hurt.write(HurtHero { slot, amount: taken, kind: hit_kind::POISON, cry: Cry::Silent });
            }
        }
        let at = Vec3::from(player.mover.position);
        for n in &mut out.notices {
            n.slot = slot;
        }
        // What every hero in play gets with this one.
        for (subtype, amount) in std::mem::take(&mut out.shared) {
            for (other, member) in party.members_mut() {
                if other != slot && member.state.alive {
                    share_pickup(&mut member.state, subtype, amount, now);
                }
            }
        }
        flush(out, (at, slot), items, (&mut sounds, &mut voices, &mut hints, &mut messages, &mut notices, &mut effects), (&mut coins, &mut secret));
    }
    // The portal steps on while every living hero stands in it; a secret
    // exit takes them as soon as one does.
    let mut out = new_out(items, 0);
    let mut on_exit: Vec<usize> = match stood.split_first() {
        Some((first, rest)) if stood.len() == living => {
            first.iter().copied().filter(|i| rest.iter().all(|e| e.contains(i))).collect()
        }
        _ => Vec::new(),
    };
    on_exit.extend(stood.iter().flatten().copied().filter(|&i| items.items[i].ty.subtype == SECRET_EXIT));
    on_exit.sort_unstable();
    on_exit.dedup();
    let first_feet = feet_all.first().map_or([0.0; 3], |f| f.to_array());
    exits(items, &on_exit, (first_feet, first_facing.unwrap_or(0.0)), &mut out);
    if timed_out.is_some() {
        out.sounds.push(PlaySoundAt::panned(TUNNEL_SOUND, Vec3::from(first_feet), CALL_VOLUME));
    }
    // The flame burns while any hero stands in an open exit that isn't
    // secret.
    items.in_exit = stood.iter().flatten().any(|&i| items.items[i].ty.subtype != SECRET_EXIT);
    if let Some(leaving) = &items.leaving {
        for mut player in &mut players {
            if player.going_out.is_none() && party.state(player.slot).is_some_and(|s| s.alive) {
                let floor = player.mover.position[1];
                player.going_out = Some(crate::going_out::GoingOut::new(floor, leaving.fields));
            }
        }
    }
    flush(
        out,
        (Vec3::from(first_feet), 0),
        items,
        (&mut sounds, &mut voices, &mut hints, &mut messages, &mut notices, &mut effects),
        (&mut coins, &mut secret),
    );
    fall_items(items, dt, ground.as_deref(), &cameras, &mut commands);
    exit_flame(items, feet_all.first().copied(), &mut loops);
    let quiet = stop.0 || camera.is_some_and(|c| c.in_cut());
    ambient_sounds(items, &feet_all, quiet, &mut loops);
}

/// What a hero's touches asked for, sent: its lines from where it is.
#[allow(clippy::type_complexity)]
fn flush(
    out: Out,
    (at, slot): (Vec3, usize),
    items: &mut LevelItems,
    (sounds, voices, hints, messages, notices, effects): (
        &mut MessageWriter<PlaySoundAt>,
        &mut MessageWriter<QueueHeroLine>,
        &mut MessageWriter<ShowHint>,
        &mut MessageWriter<ShowMessage>,
        &mut MessageWriter<PickupNotice>,
        &mut MessageWriter<EffectAt>,
    ),
    (coins, secret): (&mut MessageWriter<CoinTaken>, &mut MessageWriter<SecretExitTaken>),
) {
    let Out { sounds: s, voices: v, hints: h, messages: m, notices: n, effects: e, mut woken, coins: c, secret_exit, .. } = out;
    items.woken.append(&mut woken);
    coins.write_batch((0..c).map(|_| CoinTaken));
    secret.write_batch(secret_exit);
    sounds.write_batch(s);
    voices.write_batch(v.into_iter().map(|line| QueueHeroLine { line, volume: HERO_LINE_VOLUME, at }));
    hints.write_batch(h.into_iter().map(|hint| ShowHint::to(slot, hint)));
    messages.write_batch(m);
    notices.write_batch(n);
    effects.write_batch(e.into_iter().map(|(name, at)| EffectAt {
        name,
        bank: Some(SPARKLE_BANK),
        at: Vec3::from(at),
        facing: 0.0,
        scale: 1.0,
    }));
}

/// Counts down the heroes' going out; when it's over, the level changes
/// to where the exit goes. Whether they're going out.
fn step_leaving(items: &mut LevelItems, change: &mut MessageWriter<ChangeLevelTo>) -> bool {
    let Some(leaving) = &mut items.leaving else { return false };
    leaving.fields -= FIELDS_PER_TICK;
    if leaving.fields <= 0 {
        info!("exit to {}", leaving.to);
        change.write(ChangeLevelTo::finishing(leaving.to.clone()));
        items.leaving = None;
        items.left = true;
    }
    true
}

/// Where the pickup sparkles are.
const SPARKLE_BANK: &str = "POWERUPS";
/// A gem's sparkle by its crystal counter (1 orange … 8 black; effects
/// `0x46`–`0x4D`), a gargoyle piece's and a runestone's.
const GEM_SPARKLES: [&str; 9] = [
    "",
    "GETGEMORANGE",
    "GETGEMRED",
    "GETGEMPURPLE",
    "GETGEMBLUE",
    "GETGEMGREEN",
    "GETGEMYELLOW",
    "GETGEMWHITE",
    "GETGEMBLACK",
];
const GARGOYLE_SPARKLE: &str = "GETGARG";
const RUNE_SPARKLE: &str = "GETRUNE";

/// One tick of a hero against the items: what it touches, what blocks it,
/// the transporters. The exits it stands in (none while it's dead or being
/// transported).
#[allow(clippy::too_many_arguments)]
fn run_hero(
    items: &mut LevelItems,
    dt: f32,
    state: &mut PlayerState,
    ground: Option<&LevelGround>,
    player: &mut Player,
    cameras: &Seen,
    out: &mut Out,
) -> Option<Vec<usize>> {
    let slot = player.slot.min(MAX_PLAYERS - 1);
    let to = player.mover.position;
    // A hero moved instantly (put back at the start, a test's hop) is
    // touched where it is now, not swept along the jump.
    let from = if std::mem::take(&mut player.teleported) { to } else { items.heroes[slot].last_feet.unwrap_or(to) };
    if !state.alive {
        items.heroes[slot].last_feet = Some(to);
        return None;
    }

    // A transport under way holds the hero still, then moves them when
    // it's half done.
    if let Some(t) = &mut items.heroes[slot].transport {
        let before = t.fields;
        t.fields -= 2 * FIELDS_PER_TICK;
        let at = if before >= TRANSPORT_FIELDS / 2 && t.fields < TRANSPORT_FIELDS / 2 {
            out.hint(Hint::Transporter);
            items.heroes[slot].transport_cooldown = 1;
            t.to
        } else {
            from
        };
        if t.fields <= 0 {
            items.heroes[slot].transport = None;
        }
        player.mover.position = at;
        items.heroes[slot].last_feet = Some(at);
        return None;
    }

    // A first-person hero can touch what is beside/under them without
    // turning the camera at it. All ordinary shape, key, quest and power
    // checks still apply; classic play retains the original screen test.
    let personal = player.look.on;
    let visible = |c: [f32; 3]| personal || on_screen(cameras, c);
    let (r, h) = (state.radius, state.half_height);
    let mut blocked: Option<Contact> = None;
    let mut picked = false;
    let mut on_transporter = None;
    let mut on_exit = Vec::new();
    for i in 0..items.items.len() {
        let item = &items.items[i];
        // Contents still in their chest are only taken through it.
        if item.gone || item.leaving || item.held || item.inside.is_some() {
            continue;
        }
        if !(item.flags & ALWAYS_ACTIVE != 0 || visible(item.shape.centre)) {
            continue;
        }
        if !touchable(item) {
            continue;
        }
        // A sleeping critter's statue is touched out to its placement's
        // range — the game's touch shape for a placed monster is a
        // cylinder that wide — which wakes it (a negative range never
        // does); it blocks only up close, within its own shape.
        if let PlacementParams::Enemy { range, .. } = item.params
            && item.class() == ItemClass::EnemyInfo
            && range >= 0.0
            && contact(&Shape { kind: 1, radius: range, ..item.shape }, true, from, to, r, h).is_some()
        {
            out.woken.push(item.placement);
        }
        let pass = matches!(
            item.class(),
            ItemClass::Trigger | ItemClass::DamageTile | ItemClass::Exit | ItemClass::Transporter
        );
        let c = match &item.wall {
            Some(w) => wall_contact(w, from, to, r),
            None => contact(&item.shape, pass, from, to, r, h),
        };
        let Some(c) = c else { continue };
        match touch(items, i, state, from, to, &mut picked, out) {
            Touch::Pass => {}
            Touch::Block => {
                if blocked.is_none_or(|b| c.clearance < b.clearance) {
                    blocked = Some(c);
                }
            }
            Touch::Stand => match items.items[i].class() {
                ItemClass::Transporter => on_transporter = Some(i),
                _ => on_exit.push(i),
            },
        }
    }

    // Pushed back by what blocks, through the level's walls again.
    let mut feet = to;
    if let Some(c) = blocked {
        let delta = [c.out[0] - from[0], to[1] - from[1], c.out[2] - from[2]];
        feet = match ground {
            Some(g) => {
                let p = MoveParams::new(MOVER_RADIUS, MOVER_STEP, 16.0 * dt);
                let d = g.0.move_actor(from, delta, &p).delta;
                std::array::from_fn(|k| from[k] + d[k])
            }
            None => std::array::from_fn(|k| from[k] + delta[k]),
        };
        player.mover.position = feet;
    }

    if let Some(t) = on_transporter {
        start_transport(items, slot, t, r, ground.map(|g| &*g.0), (cameras, personal), out);
    } else if items.heroes[slot].transport_cooldown > 0 {
        items.heroes[slot].transport_cooldown -= 1;
    }
    items.heroes[slot].last_feet = Some(feet);
    Some(on_exit)
}

/// Items the touch test skips outright: freed ones, open doors, burst
/// barrels, sounds.
fn touchable(item: &Item) -> bool {
    match item.class() {
        ItemClass::Door => !(item.state > 1 || (item.state == 1 && item.timer > 30)),
        ItemClass::Obstacle => !((43..46).contains(&item.ty.subtype) && item.state > 0),
        ItemClass::Container => !(item.ty.subtype == 0x2B && item.state == 2),
        ItemClass::Sound => false,
        ItemClass::EnemyInfo => item.statue,
        _ => true,
    }
}

/// Whether a hero walking into `item` is stopped by it, as things stand
/// ([`touch`]'s blocking cases; a shut door counts though a key opens it).
fn blocks(item: &Item) -> bool {
    if item.gone || item.leaving || item.held || item.inside.is_some() || !touchable(item) {
        return false;
    }
    match item.class() {
        ItemClass::Container => !(item.state == 2 && item.holds.is_some()),
        ItemClass::Generator => !item.spent,
        ItemClass::Door | ItemClass::EnemyInfo => true,
        ItemClass::Obstacle => match item.ty.subtype {
            ROCK_FALL | LEAF_FALL | ROCK_SINK | DEBRIS | SHOT_FALL => false,
            SAFE_ROCK => item.stage > 0,
            _ => true,
        },
        _ => false,
    }
}

/// What the items' on-screen test looks through: the drawn camera; online
/// and in personal views the game's original camera bounds (`monsters::game_view`).
struct Seen {
    camera: Option<(Camera, GlobalTransform)>,
    views: Option<crate::monsters::Views>,
}

/// Is `centre` inside the play camera's view? The game only lets items
/// that are on screen (or flagged always-active) be touched.
fn on_screen(seen: &Seen, centre: [f32; 3]) -> bool {
    if let Some(views) = &seen.views {
        return crate::monsters::on_screen(views, centre, 1.0);
    }
    let Some((camera, at)) = &seen.camera else { return true };
    camera
        .world_to_ndc(at, Vec3::from(centre))
        .is_some_and(|n| n.x.abs() <= 1.1 && n.y.abs() <= 1.1 && n.z > 0.0 && n.z <= 1.0)
}

/// The game's touch handler for item `i`.
fn touch(
    items: &mut LevelItems,
    i: usize,
    state: &mut PlayerState,
    from: [f32; 3],
    to: [f32; 3],
    picked: &mut bool,
    out: &mut Out,
) -> Touch {
    let (doors, realm, level) = (items.doors, items.realm, items.level);
    let item = &mut items.items[i];
    match item.class() {
        ItemClass::Powerup => {
            // One powerup per hero per tick, once its release delay is over.
            if item.delay < 1 && !*picked {
                *picked = true;
                let (sub, value, name) = (item.ty.subtype, item.ty.value, item.ty.name.clone());
                let dur = item.ty.duration as f32;
                let taken = pick_up(state, sub, value, &name, &mut item.amount, dur, doors, out);
                out.sparkle_at(item.shape.centre);
                if taken {
                    item.leaving = true;
                    item.timer = PICKUP_LINGER;
                    info!(
                        "picked up {name}: health {:.0}, gold {}, keys {}, potions {}",
                        state.health,
                        state.gold,
                        state.keys,
                        state.potions.len()
                    );
                }
            }
            Touch::Pass
        }
        ItemClass::Container => {
            if item.state == 2 && item.ty.subtype == GOLD_CHEST {
                // An opened gold chest: its gold, and the chest goes.
                let gold = item.amount.max(0) as u32;
                if gold > 24 {
                    out.hint(Hint::CollectGold);
                }
                state.add_gold(gold);
                out.notice(1, gold as i32);
                info!("took {gold} gold from {}", item.ty.name);
                out.sound("S_PICKUPMAGIC");
                item.leaving = true;
                item.timer = PICKUP_LINGER;
            } else if item.state == 2
                && let Some(held) = item.holds
            {
                // Open and holding what came out: walked into, it's taken
                // (one powerup per hero per tick).
                if !*picked {
                    *picked = true;
                    take_contents(items, i, held, state, out);
                }
                return Touch::Pass;
            } else if item.flags & LOCKED != 0 && item.state == 0 && item.flags & USED == 0 {
                if state.use_key() {
                    info!("chest {} opened with a key; {} left", item.ty.name, state.keys);
                    out.sound_at("S_CHEST", item.shape.centre);
                    item.flags |= USED;
                    open_chest(items, i, out);
                } else {
                    out.hint(Hint::UseKeyOnChest);
                }
            }
            Touch::Block
        }
        ItemClass::Door => {
            if item.state != 0 || item.flags & USED != 0 {
                return Touch::Block;
            }
            // Only walking into the door opens it.
            let toward =
                (to[0] - from[0]) * (item.shape.centre[0] - from[0]) + (to[2] - from[2]) * (item.shape.centre[2] - from[2]);
            if toward < 0.0 {
                return Touch::Block;
            }
            if state.use_key() {
                info!("door {} opened with a key; {} left", item.ty.name, state.keys);
                item.flags |= USED;
                let sub = item.ty.subtype.clamp(0, 3) as usize;
                out.sound_at(DOOR_SOUNDS.get(realm).map_or("", |row| row[sub]), item.shape.centre);
                Touch::Pass
            } else {
                out.hint(Hint::UseKeyOnDoor);
                Touch::Block
            }
        }
        // Only while it has strength (`+0xE2`): a wreck is walked through.
        ItemClass::Generator if item.spent => Touch::Pass,
        ItemClass::Generator => Touch::Block,
        ItemClass::Obstacle => match item.ty.subtype {
            // A rock fall, sinking rock or falling leaves is set off (with
            // its realm's sound) and walked through.
            ROCK_FALL | LEAF_FALL | ROCK_SINK => {
                if item.flags & USED == 0 {
                    item.flags |= USED;
                    let name = if item.ty.subtype == LEAF_FALL { leaf_fall_sound(realm) } else { rock_fall_sound(realm, level) };
                    if let Some(name) = name {
                        out.sounds.push(PlaySoundAt::faded(name, Vec3::from(item.position), FALL_VOLUME));
                    }
                }
                Touch::Pass
            }
            // Debris and shot-down walls are walked through.
            DEBRIS | SHOT_FALL => Touch::Pass,
            // A safe rock only while it stands.
            SAFE_ROCK if item.stage <= 0 => Touch::Pass,
            _ => Touch::Block,
        },
        ItemClass::Exit | ItemClass::Transporter => Touch::Stand,
        // A sleeping critter's statue blocks; walking into it wakes the
        // critter unless its placement's range is negative.
        ItemClass::EnemyInfo => {
            if matches!(item.params, PlacementParams::Enemy { range, .. } if range >= 0.0) {
                out.woken.push(item.placement);
            }
            Touch::Block
        }
        _ => Touch::Pass,
    }
}

/// A key opened chest `i`: it plays its opening action and lets out what
/// it holds (`LevelItems::release_contents`). A CHESTEXP releases
/// nothing: it ticks (and keeps running off screen) until it's open, then
/// explodes (`breakables.rs`).
fn open_chest(items: &mut LevelItems, i: usize, out: &mut Out) {
    let chest = &mut items.items[i];
    chest.play(1.min(chest.action_count().saturating_sub(1)));
    if chest.ty.subtype == CHEST_EXP {
        chest.flags |= ALWAYS_ACTIVE;
        out.sound_as(CHEST_EXP_TICK, CHEST_EXP_TICK_VOLUME);
        return;
    }
    items.release_contents(i);
}

/// The hero walked into open chest `chest` holding contents `placement`:
/// they're picked up like a powerup on the floor, and if they're taken
/// the chest goes with them, both after [`RELEASED_LINGER`] fields.
fn take_contents(items: &mut LevelItems, chest: usize, placement: usize, state: &mut PlayerState, out: &mut Out) {
    let doors = items.doors;
    let Some(k) = items.items.iter().position(|i| i.placement == placement && !i.gone && !i.leaving) else { return };
    let item = &mut items.items[k];
    let (sub, value, name, duration) = (item.ty.subtype, item.ty.value, item.ty.name.clone(), item.ty.duration as f32);
    let taken = pick_up(state, sub, value, &name, &mut item.amount, duration, doors, out);
    out.sparkle_at(item.shape.centre);
    if taken {
        info!("took {name} from {}", items.items[chest].ty.name);
        for j in [k, chest] {
            items.items[j].leaving = true;
            items.items[j].timer = RELEASED_LINGER;
        }
    }
}

/// A pickup the game gives every hero in play, not only the one who took
/// it: a runestone's bit, a gem's or a gargoyle piece's count — each on
/// the hero's own record, up to its need, with the count shown on its
/// panel.
fn share_pickup(state: &mut PlayerState, subtype: i32, amount: i32, now: f32) {
    match subtype {
        10 => {
            if !state.runestones.contains(&amount) {
                state.runestones.push(amount);
            }
        }
        GEM => {
            if let Some(c) = state.quest.add_gem(amount) {
                state.popup = Some((c as u16, now));
            }
        }
        GARGOYLE_PIECE => {
            if let Some(p) = state.quest.add_gargoyle(amount) {
                state.popup = Some((0x100 + p as u16, now));
            }
        }
        _ => {}
    }
}

/// Picks up a powerup of `subtype`: returns `true` if it's used up (the
/// item goes), `false` if it stays (full health, key ring or potions).
#[allow(clippy::too_many_arguments)]
fn pick_up(
    state: &mut PlayerState,
    subtype: i32,
    value: i32,
    name: &str,
    amount: &mut i32,
    duration: f32,
    doors: usize,
    out: &mut Out,
) -> bool {
    match subtype {
        // Gold.
        1 => {
            let gold = (*amount).max(0) as u32;
            state.add_gold(gold);
            out.notice(1, gold as i32);
            out.sound(gold_sound(out.realm, gold));
            // In the secret realm gold is the level's coins, counted
            // (`exits/secret_realm.rs`) with no hint.
            if out.realm == SECRET_REALM {
                out.coins += 1;
            } else if gold > 24 {
                out.hint(Hint::CollectGold);
            }
            true
        }
        // Keys: what fits on the ring; the rest stays on the floor.
        2 => {
            let want = (*amount).max(0) as u32;
            let taken = state.take_keys(want);
            if taken == 0 {
                out.hint(Hint::KeysFull);
                return false;
            }
            out.hint(if doors == 0 { Hint::UseKeyOnChest } else { Hint::SaveKeys });
            out.sound("S_PICKUPKEY");
            *amount -= taken as i32;
            // The game's plate: the keys taken, or those left when not all fit.
            out.notice(2, if taken == want { want as i32 } else { *amount });
            taken == want
        }
        // Food: refused at full health; negative food is poison, a blow of
        // kind poison on the hero (its gas mask or invulnerability stops
        // it). The Pojo can't eat chicken: to it that's 100 of poison.
        3 => {
            let pojo = state.bits.special & POJO != 0 && name.eq_ignore_ascii_case(POJO_POISON);
            let health = if pojo { POJO_POISON_AMOUNT } else { *amount as f32 };
            if health < 0.0 {
                out.poison.push(-health);
            } else if state.heal(health) == Heal::Refused {
                out.hint(Hint::HealthFull);
                return false;
            }
            match health as i32 {
                a if a >= 100 => out.hint(Hint::EatMeat),
                a if a >= 50 => out.hint(Hint::EatFruit),
                a if a < 0 => out.hint(Hint::PoisonedFood),
                _ => {}
            }
            out.voice(&eat_sound(&state.class, name, health < 0.0));
            out.notice(3, health as i32);
            true
        }
        // Potions (magic).
        4 => {
            if state.take_potions(value, (*amount).max(0) as u32) == 0 {
                out.hint(Hint::MagicFull);
                return false;
            }
            let hint = [Hint::UseMagic, Hint::ThrowMagic, Hint::MagicShield].into_iter().find(|h| !out.seen.seen(out.slot, *h));
            if let Some(h) = hint {
                out.hint(h);
            }
            out.sound("S_PICKUPMAGIC");
            out.notice(4, 0);
            true
        }
        // Weapon, armour, speed, magic and special powers: one of Skorne's
        // pieces stays on the floor while the hero holds any of them.
        5..=9 => {
            let value = value as u32;
            if subtype == power::SPECIAL && value & SKORNE != 0 && state.bits.special & SKORNE != 0 {
                return false;
            }
            state.grant_power(subtype, value, *amount as f32, duration);
            if let Some(h) = Hint::for_power(subtype, value) {
                out.hint(h);
            }
            let (sound, volume) = power_sound(subtype, value);
            out.sound_as(sound, volume);
            out.notice(subtype, 0);
            true
        }
        // Runestones: one of each.
        10 => {
            if state.runestones.contains(amount) {
                return false;
            }
            state.runestones.push(*amount);
            out.shared.push((subtype, *amount));
            out.sound("S_PICKUPRUNE");
            out.notice(10, *amount);
            out.sparkle(RUNE_SPARKLE);
            true
        }
        // A realm's legendary item (numbered by the realm whose boss it's
        // for): its bit, for the boss intro, and its name spoken.
        LEGENDARY => {
            if (0..16).contains(amount) {
                state.quest.legendary |= 1 << *amount;
            }
            if (1..=11).contains(amount) {
                out.hint(Hint::Legendary(*amount as u8));
            }
            out.sound("S_PICKUPMAGIC");
            out.notice(13, *amount);
            true
        }
        // A scroll shows its text: this level's, numbered from 1.
        SCROLL => {
            debug!("scroll picked up as page {} of {}", *amount, out.scrolls);
            if let Ok(n) = usize::try_from(*amount - 1) {
                let group = out.scrolls.clone();
                out.message(&group, n, None);
            }
            true
        }
        // Gems count toward their colour's realm, gargoyle pieces toward
        // their tower section (`quest.rs`).
        GEM => {
            out.shared.push((subtype, *amount));
            if let Some(c) = state.quest.add_gem(*amount) {
                info!("{} crystals: {}/{}", quest::CRYSTAL_COLOURS[c], state.quest.crystals[c], quest::CRYSTALS_NEEDED[c]);
                state.popup = Some((c as u16, out.now));
                out.sparkle(GEM_SPARKLES[c.min(8)]);
            }
            out.sound("S_PICKUPMAGIC");
            out.notice(15, *amount);
            true
        }
        GARGOYLE_PIECE => {
            out.shared.push((subtype, *amount));
            if let Some(p) = state.quest.add_gargoyle(*amount) {
                info!("gargoyle pieces {p}: {}/{}", state.quest.gargoyle[p], quest::GARGOYLE_NEEDED[p]);
                state.popup = Some((0x100 + p as u16, out.now));
            }
            out.sparkle(GARGOYLE_SPARKLE);
            out.sound("S_PICKUPMAGIC");
            out.notice(16, *amount);
            true
        }
        _ => false,
    }
}

/// The sound a powerup plays and its requested volume (the growth and the
/// shrink louder).
fn power_sound(subtype: i32, value: u32) -> (&'static str, u8) {
    match subtype {
        9 if value & 1 != 0 => ("S_LEVITATEUP", CALL_VOLUME),
        9 if value & 0x100 != 0 => ("S_GROW", LOUD_POWER_VOLUME),
        9 if value & 0x200 != 0 => ("S_SHRINK", LOUD_POWER_VOLUME),
        9 if value & 0x400 != 0 => ("S_POJO", CALL_VOLUME),
        6 if value & 0x20_0000 != 0 => ("S_PICKUPSHIELD", CALL_VOLUME),
        _ => ("S_PICKUPSPECIAL", CALL_VOLUME),
    }
}
const LOUD_POWER_VOLUME: u8 = 0xB4;

/// Gold's sound: in the secret realm player 1's coin sound by the amount
/// (50 bronze, 100 silver, else gold), elsewhere `S_PICKUPMAGIC`.
fn gold_sound(realm: usize, gold: u32) -> &'static str {
    if realm != SECRET_REALM {
        return "S_PICKUPMAGIC";
    }
    match gold {
        50 => "S_PKUPBRONZE1",
        100 => "S_PKUPSILVER1",
        _ => "S_PKUPGOLD1",
    }
}
/// The secret realm's id, and its first level record (`SECRET.WAD`'s).
const SECRET_REALM: usize = 12;
const SECRET_FIRST_LEVEL: &str = "levelS1";
/// A CHESTEXP ticks at this requested volume, centred.
const CHEST_EXP_TICK_VOLUME: u8 = 0xE0;

/// The hero's eating sound: the class's eating effect, or — one time in
/// four in the game — its voice line (the archer has one per fruit).
/// Poisoned food plays the class's poisoned sound. All three are the
/// hero's own lines, which wait in the heroes' voice queue.
fn eat_sound(class: &str, food: &str, poisoned: bool) -> String {
    if !EATERS.contains(&class) {
        return String::new();
    }
    if poisoned {
        return format!("S_{class}POISON");
    }
    let voice = rand_quarter();
    match (voice, class) {
        (false, _) => format!("S_{class}EATSFX"),
        (true, "ARC") => {
            let kind = match food {
                "APPLE" => 2,
                "BANANA" => 3,
                "PINEAPPLE" => 4,
                _ => 1,
            };
            format!("S_ARCEAT{kind}")
        }
        (true, _) => format!("S_{class}EAT"),
    }
}

/// One time in four.
fn rand_quarter() -> bool {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEED: AtomicU32 = AtomicU32::new(0x1234_5678);
    let s = SEED.load(Ordering::Relaxed).wrapping_mul(1_103_515_245).wrapping_add(12345);
    SEED.store(s, Ordering::Relaxed);
    (s >> 16) & 3 == 0
}

/// Runs the items' own clocks: animations, opening doors and chests,
/// pickup delays, and freeing picked-up items.
fn update_items(items: &mut LevelItems, dt: f32, commands: &mut Commands) {
    for item in &mut items.items {
        if item.gone {
            continue;
        }
        item.advance(dt);
        if item.delay > 0 {
            item.delay -= FIELDS_PER_TICK;
        }
        if item.leaving {
            item.timer -= FIELDS_PER_TICK;
            if item.timer <= 0 {
                item.gone = true;
                // (Contents hanging in a chest go with its model.)
                if let Some(m) = item.model.take() {
                    commands.entity(m).try_despawn();
                }
            }
            continue;
        }
        match item.class() {
            // Falling obstacles fall (`fall_items`).
            ItemClass::Obstacle if falls(item.ty.subtype) => {}
            // Broken barrels and obstacles step through their actions like
            // opened doors and chests (`breakables.rs` marks them used).
            ItemClass::Door | ItemClass::Container | ItemClass::Obstacle if item.flags & USED != 0 => open_step(item),
            _ => {}
        }
        // An open chest holding nothing goes at once (the game's
        // container update): one that held a monster, or nothing; not a
        // barrel, a gold chest (it goes as its gold is taken) or a
        // CHESTEXP (it explodes).
        if item.class() == ItemClass::Container
            && item.state == 2
            && item.holds.is_none()
            && !matches!(item.ty.subtype, BARREL | GOLD_CHEST | CHEST_EXP)
        {
            debug!("open chest {} ({}) holds nothing: gone", item.placement, item.ty.name);
            item.gone = true;
            if let Some(m) = item.model.take() {
                commands.entity(m).try_despawn();
            }
        }
    }
}

/// Falling obstacles set off — touched, or shot down (`breakables.rs`
/// marks them used) — fall while they're on screen (or always active).
fn fall_items(
    items: &mut LevelItems,
    dt: f32,
    ground: Option<&LevelGround>,
    cameras: &Seen,
    commands: &mut Commands,
) {
    let kill = ground.map_or(f32::MIN, |g| g.0.kill_height());
    for item in &mut items.items {
        if item.gone || item.class() != ItemClass::Obstacle || !falls(item.ty.subtype) || item.flags & USED == 0 {
            continue;
        }
        if item.flags & ALWAYS_ACTIVE == 0 && !on_screen(cameras, item.shape.centre) {
            continue;
        }
        if fall(item, dt, kill) {
            debug!("falling item {} gone below the level", item.placement);
            item.gone = true;
            if let Some(m) = item.model.take() {
                commands.entity(m).try_despawn();
            }
        }
    }
}

/// A falling item's model goes where it is now.
fn place_falling(items: Res<LevelItems>, mut models: Query<&mut Transform>) {
    for item in items.items.iter().filter(|i| i.falling.is_some() && !i.gone) {
        let Some(mut t) = item.model.and_then(|m| models.get_mut(m).ok()) else { continue };
        t.translation = Vec3::from(item.position);
        t.rotation = Quat::from_mat3(&Mat3::from_cols_array(&item.rotation));
    }
}

/// How big contents hanging in a chest are by how far it has opened (the
/// game's container update), from the chest's action, its frame and that
/// action's length: a fifth of their size till it starts opening, then
/// 0.2 + 0.8 × (frame + 1) / frames through its opening action, and their
/// own size once it's open.
fn contents_scale(action: usize, frame: f32, frames: u16) -> f32 {
    match action {
        0 => CONTENTS_SMALL,
        1 if frames >= 2 => (CONTENTS_SMALL + (1.0 - CONTENTS_SMALL) * (frame + 1.0) / f32::from(frames)).min(1.0),
        _ => 1.0,
    }
}

/// What a chest lets out hangs on its model's contents node (`NULL1`),
/// sized by how far it has opened ([`contents_scale`]), till it's taken;
/// and a silver chest holding gold takes the gold-filled chest's model as
/// it opens.
fn show_contents(
    mut commands: Commands,
    mut items: ResMut<LevelItems>,
    contents: Option<Res<ContentModels>>,
    rigs: Query<&ItemRig>,
    mut transforms: Query<&mut Transform>,
) {
    for (placement, name) in std::mem::take(&mut items.swaps) {
        let Some(models) = contents.as_ref() else { continue };
        let Some(pose) = items.find(placement).map(|i| Transform {
            translation: Vec3::from(i.position),
            rotation: Quat::from_mat3(&Mat3::from_cols_array(&i.rotation)),
            ..default()
        }) else {
            continue;
        };
        if models.spawn(name, pose, placement, &mut commands).is_none() {
            debug!("no {name} model in this level");
            continue;
        }
        if let Some(old) = items.take_model(placement) {
            commands.entity(old).try_despawn();
        }
    }
    for k in 0..items.items.len() {
        let item = &items.items[k];
        if item.gone {
            continue;
        }
        let Some(chest) = item.inside.and_then(|c| items.find(c)) else { continue };
        let frames = chest.atree.as_ref().and_then(|a| a.actions.get(chest.action)).map_or(0, |a| a.frames);
        let scale = Vec3::splat(contents_scale(chest.action, chest.frame, frames));
        if let Some(m) = item.model {
            if let Ok(mut t) = transforms.get_mut(m) {
                t.scale = scale;
            }
            continue;
        }
        if item.shown {
            continue;
        }
        let (Some(models), Some(bone)) =
            (contents.as_ref(), chest.model.and_then(|m| rigs.get(m).ok()).and_then(crate::population::contents_bone))
        else {
            continue;
        };
        if let Some(e) = models.spawn(&item.ty.name, Transform::from_scale(scale), item.placement, &mut commands) {
            commands.entity(e).insert(ChildOf(bone));
        }
        items.items[k].shown = true;
    }
}

/// An opened door or chest steps through its actions: the opening action,
/// then the open one, where it stays (its state follows the action that
/// has finished). Stand-in: the game waits a timer between the two whose
/// length comes from undecoded animation fields; here it's none. Without
/// an atree a door just stops blocking.
fn open_step(item: &mut Item) {
    let count = item.action_count();
    if count < 2 {
        item.state = 2;
        if item.class() == ItemClass::Door {
            item.leaving = true;
            item.timer = 0;
        }
        return;
    }
    if item.action == 0 {
        item.play(1);
    } else if item.done {
        item.state = item.state.max(item.action);
        if item.action + 1 < count {
            let next = item.action + 1;
            item.play(next);
        }
    }
}

/// Where an exit takes the heroes (`docs/items.md`, "Exits"): the tower's
/// portals to the level their code names; a secret exit to that level of
/// the secret realm; every other exit back to the tower — but E1 and F1
/// on to E2 and F2, and a secret-realm level on to the next. A code names
/// a level id, which `order` turns into the folder its realm's record
/// names (`exits.rs`): the tower's `a2` portal goes to `levelA6`.
fn exit_goes_to(realm: usize, level: usize, secret: bool, code: Option<&str>, order: &LevelOrder) -> Option<String> {
    if secret {
        let (_, level) = exit_destination(code?)?;
        return order.folder(SECRET_REALM as u32, level);
    }
    if realm == crate::quest::TOWER as usize {
        let (realm, level) = exit_destination(code?)?;
        return order.folder(realm, level);
    }
    match (realm, level) {
        (SECRET_REALM, _) | (REALM_E | REALM_F, 0) => order.folder(realm as u32, level as u32 + 1),
        _ => Some(crate::frontend::TOWER.to_string()),
    }
}
const REALM_E: usize = 5;
const REALM_F: usize = 6;

/// A secret exit's subtype (`SECRET_ICON`).
const SECRET_EXIT: i32 = 0x32;

/// Fields a hero stands in an exit alone before the wait hint.
const WAIT_HINT_FIELDS: f32 = 6.0;

/// Exits the heroes stand in this tick: the portal steps through its
/// actions while they stay, and when the last one has played the heroes go
/// out (`going_out.rs`) to where the exit takes them ([`exit_goes_to`]),
/// `S_TUNNEL` panned at the first one's feet. Secret exits go at once,
/// and the level is kept as it's left, where the first hero stands and
/// how it faces (the secret realm's timer sends the party back to it).
fn exits(items: &mut LevelItems, on_exit: &[usize], (feet, facing): ([f32; 3], f32), out: &mut Out) {
    if items.left {
        return;
    }
    let (realm, level) = (items.realm, items.level);
    let mut go = None;
    for (i, item) in items.items.iter_mut().enumerate() {
        if item.class() != ItemClass::Exit || item.gone || item.flags & CLOSED != 0 {
            continue;
        }
        let here = on_exit.contains(&i);
        let secret = item.ty.subtype == SECRET_EXIT;
        if !here {
            if item.action != 0 && !secret {
                item.play(0);
                item.state = 0;
            }
            continue;
        }
        let code = match &item.params {
            PlacementParams::Exit { destination } => destination.as_deref(),
            _ => None,
        };
        let dest = exit_goes_to(realm, level, secret, code, &items.order);
        if secret {
            item.flags |= USED;
            go = dest.map(|to| (to, true, item.placement));
            break;
        }
        let last = item.action_count().saturating_sub(1).min(4);
        if item.action == 0 {
            item.play(1.min(last));
        } else if item.done && item.action < last {
            let next = item.action + 1;
            item.play(next);
        } else if item.done || last == 0 {
            item.flags |= USED;
            go = dest.map(|to| (to, false, item.placement));
            break;
        }
    }
    if let Some((to, secret, exit)) = go {
        if secret {
            let (gone, opened) = items.kept(exit);
            out.secret_exit = Some(SecretExitTaken { at: feet, facing, gone, opened });
        }
        // Going out takes 50 fields before the level changes (a secret
        // exit none); the first hero out goes with the tunnel's sound.
        let fields = if secret { 0 } else { crate::going_out::FIELDS };
        items.leaving = Some(Leaving { to, fields, secret });
        out.sounds.push(PlaySoundAt::panned(TUNNEL_SOUND, Vec3::from(feet), CALL_VOLUME));
    }
}

/// Going out through an exit.
const TUNNEL_SOUND: &str = "S_TUNNEL";
/// The exit's flame: a loop at the hero standing in an exit (its top
/// point, 4.4 above its feet), louder than its call.
const EXIT_FLAME: &str = "S_EXITFLAME";
const EXIT_FLAME_CHANNEL: &str = "exit_flame";
const EXIT_FLAME_VOLUME: u8 = 0xE0;
const HERO_TOP: f32 = 4.4;

/// The exit's flame burns while the hero stands in an open exit, and as it
/// goes out through one.
fn exit_flame(items: &mut LevelItems, feet: Option<Vec3>, loops: &mut MessageWriter<LoopSoundAt>) {
    let burning = items.in_exit || items.leaving.as_ref().is_some_and(|l| !l.secret);
    match feet.filter(|_| burning) {
        Some(feet) => {
            loops.write(LoopSoundAt::at(EXIT_FLAME_CHANNEL, EXIT_FLAME, feet + Vec3::Y * HERO_TOP, EXIT_FLAME_VOLUME));
        }
        None if items.flame => {
            loops.write(LoopSoundAt::stop(EXIT_FLAME_CHANNEL));
        }
        None => {}
    }
    items.flame = burning;
}

/// The placed sound items' loops: on while the hero is near (full within
/// the item's reach, fading out to half again as far), at 224 × that —
/// 16 while time stands still or a cut is on; four times louder (64 to
/// 255) on the secret realm's first level — following the volume as the
/// hero moves, and all stopped once the hero goes out.
fn ambient_sounds(items: &mut LevelItems, feet: &[Vec3], quiet: bool, loops: &mut MessageWriter<LoopSoundAt>) {
    let gone_out = items.leaving.is_some();
    let secret_first = items.secret_first;
    for (i, a) in items.ambient.iter_mut().enumerate() {
        // From the nearest hero in play.
        let distance = feet.iter().map(|f| f.distance(a.at)).fold(NO_HERO, f32::min);
        let near = ambient_near(distance, a.reach);
        if near > 0.0 && !gone_out {
            let volume = ambient_volume(near, quiet, secret_first);
            loops.write(LoopSoundAt::at(AMBIENT_CHANNEL, a.name.clone(), a.at, volume).slot(i as u32).follow_volume());
            a.playing = true;
        } else if a.playing {
            loops.write(LoopSoundAt::stop(AMBIENT_CHANNEL).slot(i as u32));
            a.playing = false;
        }
    }
}
const AMBIENT_CHANNEL: &str = "ambient";
/// The distance taken with no hero in play.
const NO_HERO: f32 = 1000.0;

/// How near the hero is for an ambient sound reaching `reach`: 1 within
/// it (or for a reach of 2 or less), falling to 0 at 1.5 × the reach.
fn ambient_near(distance: f32, reach: f32) -> f32 {
    if distance < reach || reach <= 2.0 { 1.0 } else { 2.0 * (1.5 * reach - distance) / reach }
}

/// An ambient sound's requested volume at nearness `near` (the level
/// record's scale, 1 on every level, left out).
fn ambient_volume(near: f32, quiet: bool, secret_first: bool) -> u8 {
    let mut v = if quiet { 16 } else { (224.0 * near).max(0.0) as i32 };
    if secret_first {
        v = (v * 4).clamp(64, 255);
    }
    v.clamp(0, 255) as u8
}

/// The hero stands on transporter `t`: if its partner is on screen and
/// there's floor there, the transport starts.
fn start_transport(
    items: &mut LevelItems,
    slot: usize,
    t: usize,
    radius: f32,
    ground: Option<&LevelCollision>,
    (cameras, personal): (&Seen, bool),
    out: &mut Out,
) {
    if items.heroes[slot].transport_cooldown > 0 {
        items.heroes[slot].transport_cooldown = 1;
        return;
    }
    let PlacementParams::Transporter { destination, .. } = items.items[t].params else { return };
    let Some(partner) = items.items.iter().position(|j| {
        !j.gone && matches!(j.params, PlacementParams::Transporter { id, .. } if id == destination)
    }) else {
        return;
    };
    let p = &items.items[partner];
    if !personal && !on_screen(cameras, p.shape.centre) {
        return;
    }
    let mut to = [p.shape.centre[0], p.shape.centre[1] - 1.0, p.shape.centre[2]];
    let Some(floor) = ground.and_then(|g| g.floor_probe(to, 4.0, -10.0, radius, 0)) else { return };
    to[1] = floor.point[1];
    // Faded at the transporter gone to (stand-in: where the hero lands,
    // under its centre, for its place).
    out.sound_at(TRANSPORT_SOUNDS.get(items.realm).copied().unwrap_or(""), to);
    items.heroes[slot].transport = Some(Transport { to, fields: TRANSPORT_FIELDS });
}

/// What a monster keeps of the items between its moves (`docs/monsters.md`,
/// "Items in the way"): the item that stopped it last (its placement), and
/// the fields before it looks for one again.
#[derive(Clone, Copy, Debug, Default)]
pub struct ItemWatch {
    stopped_by: Option<usize>,
    wait: i32,
}

/// The monster types that fly over what stands low.
const FLIERS: [i32; 2] = [0x1D, 0x20];

/// What an item does to a monster moving into it
/// ([`LevelItems::stops_monster`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MonsterItem {
    /// It's in the way (the item's centre): the monster is put back.
    Stops([f32; 3]),
    /// A damage tile that's out hurts it (types 0 and 3, which walk on).
    Hurts(f32),
}

impl LevelItems {
    /// The game's test of a monster's move against the items: whether one
    /// stops a monster of type `enemy` moving its centre from `from` to
    /// `to` — and where that item is. The test is the heroes' touch test
    /// with half the monster's radius (and 1.5 × that as half height),
    /// against one item: the one that stopped it last while it stands
    /// still, else the nearest to where it's going that's on screen
    /// (`seen`) or always active. Away from every item it doesn't look
    /// again until it could have reached one (30 fields at most). Doors,
    /// chests and barrels, standing generators (`standing`: its monster
    /// type, by placement), statues and most obstacles stop it; powerups,
    /// pads, exits, transporters, falling rocks and leaves don't, nor an
    /// open door (not touched at all). Fliers pass over containers and low
    /// generators; a damage tile that's out stops every type but the
    /// fliers, Death and types 0 and 3, which it hurts instead.
    #[allow(clippy::too_many_arguments)]
    pub fn stops_monster(
        &self,
        watch: &mut ItemWatch,
        (enemy, radius, per_tick): (i32, f32, f32),
        from: [f32; 3],
        to: [f32; 3],
        moving: bool,
        seen: &dyn Fn([f32; 3]) -> bool,
        standing: &dyn Fn(usize) -> Option<i32>,
    ) -> Option<MonsterItem> {
        let r = 0.5 * radius;
        let h = 1.5 * r;
        // The touch test takes feet 2.5 under the centre it tests from.
        let feet = |p: [f32; 3]| [p[0], p[1] - HERO_CENTRE, p[2]];
        let touches = |item: &Item| {
            touchable(item)
                && match &item.wall {
                    Some(w) => wall_contact(w, feet(from), feet(to), r).is_some(),
                    None => contact(&item.shape, false, feet(from), feet(to), r, h).is_some(),
                }
        };
        let there = |item: &Item| !(item.gone || item.leaving || item.held || item.flags & HOLD_REFUSED != 0);
        let mut found: Option<&Item> = None;
        if let (false, Some(placement)) = (moving, watch.stopped_by) {
            found = self.find(placement).filter(|i| there(i) && touches(i));
        } else {
            if moving {
                watch.wait -= FIELDS_PER_TICK;
            }
            if watch.wait < 1 {
                // The nearest item to where it's going, and the nearest
                // that's in play (on screen, or always active).
                let (mut nearest, mut best) = (f32::MAX, f32::MAX);
                for item in &self.items {
                    let skipped = !there(item)
                        || item.shape.kind == 0
                        || item.inside.is_some()
                        || match item.class() {
                            ItemClass::Sound | ItemClass::Random => true,
                            ItemClass::DamageTile => !matches!(item.state, 2 | 4) || item.flags & USED == 0,
                            _ => false,
                        };
                    if skipped {
                        continue;
                    }
                    let c = item.shape.centre;
                    let d = (c[0] - to[0]).dhypot(c[2] - to[2]) - item.ty.extent[0];
                    nearest = nearest.min(d);
                    if d < best && (item.flags & ALWAYS_ACTIVE != 0 || seen(c)) {
                        best = d;
                        found = Some(item);
                    }
                }
                let clear = nearest - r;
                if clear > 0.0 && per_tick > 0.0 {
                    watch.wait = ((clear * 0.5 / per_tick) as i32).min(30);
                }
                found = found.filter(|i| touches(i));
            }
        }
        let flier = FLIERS.contains(&enemy);
        let stops = |item: &Item| match item.class() {
            ItemClass::Powerup | ItemClass::Trigger | ItemClass::Exit | ItemClass::Transporter | ItemClass::Rotator => false,
            ItemClass::Container => !flier,
            ItemClass::Generator => standing(item.placement).is_some_and(|makes| makes != 0x11) && !(flier && item.ty.extent[1] <= 3.0),
            ItemClass::DamageTile => !(flier || matches!(enemy, 0x1E | 3 | 0)),
            ItemClass::Obstacle => !matches!(item.ty.subtype, ROCK_FALL | LEAF_FALL | DEBRIS | SHOT_FALL | ROCK_SINK),
            _ => true,
        };
        let stopped = found.filter(|i| stops(i));
        watch.stopped_by = stopped.map(|i| i.placement);
        if let Some(item) = stopped {
            return Some(MonsterItem::Stops(item.shape.centre));
        }
        // A tile that's out hurts the types that walk onto it.
        found.filter(|i| i.class() == ItemClass::DamageTile && matches!(enemy, 3 | 0)).map(|tile| {
            let placed = match tile.params {
                PlacementParams::DamageTile { damage, .. } if damage != 0 => damage,
                _ => i16::from_le_bytes([tile.ty.raw[0x40], tile.ty.raw[0x41]]),
            };
            MonsterItem::Hurts(f32::from(placed))
        })
    }
}

/// The level's items as a sync point carries them (`resync.rs`): each
/// item's state and timers. What a hero took, and a door or chest a key
/// opened, on any machine stays so on all; an item the machines otherwise
/// have alike takes the host's timing. The items let out as the level is
/// played (a container's contents, a boss's loot, what a critter leaves)
/// are every machine's: one let out on any machine is out on all, where
/// that machine has it.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ItemsSave {
    items: Vec<ItemSave>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct ItemSave {
    placement: usize,
    /// Its type's name: with its placement, what tells it's the same item.
    name: String,
    /// 1 a powerup, 2 a door, 3 a container a key opens, 4 an item the
    /// level's mechanisms drive (a pad, a switch, a damage tile, a trap,
    /// an exit, a transporter: what it shows follows them), 5 an obstacle
    /// that falls once set off, 0 anything else (what blows break:
    /// `breakables.rs` carries those).
    kind: u8,
    flags: u16,
    state: usize,
    action: usize,
    frame: f32,
    done: bool,
    timer: i32,
    amount: i32,
    delay: i32,
    stage: i16,
    hit_points: i16,
    leaving: bool,
    gone: bool,
    /// A critter holds it.
    held: bool,
    /// The container it hangs in, and what it holds hanging in it.
    inside: Option<usize>,
    holds: Option<usize>,
    /// Where it stands, how it's turned, its fall, and its touch shape's
    /// centre and axes.
    position: [f32; 3],
    rotation: [f32; 9],
    falling: Option<[f32; 3]>,
    centre: [f32; 3],
    axes: [[f32; 3]; 2],
}

impl ItemSave {
    fn of(i: &Item) -> Self {
        let kind = match i.class() {
            ItemClass::Powerup => 1,
            ItemClass::Door => 2,
            ItemClass::Container if i.flags & LOCKED != 0 => 3,
            ItemClass::Trigger
            | ItemClass::DamageTile
            | ItemClass::Trap
            | ItemClass::Exit
            | ItemClass::Transporter
            | ItemClass::Rotator => 4,
            ItemClass::Obstacle if falls(i.ty.subtype) => 5,
            _ => 0,
        };
        Self {
            placement: i.placement,
            name: i.ty.name.clone(),
            kind,
            flags: i.flags,
            state: i.state,
            action: i.action,
            frame: i.frame,
            done: i.done,
            timer: i.timer,
            amount: i.amount,
            delay: i.delay,
            stage: i.stage,
            hit_points: i.hit_points,
            leaving: i.leaving,
            gone: i.gone,
            held: i.held,
            inside: i.inside,
            holds: i.holds,
            position: i.position,
            rotation: i.rotation,
            falling: i.falling,
            centre: i.shape.centre,
            axes: i.shape.axes,
        }
    }

    fn same_item(&self, other: &ItemSave) -> bool {
        self.placement == other.placement && self.name == other.name
    }

    /// Taken (or on its way out).
    fn taken(&self) -> bool {
        self.gone || self.leaving
    }

    /// Let out as the level is played.
    fn released(&self) -> bool {
        self.placement >= RELEASED_BASE
    }

    /// Its timers, its place and what it hangs in or holds go on `item`.
    fn onto(&self, item: &mut Item) {
        item.frame = self.frame;
        item.done = self.done;
        item.timer = self.timer;
        item.amount = self.amount;
        item.delay = self.delay;
        item.stage = self.stage;
        item.hit_points = self.hit_points;
        item.position = self.position;
        item.rotation = self.rotation;
        item.falling = self.falling;
        item.shape.centre = self.centre;
        item.shape.axes = self.axes;
        item.inside = self.inside;
        item.holds = self.holds;
    }
}

pub(crate) fn save_synced(world: &World) -> Option<ItemsSave> {
    let items = world.get_resource::<LevelItems>()?;
    Some(ItemsSave { items: items.items.iter().map(ItemSave::of).collect() })
}

impl ItemsSave {
    /// The host's items with what another machine's game has of them: a
    /// powerup taken there is taken, a door or key chest opened there is
    /// open (as far along as it is there), an item a dead critter let go
    /// of there lies where it fell, and an item let out there and not
    /// here is out.
    pub(crate) fn keep_progress(&mut self, theirs: &ItemsSave) {
        for (k, theirs) in theirs.items.iter().enumerate() {
            // The level's own are in the same places on every machine.
            let at = match self.items.get(k) {
                Some(mine) if mine.same_item(theirs) => Some(k),
                _ => self.items.iter().position(|mine| mine.same_item(theirs)),
            };
            let Some(mine) = at.map(|k| &mut self.items[k]) else {
                if theirs.released() {
                    self.items.push(theirs.clone());
                }
                continue;
            };
            let taken = mine.kind == 1 && theirs.taken() && !mine.taken();
            // A door or key chest opened there, a rock fall set off there.
            let used = matches!(mine.kind, 2 | 3 | 5) && theirs.flags & USED != 0 && mine.flags & USED == 0 && !mine.gone;
            let dropped = mine.held && !theirs.held;
            if taken || used || dropped {
                *mine = theirs.clone();
            }
        }
    }
}

/// Every machine takes the items over as a sync point has them. The ones
/// let out in play are the save's, in its order: one this machine never
/// let out is made here, one the save hasn't goes. An item of the level's
/// own it has differently in a way a sync point doesn't carry stays as it
/// is.
pub(crate) fn load_synced(world: &mut World, save: &ItemsSave) {
    let types: Vec<ItemType> = world.get_resource::<LevelPopulation>().map(|p| p.population.item_types.clone()).unwrap_or_default();
    load_with(world, save, &types);
}

/// [`load_synced`], given the level's item types (what an item this
/// machine never let out is made from).
fn load_with(world: &mut World, save: &ItemsSave, types: &[ItemType]) {
    if !world.contains_resource::<LevelItems>() {
        return;
    }
    let (mut left, mut made) = (0, 0);
    // Models to make (type, number, where) and to move.
    let mut models: Vec<(String, usize, [f32; 3])> = Vec::new();
    let mut moved: Vec<(Entity, [f32; 3])> = Vec::new();
    world.resource_scope(|world, mut items: Mut<LevelItems>| {
        let own = items.items.iter().position(|i| i.placement >= RELEASED_BASE).unwrap_or(items.items.len());
        let mut out: Vec<Item> = items.items.drain(own..).collect();
        for s in save.items.iter().filter(|s| s.released()) {
            if let Some(k) = out.iter().position(|i| i.placement == s.placement) {
                items.items.push(out.remove(k));
                continue;
            }
            let Some(ty) = types.iter().find(|t| t.name == s.name).cloned() else {
                warn!("sync point: no item type {} for item {}", s.name, s.placement);
                continue;
            };
            if items.release_as(s.placement, ty, s.position, s.rotation, Some(s.amount), s.delay).is_none() {
                continue;
            }
            made += 1;
            let item = items.items.last_mut().expect("just let out");
            (item.flags, item.state, item.action) = (s.flags, s.state, s.action);
            (item.leaving, item.gone, item.held) = (s.leaving, s.gone, s.held);
            s.onto(item);
            // (What hangs in a chest gets its model there, `show_contents`.)
            if !s.gone && s.inside.is_none() {
                models.push((s.name.clone(), s.placement, s.position));
            }
        }
        for mut item in out {
            debug!("sync point: item {} ({}) isn't out on the other machines: it goes", item.placement, item.ty.name);
            if let Some(m) = item.model.take() {
                world.commands().entity(m).try_despawn();
            }
        }
        for (k, s) in save.items.iter().enumerate() {
            let Some(item) = items.items.get(k) else { break };
            if !ItemSave::of(item).same_item(s) {
                left += 1;
                continue;
            }
            // What was taken or opened elsewhere is taken or opened here.
            match s.kind {
                1 if s.gone && !item.gone => items.free(s.placement, &mut world.commands()),
                1 if s.leaving && !item.leaving && !item.gone => items.items[k].leaving = true,
                2 if s.flags & USED != 0 && item.flags & USED == 0 => items.items[k].flags |= USED,
                3 if s.flags & USED != 0 && item.flags & USED == 0 && item.state == 0 => {
                    items.items[k].flags |= USED;
                    open_quietly(&mut items, k);
                }
                // Set off elsewhere, it falls here too.
                5 if s.flags & USED != 0 && item.flags & USED == 0 => items.items[k].flags |= USED,
                // What the mechanisms drive shows what theirs do.
                4 => items.items[k].flags = s.flags,
                _ => {}
            }
            let item = &mut items.items[k];
            // Gone on both: nothing more to it.
            if item.gone && s.gone {
                continue;
            }
            // Its critter died elsewhere: it's let go of here.
            if item.held && !s.held {
                item.held = false;
            }
            // Its timing and place, where it's otherwise the same.
            let alike = (item.flags, item.leaving, item.gone, item.held) == (s.flags, s.leaving, s.gone, s.held)
                && (matches!(s.kind, 1..=5) || (item.state, item.action) == (s.state, s.action));
            if !alike {
                left += 1;
                continue;
            }
            if (item.state, item.action) != (s.state, s.action) {
                item.play(s.action);
                item.state = s.state;
            }
            let was = item.position;
            s.onto(item);
            // A powerup lying somewhere else (thrown, or let go of): its
            // model goes there.
            if s.kind == 1 && was != s.position && s.inside.is_none() && let Some(m) = item.model {
                moved.push((m, s.position));
            }
        }
        left += items.items.len().abs_diff(save.items.len());
    });
    world.flush();
    if !models.is_empty() && world.contains_resource::<ContentModels>() {
        world.resource_scope(|world, contents: Mut<ContentModels>| {
            for (name, placement, at) in &models {
                contents.spawn(name, Transform::from_translation(Vec3::from(*at)), *placement, &mut world.commands());
            }
        });
        world.flush();
    }
    for (model, at) in moved {
        if let Some(mut t) = world.get_mut::<Transform>(model) {
            t.translation = Vec3::from(at);
        }
    }
    if made > 0 {
        info!("sync point: {made} items let out on another machine are out here");
    }
    if left > 0 {
        info!("sync point: {left} items stay as this machine has them");
    }
}

/// `GDL_DESYNC_AT=<tick>:item|door|chest` (testing the sync points,
/// `online.rs`): on this machine alone the first powerup still there is
/// taken, the first shut door opens, or the first locked chest does.
pub(crate) fn test_diverge(world: &mut World, what: &str) {
    if !world.contains_resource::<LevelItems>() {
        return;
    }
    world.resource_scope(|world, mut items: Mut<LevelItems>| {
        let fresh = |i: &Item| !i.gone && !i.leaving && i.flags & USED == 0 && i.state == 0;
        let found = match what {
            "item" => items.items.iter().position(|i| i.class() == ItemClass::Powerup && fresh(i)),
            "door" => items.items.iter().position(|i| i.class() == ItemClass::Door && fresh(i)),
            _ => items.items.iter().position(|i| i.class() == ItemClass::Container && i.flags & LOCKED != 0 && fresh(i)),
        };
        let Some(k) = found else {
            warn!("GDL_DESYNC_AT: no {what} left to change");
            return;
        };
        info!("GDL_DESYNC_AT: {what} {} ({})", items.items[k].placement, items.items[k].ty.name);
        match what {
            "item" => {
                let placement = items.items[k].placement;
                items.free(placement, &mut world.commands());
            }
            "door" => items.items[k].flags |= USED,
            _ => {
                items.items[k].flags |= USED;
                open_quietly(&mut items, k);
            }
        }
    });
    world.flush();
}

/// [`open_chest`] with no sound: a chest a key opened on another machine.
fn open_quietly(items: &mut LevelItems, i: usize) {
    let chest = &mut items.items[i];
    chest.play(1.min(chest.action_count().saturating_sub(1)));
    if chest.ty.subtype == CHEST_EXP {
        chest.flags |= ALWAYS_ACTIVE;
        return;
    }
    items.release_contents(i);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(kind: u16) -> Shape {
        Shape {
            kind,
            radius: 1.0,
            reach: 2.0,
            half: [3.0, 1.0],
            centre: [0.0, 1.0, 0.0],
            axes: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        }
    }

    fn obstacle(subtype: i32) -> ItemType {
        ItemType {
            class: ItemClass::Obstacle,
            subtype,
            name: String::new(),
            choices: Vec::new(),
            extent: [15.0, 20.0, 0.0, 0.0],
            center_offset: [0.0; 3],
            value: 0,
            amount: 0,
            armor: -1,
            hit_points: 0,
            flags: 0,
            duration: 0,
            raw: [0; 0x50],
        }
    }

    /// Exits go to level ids, which the realms' records turn into folders.
    #[test]
    fn exits_go_to_the_folders_their_ids_load() {
        let mut order = LevelOrder::default();
        order.add_names(["A1", "A6", "A2", "A3", "A4", "A5"]);
        order.add_names(["S1", "S2", "S3"]);
        let tower = crate::quest::TOWER as usize;
        // The tower's second castle portal; its sixth, the boss.
        assert_eq!(exit_goes_to(tower, 0, false, Some("a2"), &order).as_deref(), Some("levelA6"));
        assert_eq!(exit_goes_to(tower, 0, false, Some("a6"), &order).as_deref(), Some("levelA5"));
        // A realm without records here: the folder the code names.
        assert_eq!(exit_goes_to(tower, 0, false, Some("g1"), &order).as_deref(), Some("levelG1"));
        // A secret exit; E1 on to E2; the castle's own exits to the tower.
        assert_eq!(exit_goes_to(1, 1, true, Some("S3"), &order).as_deref(), Some("levelS3"));
        assert_eq!(exit_goes_to(REALM_E, 0, false, None, &order).as_deref(), Some("levelE2"));
        assert_eq!(exit_goes_to(1, 1, false, Some("A3"), &order).as_deref(), Some(crate::frontend::TOWER));
    }

    #[test]
    fn a_rock_fall_spins_and_drops_out_of_the_level() {
        let mut items = LevelItems { realm: 2, ..default() };
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let placement = items.add(obstacle(ROCK_FALL), [5.0, 30.0, -2.0], identity, None, 0);
        let item = items.items.iter_mut().find(|i| i.placement == placement).unwrap();
        // Two units a second slower each update, from rest: after a second
        // (30 updates) it's going 60 down and has fallen 31.
        for _ in 0..30 {
            assert!(!fall(item, 1.0 / 30.0, -10.0));
        }
        assert_eq!(item.falling.map(|v| v[1]), Some(-60.0));
        assert!((item.position[1] - (30.0 - 31.0)).abs() < 1e-3, "{:?}", item.position);
        assert_eq!((item.position[0], item.position[2]), (5.0, -2.0));
        // Spinning about its X and Z by its slot's steps (20° a second each),
        // its matrix still a rotation; its touch centre follows it.
        let r = item.rotation;
        let det = r[0] * (r[4] * r[8] - r[5] * r[7]) - r[1] * (r[3] * r[8] - r[5] * r[6]) + r[2] * (r[3] * r[7] - r[4] * r[6]);
        assert!((det - 1.0).abs() < 1e-4 && r != identity, "{r:?}");
        // (Its centre is 1 up the item's own Y: row 1 of its matrix.)
        assert!((0..3).all(|k| (item.shape.centre[k] - (item.position[k] + r[3 + k])).abs() < 1e-4), "{:?}", item.shape.centre);
        // Gone once 200 below the kill height.
        let mut n = 0;
        while !fall(item, 1.0 / 30.0, -10.0) {
            n += 1;
            assert!(n < 300);
        }
        assert!(item.position[1] < -210.0);
    }

    #[test]
    fn first_clips_go_round_until_the_action_changes() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let mut items = LevelItems::default();
        let key = ItemType { class: ItemClass::Powerup, subtype: 2, ..obstacle(0) };
        let k = items.add(key, [0.0; 3], identity, None, 0);
        let item = items.items.iter_mut().find(|i| i.placement == k).unwrap();
        // The key's ACTIVE has no loop flag, but it's the clip the build
        // started: round it goes, till another action starts.
        assert!(item.loops(false));
        item.play(1);
        assert!(!item.loops(false) && item.loops(true));
        // A pad never goes round; an exit's waiting and open actions do.
        let pad = ItemType { class: ItemClass::Trigger, ..obstacle(0x18) };
        let p = items.add(pad, [0.0; 3], identity, None, 0);
        assert!(!items.items.iter().find(|i| i.placement == p).unwrap().loops(true));
        let exit = ItemType { class: ItemClass::Exit, ..obstacle(0) };
        let e = items.add(exit, [0.0; 3], identity, None, 0);
        let item = items.items.iter_mut().find(|i| i.placement == e).unwrap();
        let by_action: Vec<bool> = (0..5)
            .map(|a| {
                item.play(a);
                item.loops(false)
            })
            .collect();
        assert_eq!(by_action, [true, true, false, true, false]);
    }

    /// What the touch handler reports to (nothing seen yet).
    fn out(seen: &Hints) -> Out<'_> {
        Out {
            sounds: Vec::new(),
            voices: Vec::new(),
            poison: Vec::new(),
            hints: Vec::new(),
            messages: Vec::new(),
            sparkle: None,
            effects: Vec::new(),
            woken: Vec::new(),
            notices: Vec::new(),
            seen,
            slot: 0,
            scrolls: String::new(),
            now: 0.0,
            realm: 1,
            coins: 0,
            secret_exit: None,
            shared: Vec::new(),
        }
    }

    /// A runestone, a gem and a gargoyle piece go to every hero in play,
    /// each on its own record: once, and never past its own need.
    #[test]
    fn shared_pickups_count_once_on_each_heros_own_record() {
        let seen = Hints::default();
        let mut out = out(&seen);
        let (mut picker, mut friend) = (PlayerState::default(), PlayerState::default());
        // The friend is one short of its need on this gem's counter (4).
        let counter = quest::GEM_COUNTERS[0].unwrap();
        friend.quest.crystals[counter] = quest::CRYSTALS_NEEDED[counter] - 1;
        for (subtype, mut amount) in [(10, 3), (GEM, 0), (GARGOYLE_PIECE, 0)] {
            assert!(pick_up(&mut picker, subtype, 0, "X", &mut amount, 0.0, 0, &mut out));
        }
        assert_eq!(out.shared, vec![(10, 3), (GEM, 0), (GARGOYLE_PIECE, 0)]);
        for _ in 0..2 {
            for &(subtype, amount) in &out.shared {
                share_pickup(&mut friend, subtype, amount, 1.0);
            }
        }
        assert_eq!(friend.runestones, vec![3], "the stone once");
        assert_eq!(friend.quest.crystals[counter], quest::CRYSTALS_NEEDED[counter], "up to the need, no further");
        assert_eq!(friend.quest.gargoyle[0], 2);
        assert_eq!((picker.quest.crystals[counter], picker.quest.gargoyle[0]), (1, 1), "the picker's own count");
    }

    /// In the secret realm gold is a coin, counted with no hint; elsewhere
    /// 25 or more raises the gold hint.
    #[test]
    fn secret_realm_gold_is_a_coin() {
        let seen = Hints::default();
        let mut state = PlayerState::default();
        let mut out = Out { realm: SECRET_REALM, ..out(&seen) };
        let mut amount = 0;
        assert!(pick_up(&mut state, GOLD, 0, "COIN_JACKAL", &mut amount, 0.0, 0, &mut out));
        assert_eq!((out.coins, out.hints.len()), (1, 0));
        assert_eq!(out.sounds.first().map(|s| s.name.as_str()), Some("S_PKUPGOLD1"));
        let mut out = super::tests::out(&seen);
        let mut amount = 50;
        assert!(pick_up(&mut state, GOLD, 0, "TREAS_GOLD", &mut amount, 0.0, 0, &mut out));
        assert_eq!((out.coins, out.hints.as_slice()), (0, [Hint::CollectGold].as_slice()));
        assert_eq!(state.gold, 50);
    }

    /// A level left through a secret exit is kept as it was left — what
    /// was taken or opened, the exit — and laid on the level built afresh.
    #[test]
    fn a_level_kept_through_a_secret_exit_comes_back_as_left() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let door = ItemType { class: ItemClass::Door, ..obstacle(0) };
        let level = [
            (powerup(GOLD, "COIN", 0), 1),
            (powerup(KEY, "KEY", 1), 2),
            (door.clone(), 3),
            (door, 4),
            (ItemType { class: ItemClass::Container, ..obstacle(0x2E) }, 5),
            (ItemType { class: ItemClass::Exit, ..obstacle(SECRET_EXIT) }, 6),
        ];
        let build = || {
            let mut items = LevelItems::default();
            for (ty, placement) in level.iter().cloned() {
                let p = items.add(ty, [0.0; 3], identity, None, 0);
                items.items.iter_mut().find(|i| i.placement == p).unwrap().placement = placement;
            }
            items
        };
        let mut items = build();
        let at = |items: &mut LevelItems, p: usize| items.items.iter().position(|i| i.placement == p).unwrap();
        // The coin taken, a door opened, the chest opened; the gold it let
        // out lies about (not the level's own: not kept).
        let i = at(&mut items, 1);
        items.items[i].gone = true;
        let i = at(&mut items, 3);
        items.items[i].flags |= USED;
        let i = at(&mut items, 5);
        items.items[i].state = 2;
        items.add(powerup(GOLD, "TREAS_GOLD", 100), [0.0; 3], identity, None, 0);
        let (gone, opened) = items.kept(6);
        assert_eq!((gone.as_slice(), opened.as_slice()), ([1, 5, 6].as_slice(), [3].as_slice()));
        let mut fresh = build();
        assert_eq!(fresh.restore(&gone, &opened), (3, 1));
        let state = |items: &mut LevelItems, p: usize| {
            let i = at(items, p);
            (items.items[i].gone, items.items[i].flags & USED != 0)
        };
        assert_eq!(
            [1, 2, 3, 4, 5, 6].map(|p| state(&mut fresh, p)),
            [(true, false), (false, false), (false, true), (false, false), (true, false), (true, false)]
        );
    }

    /// The monsters' item test: a door, a chest and a standing generator
    /// stop a move into them; an open door, a powerup, a broken generator
    /// and a move away don't; a flier passes over a chest.
    #[test]
    fn items_stop_monsters_as_the_game_does() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        // A door's box: 3.5 wide either way, 1.0 deep.
        let boxed = |class: ItemClass| {
            let mut ty = ItemType { class, extent: [3.7, 5.0, 3.5, 1.0], ..obstacle(0) };
            ty.raw[8] = 3;
            ty
        };
        let stopped = |items: &LevelItems, enemy: i32, from_z: f32, to_z: f32, makes: Option<i32>| {
            let mut watch = ItemWatch::default();
            let kind = (enemy, 1.0, 0.25);
            matches!(
                items.stops_monster(&mut watch, kind, [0.0, 1.0, from_z], [0.0, 1.0, to_z], true, &|_| true, &|_| makes),
                Some(MonsterItem::Stops(_))
            )
        };
        let mut items = LevelItems::default();
        items.add(boxed(ItemClass::Door), [0.0; 3], identity, None, 0);
        // Into the door (its depth and half the monster's radius: 1.5);
        // short of it; away from it.
        assert!(stopped(&items, 4, -3.0, -1.2, None));
        assert!(!stopped(&items, 4, -3.0, -2.0, None));
        assert!(!stopped(&items, 4, -1.0, -1.3, None));
        // Open, it's no longer there to touch.
        items.items[0].state = 2;
        assert!(!stopped(&items, 4, -3.0, -1.2, None));

        let mut items = LevelItems::default();
        items.add(boxed(ItemClass::Container), [0.0; 3], identity, None, 0);
        assert!(stopped(&items, 4, -3.0, -1.2, None));
        assert!(!stopped(&items, 0x1D, -3.0, -1.2, None), "a flier passes over a chest");

        let mut items = LevelItems::default();
        items.add(boxed(ItemClass::Generator), [0.0; 3], identity, None, 0);
        assert!(stopped(&items, 4, -3.0, -1.2, Some(4)));
        assert!(!stopped(&items, 4, -3.0, -1.2, None), "a broken generator's wreck");
        // A hero is stopped by it while it has strength, and walks
        // through its wreck (the touch handler's `+0xE2` test).
        let p = items.items[0].placement;
        assert!(items.in_way().contains(&p));
        items.spend_generator(p);
        assert!(!items.in_way().contains(&p), "a broken generator's wreck is walked through");

        let mut items = LevelItems::default();
        items.add(boxed(ItemClass::Powerup), [0.0; 3], identity, None, 0);
        assert!(!stopped(&items, 4, -3.0, -1.2, None));

        // Stopped, and standing still, it stays stopped by the same item;
        // far from every item it doesn't look again for a while.
        let mut items = LevelItems::default();
        items.add(boxed(ItemClass::Door), [0.0; 3], identity, None, 0);
        let mut watch = ItemWatch::default();
        let test = |watch: &mut ItemWatch, from_z: f32, to_z: f32, moving: bool| {
            items.stops_monster(watch, (4, 1.0, 0.25), [0.0, 1.0, from_z], [0.0, 1.0, to_z], moving, &|_| true, &|_| None).is_some()
        };
        let _ = &items;
        assert!(test(&mut watch, -3.0, -1.2, true));
        assert!(test(&mut watch, -1.2, -1.2, false));
        let mut watch = ItemWatch::default();
        assert!(!test(&mut watch, -30.0, -29.75, true));
        assert_eq!(watch.wait, 30);

        // A damage tile that's out (state 2, its hurting flag set) hurts a
        // type 3 monster walking onto it, stops a type 4, and is nothing
        // to either while it's in.
        let mut items = LevelItems::default();
        let mut tile = boxed(ItemClass::DamageTile);
        tile.raw[0x40] = 12;
        tile.flags = USED;
        items.add(tile, [0.0; 3], identity, None, 0);
        let onto = |items: &LevelItems, enemy: i32| {
            let mut watch = ItemWatch::default();
            items.stops_monster(&mut watch, (enemy, 1.0, 0.25), [0.0, 1.0, -3.0], [0.0, 1.0, -1.2], true, &|_| true, &|_| None)
        };
        assert_eq!((onto(&items, 3), onto(&items, 4)), (None, None));
        items.items[0].state = 2;
        assert_eq!(onto(&items, 3), Some(MonsterItem::Hurts(12.0)));
        assert!(matches!(onto(&items, 4), Some(MonsterItem::Stops(_))));
        assert_eq!(onto(&items, 0x1E), None);
    }

    /// A locked chest of `subtype` holding `contents` (`count` of them) at
    /// the origin, and its index.
    fn chest(items: &mut LevelItems, subtype: i32, contents: ItemType, count: i16) -> usize {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let ty = ItemType { class: ItemClass::Container, flags: LOCKED | 6, extent: [3.9, 2.0, 1.2, 1.0], ..obstacle(subtype) };
        let p = items.add(ty, [0.0; 3], identity, None, 0);
        let i = items.items.iter().position(|i| i.placement == p).unwrap();
        let c = &mut items.items[i];
        c.contents = Some(contents);
        c.params = PlacementParams::Container { contents: Some(0), param: count };
        c.hangs = true;
        i
    }

    fn powerup(subtype: i32, name: &str, amount: i16) -> ItemType {
        ItemType { class: ItemClass::Powerup, name: name.into(), amount, extent: [0.5, 2.0, 0.0, 0.0], ..obstacle(subtype) }
    }

    #[test]
    fn a_chest_lets_out_its_contents_and_goes_with_them() {
        let seen = Hints::default();
        let mut out = out(&seen);
        let mut state = PlayerState::default();
        let mut items = LevelItems::default();
        let c = chest(&mut items, 0x2E, powerup(GOLD, "TREAS_GOLD", 200), 0);
        // A key opens it: the gold hangs in it, out of reach on its own,
        // and can't be picked up for 30 fields.
        open_chest(&mut items, c, &mut out);
        let held = items.items[c].holds.expect("the chest holds what came out");
        let g = items.items.iter().position(|i| i.placement == held).unwrap();
        assert_eq!(items.items[g].inside, Some(items.items[c].placement));
        assert_eq!((items.items[g].amount, items.items[g].delay), (200, CONTENTS_DELAY));
        assert!(!LevelItems::view_of(&items.items[g]).live);
        // Shut, it blocks; open, the hero walks in and takes the gold, and
        // the chest goes with it, both after 15 fields.
        let mut picked = false;
        let at = items.items[c].shape.centre;
        assert!(matches!(touch(&mut items, c, &mut state, at, at, &mut picked, &mut out), Touch::Block));
        items.items[c].state = 2;
        assert!(matches!(touch(&mut items, c, &mut state, at, at, &mut picked, &mut out), Touch::Pass));
        assert_eq!(state.gold, 200);
        for i in [c, g] {
            assert!(items.items[i].leaving && items.items[i].timer == RELEASED_LINGER, "{i}");
        }
    }

    /// Items let out as the level is played are numbered by what let them
    /// out — the same on every machine online, whatever order they came
    /// out in — and one already out isn't let out again.
    #[test]
    fn released_items_are_numbered_by_what_let_them_out() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let gold = || powerup(GOLD, "TREAS_GOLD", 100);
        let mut items = LevelItems::default();
        assert_eq!(items.release(Released::Contents(7), gold(), [0.0; 3], identity, None, 0), Some(RELEASED_BASE + 7));
        assert_eq!(items.release(Released::Contents(7), gold(), [0.0; 3], identity, None, 0), None);
        let loot = items.release(Released::Loot(7), gold(), [0.0; 3], identity, None, 0).unwrap();
        let drop = items.release(Released::Drop(7), gold(), [0.0; 3], identity, None, 0).unwrap();
        assert!(loot != drop && loot != RELEASED_BASE + 7 && drop != RELEASED_BASE + 7);
        assert_eq!(items.items.len(), 3);
    }

    /// A sync point's items (`resync.rs`): what any machine let out is out
    /// on all, where that machine has it; what a hero took on any is
    /// taken; and every machine ends with the same ones in the same order.
    #[test]
    fn a_sync_point_carries_the_items_let_out() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let (gold, food) = (powerup(GOLD, "TREAS_GOLD", 100), powerup(0x10, "FOOD_MEAT", 50));
        let saved = |items: &LevelItems| ItemsSave { items: items.items.iter().map(ItemSave::of).collect() };
        // The host broke barrel 3 (its food is out); the client opened
        // chest 5 first (its gold lies at 9, 0, 4), then broke the barrel
        // and ate the food, and has a coin of its own the host hasn't.
        let mut host = LevelItems::default();
        host.release(Released::Contents(3), food.clone(), [1.0, 0.0, 1.0], identity, None, 0);
        let mut client = LevelItems::default();
        client.release(Released::Contents(5), gold.clone(), [9.0, 0.0, 4.0], identity, None, 30);
        let eaten = client.release(Released::Contents(3), food.clone(), [1.0, 0.0, 1.0], identity, None, 0).unwrap();
        client.find_mut(eaten).unwrap().gone = true;
        let mut save = saved(&host);
        save.keep_progress(&saved(&client));
        assert_eq!(save.items.iter().map(|i| (i.placement, i.gone)).collect::<Vec<_>>(), [(RELEASED_BASE + 3, true), (RELEASED_BASE + 5, false)]);

        // Each machine takes it over. The client throws a coin only it
        // has (the host never reported it: say its report was late).
        client.release(Released::Loot(0), gold.clone(), [0.0; 3], identity, None, 0);
        let types = [gold, food];
        for mut machine in [host, client] {
            let mut world = World::new();
            machine.items.iter_mut().for_each(|i| i.model = None);
            world.insert_resource(machine);
            load_with(&mut world, &save, &types);
            let items = world.resource::<LevelItems>();
            let now: Vec<_> = items.items.iter().map(|i| (i.placement, i.ty.name.as_str(), i.gone, i.position, i.delay)).collect();
            assert_eq!(now, [(RELEASED_BASE + 3, "FOOD_MEAT", true, [1.0, 0.0, 1.0], 0), (RELEASED_BASE + 5, "TREAS_GOLD", false, [9.0, 0.0, 4.0], 30)]);
            assert_eq!(items.sync_hash(), {
                let mut again = World::new();
                again.insert_resource(LevelItems::default());
                load_with(&mut again, &save, &types);
                again.resource::<LevelItems>().sync_hash()
            });
        }
    }

    /// An item taken on one machine and freed by a sync point on another
    /// compares the same: gone is gone, however it went.
    #[test]
    fn a_gone_item_compares_alike_however_it_went() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let machine = || {
            let mut items = LevelItems::default();
            let p = items.add(powerup(GOLD, "TREAS_GOLD", 100), [2.0, 0.0, 2.0], identity, None, 0);
            (items, p)
        };
        // Taken here: it lingered (its clip running on) and went.
        let (mut taken, p) = machine();
        let item = taken.find_mut(p).unwrap();
        (item.leaving, item.frame, item.timer, item.gone) = (true, 15.0, -1, true);
        // Freed there, at once.
        let (mut freed, _) = machine();
        freed.find_mut(p).unwrap().gone = true;
        assert_eq!(taken.sync_hash(), freed.sync_hash());
        assert_ne!(taken.sync_hash(), machine().0.sync_hash());
    }

    /// An item a critter held and let go of on one machine (it died
    /// there) lies where it fell on every machine after a sync point.
    #[test]
    fn a_sync_point_carries_what_a_critter_let_go_of() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let key = powerup(KEY, "KEY", 1);
        let machine = || {
            let mut items = LevelItems::default();
            let k = items.add(key.clone(), [2.0, 0.0, 2.0], identity, None, 0);
            assert_eq!(items.hold_nearest([2.0, 0.0, 2.0]), Some(k));
            (items, k)
        };
        let saved = |items: &LevelItems| ItemsSave { items: items.items.iter().map(ItemSave::of).collect() };
        let (host, k) = machine();
        let (mut client, _) = machine();
        client.drop_held(k, [7.0, 0.0, -3.0], 30);
        let mut save = saved(&host);
        save.keep_progress(&saved(&client));
        let mut world = World::new();
        world.insert_resource(host);
        load_with(&mut world, &save, &[]);
        let items = world.resource::<LevelItems>();
        let item = items.find(k).unwrap();
        assert!(!item.held && item.delay == 30);
        assert_eq!((item.position, item.shape.centre), ([7.0, 0.0, -3.0], client.find(k).unwrap().shape.centre));
        assert_eq!(items.sync_hash(), client.sync_hash());
    }

    #[test]
    fn contents_grow_as_the_chest_opens() {
        assert_eq!(contents_scale(0, 0.0, 0), CONTENTS_SMALL);
        // Through the 50-frame opening: 0.2 + 0.8 × (frame + 1) / 50.
        assert!((contents_scale(1, 0.0, 50) - 0.216).abs() < 1e-5);
        assert!((contents_scale(1, 24.0, 50) - 0.6).abs() < 1e-5);
        assert_eq!(contents_scale(1, 49.0, 50), 1.0);
        assert_eq!(contents_scale(2, 0.0, 0), 1.0);
    }

    #[test]
    fn chests_by_what_they_hold() {
        let seen = Hints::default();
        let mut out = out(&seen);
        let gold_chest = ItemType { class: ItemClass::Container, name: "CHESTG1".into(), ..obstacle(GOLD_CHEST) };
        let key_ring = powerup(KEY, KEY_RING, 1);
        let mut items = LevelItems { gold_chest: Some(gold_chest), key_ring: Some(key_ring), ..default() };
        // A silver chest holding gold becomes a gold chest, its model the
        // gold-filled silver chest; the gold stays in it.
        let s = chest(&mut items, SILVER_CHEST, powerup(GOLD, "TREAS_JUNK", 10), 0);
        open_chest(&mut items, s, &mut out);
        let p = items.items[s].placement;
        assert_eq!((items.items[s].ty.subtype, items.items[s].amount, items.items[s].holds), (GOLD_CHEST, 10, None));
        assert_eq!(items.swaps, [(p, crate::population::SILVER_GOLD_CHEST)]);
        // More than one key comes as the key ring, as many as it says.
        let k = chest(&mut items, 0x2E, powerup(KEY, "KEY", 1), 3);
        open_chest(&mut items, k, &mut out);
        let held = items.items[k].holds.and_then(|h| items.find(h)).expect("keys hang in it");
        assert_eq!((held.ty.name.as_str(), held.amount), (KEY_RING, 3));
        // A Death is let out where the chest stands, and the open chest,
        // holding nothing, goes at once.
        let death = ItemType { class: ItemClass::EnemyInfo, name: "DEATH".into(), ..obstacle(0) };
        let d = chest(&mut items, 0x2E, death, 0);
        open_chest(&mut items, d, &mut out);
        assert_eq!(items.take_let_out().len(), 1);
        items.items[d].flags |= USED;
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let world = World::new();
        let mut commands = Commands::new(&mut queue, &world);
        update_items(&mut items, 1.0 / 30.0, &mut commands);
        assert!(items.items[d].gone);
        // A gold chest stays open with its gold; a chest without a node to
        // hang them on lets its contents out where it stands.
        assert!(!items.items[s].gone);
        let n = chest(&mut items, 0x2E, powerup(3, "HAM", 200), 0);
        items.items[n].hangs = false;
        let before = items.items.len();
        open_chest(&mut items, n, &mut out);
        assert_eq!((items.items.len(), items.items[n].holds), (before + 1, None));
        assert_eq!(items.items.last().map(|i| i.inside), Some(None));
    }

    #[test]
    fn falls_by_kind_and_their_sounds() {
        assert_eq!(fall_rates(LEAF_FALL), (1.0, 10f32.to_radians()));
        assert_eq!(fall_rates(ROCK_SINK), (2.0, 1f32.to_radians()));
        assert_eq!(fall_rates(SHOT_FALL), (2.0, 20f32.to_radians()));
        assert!(falls(ROCK_FALL) && falls(SHOT_FALL) && !falls(DEBRIS) && !falls(SAFE_ROCK));
        assert_eq!(rock_fall_sound(1, 0), Some("S_FALLAWAY"));
        assert_eq!(rock_fall_sound(6, 0), Some("S_ROCKBREAKF"));
        assert_eq!(rock_fall_sound(6, 1), Some("S_ROCKBREAKF2"));
        assert_eq!(rock_fall_sound(9, 4), Some("S_ICEBREAKY"));
        assert_eq!(rock_fall_sound(10, 0), None);
        assert_eq!(leaf_fall_sound(4), Some("S_LEAFBREAK"));
        assert_eq!(leaf_fall_sound(1), None);
    }

    #[test]
    fn cylinder_touch_and_slide() {
        let s = shape(1);
        // Out of reach, then just in reach walking in.
        assert!(contact(&s, false, [-3.0, 0.0, 0.0], [-2.6, 0.0, 0.0], 1.5, 2.5).is_none());
        let c = contact(&s, false, [-2.6, 0.0, 0.1], [-2.4, 0.0, 0.1], 1.5, 2.5).unwrap();
        assert!((c.clearance - (2.4f32.dhypot(0.1) - 1.0)).abs() < 1e-5);
        // Walking straight at it slides (almost) nowhere; walking away is
        // no touch at all.
        assert!(c.out[0] < -2.5);
        assert!(contact(&s, false, [-2.4, 0.0, 0.0], [-2.5, 0.0, 0.0], 1.5, 2.5).is_none());
        // Too far above.
        assert!(contact(&s, false, [-2.0, 6.0, 0.0], [-1.9, 6.0, 0.0], 1.5, 2.5).is_none());
        // Pads and exits are stood in, never pushed back.
        let c = contact(&s, true, [-2.4, 0.0, 0.0], [-2.5, 0.0, 0.0], 1.5, 2.5).unwrap();
        assert_eq!(c.out, [-2.5, 0.0, 0.0]);
    }

    #[test]
    fn box_pushes_out_the_short_way() {
        // A door 6 wide (X) and 2 deep (Z), reach 4 around its centre.
        let s = Shape { radius: 4.0, ..shape(3) };
        // Walking into its face along +Z is pushed back out along -Z.
        let c = contact(&s, false, [0.5, 0.0, -2.6], [0.5, 0.0, -2.4], 1.5, 2.5).unwrap();
        assert!((c.out[2] - -2.5).abs() < 1e-5 && (c.out[0] - 0.5).abs() < 1e-5, "{c:?}");
        // Beside the box: no touch though inside the radius.
        assert!(contact(&s, false, [4.6, 0.0, -2.4], [4.6, 0.0, -2.3], 1.5, 2.5).is_none());
    }

    #[test]
    fn pickup_and_ambient_sounds() {
        assert_eq!(power_sound(9, 0x100), ("S_GROW", 0xB4));
        assert_eq!(power_sound(9, 1), ("S_LEVITATEUP", 0x7F));
        assert_eq!(gold_sound(12, 50), "S_PKUPBRONZE1");
        assert_eq!(gold_sound(12, 100), "S_PKUPSILVER1");
        assert_eq!(gold_sound(12, 25), "S_PKUPGOLD1");
        assert_eq!(gold_sound(1, 50), "S_PICKUPMAGIC");
        // Full within the reach, gone at 1.5 × it.
        assert_eq!(ambient_near(10.0, 20.0), 1.0);
        assert_eq!(ambient_near(25.0, 20.0), 0.5);
        assert!(ambient_near(31.0, 20.0) < 0.0);
        assert_eq!(ambient_near(100.0, 2.0), 1.0);
        assert_eq!(ambient_volume(1.0, false, false), 224);
        assert_eq!(ambient_volume(0.5, false, false), 112);
        assert_eq!(ambient_volume(1.0, true, false), 16);
        assert_eq!(ambient_volume(0.05, false, true), 64);
        assert_eq!(ambient_volume(1.0, false, true), 255);
        let mut params = [0u8; 12];
        params[0..4].copy_from_slice(&15.0f32.to_le_bytes());
        let a = Ambient::of("s_waterfall", &params, Vec3::ZERO).unwrap();
        assert_eq!((a.name.as_str(), a.reach), ("S_WATERFALL", 15.0));
        params[4] = 1;
        assert!(Ambient::of("S_WATERFALL", &params, Vec3::ZERO).is_none());
    }

    /// A collision triangle with corners `a`, `b`, `c` (counter-clockwise
    /// round `normal`), its corners in the plane frame as the file has them.
    fn triangle(normal: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> CollisionTriangle {
        let mut t = CollisionTriangle { height_range: [i16::MIN, i16::MAX], frame_scale: 1.0, normal, origin: a, corners: [[0; 2]; 2] };
        for (k, v) in [b, c].iter().enumerate() {
            let p = t.to_plane([v[0] - a[0], v[1] - a[1], v[2] - a[2]]);
            t.corners[k] = [(p[0] * 64.0).round() as i16, (p[2] * 64.0).round() as i16];
        }
        t
    }

    #[test]
    fn secret_walls_block() {
        // A wall 10 wide and 10 high across z = 0, facing +Z, standing at
        // (0, 0, 20) unturned.
        let n = [0.0, 0.0, 1.0];
        let triangles = vec![
            triangle(n, [-5.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 10.0, 0.0]),
            triangle(n, [-5.0, 0.0, 0.0], [5.0, 10.0, 0.0], [-5.0, 10.0, 0.0]),
        ];
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let w = Wall { triangles: triangles.into(), position: [0.0, 0.0, 20.0], rotation: identity };
        // Walking into it: pushed back out to a radius from it.
        let c = wall_contact(&w, [0.0, 0.0, 23.0], [0.0, 0.0, 21.0], 1.5).expect("a contact");
        assert!((c.out[2] - 21.5).abs() < 1e-3 && c.out[0].abs() < 1e-3, "{c:?}");
        // Out of reach, past its side, or walking away: none.
        assert!(wall_contact(&w, [0.0, 0.0, 25.0], [0.0, 0.0, 24.0], 1.5).is_none());
        assert!(wall_contact(&w, [9.0, 0.0, 23.0], [9.0, 0.0, 21.0], 1.5).is_none());
        assert!(wall_contact(&w, [0.0, 0.0, 21.0], [0.0, 0.0, 23.0], 1.5).is_none());
        // Turned half round (facing −Z), it blocks from the other side.
        let turned = [-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -1.0];
        let w = Wall { rotation: turned, ..w };
        let c = wall_contact(&w, [0.0, 0.0, 17.0], [0.0, 0.0, 19.0], 1.5).expect("a contact");
        assert!((c.out[2] - 18.5).abs() < 1e-3, "{c:?}");
    }

    #[test]
    fn sphere_reach_is_3d() {
        // A sphere at height 1 reaching 2.5 (its radius and the hero's)
        // touches the hero's collision centre — 2.5 above its feet — 2
        // above it (feet at 0.5), not 3 (feet at 1.5).
        let s = shape(2);
        assert!(contact(&s, true, [0.0, 0.5, 0.0], [0.0, 0.5, 0.0], 1.5, 2.5).is_some());
        assert!(contact(&s, true, [0.0, 1.5, 0.0], [0.0, 1.5, 0.0], 1.5, 2.5).is_none());
    }

    #[test]
    fn touches_reach_from_the_collision_centre() {
        // A pad's centre 2.4 below the hero's feet and 7.9 above them are
        // both within its reach of 3 and the hero's 2.5 from 2.5 up: the
        // window is 3 below the feet to 8 above.
        let s = Shape { reach: 3.0, ..shape(1) };
        let at = |feet: f32| contact(&s, true, [0.0, feet, 0.0], [0.0, feet, 0.0], 1.5, 2.5).is_some();
        assert!(at(1.0 + 2.4) && at(1.0 - 7.9));
        assert!(!at(1.0 + 3.1) && !at(1.0 - 8.1));
    }
}
