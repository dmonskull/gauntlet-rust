# Audit: the port against the game's own code

Started 2026-11-28, at Mark's request: go through the port's stand-ins
and gaps, take each from the decompiled game (`tools/decompile.sh`, Rev 0,
`~/Projects/gauntlet-dols/decomp/main_rev0.c`, never in the repo) and
reimplement it. A fix lands only through `tools/gate.sh`, and a row is done
when it's matched against Dolphin ([verification.md](verification.md)).

The queue comes from the code itself: every comment in `crates/` saying
stand-in, not traced, unconfirmed or not ported (68), plus the gaps in
[STATUS.md](STATUS.md). Ordered by what a player sees first.

## 1. Seen in ordinary play

| # | where | the port now | the game | status |
| --- | --- | --- | --- | --- |
| 1 | `critters.rs` drop (`drop_spot`, `DROP_DELAY`) | a held item appears where its critter fell | tossed out as an effect missile from there (`FUN_8003a750` → `FUN_80091918`: straight up at 20 (default speed, `r2-0x56b0`), tilted 15° + random 60° (`r2-0x56d0`, `r2-0x56ac`)); when the missile's life ends the item is put where it is, shown, given a 10-field pickup delay and dropped onto the floor (`FUN_80094418` → `FUN_80064140`) | **floor drop ported 2026-11-28**; the flight next (Part C 2) |
| 2 | monsters (STATUS "Monsters and generators") | most AIs run a chase stand-in | each AI's own routine (`monsters.md` lists them) | to read |
| 3 | `effects.rs` potion blasts and effect lights | a translucent sphere shows a blast's reach; lights aren't drawn | the effect's own model and light | to read |
| 4 | `critters.rs` missile looks | a stand-in glow for critter missiles and some effect models | textures from the effects system | to read |
| 5 | Valkyrie's thrown spear | a white square | `SWD_THROW0` (data sound) | Part C 3 |
| 6 | scroll pickup | no plate | the scroll's text on its plate | Part C 4 |
| 7 | character select | three Valkyries | all classes | Part C 5 |
| 8 | `texanim.rs` | an action's texture wipes don't run | they run | to read |
| 9 | `items.rs` doors and chests opening | step through their actions | a timer between them | to read |
| 10 | `particles.rs` | approximate particle maths (fire spouts matched by eye) | the game's particle routine | to read |
| 11 | `projectiles.rs` critter missiles | fly 3 s | the effect record's life | to read |
| 12 | `frontend.rs` dying time | the DEATH action, capped | the game's own counter | to read |
| 13 | the levelA1 drawbridge cut | the camera goes through the wall (Mark, 2026-11-28) | — | to look at |

## 2. Rarely seen

| where | the port now |
| --- | --- |
| `critters.rs` | where the heroes go after a boss (first level of world 13 flagged for it) |
| `exits/secret_realm.rs` | a secret level's time up with nothing kept: back to the tower |
| `tower_scenes.rs` | the temple's light comes on at once (the portal fades) |
| `items.rs` transporters | faded at where the hero lands, for the transporter's place |
| `frontend.rs` | memory card screens, options |
| `projectiles.rs` | which missiles are silent (flag `0x2000`) |
| `player.rs` | a looping clip's end flag |
| `deaths.rs`, `damage.rs` | where hit/die effects and damage numbers sit |

## 3. Under the hood (numbers that aren't decoded yet)

`items.rs`, `monsters.rs`, `player_state.rs`: the player's collision
cylinder values; `monsters.rs`: generator heights for the hit search, the
forest realm's zero tuning scales; `hazards.rs`: the random generator
(xorshift, not the game's); `critter.rs`: two record fields.

## Done

| date | what | how checked |
| --- | --- | --- |
| 2026-11-28 | fire spout flames (item particle systems; drawn last) | Dolphin, levelB2 spout 54 |
| 2026-11-28 | a critter's dropped item lands on the floor below | port log; Dolphin to do |
