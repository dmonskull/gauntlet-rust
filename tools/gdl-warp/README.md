# gdl-warp

Puts the hero on the same spot in Dolphin (the original game) and in gauntlet-rust, so you
can play one place in both and compare what happens.

- **Dolphin side:** it writes the hero's position straight into the running game's memory,
  the way Dolphin Memory Engine does.
- **Port side:** it starts `tools/session.sh LEVEL HERO --warp x,y,z,deg`, which uses the
  port's existing `GDL_WARP`.

It doesn't need Bevy and has its own `[workspace]`, so it leaves the game's `Cargo.lock`
alone. Linux only.

## Build (once)

```sh
cd ~/Projects/gauntlet-rust/tools/gdl-warp
cargo build --release
sudo setcap cap_sys_ptrace=eip target/release/gdl-warp   # let it look into Dolphin
```

Linux normally won't let one program read another program's memory, which is why the
`setcap` line is needed. Run it again after every rebuild. If you'd rather not, use
`sudo sysctl kernel.yama.ptrace_scope=0`, which lasts until you reboot.

## Use

```sh
gdl-warp where              # level + where the Dolphin hero stands, and the port command for it
gdl-warp save gate          # remember this spot as "gate"
gdl-warp go gate --rust     # Dolphin hero back to "gate", and the port starts there too
gdl-warp to -46.8,0.25,7.5  # move the Dolphin hero to coordinates (add ,90 to face +X)
gdl-warp from-log           # in the port press F8 where you stand, close it, then this:
                            # the Dolphin hero goes to the port's spot
gdl-warp watch --csv a.csv  # log the Dolphin hero's path to compare with the port's
gdl-warp list               # saved spots (~/.config/gdl-warp/spots.txt)
```

- Anything after `--` goes to `session.sh`, for example `gdl-warp go gate --rust -- --immortal`.
- `--player 2` picks another player.
- Dolphin has to be in the right level already. The tool moves the hero, but it can't load
  a level.

## Hands-free comparison: `gdl-warp compare`

```sh
gdl-warp compare gate --at 90 --stick 0,1 --buttons attack@10-20,power@40
```

This runs the whole test on its own:

1. Warps the Dolphin hero to the spot.
2. Plays the input there in real time, at 30 ticks a second, and samples the hero's position
   on every tick.
3. Takes a screenshot of the screen at tick `--at`.
4. Starts the port on the same spot with the same input (`GDL_STICK`/`GDL_BUTTONS`), and the
   port takes its own screenshot at the same tick, then quits.

Everything goes into `~/Projects/gauntlet-rust/target/compare/<time>__<spot>/`:

| file | what it is |
| --- | --- |
| `dolphin.png` | Dolphin's screenshot |
| `rust.png` | the port's screenshot |
| `dolphin_path.csv` | where the Dolphin hero was on each tick |
| `logs/` | the port's log |
| `info.txt` | a summary of the run |

Claude can read that folder to look at the two shots.

- `--buttons` uses the port's names: `attack power turbo magic charge strafe combo start up
  down left right`, each written as `name` (held the whole run) or `name@from-to` (held for
  those ticks).
- `--stick X,Y` holds the stick (`0,1` is forward).

### Setup (once) for the Dolphin input

Dolphin can read a named pipe as if it were a GameCube pad:

1. Run `gdl-warp setup` and restart Dolphin.
2. Go to Controllers → GameCube Port 1 → Configure, and set **Device** to `Pipe/0/gdl`.
3. Map each button to the pipe input of the same name, and Main Stick to `MAIN`.
4. Save the profile as `gdl-pipe`.

Load your Xbox profile again to play by hand. Without `--stick`/`--buttons`, `compare` needs
no pipe: it just warps and takes both screenshots.

- The screenshot needs `grim` (Wayland) or one of spectacle, gnome-screenshot, import or
  scrot. Keep Dolphin visible on screen.
- Dolphin runs on the clock, not frame by frame, so its timing can be off by a tick or two.
  Not tested on real Dolphin yet: which stick axis direction counts as forward.

## Where the values come from (USA Rev 0, from `docs/`)

| what | address |
| --- | --- |
| player records | `0x802754C0` + player × `0x335C` |
| class | `+0x0C` |
| state | `+0xE8` (1 alive) |
| name | `+0xA80` |
| hero's frame | RenderWare-style matrix at `+0x14`: right `+0x14`, up `+0x24`, at `+0x34`, **feet `+0x44`** (`collision.md`) |
| current level | `LEVL` record pointer at `r13-0x72bc` = `0x80344224`, name at `+0x08` |

The tool only runs on the USA Rev 0 disc (`GUNE5D` Rev 0) unless you add `--force`.

**Checked on real Dolphin (Rev 0, 2026-11-29):** the level name reads right (`levelL1` in
the hub); writing the feet moves the hero and it holds (moves of 3, 5 and 7 units in the
hub's open floor, read back 3 s later); a facing written with it holds too. Once, starting
from the green realm's door in the hub, the game put the hero back at once (it stood by the
door for the whole 300-tick run); `compare` now checks the warp held and stops if it didn't.
Why that spot does it isn't known.

Screenshots take the whole screen: keep Dolphin's window on top while `compare` runs.

If the facing doesn't stick, warp without the `,DEG` part.

## Peek (reads only)

`gdl-warp peek ADDR [N] [f32|u32|u16|u8|hex|str]` prints N values from the
game's RAM and writes nothing. ADDR takes hex (`8034B4E0`), `r13`/`r2`
offsets (`r13-0x6b20`), sums, and `[...]` to follow a pointer:

    gdl-warp peek [[r13-0x6b20]+0x1c]+0x80 6 f32

## Warps that hold

A warp writes the feet and also the collision centre and top point the
next update sweeps the walls from (`+0x64`, `+0x54`), and keeps writing them
for 0.4 s. Before, only the feet moved, and next to a wall the game swept
from the old centre, hit the wall and put the hero back.


## Repo jobs (for working from the phone)

`serve` also runs two fixed jobs dropped in its inbox: `gate` (tools/gate.sh)
and `commit NAME [PATH...]`: the gate, then `git add` of code and docs only
(`crates`, `docs`, `tools/gdl-warp`, `tools/session.sh`, `tools/gate.sh`,
`STATUS.md`, or the listed ones among them), `git commit -F
~/Games/Gauntlet-Dark-Legacy/captures/commit-msgs/NAME.txt` and `git push
origin master` (the fork). Nothing else, so no assets and nothing upstream.
