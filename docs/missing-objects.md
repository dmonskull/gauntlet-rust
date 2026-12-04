# Missing objects: the work queue

Every object type the disc places, against what the port does with it.
Generated 2026-11-28 from the Rev 0 tree (`itemtypes` example over every
level's `WORLDS.PS2`: 2,407 type uses, 175 distinct class/subtype/name
entries), then filled in by hand as each is checked. Rev 0 and Rev 1 game
data are byte-identical, so this list holds for both.

Status: **absent** (not built) · **present but not rendering** · **renders
but behavior wrong** · **verified** (date, build) · **untested** (built,
not yet run through [verification.md](verification.md)).
Priority: **a** deals damage or blocks progress · **b** pickups and
interactables · **c** projectiles and effect visuals · **d** cosmetic.
Fill in that order; a row is only marked verified after its
verification.md row is.

## Findings so far

- **Damage-tile flames are particle systems in the item's own atree**
  (`ITEMS/level<realm>`): `FLAMEH` and `FLAMEV` each carry one kind-4
  node ("particles 1"), with actions `OFF`, `ONA`, `ON` (30 frames),
  `ONB`. The port spawns emitters only for the level's own `PSYS` nodes
  (`world.rs`); nothing spawns an item atree's particle nodes, so the
  flame never shows while the damage cycle runs (`hazards.rs`). **Fixed
  2026-11-28:** `items.rs` now gives each item its atree's particle
  systems, moved with their node and lit while a damage tile is out of
  `OFF` (which actions the game sprays in isn't traced: a stand-in); and
  every particle system's entity now stands at its emitter (`particles.rs`),
  so it sorts with the blended floor layers instead of from the world's
  origin (the flame was drawn under the floor), and particles draw after
  every other see-through thing (`LevelMaterial::drawn_last`), as the
  game's do — the vent and floor had been painted over the flame. Mark
  matched the floor spout against Dolphin at levelB2 (spout 54). **Left:**
  the wall spout's flame against Dolphin; how the column was first drawn:
  The record (`ITEMS/levelB`, preset 5, texture `FBALLX2`, additive): speed
  15, life 0.25 + 0.15, rise 3.2, spread 10°, start box 0.8, sizes 1 → 3,
  alphas 1, 1, 1, 0. Simulated, the particles fill 0–6 units above the vent
  (median ≈ 2.6, `RUST_LOG=gdl_game::items=debug`), as tall as the original's
  column (levelB2, by the start); drawn, only the lowest ≈ 1.5 units read as
  flame and the rest is a faint haze, and it's wider than the original's.
  That's the port's particle drawing in general (STATUS.md "exact particle
  maths"), to be taken from the game's own draw routine. FLAMEH's
  particle node sits off its root (B/D realms: 0.01, 3.57, −2.92; I realm:
  0, 3.18, 1.11), FLAMEV's at the root. The `_D` variants (`FLAMEH_D`,
  `FLAMEV_D`) and the I realm's `FLAMEH1`/`FLAMEV1` are separate atrees too.
- **Valkyrie's thrown weapon** is `SWD_THROW0` in `PLAYERS/VAL/<colour>`
  (object `SWD_THROW0VAL_L`, three submeshes, all textured from the same
  bank, format 0x30: the same shape as the Warrior's `AXE_THROW0GROUP`).
  The data looks sound, so the white quad is probably something else drawn
  with the throw (a streak/glow, or a missing texture lookup in the
  build); to be settled in the rig.

## Object types (from the disc)

| class | subtype | type | levels | first in | priority | status | note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| DAMAGETILE | 0x00 | `SPIKES` | 31 | levelA1 | a | untested |  |
| DAMAGETILE | 0x01 | `FLAMEH` | 9 | levelB1 | a | renders but behavior wrong | flame now spawned and cycles with the spout (2026-11-28); the wall spout's flame not yet compared with Dolphin — Part C 1 |
| DAMAGETILE | 0x01 | `FLAMEV` | 19 | levelB1 | a | verified | 2026-11-28, Rev 0: flame matched by eye against Dolphin at levelB2 spout 54 (Mark) |
| DAMAGETILE | 0x02 | `FORCEF` | 4 | levelA2 | a | untested |  |
| DAMAGETILE | 0x02 | `FORCEF_S` | 3 | levelA1 | a | untested |  |
| DAMAGETILE | 0x03 | `SAWBLADE` | 14 | levelA1 | a | untested |  |
| DAMAGETILE | 0x04 | `TENTACLE` | 1 | levelA1 | a | untested |  |
| DAMAGETILE | 0x05 | `TENTWALL` | 3 | levelA6 | a | untested |  |
| DOOR | 0x00 | `GATEA` | 7 | levelA6 | a | untested |  |
| DOOR | 0x00 | `GATEAL` | 4 | levelD1 | a | untested |  |
| DOOR | 0x00 | `GATEAS` | 1 | levelD3 | a | untested |  |
| DOOR | 0x00 | `armour` | 1 | levelE1 | a | untested |  |
| DOOR | 0x01 | `GATEB` | 20 | levelA1 | a | untested |  |
| DOOR | 0x01 | `GATEBL` | 3 | levelA2 | a | untested |  |
| DOOR | 0x02 | `GATECL` | 2 | levelA1 | a | untested |  |
| DOOR | 0x03 | `GATED` | 5 | levelG1 | a | untested |  |
| DOOR | 0x03 | `GATEDL` | 1 | levelG4 | a | untested |  |
| DOOR | 0x03 | `GATEDS` | 2 | levelA1 | a | untested |  |
| ENEMYINFO | 0x00 | `DEATH` | 36 | levelA1 | a | untested |  |
| ENEMYINFO | 0x00 | `GAR` | 31 | levelA1 | a | untested |  |
| ENEMYINFO | 0x00 | `GENERAL` | 39 | levelA1 | a | untested |  |
| ENEMYINFO | 0x00 | `GHO` | 6 | levelB3 | a | untested |  |
| ENEMYINFO | 0x00 | `GOLEM` | 39 | levelA1 | a | untested |  |
| ENEMYINFO | 0x00 | `GRU` | 40 | levelA1 | a | untested |  |
| ENEMYINFO | 0x00 | `IT` | 15 | levelA3 | a | untested |  |
| ENEMYINFO | 0x00 | `KNI` | 2 | levelG2 | a | untested |  |
| ENEMYINFO | 0x00 | `LIZ` | 2 | levelD1 | a | untested |  |
| ENEMYINFO | 0x00 | `TRO` | 1 | levelT2 | a | untested |  |
| EXIT | 0x00 | `EXIT_PORTAL` | 45 | levelA1 | a | untested |  |
| EXIT | 0x32 | `SECRET_ICON` | 10 | levelA6 | a | untested |  |
| GENERATOR | 0x00 | `GRU` | 36 | levelA1 | a | untested |  |
| GENERATOR | 0x00 | `KNI` | 4 | levelA3 | a | untested |  |
| GENERATOR | 0x00 | `RAT` | 39 | levelA1 | a | untested |  |
| GENERATOR | 0x00 | `TRO` | 1 | levelT2 | a | untested |  |
| GENERATOR | 0x09 | `SPECIAL` | 2 | levelE1 | a | untested |  |
| OBSTACLE | 0x00 | `EXITSIGN` | 42 | levelA1 | a | untested |  |
| OBSTACLE | 0x28 | `armour` | 20 | levelB3 | a | untested |  |
| OBSTACLE | 0x29 | `SAFEROCK` | 4 | levelA5 | a | untested |  |
| OBSTACLE | 0x2a | `armour` | 43 | levelA1 | a | untested |  |
| OBSTACLE | 0x2b | `BAROBJ` | 36 | levelA1 | a | untested |  |
| OBSTACLE | 0x2c | `BAREXP` | 37 | levelA1 | a | untested |  |
| OBSTACLE | 0x2d | `BARPOI` | 36 | levelA1 | a | untested |  |
| OBSTACLE | 0x31 | `armour` | 2 | levelD3 | a | untested |  |
| OBSTACLE | 0x33 | `armour` | 1 | levelE2 | a | untested |  |
| OBSTACLE | 0x34 | `armour` | 3 | levelA6 | a | untested |  |
| OBSTACLE | 0x35 | `armour` | 7 | levelF1 | a | untested |  |
| ROTATOR | 0x00 | `armour` | 3 | levelD3 | a | untested |  |
| ROTATOR | 0x02 | `BRIDGEPAD` | 2 | levelI2 | a | untested |  |
| TRANSPORTER | 0x00 | `TRANS` | 7 | levelA1 | a | untested |  |
| TRIGGER | 0x14 | `BRIDGEPAD` | 9 | levelA3 | a | untested |  |
| TRIGGER | 0x17 | `BRIDGEPAD` | 15 | levelA1 | a | untested |  |
| TRIGGER | 0x18 | `BIGTRIGGER` | 1 | levelT1 | a | untested |  |
| TRIGGER | 0x18 | `BRIDGEPAD` | 40 | levelA1 | a | untested |  |
| TRIGGER | 0x18 | `TRIGGER2` | 38 | levelA1 | a | untested |  |
| TRIGGER | 0x18 | `TRIGGER3` | 36 | levelA2 | a | untested |  |
| TRIGGER | 0x19 | `BRIDGEPAD` | 1 | levelT1 | a | untested |  |
| TRIGGER | 0x1a | `BRIDGEPAD` | 20 | levelA1 | a | untested |  |
| TRIGGER | 0x1b | `BRIDGEPAD` | 4 | levelA4 | a | untested |  |
| TRIGGER | 0x1c | `BRIDGEPAD` | 6 | levelA4 | a | untested |  |
| TRIGGER | 0x1d | `BRIDGEPAD` | 8 | levelA4 | a | untested |  |
| TRIGGER | 0x1f | `TRIGGERS` | 10 | levelC1 | a | untested |  |
| CONTAINER | 0x2b | `BAROBJ` | 40 | levelA1 | b | untested |  |
| CONTAINER | 0x2c | `CHESTEXP` | 40 | levelA1 | b | untested |  |
| CONTAINER | 0x2e | `CHEST` | 41 | levelA1 | b | untested |  |
| CONTAINER | 0x2f | `CHESTG0` | 31 | levelB3 | b | untested |  |
| CONTAINER | 0x2f | `CHESTG1` | 27 | levelA1 | b | untested |  |
| CONTAINER | 0x2f | `CHESTG2` | 23 | levelA1 | b | untested |  |
| CONTAINER | 0x2f | `CHESTG3` | 26 | levelA2 | b | untested |  |
| CONTAINER | 0x2f | `CHESTG4` | 24 | levelA1 | b | untested |  |
| CONTAINER | 0x2f | `CHESTG5` | 16 | levelA1 | b | untested |  |
| CONTAINER | 0x30 | `CHESTS` | 35 | levelA1 | b | untested |  |
| POWERUP | 0x01 | `COIN_BRONZE` | 1 | levelT2 | b | untested |  |
| POWERUP | 0x01 | `COIN_FALCON` | 2 | levelS3 | b | untested |  |
| POWERUP | 0x01 | `COIN_GOLD` | 1 | levelT2 | b | untested |  |
| POWERUP | 0x01 | `COIN_GOODWIZ` | 2 | levelS5 | b | untested |  |
| POWERUP | 0x01 | `COIN_HYE` | 2 | levelS7 | b | untested |  |
| POWERUP | 0x01 | `COIN_JACKAL` | 2 | levelS1 | b | untested |  |
| POWERUP | 0x01 | `COIN_MED` | 2 | levelS8 | b | untested |  |
| POWERUP | 0x01 | `COIN_MINOTAUR` | 2 | levelS4 | b | untested |  |
| POWERUP | 0x01 | `COIN_OGR` | 2 | levelS6 | b | untested |  |
| POWERUP | 0x01 | `COIN_SILVER` | 1 | levelT2 | b | untested |  |
| POWERUP | 0x01 | `COIN_TIGRESS` | 2 | levelS2 | b | untested |  |
| POWERUP | 0x01 | `COIN_UNI` | 2 | levelS9 | b | untested |  |
| POWERUP | 0x01 | `TREAS_BAR1` | 10 | levelA4 | b | untested |  |
| POWERUP | 0x01 | `TREAS_BAR2` | 6 | levelA4 | b | untested |  |
| POWERUP | 0x01 | `TREAS_GEMS` | 19 | levelA4 | b | untested |  |
| POWERUP | 0x01 | `TREAS_GOLD` | 33 | levelA3 | b | untested |  |
| POWERUP | 0x01 | `TREAS_GOLDGEM` | 27 | levelA1 | b | untested |  |
| POWERUP | 0x01 | `TREAS_GOLDSIL` | 32 | levelA1 | b | untested |  |
| POWERUP | 0x01 | `TREAS_JUNK` | 26 | levelA1 | b | untested |  |
| POWERUP | 0x01 | `TREAS_SILVER` | 35 | levelA1 | b | untested |  |
| POWERUP | 0x02 | `KEY` | 41 | levelA1 | b | untested |  |
| POWERUP | 0x02 | `KEYRING` | 39 | levelA1 | b | untested |  |
| POWERUP | 0x03 | `APPLE` | 38 | levelA1 | b | untested |  |
| POWERUP | 0x03 | `BADMEAT` | 4 | levelA2 | b | untested |  |
| POWERUP | 0x03 | `BANANNA` | 34 | levelA1 | b | renders but behavior wrong | Part C 2: any item a general drops lands where he fell (the game tosses it): stuck by a portal on levelG1 |
| POWERUP | 0x03 | `CHERRY` | 36 | levelA1 | b | verified | Mark 2026-11-27, Rev 0, early forest |
| POWERUP | 0x03 | `CHICKEN` | 32 | levelA4 | b | untested |  |
| POWERUP | 0x03 | `FOODPLATE` | 8 | levelA6 | b | untested |  |
| POWERUP | 0x03 | `GAPPLE` | 18 | levelA1 | b | untested |  |
| POWERUP | 0x03 | `HAM` | 15 | levelA4 | b | untested |  |
| POWERUP | 0x03 | `MELLON` | 9 | levelC1 | b | untested |  |
| POWERUP | 0x03 | `PINEAPPLE` | 23 | levelA1 | b | untested |  |
| POWERUP | 0x03 | `RIBS` | 14 | levelA5 | b | untested |  |
| POWERUP | 0x03 | `STEAK` | 24 | levelA1 | b | untested |  |
| POWERUP | 0x04 | `POT_BLU` | 30 | levelA1 | b | untested |  |
| POWERUP | 0x04 | `POT_GRE` | 17 | levelD1 | b | untested |  |
| POWERUP | 0x04 | `POT_RED` | 20 | levelA3 | b | untested |  |
| POWERUP | 0x04 | `POT_YEL` | 21 | levelC1 | b | untested |  |
| POWERUP | 0x05 | `ACIDICON` | 12 | levelA3 | b | untested |  |
| POWERUP | 0x05 | `ELECICON` | 8 | levelA5 | b | untested |  |
| POWERUP | 0x05 | `FIREICON` | 8 | levelC4 | b | untested |  |
| POWERUP | 0x05 | `HAMMER_ICON` | 9 | levelA1 | b | untested |  |
| POWERUP | 0x05 | `LIGHTICON` | 15 | levelC2 | b | untested |  |
| POWERUP | 0x05 | `MULTI5ICON` | 3 | levelF1 | b | untested |  |
| POWERUP | 0x05 | `MULTIICON` | 16 | levelA5 | b | untested |  |
| POWERUP | 0x05 | `RAPIDFIRE` | 16 | levelB2 | b | untested |  |
| POWERUP | 0x05 | `REFLECTICON` | 7 | levelA2 | b | untested |  |
| POWERUP | 0x05 | `XBOWICON` | 10 | levelC3 | b | untested |  |
| POWERUP | 0x06 | `FW_SHLD_ICON` | 8 | levelA2 | b | untested |  |
| POWERUP | 0x06 | `GASMASK` | 5 | levelG3 | b | untested |  |
| POWERUP | 0x06 | `HALOICON` | 10 | levelA1 | b | untested |  |
| POWERUP | 0x06 | `INVULGICON` | 6 | levelA4 | b | untested |  |
| POWERUP | 0x06 | `INVULICON` | 9 | levelA4 | b | untested |  |
| POWERUP | 0x06 | `L_SHLD_ICON` | 5 | levelB2 | b | untested |  |
| POWERUP | 0x06 | `RF_SHLD_ICON` | 10 | levelB4 | b | untested |  |
| POWERUP | 0x07 | `BOOSTICON` | 23 | levelA4 | b | untested |  |
| POWERUP | 0x09 | `BREATHEA_ICON` | 4 | levelC4 | b | untested |  |
| POWERUP | 0x09 | `BREATHEE_ICON` | 6 | levelC4 | b | untested |  |
| POWERUP | 0x09 | `BREATHEF_ICON` | 6 | levelA1 | b | untested |  |
| POWERUP | 0x09 | `GROWPOT` | 9 | levelA5 | b | untested |  |
| POWERUP | 0x09 | `INVISICON` | 15 | levelA4 | b | untested |  |
| POWERUP | 0x09 | `LEVITICON` | 6 | levelA2 | b | verified | Mark 2026-11-27 (Limited Levitation) |
| POWERUP | 0x09 | `PHOENIX_ICON` | 6 | levelB2 | b | verified | Mark 2026-11-27 |
| POWERUP | 0x09 | `POJOEGG` | 7 | levelA6 | b | untested |  |
| POWERUP | 0x09 | `SHRINKPOT` | 9 | levelC3 | b | untested |  |
| POWERUP | 0x09 | `TIMEICON` | 6 | levelC1 | b | untested |  |
| POWERUP | 0x09 | `TURBOPUP` | 38 | levelA1 | b | verified | Mark 2026-11-27 |
| POWERUP | 0x09 | `XRAYICON` | 8 | levelB4 | b | untested |  |
| POWERUP | 0x0a | `RUNEA1` | 2 | levelA3 | b | untested |  |
| POWERUP | 0x0a | `RUNEA2` | 2 | levelK3 | b | untested |  |
| POWERUP | 0x0a | `RUNEA3` | 2 | levelK1 | b | untested |  |
| POWERUP | 0x0a | `RUNEB1` | 2 | levelB1 | b | untested |  |
| POWERUP | 0x0a | `RUNEB2` | 2 | levelI2 | b | untested |  |
| POWERUP | 0x0a | `RUNEB3` | 2 | levelI3 | b | untested |  |
| POWERUP | 0x0a | `RUNEC1` | 2 | levelC1 | b | untested |  |
| POWERUP | 0x0a | `RUNEC2` | 2 | levelG1 | b | untested |  |
| POWERUP | 0x0a | `RUNEC3` | 2 | levelG4 | b | untested |  |
| POWERUP | 0x0a | `RUNED1` | 2 | levelD2 | b | untested |  |
| POWERUP | 0x0a | `RUNED2` | 2 | levelJ6 | b | untested |  |
| POWERUP | 0x0a | `RUNED3` | 2 | levelJ4 | b | untested |  |
| POWERUP | 0x0a | `RUNEE1` | 2 | levelH3 | b | untested |  |
| POWERUP | 0x0c | `OBELISK` | 1 | levelT2 | b | untested |  |
| POWERUP | 0x0d | `QUEST_BELLOWS` | 2 | levelC3 | b | untested |  |
| POWERUP | 0x0d | `QUEST_BOOK` | 2 | levelK4 | b | untested |  |
| POWERUP | 0x0d | `QUEST_ICE` | 2 | levelA2 | b | untested |  |
| POWERUP | 0x0d | `QUEST_JAV` | 2 | levelB5 | b | untested |  |
| POWERUP | 0x0d | `QUEST_LAMP` | 2 | levelI4 | b | untested |  |
| POWERUP | 0x0d | `QUEST_PARCH` | 2 | levelG3 | b | untested |  |
| POWERUP | 0x0d | `QUEST_SLAMP` | 2 | levelJ2 | b | untested |  |
| POWERUP | 0x0d | `QUEST_SOUL` | 2 | levelE1 | b | untested |  |
| POWERUP | 0x0d | `QUEST_SWORD` | 2 | levelD4 | b | untested |  |
| POWERUP | 0x0e | `SCROLL` | 33 | levelA1 | b | verified | 2026-11-28: ground and barrel scrolls show their plate (Mark, levelA1, levelB2) |
| POWERUP | 0x0f | `GEMBLACK` | 19 | levelA1 | b | untested |  |
| POWERUP | 0x0f | `GEMBLUE` | 16 | levelA1 | b | untested |  |
| POWERUP | 0x0f | `GEMGREEN` | 19 | levelA1 | b | untested |  |
| POWERUP | 0x0f | `GEMORANGE` | 3 | levelL1 | b | untested |  |
| POWERUP | 0x0f | `GEMPURPLE` | 11 | levelB1 | b | untested |  |
| POWERUP | 0x0f | `GEMRED` | 6 | levelG1 | b | untested |  |
| POWERUP | 0x0f | `GEMWHITE` | 20 | levelB1 | b | untested |  |
| POWERUP | 0x0f | `GEMYELLOW` | 19 | levelA1 | b | untested |  |
| POWERUP | 0x10 | `GARGEAGL` | 8 | levelA1 | b | untested |  |
| POWERUP | 0x10 | `GARGLION` | 13 | levelC1 | b | untested |  |
| POWERUP | 0x10 | `GARGSERP` | 7 | levelB3 | b | untested |  |
| SOUND | 0x00 | `armour` | 44 | levelA1 | d | untested |  |

## Projectiles and effects (not item placements)

| object | priority | status | note |
| --- | --- | --- | --- |
| Warrior `AXE_THROW0` | c | verified | per projectiles.md (levelA1) |
| Archer `BOW_THROW1…4` | c | verified | per projectiles.md (levelA1) |
| Valkyrie `SWD_THROW0` | c | untested | Part C 3: draws right in three runs (plain, power, phoenix); the playtest's white square not reproduced yet |
| Wizard `STF_THROW1…3` | c | untested | |
| Dwarf, Knight, Sorceress, Jester and the secret characters' throws | c | untested | WEAPONS table rows in projectiles.md |
| Missile streaks | c | absent | STATUS.md |
| Magic element models | c | absent | STATUS.md |
| Scroll popup plate | b | absent | Part C 4 |
