#!/usr/bin/env bash
# One check session: builds the game, then starts it on a named level with a
# named hero, against Mark's Rev 0 tree. Everything it writes (log, shots)
# goes into the capture folder, outside the repo, so nothing from the game
# can be committed by accident.
#
# Usage: tools/session.sh LEVEL [HERO] [options]
#   LEVEL     levelA1 … (tools/session.sh --levels lists them)
#   HERO      WAR | VAL | WIZ | ARC (the elf) | DWF | KNI | … (default VAL)
#   --variant V     colour folder (default BLU)
#   --warp x,y,z    put the hero there on the first frame (GDL_WARP)
#   --near x,y,z    log every model placed within 12 units of there
#   --look x,y,z[,dist[,yaw]]  hold the camera on that point (GDL_LOOK_AT;
#                   dist default 12, yaw in degrees, 0 looks from -Z)
#   --shot NAME     save a screenshot after --at ticks, named
#                   LEVEL__NAME.png, then quit (capture convention)
#   --at TICKS      when to take --shot (default 300 = 10 s)
#   --burst N,K     with --shot: N shots K ticks apart (NAME.png, NAME_1.png…),
#                   to catch a cycle such as a fire spout's jet
#   --immortal      the hero can't die
#   --character N   play the port's saved character N (characters.ron;
#                   tools/gdl-save to-rust copies one in from Dolphin's .gci)
#   --fix NAME      turn on a fix for the original game's own bugs (docs/fixes.md;
#                   "all" for every one); repeat for several
#   --no-scenes     no opening shot, no tower welcome or wizard scenes: the camera
#                   on the hero from the start (side-by-side shots)
#   --no-build      skip cargo build
#   --menus         start at the title screen instead (character select,
#                   Tower; the brief's Part C 5 test)
# Env: GDL_GAME (default ~/Games/Gauntlet-Dark-Legacy/disc/files),
#      GDL_CAPTURES (default ~/Games/Gauntlet-Dark-Legacy/captures)
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
GAME=${GDL_GAME:-$HOME/Games/Gauntlet-Dark-Legacy/disc/files}
CAP=${GDL_CAPTURES:-$HOME/Games/Gauntlet-Dark-Legacy/captures}
if [[ ${1:-} == --levels ]]; then ls "$GAME/Gauntlet/LEVELS"; exit 0; fi
[[ $# -ge 1 ]] || { sed -n '2,24p' "$0"; exit 1; }
LEVEL=$1; shift
HERO=VAL
if [[ $# -ge 1 && $1 != --* ]]; then HERO=${1^^}; shift; fi
VARIANT=BLU; BUILD=1; MENUS=0; SHOT=""; AT=300; BURST=1,10
while [[ $# -gt 0 ]]; do
  case $1 in
    --variant) VARIANT=${2^^}; shift 2 ;;
    --warp) export GDL_WARP=$2; shift 2 ;;
    --near) export GDL_LIST_NEAR=$2; shift 2 ;;
    --look) export GDL_LOOK_AT=$2; shift 2 ;;
    --shot) SHOT=$2; shift 2 ;;
    --at) AT=$2; shift 2 ;;
    --burst) BURST=$2; shift 2 ;;
    --immortal) export GDL_IMMORTAL=1; shift ;;
    --character) export GDL_CHARACTER=$2; shift 2 ;;
    --no-scenes) export GDL_NO_SCENES=1; shift ;;
    --fix) export GDL_FIXES=${GDL_FIXES:+$GDL_FIXES,}$2; shift 2 ;;
    --no-build) BUILD=0; shift ;;
    --menus) MENUS=1; shift ;;
    *) echo "unknown option $1"; exit 1 ;;
  esac
done
[[ -d $GAME/Gauntlet/LEVELS/$LEVEL ]] || { echo "no level $LEVEL in $GAME"; exit 1; }
mkdir -p "$CAP/port" "$CAP/logs"
if (( BUILD )); then cargo build -p gdl-game; fi
STAMP=$(date +%Y%m%d-%H%M%S)
LOG=$CAP/logs/${LEVEL}__${HERO}__$STAMP.log
export RUST_LOG=${RUST_LOG:-warn,gdl_game::mark_spot=info,gdl_game::items=info,gdl_game::hazards=info,gdl_game::projectiles=info,gdl_game::world=info,gdl_game::point_lights=info}
export GDL_SKIP_INTRO=${GDL_SKIP_INTRO:-1}
if [[ -n $SHOT ]]; then
  export GDL_SHOT_CLOCK=ticks GDL_SHOT_AT=$AT GDL_SHOTS=${BURST%,*} GDL_SHOT_EVERY=${BURST#*,} GDL_SCREENSHOT=$CAP/port/${LEVEL}__${SHOT}.png
fi
echo "build $(git rev-parse --short HEAD)$(git diff --quiet || echo +dirty) · $LEVEL · $HERO/$VARIANT · log $LOG"
if (( MENUS )); then
  ./target/debug/gdl-game "$GAME" 2>&1 | tee "$LOG"
else
  ./target/debug/gdl-game "$GAME" --level "$LEVEL" --character "$HERO" --variant "$VARIANT" 2>&1 | tee "$LOG"
fi
