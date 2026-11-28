#!/usr/bin/env bash
# Decompiles both main.dol revisions with Ghidra, headless: downloads Java
# 21, Ghidra 12.1 and the GameCube loader once (into ~/Projects/gauntlet-dols/
# ghidra-tools), analyses each DOL and writes every function's C to
# ~/Projects/gauntlet-dols/decomp/main_rev0.c and main_rev1.c. Takes a
# while (tens of minutes per revision). The output is the game's own code:
# it stays in that folder and never goes into the repo.
# Usage: tools/decompile.sh [rev0|rev1]   (default: both)
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DOLS=${GDL_DOLS:-$HOME/Projects/gauntlet-dols}
T=$DOLS/ghidra-tools
OUT=$DOLS/decomp
mkdir -p "$T" "$OUT" "$DOLS/ghidra-projects"
cd "$T"
if [[ ! -d jdk ]]; then
  echo "== downloading Java 21"
  curl -fL -o jdk.tgz "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_x64_linux_hotspot_21.0.13.1_2.tar.gz"
  mkdir jdk && tar xzf jdk.tgz -C jdk --strip-components=1 && rm jdk.tgz
fi
if [[ ! -d ghidra ]]; then
  echo "== downloading Ghidra 12.1 and the GameCube loader"
  curl -fL -o ghidra.zip https://github.com/NationalSecurityAgency/ghidra/releases/download/Ghidra_12.1_build/ghidra_12.1_PUBLIC_20260513.zip
  python3 -m zipfile -e ghidra.zip . && rm ghidra.zip && mv ghidra_12.1_PUBLIC ghidra
  curl -fL -o gcl.zip https://github.com/Cuyler36/Ghidra-GameCube-Loader/releases/download/1.3.1/GameCubeLoader-1.3.0-921504c-Ghidra_12.1.zip
  python3 -m zipfile -e gcl.zip ghidra/Ghidra/Extensions/ && rm gcl.zip
fi
# Python's unzip drops the executable bits: the decompiler and the
# launcher need them back.
chmod +x ghidra/support/analyzeHeadless ghidra/support/launch.sh ghidra/Ghidra/Features/*/os/linux_x86_64/*
export JAVA_HOME=$T/jdk PATH=$T/jdk/bin:$PATH
for rev in ${1:-rev0 rev1}; do
  dol=$DOLS/main_$rev.dol
  [[ -f $dol ]] || { echo "no $dol"; exit 1; }
  echo "== $rev: analysing (long) — log $OUT/main_$rev.log"
  # As an ELF: the GameCube loader asks questions in a dialog, which a
  # headless run can't answer; its Gekko language is still used.
  python3 "$ROOT/tools/ghidra/dol2elf.py" "$dol" "$OUT/main_$rev.elf"
  "$T/ghidra/support/analyzeHeadless" "$DOLS/ghidra-projects" "gdl_$rev" \
    -import "$OUT/main_$rev.elf" -overwrite \
    -processor "PowerPC:BE:32:Gekko_Broadway" -cspec default \
    -scriptPath "$ROOT/tools/ghidra" -postScript ExportDecompiled.java "$OUT/main_$rev.c" \
    > "$OUT/main_$rev.log" 2>&1
  grep -E "ExportDecompiled:|ERROR" "$OUT/main_$rev.log" | tail -3
done
echo "done: $OUT"
