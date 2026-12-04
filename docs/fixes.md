# Fixes for the original game's bugs

The port copies Rev 0, bugs included, so it plays and looks like the
original and the Dolphin checks stay exact. Where the original has a bug
that changes only how the game looks or sounds, the port can fix it as an
option: off by default, on with `GDL_FIXES=<name>[,<name>...]`
(`GDL_FIXES=all` for every one) or `tools/session.sh --fix <name>`. The
code is `crates/gdl-game/src/fixes.rs`.

A fix never changes the game's state (what happens, when, or the random
draws), only how it's drawn or heard, so players with different fixes
stay in step online.

| name | the original | with the fix |
| --- | --- | --- |
| `lighting` | its software lighting (items, heroes, monsters, anything without prelit colours) uses the light matrix transposed: only the light's X reaches the normals, at most 0.156 of the light, so those things are lit almost only by the ambient 0.8 ([rendering.md](rendering.md), "Lighting") | the real N · L: faces toward the light are lit by it (up-facing ones most, the levels' light being nearly straight down); a lava vent comes out about 1.8× brighter than the original's |
