#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Rung 3m: the middle timing level (middle.rs, the reference's middle.py) and the BSC without
# refresh. The families of rungs 3, 4 and 5 (pipeline figures and programs, the speed loop,
# the write-buffer and purge programs, 32xspd, DN's loops, the S1 input captures, the read
# cycles, the edges, seeded fuzz and fresh-chip restores) run on chips built with
# timing="middle"; seed 2's fuzz and fresh families also with sdram_refresh=False. Every bus
# cycle, every step, every capture identical (scripts/lockstep.py). The pipeline and
# instruction levels' rungs are unchanged.
# BIN: another build of sh2-trace; LABEL: where its traces go.
set -euo pipefail
source "$(dirname "$0")/env.sh"
require_reference
[ -n "${BIN:-}" ] || build
S="$ROOT/external/scenarios"
make() { [ -d "$1" ] || "$REFERENCE_PYTHON" "$ROOT/scripts/make_scenarios.py" "$SH2_PYTHON" "$@" > /dev/null; }
make "$S/m-pipeline" --only pipeline --only bench --timing middle
make "$S/m-rung4" --only rung4 --timing middle
make "$S/m-s1" --only s1 --timing middle
make "$S/m-edges" --only edges --timing middle
make "$S/m-rc" --only rc --timing middle
make "$S/m-fuzz-s1-n40" --only fuzz --only fresh --fuzz 40 --seed 1 --timing middle
make "$S/m-nr-fuzz-s2-n40" --only fuzz --only fresh --fuzz 40 --seed 2 --timing middle --no-refresh
exec python3 "$ROOT/scripts/lockstep.py" "$S/m-pipeline" "$S/m-rung4" "$S/m-s1" "$S/m-edges" "$S/m-rc" "$S/m-fuzz-s1-n40" \
    "$S/m-nr-fuzz-s2-n40" --rust "${BIN:-$ROOT/target/release/sh2-trace}" --label "${LABEL:-main}-3m" ${EXPLAIN:+--explain}
