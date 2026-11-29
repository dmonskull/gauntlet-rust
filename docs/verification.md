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
| Monster bomb (`<type>_BOMB`, GDL_THROWER 0x11) | ✓ | ✓ fuse runs | ✓ | ✓ EXPSMALL, S_LOBBER_BOMB, red point light | ✓ | 2026-11-29 (Mark, by eye from memory; Dolphin side-by-side to do) | `207b83b` |
| BANANNA (open ground) | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark) | |
| BANANNA dropped by a general by a monster portal | ✓ | ✓ | fix in (`d7a7aaa`): lands on the floor below as the game's does | | | | Part C 2: Mark, 2026-11-28 — never happens in the original (beaten at level 99); the port left the item at the general's height. Re-check on levelG1 when next played there |
| General holds and drops the item on its spot | ✓ | ✓ | ✓ | | ✓ | 2026-11-28 (port log) | levelG1 #239: held on waking, dropped where he died; the toss still a stand-in |
| LEVITICON | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark) | |
| PHOENIX_ICON | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark) | |
| TURBOPUP | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark) | |
| HAM (big roast) inside a spawner's radius | | | | | | | extra case for Part C 2 |
| Breakable walls and boxes | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-27 (Mark) | |
| FLAMEH (wall spout) | ✓ | flame spawns, not yet seen | — | damage ✓, flame cycles ✓ | | | Part C 1; levelB1 spout 31; compare with Dolphin |
| FLAMEV (floor spout) | ✓ | ✓ | — | damage ✓, flame cycles ✓ | | 2026-11-28, Rev 0 (Mark, by eye vs Dolphin) | levelB2 spout 54 |
| SCROLL (on the ground) | ✓ | ✓ | ✓ | popup ✓ | ✓ | 2026-11-28 (Mark, levelA1 #367: the plate shows, B closes it) | Part C 4 |
| SCROLL (from a barrel) | ✓ | ✓ | ✓ | popup ✓ | ✓ | 2026-11-28 (Mark, levelB2 #5: the plate shows) | Part C 4: a broken barrel's scroll took page 0 → nothing showed; now the barrel's number |
| Warrior thrown axe | ✓ | ✓ | ✓ | ✓ | ✓ | per projectiles.md | |
| Archer arrow | ✓ | ✓ | ✓ | ✓ | ✓ | per projectiles.md | |
| Valkyrie thrown spear | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-11-28 (port, levelA1: plain throws, power throws, with the phoenix) | Part C 3: the white square not reproduced; `SWD_THROW0` loads and draws. Watch for it in play (F8 marks the spot, a screenshot shows it) |
| The phoenix's fireball | ✓ | ✓ | ✓ | | | 2026-11-28 (port) | fires a tick after each throw, from the mouth point above and behind (VAL −1, 6, −1), as the game's code does (projectiles.md); Mark saw it trail the spear — compare in Dolphin |
| Character select: all classes | ✓ | ✓ | ✓ | | | 2026-11-28 (Mark: other characters show) | Part C 5: left/right step the class, up/down the colour; with the generic pad layout (before `0f301b7`) left/right read as up/down, so only Valkyrie's colours came up. The Tower's Manage Character → Change checked too (Mark, 2026-11-28) |
| Tower: Manage Character → Change | ✓ | ✓ | ✓ | | | 2026-11-28 (Mark) | Part C 5 |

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
