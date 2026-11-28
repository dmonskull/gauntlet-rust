# Verification matrix

How every fix is checked, the same way each time. Started 2026-11-28.

## The rig

- **Launch a check session:** `tools/session.sh LEVEL [HERO] [--warp x,y,z]
  [--near x,y,z] [--shot NAME --at TICKS] [--immortal] [--menus]`. It builds,
  starts the level with the hero on the Rev 0 tree
  (`~/Games/Gauntlet-Dark-Legacy/disc/files`), and logs to the capture
  folder. Heroes: WAR, VAL, WIZ, ARC (the elf), and the rest by class code.
- **Gate before every commit:** `tools/gate.sh`, which runs a clean build,
  the workspace tests over the disc data, a scripted 40 s smoke run on
  levelA1, then the manual 5-minute list it prints. If any step fails, the
  commit doesn't ship.
- **Captures:** `~/Games/Gauntlet-Dark-Legacy/captures/`, outside the
  repo: `port/` (from the rig), `dolphin/` (the original, same spot),
  `logs/`, `gate/`. Names are `level__object__state.png`, e.g.
  `levelB1__FLAMEH__on.png`. Dolphin captures never leave this PC.
- **The original:** Dolphin (Flatpak `org.DolphinEmu.dolphin-emu`), Rev 0,
  the same level and spot. A row is verified only when the port matches it.
- **Can't be scripted:** the title → character select → Tower path
  (`--menus`), and Dolphin itself. Steps for those go in the row's note.

## Objects and heroes

Columns: spawns · renders · interacts · damage/effects · despawns/cleanup ·
verified (date, build). ✓ matches the original, ✗ wrong, — not applicable,
blank means not checked yet.

| row | spawns | renders | interacts | damage/effects | despawns | verified | note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CHERRY | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark, Rev 0) | early forest, Valkyrie |
| BANANNA (open ground) | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark) | |
| BANANNA (inside a spawner's radius) | ✓ | ✓ | ✗ | | | | Part C 2: not a placement — a general carried it (levelG1 #239, held on his spot) and died by a monster portal; the port drops held items where the critter fell (stand-in), the game tosses them out (`FUN_8003a750` → `FUN_80091918`: an effect missile, up at 20, tilted 15°–75°). Port the toss. |
| General holds and drops the item on its spot | ✓ | ✓ | ✓ | | ✓ | 2026-11-28 (port log) | levelG1 #239: held on waking, dropped where he died; the toss still a stand-in |
| LEVITICON | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark) | |
| PHOENIX_ICON | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark) | |
| TURBOPUP | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark) | |
| HAM (big roast) inside a spawner's radius | | | | | | | extra case for Part C 2 |
| Breakable walls and boxes | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark) | |
| FLAMEH (wall spout) | ✓ | flame spawns, not yet seen | — | damage ✓, flame cycles ✓ | | | Part C 1; levelB1 spout 31; compare with Dolphin |
| FLAMEV (floor spout) | ✓ | ✓ | — | damage ✓, flame cycles ✓ | | 2026-11-28, Rev 0 (Mark, by eye vs Dolphin) | levelB2 spout 54 |
| SCROLL | ✓ | ✓ | | popup ✗ | | | Part C 4 |
| Warrior thrown axe | ✓ | ✓ | ✓ | ✓ | ✓ | per projectiles.md | |
| Archer arrow | ✓ | ✓ | ✓ | ✓ | ✓ | per projectiles.md | |
| Valkyrie thrown spear | ✓ | ✗ | | | | | white quad, Part C 3 |
| Character select: all four classes | | | | | | | Part C 5 |
| Tower: Manage Character → Change | | | | | | | Part C 5 |

The full object list, with status, is [missing-objects.md](missing-objects.md);
a row moves here when it's being checked.

## Levels

One level per batch. A level is done when it's been played start to exit
in the port and matches the original at its levers, doors, keys, hazards
and exit.

| level | start → exit | hazards | pickups | monsters/spawners | verified | note |
| --- | --- | --- | --- | --- | --- | --- |
| DEMO1 | | | | | | |
| levelA1 | ✓ (exit leads to A6) | | | | STATUS.md | |
| levelA2 | | | | | | |
| levelA3 | | | | | | |
| levelA4 | | | | | | |
| levelA5 | | | | | | |
| levelA6 | | | | | | |
| levelB1 | | | | | | |
| levelB2 | | | | | | |
| levelB3 | | | | | | |
| levelB4 | | | | | | |
| levelB5 | | | | | | |
| levelB6 | | | | | | |
| levelC1 | | | | | | |
| levelC2 | | | | | | |
| levelC3 | | | | | | |
| levelC4 | | | | | | |
| levelC5 | | | | | | |
| levelD1 | | | | | | |
| levelD2 | | | | | | |
| levelD3 | | | | | | |
| levelD4 | | | | | | |
| levelD5 | | | | | | |
| levelE1 | | | | | | |
| levelE2 | | | | | | |
| levelF1 | | | | | | |
| levelF2 | | | | | | |
| levelG1 | | | | | | |
| levelG2 | | | | | | |
| levelG3 | | | | | | |
| levelG4 | | | | | | |
| levelG5 | | | | | | |
| levelH1 | | | | | | |
| levelH2 | | | | | | |
| levelH3 | | | | | | |
| levelH4 | | | | | | |
| levelI1 | | | | | | |
| levelI2 | | | | | | |
| levelI3 | | | | | | |
| levelI4 | | | | | | |
| levelI5 | | | | | | |
| levelJ1 | | | | | | |
| levelJ2 | | | | | | |
| levelJ3 | | | | | | |
| levelJ4 | | | | | | |
| levelJ5 | | | | | | |
| levelJ6 | | | | | | |
| levelK1 | | | | | | |
| levelK2 | | | | | | |
| levelK3 | | | | | | |
| levelK4 | | | | | | |
| levelK5 | | | | | | |
| levelL1 | | | | | | |
| levelL2 | | | | | | |
| levelL3 | | | | | | |
| levelS1 | | | | | | |
| levelS2 | | | | | | |
| levelS3 | | | | | | |
| levelS4 | | | | | | |
| levelS5 | | | | | | |
| levelS6 | | | | | | |
| levelS7 | | | | | | |
| levelS8 | | | | | | |
| levelS9 | | | | | | |
| levelT1 | | | | | | |
| levelT2 | | | | | | |
| levelT3 | | | | | | |
| levelT4 | | | | | | |
