//! Where Gauntlet Dark Legacy (USA, Rev 0, `GUNE5D`) keeps what the warp
//! needs, from gauntlet-rust's `docs/`:
//!
//! - player records: 4 × `0x335C` at `0x802754C0` (`items.md`, "The player
//!   record"); class `+0x0C` (`frontend.md`, "Changing class"), state
//!   `+0xE8` (1 alive, 4 leaving, 5 left, 8 dying), name `+0xA80`;
//! - the hero's frame: a RenderWare-style matrix at `+0x14` — right
//!   `+0x14`, up `+0x24`, at `+0x34`, position `+0x44` (`collision.md`:
//!   "feet (`+0x44`, the matrix translation at `+0x14` + `0x30`)"); the
//!   player update moves `+0x44` itself (`+0x44 += d`), so writing it moves
//!   the hero;
//! - the current level's `LEVL` record: pointer at `r13-0x72bc` (r13 =
//!   `0x8034B4E0`, so `0x80344224`; `monsters.md`), its name at `+0x08`
//!   (`level-population.md`: the game loads `"levels/level%s"` with it).

use crate::dolphin::Dolphin;

pub const PLAYERS: u32 = 0x8027_54C0;
pub const PLAYER_LEN: u32 = 0x335C;
pub const LEVEL_PTR: u32 = 0x8034_B4E0 - 0x72BC;

const CLASS: u32 = 0x0C;
const RIGHT: u32 = 0x14;
const UP: u32 = 0x24;
const AT: u32 = 0x34;
const FEET: u32 = 0x44;
/// The collision centre and top point the next update starts from
/// (`collision.md`: `FUN_8005a334` sets them from the feet + the class's
/// offsets `+0x844`/`+0x838` before the update, but the walls are swept
/// from where they were): moved with the feet, so a warp next to a wall
/// isn't pushed back to the old side.
const TOP: u32 = 0x54;
const CENTRE: u32 = 0x64;
const TOP_OFFSET: u32 = 0x838;
const CENTRE_OFFSET: u32 = 0x844;
const STATE: u32 = 0xE8;
const NAME: u32 = 0xA80;

pub const CLASSES: [&str; 17] =
    ["WAR", "VAL", "WIZ", "ARC", "DWF", "KNI", "SOR", "JES", "MIN", "FAL", "JAC", "TIG", "OGR", "UNI", "MED", "HYE", "SUM"];

pub fn player(p: u32) -> u32 {
    PLAYERS + p * PLAYER_LEN
}

/// The disc in Dolphin: its game id (`GUNE5D`) and revision.
pub fn disc(d: &Dolphin) -> Result<(String, u8), String> {
    let id = d.read(0x8000_0000, 8)?;
    Ok((String::from_utf8_lossy(&id[..6]).into_owned(), id[7]))
}

/// Refuses anything but the disc the addresses are for.
pub fn check_disc(d: &Dolphin, force: bool) -> Result<(), String> {
    let (id, rev) = disc(d)?;
    if !id.starts_with("GUN") {
        return Err(format!("Dolphin is running {id:?}, not Gauntlet Dark Legacy"));
    }
    if (id != "GUNE5D" || rev != 0) && !force {
        return Err(format!(
            "this is {id} Rev {rev}; the addresses are the USA Rev 0 disc's (your reference dump). \
             Boot the Rev 0 disc, or add --force to try anyway"
        ));
    }
    Ok(())
}

/// The level being played, as the port names it (`levelA1`), if a level is
/// loaded.
pub fn level(d: &Dolphin) -> Option<String> {
    let rec = d.u32(LEVEL_PTR).ok()?;
    if !(0x8000_0000..0x8180_0000).contains(&rec) {
        return None;
    }
    let name = d.cstring(rec + 0x08, 16).ok()?;
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    Some(if name.to_ascii_lowercase().starts_with("level") { name } else { format!("level{name}") })
}

pub struct Hero {
    #[allow(dead_code)]
    pub slot: u32,
    pub name: String,
    pub class: Option<&'static str>,
    pub state: u32,
    pub feet: [f32; 3],
    /// Degrees, the port's way: 0 faces +Z, 90 faces +X (from the matrix's
    /// "at" row).
    pub facing: f32,
}

impl Hero {
    pub fn in_play(&self) -> bool {
        matches!(self.state, 1 | 4 | 8)
    }

    pub fn state_text(&self) -> &'static str {
        match self.state {
            0 => "not in game",
            1 => "alive",
            4 => "leaving by an exit",
            5 => "left",
            8 => "dying",
            0xB => "out",
            _ => "?",
        }
    }
}

/// Warps and keeps writing the spot for `ms`, so the frames in between
/// (the update moving the feet by its displacement, the walls pushing back)
/// can't take the hero off it; then says how far off it ended.
pub fn warp_held(d: &Dolphin, p: u32, feet: [f32; 3], facing: Option<f32>, ms: u64) -> Result<f32, String> {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < until {
        warp(d, p, feet, facing)?;
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    let h = hero(d, p)?;
    Ok(((h.feet[0] - feet[0]).powi(2) + (h.feet[1] - feet[1]).powi(2) + (h.feet[2] - feet[2]).powi(2)).sqrt())
}

pub fn hero(d: &Dolphin, p: u32) -> Result<Hero, String> {
    let r = player(p);
    let c = d.u32(r + CLASS)?;
    let at = [d.f32(r + AT)?, d.f32(r + AT + 8)?];
    Ok(Hero {
        slot: p,
        name: d.cstring(r + NAME, 8)?,
        class: CLASSES.get(c as usize).copied(),
        state: d.u32(r + STATE)?,
        feet: [d.f32(r + FEET)?, d.f32(r + FEET + 4)?, d.f32(r + FEET + 8)?],
        facing: at[0].atan2(at[1]).to_degrees().rem_euclid(360.0),
    })
}

/// Moves the hero's feet there (and its collision centre and top point
/// with them), and turns it when `facing` is given.
pub fn warp(d: &Dolphin, p: u32, feet: [f32; 3], facing: Option<f32>) -> Result<(), String> {
    let r = player(p);
    for (i, v) in feet.iter().enumerate() {
        d.put_f32(r + FEET + 4 * i as u32, *v)?;
    }
    for (point, offset) in [(TOP, TOP_OFFSET), (CENTRE, CENTRE_OFFSET)] {
        for i in 0..3u32 {
            let o = d.f32(r + offset + 4 * i)?;
            // Sanity: the offsets are small (0, 4.4, 0) and (0, 2.5, 0).
            let o = if o.is_finite() && o.abs() < 20.0 { o } else { 0.0 };
            d.put_f32(r + point + 4 * i, feet[i as usize] + o)?;
        }
    }
    if let Some(deg) = facing {
        let (s, c) = deg.to_radians().sin_cos();
        for (row, v) in [(RIGHT, [c, 0.0, -s]), (UP, [0.0, 1.0, 0.0]), (AT, [s, 0.0, c])] {
            for (i, x) in v.iter().enumerate() {
                d.put_f32(r + row + 4 * i as u32, *x)?;
            }
        }
    }
    Ok(())
}
