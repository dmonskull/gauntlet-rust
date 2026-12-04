# Rev 0 → Rev 1: what the later `main.dol` changes

Started 2026-11-28. Rev 0 (`e5892595…`, 2,348,992 B, the disc tree's own
`sys/main.dol`) against Rev 1 (`7cba77aa…`, 2,351,264 B). The game data is
byte-identical between the two; only the program differs. The port
follows Rev 0; anything here is a lead, and porting a Rev 1 behaviour
needs Mark's OK first (brief, Part D).

## Method so far

Functions split at their `stwu r1` prologues (2,152 in each), matched in
order after masking what moves when data moves (branch targets,
`lis`/`addi` halves, load and store displacements). 184 blocks differ;
about 60 differ in length, which is where logic changed. Rev 1's text is
0x860 bytes longer and its small-data areas moved +0x620, so its `r2` is
`0x8034D720` (Rev 0: `0x8034D100`).

**Caveat:** Rev 1 also moved fields in the big per-player record (the
input read clears `+0x828…` in Rev 0, `+0x678…` in Rev 1), so many
"changes" are only layout. Telling real fixes from layout needs both
versions decompiled and compared function by function (Ghidra, next).

## Decompiled comparison (2026-11-28)

`tools/decompile.sh` (Ghidra 12.1, headless; the DOL wrapped as an ELF by
`tools/ghidra/dol2elf.py`, Gekko language from the GameCube loader)
decompiles both on Mark's PC in about a minute each: Rev 0 2,962
functions, Rev 1 2,961, none failed. Output stays in
`~/Projects/gauntlet-dols/decomp/` (the game's own code: never in the
repo). Matched in order with names, addresses and literals masked, 649
functions differ in text; the list, least alike first, is
`decomp/rev0-vs-rev1-functions.txt`. Most are the moved data; read so far:

| Rev 0 | Rev 1 | what changed |
| --- | --- | --- |
| `FUN_8007b4ec` | `FUN_8007b558` | the name check: Rev 1's code name `DBRNKR` and the developer prompts (below) |
| `FUN_800aea84` | `FUN_800af254` | a stub that only returned 1 now passes a two-byte value from its third argument to `FUN_800cb060` — one of the pad path's stubs (combat.md: `FUN_800aea8c`, `FUN_800aea7c`), so likely the controller (rumble or an analog value) |
| `FUN_8006af38` | `FUN_8006af44` | Rev 0 waits until the frame counter (`r13-0x6990`) has moved on twice before its call; Rev 1 drops the wait — a two-frame stall gone |
| `FUN_80014fa0` | `FUN_80014fc8` | a button check that took input bits `0x100000`/`0x200000` also takes `0x400000`/`0x800000` |
| `FUN_80067af8` | `FUN_80067b0c` | three resets always run in Rev 0; Rev 1 picks them by flag bits |
| `FUN_8007fbcc` | `FUN_8008033c` | held powers: same logic over the moved records (+ one more branch, to read) |

Still to read, least alike first: `FUN_800ba13c`, `FUN_800c36f8`,
`FUN_80040008` (the boss loader), `FUN_800b3a14`, `FUN_800bf31c`,
`FUN_800c06a0`, `FUN_80033c3c` (packing the pads), `FUN_8006a7fc`, and the
`0x800e…` group (library code, shorter in Rev 1).

## Findings (raw diff, before decompiling)

| Rev 0 | Rev 1 | what | change |
| --- | --- | --- | --- |
| `FUN_8007b4f8` | `0x8007b564` | the name check (the hero's name at `+0xA80` against the code names, `MNTHRX`, `ARIENT`, `ADMBLY`…) | grows 160 → 603 instructions: a new code name `DBRNKR`, an `AAAAAA` check, and a set of yes/no prompts — `Access?`, `Fly?`, `Shards?`, `Runes?`, `Cheats?`, `Rand !!` — through a new routine at `0x8006afe0`. Looks like a developer menu added in Rev 1, not a fix. |
| `FUN_80033c3c` | `0x80033c5c` | packing the pads into the input word (combat.md) | +21 instructions; a path that set `r13-0x7504` to 1 is gone and new ones added — real logic change, to read |
| `FUN_80032b94` | `0x80032b84` | the input read (camera.md) | +12; partly the record's new layout |
| `FUN_8007fbcc` | `0x80080340` | held powers (powers.md) | +21 |
| `FUN_8007c4f0` | `0x8007cc48` | the hero's per-frame stats (the halo's drain, the turbo meter) | +6 |
| `FUN_80040008` | `0x800400f0` | the critter (boss) loader (monsters.md) | −20 |
| `FUN_8006d7f4` | `0x8006d7ec` | the message box (frontend.md) | +2 |

Not yet named: the rest of the ~60 changed-length functions (list in the
session's notes), and two functions Rev 1 adds.
