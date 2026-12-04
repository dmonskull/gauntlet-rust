//! Feeding Dolphin input by script through its pipe controller: Dolphin
//! (Linux/macOS) reads each FIFO in `<user dir>/Pipes/` as a pad device
//! (`Pipe/0/<name>`) taking lines like `PRESS A`, `RELEASE A`,
//! `SET MAIN 0.5 1` (sticks 0..1, centre 0.5) and `SET L 1`. The FIFO must
//! exist before Dolphin starts, and the GameCube port mapped to it once in
//! Controllers → Configure.
//!
//! The script is the port's own (`GDL_STICK`, `GDL_BUTTONS`): the names
//! map to the GameCube buttons as `player.rs`'s table has them — attack A,
//! power Y, turbo B, magic X, charge L, strafe R, combo Z, the D-pad.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const PIPE_NAME: &str = "gdl";

/// Dolphin's Pipes folders (Flatpak first, then native).
pub fn pipe_dirs() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    vec![
        home.join(".var/app/org.DolphinEmu.dolphin-emu/data/dolphin-emu/Pipes"),
        home.join(".local/share/dolphin-emu/Pipes"),
        home.join(".dolphin-emu/Pipes"),
    ]
}

/// The folder Dolphin uses: the first whose parent (Dolphin's user folder)
/// exists.
pub fn pipe_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("GDL_PIPE") {
        return Some(PathBuf::from(p));
    }
    pipe_dirs().into_iter().find(|d| d.parent().is_some_and(|p| p.is_dir())).map(|d| d.join(PIPE_NAME))
}

/// Makes the FIFO (once; Dolphin must be restarted after).
pub fn setup() -> Result<PathBuf, String> {
    let p = pipe_path().ok_or("can't find Dolphin's user folder (start Dolphin once first)")?;
    if p.exists() {
        return Ok(p);
    }
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: a plain mkfifo on a NUL-terminated path.
    if unsafe { libc::mkfifo(c.as_ptr(), 0o644) } != 0 {
        return Err(format!("mkfifo {}: {}", p.display(), std::io::Error::last_os_error()));
    }
    Ok(p)
}

pub fn gc_button(name: &str) -> Option<&'static str> {
    Some(match name {
        "attack" => "A",
        "power" => "Y",
        "turbo" => "B",
        "magic" => "X",
        "charge" => "L",
        "strafe" => "R",
        "combo" => "Z",
        "start" => "START",
        "up" => "D_UP",
        "down" => "D_DOWN",
        "left" => "D_LEFT",
        "right" => "D_RIGHT",
        _ => return None,
    })
}

/// `GDL_BUTTONS`: `name` (whole run) or `name@from-to` (ticks, inclusive).
pub fn parse_buttons(spec: &str) -> Result<Vec<(&'static str, Option<(u64, u64)>)>, String> {
    spec.split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|item| {
            let item = item.trim();
            let (name, range) = match item.split_once('@') {
                Some((n, w)) => {
                    let (a, b) = w.split_once('-').unwrap_or((w, w));
                    let a: u64 = a.trim().parse().map_err(|_| format!("{item:?}: ticks are numbers"))?;
                    let b: u64 = b.trim().parse().map_err(|_| format!("{item:?}: ticks are numbers"))?;
                    (n, Some((a, b)))
                }
                None => (item, None),
            };
            let b = gc_button(name.trim()).ok_or_else(|| {
                format!("button {name:?}: one of attack power turbo magic charge strafe combo start up down left right")
            })?;
            Ok((b, range))
        })
        .collect()
}

pub struct Pad {
    file: std::fs::File,
    held: Vec<&'static str>,
}

impl Pad {
    pub fn open() -> Result<Self, String> {
        let p = pipe_path().ok_or("no Dolphin pipe (gdl-warp setup)")?;
        if !p.exists() {
            return Err(format!("no pipe at {} — run `gdl-warp setup` and restart Dolphin", p.display()));
        }
        let file = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&p).map_err(|e| {
            if e.raw_os_error() == Some(libc::ENXIO) {
                format!(
                    "Dolphin isn't reading {} — in Dolphin: Controllers → Port 1 Configure → Device = Pipe/0/{PIPE_NAME}, map the buttons (gdl-warp setup shows how)",
                    p.display()
                )
            } else {
                format!("{}: {e}", p.display())
            }
        })?;
        Ok(Pad { file, held: Vec::new() })
    }

    fn send(&mut self, line: &str) -> Result<(), String> {
        writeln!(self.file, "{line}").map_err(|e| format!("pipe: {e}"))
    }

    /// The port's stick (x right, y forward, −1..1) as Dolphin's 0..1.
    pub fn stick(&mut self, v: [f32; 2]) -> Result<(), String> {
        let f = |a: f32| (a.clamp(-1.0, 1.0) + 1.0) / 2.0;
        self.send(&format!("SET MAIN {:.3} {:.3}", f(v[0]), f(v[1])))
    }

    pub fn set_buttons(&mut self, now: &[&'static str]) -> Result<(), String> {
        for b in self.held.clone() {
            if !now.contains(&b) {
                self.send(&format!("RELEASE {b}"))?;
            }
        }
        for b in now {
            if !self.held.contains(b) {
                self.send(&format!("PRESS {b}"))?;
            }
        }
        self.held = now.to_vec();
        Ok(())
    }

    pub fn release_all(&mut self) -> Result<(), String> {
        self.set_buttons(&[])?;
        self.stick([0.0, 0.0])
    }
}

/// Plays the script for `ticks` game ticks (30 a second), calling `each`
/// on every tick (to sample the hero). Dolphin is driven by the clock, not
/// frame by frame: a tick or two either way.
pub fn play(
    pad: Option<&mut Pad>,
    stick: Option<[f32; 2]>,
    buttons: &[(&'static str, Option<(u64, u64)>)],
    ticks: u64,
    mut each: impl FnMut(u64),
) -> Result<(), String> {
    let start = Instant::now();
    let mut pad = pad;
    if let (Some(p), Some(s)) = (pad.as_deref_mut(), stick) {
        p.stick(s)?;
    }
    for t in 0..=ticks {
        if let Some(p) = pad.as_deref_mut() {
            let now: Vec<&'static str> =
                buttons.iter().filter(|(_, r)| r.is_none_or(|(a, b)| (a..=b).contains(&t))).map(|(b, _)| *b).collect();
            p.set_buttons(&now)?;
        }
        each(t);
        let due = start + Duration::from_secs_f64((t + 1) as f64 / 30.0);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
    Ok(())
}
