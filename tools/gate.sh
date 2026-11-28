#!/usr/bin/env bash
# The regression gate: run before every commit. A fix that fails it doesn't
# ship. Steps: clean build, the workspace's tests over the real disc data,
# a scripted smoke run, then the manual smoke list (docs/verification.md).
# Usage: tools/gate.sh [--skip-tests]
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
GAME=${GDL_GAME:-$HOME/Games/Gauntlet-Dark-Legacy/disc/files}
CAP=${GDL_CAPTURES:-$HOME/Games/Gauntlet-Dark-Legacy/captures}
OUT=$CAP/gate/$(date +%Y%m%d-%H%M%S)
mkdir -p "$OUT"
fail() { echo "GATE FAILED: $*"; exit 1; }

echo "== 1/4 build"
cargo build -p gdl-game 2>&1 | tee "$OUT/build.log" | grep -E "^(warning|error)" | sort | uniq -c
grep -q "^error" "$OUT/build.log" && fail "build"

if [[ ${1:-} != --skip-tests ]]; then
  echo "== 2/4 tests"
  GAUNTLET_ASSET_ROOT=$GAME/Gauntlet cargo test --workspace --exclude gdl-net 2>&1 | tee "$OUT/test.log" | grep -E "^test result|FAILED|panicked" 
  grep -qE "test result: FAILED|error\[" "$OUT/test.log" && fail "tests"
fi

echo "== 3/4 scripted smoke (levelA1, Valkyrie, moving and attacking 40 s)"
GDL_SKIP_INTRO=1 GDL_MUTE=1 GDL_BUTTONS=attack GDL_STICK="0.4,1" GDL_SHOT_CLOCK=ticks GDL_SHOT_AT=1200 GDL_SHOTS=1 \
  GDL_SCREENSHOT=$OUT/levelA1__smoke__end.png RUST_LOG=warn \
  timeout 120 ./target/debug/gdl-game "$GAME" --level levelA1 --character VAL > "$OUT/smoke.log" 2>&1
grep -q panicked "$OUT/smoke.log" && { grep -m3 -A3 panicked "$OUT/smoke.log"; fail "smoke panicked"; }
[[ -f $OUT/levelA1__smoke__end.png ]] || fail "smoke took no screenshot (see $OUT/smoke.log)"

echo "== 4/4 manual smoke (about 5 minutes): tools/session.sh levelA1 VAL --no-build --menus"
cat <<'LIST'
  [ ] boots to the title, character select works
  [ ] a level loads; the hero attacks and throws
  [ ] picks up a food item (health goes up)
  [ ] takes damage from a hazard (fire spout) and the flame shows
  [ ] no new warnings in the log beyond the last gate's
LIST
echo "gate passed steps 1-3 · output in $OUT"
