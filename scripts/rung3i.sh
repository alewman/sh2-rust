#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Rung 3i: the instruction timing level (instruction.rs, the reference's instruction.py) and
# the BSC without refresh. The families of rungs 3, 4 and 5 (pipeline figures and programs,
# the speed loop, the write-buffer and purge programs, 32xspd, DN's loops, the S1 input
# captures, the read cycles, the edges, seeded fuzz and fresh-chip restores) run on chips
# built with timing="instruction"; seed 2's fuzz and fresh families also with
# sdram_refresh=False. Every bus cycle, every step, every capture identical
# (scripts/lockstep.py). The pipeline level's rungs are unchanged.
# BIN: another build of sh2-trace; LABEL: where its traces go.
set -euo pipefail
source "$(dirname "$0")/env.sh"
require_reference
[ -n "${BIN:-}" ] || build
S="$ROOT/external/scenarios"
make() { [ -d "$1" ] || "$REFERENCE_PYTHON" "$ROOT/scripts/make_scenarios.py" "$SH2_PYTHON" "$@" > /dev/null; }
make "$S/i-pipeline" --only pipeline --only bench --timing instruction
make "$S/i-rung4" --only rung4 --timing instruction
make "$S/i-s1" --only s1 --timing instruction
make "$S/i-edges" --only edges --timing instruction
make "$S/i-rc" --only rc --timing instruction
make "$S/i-fuzz-s1-n40" --only fuzz --only fresh --fuzz 40 --seed 1 --timing instruction
make "$S/i-nr-fuzz-s2-n40" --only fuzz --only fresh --fuzz 40 --seed 2 --timing instruction --no-refresh
exec python3 "$ROOT/scripts/lockstep.py" "$S/i-pipeline" "$S/i-rung4" "$S/i-s1" "$S/i-edges" "$S/i-rc" "$S/i-fuzz-s1-n40" \
    "$S/i-nr-fuzz-s2-n40" --rust "${BIN:-$ROOT/target/release/sh2-trace}" --label "${LABEL:-main}-3i" ${EXPLAIN:+--explain}
