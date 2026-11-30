//! gdl-warp — put the hero on the same spot in Dolphin (the original game)
//! and in gauntlet-rust, so a place can be played in both and compared.
//! `gdl-warp help` lists the commands.

#[cfg(not(target_os = "linux"))]
compile_error!("gdl-warp reads Dolphin's memory the Linux way (process_vm_readv); it builds on Linux only");

mod dolphin;
mod game;
mod pipe;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use dolphin::Dolphin;

const HELP: &str = "\
gdl-warp — the same spot in Dolphin and in gauntlet-rust

  gdl-warp where                 where the heroes stand in Dolphin (and the port command for it)
  gdl-warp to X,Y,Z[,DEG]        move the Dolphin hero there (DEG: facing, 0 = +Z, 90 = +X)
  gdl-warp save NAME             remember where the Dolphin hero stands, as NAME
  gdl-warp go NAME [--rust]      move the Dolphin hero to NAME; --rust also starts the port there
  gdl-warp rust NAME|LEVEL X,Y,Z[,DEG] [HERO]   start only the port there (tools/session.sh)
  gdl-warp from-log [LOG]        move the Dolphin hero to the port's last F8 spot
  gdl-warp watch [--csv FILE]    print the Dolphin hero's position as it moves (Ctrl+C stops)
  gdl-warp list | forget NAME    the saved spots
  gdl-warp peek ADDR [N] [f32|u32|u16|u8|hex|str]
                                 read N values at ADDR from the game's RAM (only reads). ADDR is
                                 hex (8034B4E0), r13-0x6b20 / r2-0x4834, sums, and [..] to read a
                                 pointer: [[r13-0x6b20]+0x1c]+0x80

  gdl-warp compare SPOT [--at TICKS] [--stick X,Y] [--buttons SPEC] [--tag NAME]
      the whole test, hands-free: warps Dolphin to SPOT, plays the input there, screenshots
      the screen at TICKS (30 a second, default 90), then runs the port on the same spot with
      the same input and its own screenshot. Both pictures, Dolphin's path and the port's log
      go into tools/../target/compare/<time>__<tag>/.
      --buttons is the port's GDL_BUTTONS (attack@10-12,power...), --stick its GDL_STICK (0,1 = forward).
  gdl-warp serve                 leave running: runs the commands Claude drops in target/gdl-warp/inbox,
                                 and two repo jobs: gate (tools/gate.sh) and commit NAME [PATH...]
                                 (gate, stage code/docs only, commit with commit-msgs/NAME.txt, push)
  gdl-warp setup                 make Dolphin's input pipe (once; then restart Dolphin and map it)

  Options: --player N (1-4, default 1)   --force (not the USA Rev 0 disc)
           extra arguments after -- go to tools/session.sh (e.g. -- --immortal)

How to compare a spot
  1. In Dolphin, play to the level and stand where you want:  gdl-warp save gate
  2. gdl-warp go gate --rust      (Dolphin's hero goes back there, the port starts there)
  Or from the port: press F8 there, close it, then  gdl-warp from-log
  Dolphin must already be in that level: this moves the hero, it can't load a level.
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

#[derive(Default)]
struct Opts {
    pos: Vec<String>,
    player: u32,
    force: bool,
    rust: bool,
    csv: Option<PathBuf>,
    pass: Vec<String>,
    at: Option<u64>,
    stick: Option<String>,
    buttons: Option<String>,
    tag: Option<String>,
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--player" | "-p" => {
                let n: u32 = it.next().and_then(|v| v.parse().ok()).ok_or("--player takes 1-4")?;
                if !(1..=4).contains(&n) {
                    return Err("--player takes 1-4".into());
                }
                o.player = n - 1;
            }
            "--force" => o.force = true,
            "--rust" => o.rust = true,
            "--csv" => o.csv = Some(PathBuf::from(it.next().ok_or("--csv takes a file")?)),
            "--at" => o.at = Some(it.next().and_then(|v| v.parse().ok()).ok_or("--at takes ticks (30 a second)")?),
            "--stick" => o.stick = Some(it.next().ok_or("--stick X,Y")?.clone()),
            "--buttons" => o.buttons = Some(it.next().ok_or("--buttons SPEC")?.clone()),
            "--tag" => o.tag = Some(it.next().ok_or("--tag NAME")?.clone()),
            "--" => {
                o.pass = it.cloned().collect();
                break;
            }
            _ => o.pos.push(a.clone()),
        }
    }
    Ok(o)
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(cmd) = args.first() else {
        print!("{HELP}");
        return Ok(());
    };
    let o = parse(&args[1..])?;
    match cmd.as_str() {
        "help" | "-h" | "--help" => {
            print!("{HELP}");
            Ok(())
        }
        "where" => where_(&o),
        "to" => {
            let (feet, deg) = coords(o.pos.first().ok_or("to X,Y,Z[,DEG]")?)?;
            let d = attach(&o)?;
            warp_dolphin(&d, &o, None, feet, deg)
        }
        "save" => save(&o),
        "go" => go(&o),
        "rust" => rust_only(&o),
        "from-log" => from_log(&o),
        "watch" => watch(&o),
        "list" => list(),
        "peek" => peek(&o),
        "forget" => forget(&o),
        "compare" => compare(&o),
        "setup" => setup(),
        "serve" => serve(),
        other => Err(format!("unknown command {other:?} — try `gdl-warp help`")),
    }
}

fn attach(o: &Opts) -> Result<Dolphin, String> {
    let d = Dolphin::attach()?;
    game::check_disc(&d, o.force)?;
    Ok(d)
}

fn coords(s: &str) -> Result<([f32; 3], Option<f32>), String> {
    let v: Vec<f32> = s
        .trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .map(|x| x.trim().parse::<f32>().map_err(|_| format!("{x:?} in {s:?} isn't a number")))
        .collect::<Result<_, _>>()?;
    if !(3..=4).contains(&v.len()) {
        return Err(format!("{s:?}: give X,Y,Z or X,Y,Z,DEG"));
    }
    Ok(([v[0], v[1], v[2]], v.get(3).copied()))
}

fn spot_text(feet: [f32; 3], deg: Option<f32>) -> String {
    let base = format!("{:.2},{:.2},{:.2}", feet[0], feet[1], feet[2]);
    deg.map_or(base.clone(), |d| format!("{base},{d:.0}"))
}

// ---------------------------------------------------------------------------
// Dolphin

fn where_(o: &Opts) -> Result<(), String> {
    let d = attach(o)?;
    let (id, rev) = game::disc(&d)?;
    let level = game::level(&d);
    println!("Dolphin (pid {}): {id} Rev {rev}, level {}", d.pid, level.as_deref().unwrap_or("? (not in a level)"));
    for p in 0..4 {
        let h = game::hero(&d, p)?;
        if !h.in_play() && p != o.player {
            continue;
        }
        println!(
            "  player {}: {} {}  {}  at [{:.2}, {:.2}, {:.2}] facing {:.0}°",
            p + 1,
            if h.name.is_empty() { "—" } else { &h.name },
            h.class.unwrap_or("?"),
            h.state_text(),
            h.feet[0],
            h.feet[1],
            h.feet[2],
            h.facing
        );
        if p == o.player {
            println!(
                "  the port there:  tools/session.sh {} {} --warp {}",
                level.as_deref().unwrap_or("LEVEL"),
                h.class.unwrap_or("VAL"),
                spot_text(h.feet, Some(h.facing))
            );
        }
    }
    Ok(())
}

fn warp_dolphin(d: &Dolphin, o: &Opts, want_level: Option<&str>, feet: [f32; 3], deg: Option<f32>) -> Result<(), String> {
    let level = game::level(d);
    if let (Some(want), Some(now)) = (want_level, level.as_deref())
        && !want.eq_ignore_ascii_case(now)
    {
        return Err(format!("that spot is in {want}, Dolphin is in {now}: go to {want} in Dolphin first"));
    }
    if level.is_none() {
        return Err("Dolphin isn't in a level yet (start one, then warp)".into());
    }
    let h = game::hero(d, o.player)?;
    if !h.in_play() {
        return Err(format!("player {} isn't in play in Dolphin ({})", o.player + 1, h.state_text()));
    }
    let off = game::warp_held(d, o.player, feet, deg, 400)?;
    let after = game::hero(d, o.player)?;
    if off > 0.5 {
        println!("Dolphin: the game moved player {} {off:.2} off the spot after the warp", o.player + 1);
    }
    println!(
        "Dolphin: player {} moved from [{:.2}, {:.2}, {:.2}] to [{:.2}, {:.2}, {:.2}]{}",
        o.player + 1,
        h.feet[0],
        h.feet[1],
        h.feet[2],
        after.feet[0],
        after.feet[1],
        after.feet[2],
        deg.map_or(String::new(), |x| format!(", facing {x:.0}°"))
    );
    Ok(())
}

fn watch(o: &Opts) -> Result<(), String> {
    let d = attach(o)?;
    let mut csv = match &o.csv {
        Some(p) => {
            let mut f = std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()))?;
            writeln!(f, "seconds,level,x,y,z,facing").map_err(|e| e.to_string())?;
            Some(f)
        }
        None => None,
    };
    let start = std::time::Instant::now();
    let mut last = [f32::NAN; 3];
    println!("watching player {} (Ctrl+C to stop)", o.player + 1);
    loop {
        let h = game::hero(&d, o.player)?;
        let moved = (0..3).any(|i| (h.feet[i] - last[i]).abs() > 0.01) || last[0].is_nan();
        if moved {
            let t = start.elapsed().as_secs_f32();
            let level = game::level(&d).unwrap_or_else(|| "?".into());
            println!("{t:8.2}s  {level}  [{:.2}, {:.2}, {:.2}]  facing {:.0}°", h.feet[0], h.feet[1], h.feet[2], h.facing);
            if let Some(f) = csv.as_mut() {
                let _ = writeln!(f, "{t:.3},{level},{},{},{},{}", h.feet[0], h.feet[1], h.feet[2], h.facing);
            }
            last = h.feet;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------------------
// Saved spots: one per line, `name level x y z facing`

struct Spot {
    name: String,
    level: String,
    feet: [f32; 3],
    facing: f32,
}

fn spots_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("gdl-warp/spots.txt")
}

fn read_spots() -> Vec<Spot> {
    let text = std::fs::read_to_string(spots_path()).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 6 || l.starts_with('#') {
                return None;
            }
            let n = |i: usize| f[i].parse::<f32>().ok();
            Some(Spot { name: f[0].into(), level: f[1].into(), feet: [n(2)?, n(3)?, n(4)?], facing: n(5)? })
        })
        .collect()
}

fn write_spots(spots: &[Spot]) -> Result<(), String> {
    let p = spots_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let mut text = String::from("# gdl-warp spots: name level x y z facing\n");
    for s in spots {
        text += &format!("{} {} {} {} {} {}\n", s.name, s.level, s.feet[0], s.feet[1], s.feet[2], s.facing);
    }
    std::fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))
}

fn find_spot(name: &str) -> Result<Spot, String> {
    read_spots().into_iter().find(|s| s.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("no spot {name:?} (gdl-warp list)"))
}

fn save(o: &Opts) -> Result<(), String> {
    let name = o.pos.first().ok_or("save NAME")?;
    if name.contains(char::is_whitespace) {
        return Err("a spot's name can't have spaces".into());
    }
    let d = attach(o)?;
    let level = game::level(&d).ok_or("Dolphin isn't in a level")?;
    let h = game::hero(&d, o.player)?;
    let mut spots: Vec<Spot> = read_spots().into_iter().filter(|s| !s.name.eq_ignore_ascii_case(name)).collect();
    spots.push(Spot { name: name.clone(), level: level.clone(), feet: h.feet, facing: h.facing });
    write_spots(&spots)?;
    println!("saved {name}: {level} {} (in {})", spot_text(h.feet, Some(h.facing)), spots_path().display());
    Ok(())
}

fn list() -> Result<(), String> {
    let spots = read_spots();
    if spots.is_empty() {
        println!("no spots yet (gdl-warp save NAME while standing there in Dolphin)");
    }
    for s in spots {
        println!("  {:16} {:10} {}", s.name, s.level, spot_text(s.feet, Some(s.facing)));
    }
    Ok(())
}

fn forget(o: &Opts) -> Result<(), String> {
    let name = o.pos.first().ok_or("forget NAME")?;
    let spots = read_spots();
    let n = spots.len();
    let kept: Vec<Spot> = spots.into_iter().filter(|s| !s.name.eq_ignore_ascii_case(name)).collect();
    if kept.len() == n {
        return Err(format!("no spot {name:?}"));
    }
    write_spots(&kept)?;
    println!("forgot {name}");
    Ok(())
}

fn go(o: &Opts) -> Result<(), String> {
    let s = find_spot(o.pos.first().ok_or("go NAME")?)?;
    // The port can start without Dolphin; Dolphin's warp is tried first.
    let hero = match attach(o) {
        Ok(d) => {
            let h = game::hero(&d, o.player).ok().and_then(|h| h.class);
            if let Err(e) = warp_dolphin(&d, o, Some(&s.level), s.feet, Some(s.facing)) {
                eprintln!("Dolphin: {e}");
            }
            h
        }
        Err(e) => {
            eprintln!("Dolphin: {e}");
            None
        }
    };
    if o.rust {
        start_port(&s.level, s.feet, Some(s.facing), o.pos.get(1).map(String::as_str).or(hero), &o.pass)
    } else {
        println!("the port there:  gdl-warp go {} --rust   (or tools/session.sh {} {} --warp {})", s.name, s.level, hero.unwrap_or("VAL"), spot_text(s.feet, Some(s.facing)));
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// The port

/// The gauntlet-rust checkout: `GDL_REPO`, else the folder above this
/// program's `tools/`, else the current folder's, else ~/Projects/gauntlet-rust.
fn repo() -> Result<PathBuf, String> {
    let has = |p: &Path| p.join("tools/session.sh").is_file();
    if let Some(r) = std::env::var_os("GDL_REPO").map(PathBuf::from) {
        return if has(&r) { Ok(r) } else { Err(format!("GDL_REPO={} has no tools/session.sh", r.display())) };
    }
    let mut tries: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        tries.extend(exe.ancestors().map(Path::to_path_buf));
    }
    if let Ok(cwd) = std::env::current_dir() {
        tries.extend(cwd.ancestors().map(Path::to_path_buf));
    }
    if let Some(h) = std::env::var_os("HOME") {
        tries.push(PathBuf::from(h).join("Projects/gauntlet-rust"));
    }
    tries.into_iter().find(|p| has(p)).ok_or_else(|| "can't find the gauntlet-rust checkout (set GDL_REPO)".into())
}

fn start_port(level: &str, feet: [f32; 3], deg: Option<f32>, hero: Option<&str>, pass: &[String]) -> Result<(), String> {
    start_port_with(level, feet, deg, hero, pass, &[])
}

fn start_port_with(level: &str, feet: [f32; 3], deg: Option<f32>, hero: Option<&str>, pass: &[String], env: &[(&str, String)]) -> Result<(), String> {
    let root = repo()?;
    let hero = hero.unwrap_or("VAL").to_ascii_uppercase();
    let warp = spot_text(feet, deg);
    println!("starting the port: tools/session.sh {level} {hero} --warp {warp} {}", pass.join(" "));
    let status = Command::new(root.join("tools/session.sh"))
        .current_dir(&root)
        .arg(level)
        .arg(&hero)
        .arg("--warp")
        .arg(&warp)
        .args(pass)
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .status()
        .map_err(|e| format!("tools/session.sh: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("the port exited with {status}")) }
}

fn rust_only(o: &Opts) -> Result<(), String> {
    let first = o.pos.first().ok_or("rust NAME, or rust LEVEL X,Y,Z[,DEG] [HERO]")?;
    if let Ok(s) = find_spot(first) {
        return start_port(&s.level, s.feet, Some(s.facing), o.pos.get(1).map(String::as_str), &o.pass);
    }
    let (feet, deg) = coords(o.pos.get(1).ok_or("rust LEVEL X,Y,Z[,DEG] [HERO]")?)?;
    start_port(first, feet, deg, o.pos.get(2).map(String::as_str), &o.pass)
}

/// The newest session log (tools/session.sh writes them to the captures'
/// logs folder).
fn newest_log() -> Result<PathBuf, String> {
    let cap = std::env::var_os("GDL_CAPTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Games/Gauntlet-Dark-Legacy/captures"));
    let dir = cap.join("logs");
    std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
        .ok_or_else(|| format!("no session logs in {}", dir.display()))
}

/// The port's last `spot: LEVEL, player N at [x, y, z]` line (F8).
fn last_spot(log: &Path, player: u32) -> Result<(String, [f32; 3]), String> {
    let text = std::fs::read_to_string(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let want = format!("player {} at [", player + 1);
    for line in text.lines().rev() {
        let Some(i) = line.rfind("spot: ") else { continue };
        let rest = &line[i + 6..];
        let Some((level, tail)) = rest.split_once(", ") else { continue };
        let Some(tail) = tail.strip_prefix(&want) else { continue };
        let Some(nums) = tail.split(']').next() else { continue };
        if let Ok((feet, _)) = coords(nums) {
            return Ok((level.to_string(), feet));
        }
    }
    Err(format!("no F8 spot for player {} in {} (press F8 in the port where you stand)", player + 1, log.display()))
}

fn from_log(o: &Opts) -> Result<(), String> {
    let log = match o.pos.first() {
        Some(p) => PathBuf::from(p),
        None => newest_log()?,
    };
    let (level, feet) = last_spot(&log, o.player)?;
    println!("the port's spot ({}): {level} {}", log.display(), spot_text(feet, None));
    let d = attach(o)?;
    warp_dolphin(&d, o, Some(&level), feet, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_parse() {
        assert_eq!(coords("1,2.5,-3").unwrap(), ([1.0, 2.5, -3.0], None));
        assert_eq!(coords("[1, 2, 3, 90]").unwrap(), ([1.0, 2.0, 3.0], Some(90.0)));
        assert!(coords("1,2").is_err());
    }

    #[test]
    fn the_ports_f8_line_is_found() {
        let p = std::env::temp_dir().join("gdl-warp-test.log");
        std::fs::write(&p, "x\n\u{1b}[32m INFO\u{1b}[0m gdl_game::mark_spot: spot: levelA1, player 1 at [-46.80, 0.25, 7.50]\nspot:   banana\n").unwrap();
        assert_eq!(last_spot(&p, 0).unwrap(), ("levelA1".to_string(), [-46.8, 0.25, 7.5]));
        assert!(last_spot(&p, 1).is_err());
    }

    #[test]
    fn addresses() {
        assert_eq!(game::LEVEL_PTR, 0x8034_4224);
        assert_eq!(game::player(1), 0x8027_881C);
    }
}

// ---------------------------------------------------------------------------
// The hands-free comparison

fn setup() -> Result<(), String> {
    let p = pipe::setup()?;
    println!(
        "Dolphin's input pipe: {}\n\nOnce, in Dolphin (restart it first so it sees the pipe):\n  \
         Controllers → GameCube Port 1 → Configure → Device: Pipe/0/{}\n  \
         map A B X Y Z Start L R, the D-pad and the Control Stick to the pipe's inputs of the same names\n  \
         (Main Stick = MAIN), then Profile → save as \"gdl-pipe\".\n\
         Switch back to your Xbox profile to play by hand. While Port 1 is on the pipe, `gdl-warp compare`\n\
         drives Dolphin's hero.",
        p.display(),
        pipe::PIPE_NAME
    );
    Ok(())
}

/// A whole-screen picture with whichever tool the system has.
fn screenshot(out: &Path) -> Result<String, String> {
    let o = out.to_string_lossy().to_string();
    let tries: [(&str, Vec<String>); 5] = [
        ("grim", vec![o.clone()]),
        ("spectacle", vec!["-b".into(), "-n".into(), "-f".into(), "-o".into(), o.clone()]),
        ("gnome-screenshot", vec!["-f".into(), o.clone()]),
        ("import", vec!["-window".into(), "root".into(), o.clone()]),
        ("scrot", vec!["-o".into(), o.clone()]),
    ];
    for (tool, args) in tries {
        if let Ok(st) = Command::new(tool).args(&args).status()
            && st.success()
            && out.exists()
        {
            return Ok(tool.to_string());
        }
    }
    Err("no screenshot tool worked (install grim: sudo pacman -S grim)".into())
}

fn compare(o: &Opts) -> Result<(), String> {
    let s = find_spot(o.pos.first().ok_or("compare SPOT (a spot saved with gdl-warp save)")?)?;
    let at = o.at.unwrap_or(90);
    let stick = match &o.stick {
        Some(t) => {
            let v: Vec<f32> = t.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() != 2 {
                return Err("--stick X,Y (each -1..1)".into());
            }
            Some([v[0], v[1]])
        }
        None => None,
    };
    let buttons = pipe::parse_buttons(o.buttons.as_deref().unwrap_or(""))?;
    let tag = o.tag.clone().unwrap_or_else(|| s.name.clone());
    let stamp = Command::new("date").arg("+%Y%m%d-%H%M%S").output().ok().map(|x| String::from_utf8_lossy(&x.stdout).trim().to_string()).unwrap_or_default();
    let root = repo()?;
    let dir = root.join("target/compare").join(format!("{stamp}__{tag}"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut info = format!(
        "spot {} · {} {} · ticks {at} · stick {:?} · buttons {:?}\n",
        s.name,
        s.level,
        spot_text(s.feet, Some(s.facing)),
        o.stick,
        o.buttons
    );

    // 1. Dolphin
    let d = attach(o)?;
    let hero = game::hero(&d, o.player)?.class;
    warp_dolphin(&d, o, Some(&s.level), s.feet, Some(s.facing))?;
    let scripted = stick.is_some() || !buttons.is_empty();
    let mut pad = if scripted { Some(pipe::Pad::open()?) } else { None };
    let mut path = String::from("tick,x,y,z,facing\n");
    std::thread::sleep(std::time::Duration::from_millis(300)); // let the warp land
    // The game can put the hero back (seen once, starting by a realm door in
    // the hub): say so rather than compare two different places.
    if let Ok(h) = game::hero(&d, o.player) {
        let off: f32 = h.feet.iter().zip(s.feet.iter()).map(|(a, b)| (a - b) * (a - b)).sum::<f32>().sqrt();
        if off > 0.5 {
            return Err(format!(
                "the warp didn't hold: the game put player {} back at [{:.2}, {:.2}, {:.2}], {off:.1} from the spot; \
                 try a spot a step away from the wall",
                o.player + 1,
                h.feet[0],
                h.feet[1],
                h.feet[2]
            ));
        }
    }
    pipe::play(pad.as_mut(), stick, &buttons, at, |t| {
        if let Ok(h) = game::hero(&d, o.player) {
            path += &format!("{t},{:.3},{:.3},{:.3},{:.1}\n", h.feet[0], h.feet[1], h.feet[2], h.facing);
        }
    })?;
    let shot = dir.join("dolphin.png");
    let tool = screenshot(&shot);
    if let Some(p) = pad.as_mut() {
        p.release_all()?;
    }
    let end = game::hero(&d, o.player)?;
    info += &format!(
        "dolphin: end [{:.2}, {:.2}, {:.2}] facing {:.0}° ({})\n",
        end.feet[0],
        end.feet[1],
        end.feet[2],
        end.facing,
        match &tool {
            Ok(t) => format!("screen by {t}"),
            Err(e) => e.clone(),
        }
    );
    std::fs::write(dir.join("dolphin_path.csv"), &path).map_err(|e| e.to_string())?;
    println!("Dolphin done: {}", info.lines().last().unwrap_or(""));

    // 2. The port, writing its picture and log into the same folder.
    let mut env = vec![("GDL_CAPTURES", dir.to_string_lossy().to_string())];
    if let Some(t) = &o.stick {
        env.push(("GDL_STICK", t.clone()));
    }
    if let Some(b) = &o.buttons {
        env.push(("GDL_BUTTONS", b.clone()));
    }
    let mut pass = vec!["--shot".to_string(), "rust".to_string(), "--at".to_string(), at.to_string()];
    pass.extend(o.pass.iter().cloned());
    let port = start_port_with(&s.level, s.feet, Some(s.facing), hero, &pass, &env);
    let shot = dir.join("port").join(format!("{}__rust.png", s.level));
    if shot.exists() {
        let _ = std::fs::rename(&shot, dir.join("rust.png"));
    }
    info += &format!("port: {}\n", match &port {
        Ok(()) => "ran".to_string(),
        Err(e) => e.clone(),
    });
    std::fs::write(dir.join("info.txt"), &info).map_err(|e| e.to_string())?;
    println!("\n{info}results: {}", dir.display());
    port
}

// ---------------------------------------------------------------------------
// Serve: run commands dropped as files (so Claude can drive the tests)

/// The commands a dropped file may run: gdl-warp's own, nothing else.
const SERVE_COMMANDS: [&str; 11] = ["where", "to", "save", "go", "rust", "from-log", "list", "compare", "forget", "setup", "peek"];

/// The game's small-data registers (Rev 0).
const R13: u32 = 0x8034_B4E0;
const R2: u32 = 0x8034_D100;

/// An address: hex numbers, `r13`/`r2`, `+`/`-`, and `[expr]` for the
/// word at expr.
fn address(d: &Dolphin, text: &str) -> Result<u32, String> {
    fn sum(d: &Dolphin, t: &[u8], i: &mut usize) -> Result<u32, String> {
        let mut total = term(d, t, i)?;
        while *i < t.len() && (t[*i] == b'+' || t[*i] == b'-') {
            let neg = t[*i] == b'-';
            *i += 1;
            let v = term(d, t, i)?;
            total = if neg { total.wrapping_sub(v) } else { total.wrapping_add(v) };
        }
        Ok(total)
    }
    fn term(d: &Dolphin, t: &[u8], i: &mut usize) -> Result<u32, String> {
        if *i < t.len() && t[*i] == b'[' {
            *i += 1;
            let a = sum(d, t, i)?;
            if *i >= t.len() || t[*i] != b']' {
                return Err("a [ without its ]".into());
            }
            *i += 1;
            return d.u32(a);
        }
        let start = *i;
        while *i < t.len() && t[*i].is_ascii_alphanumeric() {
            *i += 1;
        }
        let word = std::str::from_utf8(&t[start..*i]).unwrap_or("").to_ascii_lowercase();
        match word.as_str() {
            "r13" => Ok(R13),
            "r2" => Ok(R2),
            "" => Err(format!("expected a number at {:?}", std::str::from_utf8(&t[start..]).unwrap_or(""))),
            w => u32::from_str_radix(w.trim_start_matches("0x"), 16).map_err(|_| format!("{w:?} isn't hex")),
        }
    }
    let t: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut i = 0;
    let a = sum(d, &t, &mut i)?;
    if i != t.len() {
        return Err(format!("couldn't read {text:?} past {i}"));
    }
    Ok(a)
}

fn peek(o: &Opts) -> Result<(), String> {
    let d = attach(o)?;
    let at = address(&d, o.pos.first().ok_or("peek ADDR [N] [f32|u32|u16|u8|hex|str]")?)?;
    let n: usize = o.pos.get(1).and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, 4096);
    let kind = o.pos.get(2).map_or("hex", String::as_str);
    println!("{at:#010x}:");
    match kind {
        "str" => println!("  {:?}", d.cstring(at, n.max(1))?),
        "hex" | "u8" => {
            let b = d.read(at, n)?;
            for (row, chunk) in b.chunks(16).enumerate() {
                let hex: Vec<String> = chunk.iter().map(|x| if kind == "u8" { format!("{x:3}") } else { format!("{x:02x}") }).collect();
                println!("  {:#010x}  {}", at + row as u32 * 16, hex.join(" "));
            }
        }
        "u16" => {
            let b = d.read(at, n * 2)?;
            let v: Vec<String> = b.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]]).to_string()).collect();
            println!("  {}", v.join(" "));
        }
        "u32" | "f32" => {
            for k in 0..n {
                let a = at + 4 * k as u32;
                let w = d.u32(a)?;
                if kind == "f32" {
                    println!("  {a:#010x}  {:<14}  ({w:#010x})", f32::from_bits(w));
                } else {
                    println!("  {a:#010x}  {w:#010x}  {w}");
                }
            }
        }
        other => return Err(format!("peek shows f32, u32, u16, u8, hex or str, not {other:?}")),
    }
    Ok(())
}

/// Where the commit messages wait (outside the repo: they name the session).
fn commit_messages() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join("Games/Gauntlet-Dark-Legacy/captures/commit-msgs")
}

/// What `commit` may stage: the repo's own code and docs, never assets.
const COMMIT_PATHS: [&str; 6] = ["crates", "docs", "tools/gdl-warp", "tools/session.sh", "tools/gate.sh", "STATUS.md"];

/// The two repo jobs serve runs for Claude so Mark needn't be at the PC:
/// `gate` (tools/gate.sh) and `commit NAME [PATH...]`, which runs the gate,
/// stages only COMMIT_PATHS (or the listed ones among them), commits with
/// commit-msgs/NAME.txt and pushes to origin master (the fork).
fn repo_job(root: &Path, args: &[String]) -> String {
    let run = |what: &str, cmd: &mut Command| -> Result<String, String> {
        let o = cmd.current_dir(root).output().map_err(|e| format!("{what}: {e}"))?;
        let text = format!("$ {what}\n{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        if o.status.success() { Ok(text) } else { Err(format!("{text}\n{what} failed: {}\n", o.status)) }
    };
    let gate = |log: &mut String| -> Result<(), String> {
        *log += &run("tools/gate.sh", &mut Command::new(root.join("tools/gate.sh")))?;
        Ok(())
    };
    let mut log = String::new();
    let done = (|| -> Result<(), String> {
        match args[0].as_str() {
            "gate" => gate(&mut log),
            _ => {
                let name = args.get(1).ok_or("commit NAME [PATH...] (NAME: a file in commit-msgs, without .txt)")?;
                if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                    return Err(format!("{name:?}: letters, digits, - and _ only"));
                }
                let msg = commit_messages().join(format!("{name}.txt"));
                if !msg.is_file() {
                    return Err(format!("no message {}", msg.display()));
                }
                let paths: Vec<&str> = if args.len() > 2 {
                    let mut v = Vec::new();
                    for p in &args[2..] {
                        let ok = COMMIT_PATHS.iter().any(|a| p == a || p.starts_with(&format!("{a}/")));
                        if !ok || p.contains("..") {
                            return Err(format!("{p:?} isn't one commit may stage ({})", COMMIT_PATHS.join(" ")));
                        }
                        v.push(p.as_str());
                    }
                    v
                } else {
                    COMMIT_PATHS.iter().copied().filter(|p| root.join(p).exists()).collect()
                };
                gate(&mut log)?;
                log += &run("git add", Command::new("git").arg("add").arg("--").args(&paths))?;
                log += &run("git commit", Command::new("git").arg("commit").arg("-F").arg(&msg))?;
                log += &run("git push origin master", Command::new("git").args(["push", "origin", "master"]))?;
                Ok(())
            }
        }
    })();
    match done {
        Ok(()) => format!("{log}\nexit: ok\n"),
        Err(e) => format!("{log}{e}\nexit: failed\n"),
    }
}

fn serve() -> Result<(), String> {
    let root = repo()?;
    let base = root.join("target/gdl-warp");
    let (inbox, outbox) = (base.join("inbox"), base.join("outbox"));
    for d in [&inbox, &outbox] {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    println!("gdl-warp serve: watching {} (Ctrl+C stops)", inbox.display());
    std::fs::write(base.join("serving"), format!("{}\n", std::process::id())).map_err(|e| e.to_string())?;
    loop {
        let mut jobs: Vec<PathBuf> = std::fs::read_dir(&inbox)
            .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "cmd")).collect())
            .unwrap_or_default();
        jobs.sort();
        for job in jobs {
            let text = std::fs::read_to_string(&job).unwrap_or_default();
            let _ = std::fs::remove_file(&job);
            let name = job.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let args: Vec<String> = text.split_whitespace().map(String::from).collect();
            let out = outbox.join(format!("{name}.out"));
            let result = match args.first() {
                Some(c) if c == "gate" || c == "commit" => {
                    println!("> {}", args.join(" "));
                    repo_job(&root, &args)
                }
                Some(c) if SERVE_COMMANDS.contains(&c.as_str()) => {
                    println!("> gdl-warp {}", args.join(" "));
                    match Command::new(&exe).args(&args).current_dir(&root).output() {
                        Ok(o) => format!(
                            "$ gdl-warp {}\n{}{}\nexit: {}\n",
                            args.join(" "),
                            String::from_utf8_lossy(&o.stdout),
                            String::from_utf8_lossy(&o.stderr),
                            o.status
                        ),
                        Err(e) => format!("couldn't run: {e}\n"),
                    }
                }
                _ => format!("refused {text:?}: only {}, gate and commit run here\n", SERVE_COMMANDS.join(" ")),
            };
            print!("{result}");
            let _ = std::fs::write(&out, result);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}
