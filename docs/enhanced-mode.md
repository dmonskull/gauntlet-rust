# Enhanced mode (plan)

A modern look for the port, on top of a game that still plays exactly
like the original. Proposed by Mark, 2026-11-29. Nothing here is built
yet; this is the design to build it against.

## The rule it rests on

The port has two layers:

- **The game**: everything that decides what happens (movement,
  collision, combat, monsters, items, timing, randomness). It follows
  the original's code (`docs/`, checked against Rev 0 in Dolphin) and
  runs the same whether enhanced mode is on or off.
- **The picture**: how that is drawn. The faithful renderer draws it as
  the GameCube did; enhanced mode draws the same state another way.

Enhanced mode only ever **reads** the game. It never adds a component,
event, timer or random draw that game code can see, and never changes a
value the game uses. That is what keeps:

- **Online play working.** The simulation is deterministic lockstep
  ([online.md](online.md)): machines exchange inputs and compare
  checksums. One player can play enhanced and another faithful; their
  games stay identical because only the pictures differ.
- **The checks honest.** The Dolphin comparisons (`tools/gdl-warp
  compare`), the gate's smoke run and the screenshots in
  [verification.md](verification.md) run with it off, so the faithful
  port stays the reference.
- **The code fit to offer upstream.** It is a separate plugin in its own
  folder, so the original author can take the faithful fixes without it,
  or take it as an optional extra. (Mark decides what goes upstream and
  posts it himself.)

## How it's switched

- `GDL_ENHANCED=1` (and later a menu setting) turns it on; off by default.
- Each feature has its own switch inside it (`GDL_ENHANCED=lights,bloom`
  or a settings file), so any one can be turned off if it looks wrong or
  runs slowly.
- Code: `crates/gdl-game/src/enhanced/`, one `EnhancedPlugin` added in
  `main.rs` only when it's on. Faithful files get at most a hook that
  does nothing while it's off (a material flag, a marker read by
  enhanced systems).
- Tests: a test that the game's checksum over a scripted run is the same
  with enhanced mode on and off (the lockstep guarantee), and a gate step
  taking one enhanced screenshot so it can't silently break.

## Where the picture stands now

- Level geometry, items and characters draw with one custom material
  (`LevelMaterial`, `level.wgsl`) that copies the GameCube's TEV stages
  in gamma space, into a float target with tonemapping off (`gamma.rs`
  converts at the end).
- Lighting is the game's: prelit vertex colours and lightmaps on the
  levels, one scene light computed per pixel for the rest, and the
  game's 13 point lights ([rendering.md](rendering.md)).
- Particles are camera-facing squares from the game's particle maths.

So most modern effects need two things first: a **linear, HDR path** for
enhanced mode (the faithful one stays gamma), and `LevelMaterial` taking
part in Bevy's **depth/normal prepass** and **shadow pass**.

## The features, in the order to build them

### Phase 0: foundation
- The plugin, the switches, the checksum test, the gate screenshot.
- Enhanced camera: HDR on, a real tonemapper (AgX or TonyMcMapface),
  linear-space blending for enhanced materials.
- `LevelMaterial` gains a prepass and shadow-pass shader (needed by
  phases 2 and 3).

### Phase 1: light (the biggest win)
- **Many dynamic lights**, per pixel with smooth falloff: torches and
  braziers, fire spouts while they burn, lava and fire pools, magic
  shots and potions in flight, glowing pickups, exits and portals, hero
  hand glows. Colour and size come from what each thing already is (its
  texture, its effect record), with a table to tune by hand.
- **Bloom** on what glows: additive textures (glows, flames, sparks),
  lava, magic. Bevy's `Bloom`.
- **Emissive** surfaces: lava, fire, glowing runes and crystals stay
  bright when the rest is dark.

### Phase 2: air
- **Fog**: distance fog per realm (dark, damp dungeons; hazy fields),
  and volumetric fog with light shafts where a level has a strong light
  (Bevy's `DistanceFog`, `VolumetricFog`/`FogVolume`). The game's own
  fog cards stay as they are.
- **Particles**: soft particles (they fade where they meet walls and
  floors instead of cutting through), more and finer sparks and embers,
  smoke that is lit by the lights around it, heat shimmer over fire and
  lava. Same emitters and timing as the game's, drawn richer.
- **Atmosphere**: dust in light beams, drifting embers in fire realms,
  falling snow in the ice realm, from the level's realm, never touching
  the game.

### Phase 3: depth
- **Real-time shadows** from the scene light and the strongest dynamic
  lights, for heroes, monsters and items (the game's blob shadow can
  stay under them or go).
- **Ambient occlusion** (`ScreenSpaceAmbientOcclusion`): contact
  darkening in corners and under things.
- **Normal maps** made from the textures, so walls and floors catch the
  dynamic lights.

### Phase 4: polish
- Anti-aliasing (TAA or SMAA), anisotropic filtering, any resolution,
  high refresh (the game ticks at 30 Hz; drawing is already
  interpolated between ticks).
- Water and lava shaders: moving surfaces, reflections where it suits
  (`ScreenSpaceReflections`).
- Optional colour grading per realm.
- **Texture packs**: higher-resolution textures from a folder the player
  supplies, matched by texture name; nothing shipped in the repo.

## What it won't do

- Change gameplay: no extra monsters, different damage, speeds, timing,
  camera behaviour or difficulty. (Anything like that is a separate
  "gameplay mod" with its own rules, if ever.)
- Ship game assets or another game's assets.
- Replace the faithful renderer: it stays the default and the reference.

## Before starting

The faithful look is finished first, so enhanced mode builds on a
correct base: the open checks in [audit.md](audit.md) (the lava vents'
lighting, the HUD colours, the spouts' timing) and the rest of the
brief's work.
