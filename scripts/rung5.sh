#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Rung 5: the modules, through seeded fuzz. Random programs over every form with random
# BSC (ordinary and synchronous DRAM with refresh), cache, FRT, WDT, INTC, DMAC, DIVU and
# SCI settings, pins changed between steps, direct register accesses, resets and save-state
# round trips (scripts/make_scenarios.py, fuzz family), and with seed 1 the 36 edge
# scenarios (its edges family): every bus cycle, step and slice state identical. FUZZ scenarios (default 40) from SEED (default 1).
set -euo pipefail
source "$(dirname "$0")/env.sh"
require_reference
[ -n "${BIN:-}" ] || build
FUZZ=${FUZZ:-40}; SEED=${SEED:-1}
DIR="$ROOT/external/scenarios/fuzz-s$SEED-n$FUZZ"
[ -d "$DIR" ] || "$REFERENCE_PYTHON" "$ROOT/scripts/make_scenarios.py" "$SH2_PYTHON" "$DIR" --only fuzz --fuzz "$FUZZ" --seed "$SEED" > /dev/null
# With seed 1, the edge family too: the paths random programs seldom reach (rung 6 found one).
EDGES="$ROOT/external/scenarios/edges"
[ -d "$EDGES" ] || "$REFERENCE_PYTHON" "$ROOT/scripts/make_scenarios.py" "$SH2_PYTHON" "$EDGES" --only edges > /dev/null
[ "$SEED" = 1 ] && set -- "$EDGES" || set --
exec python3 "$ROOT/scripts/lockstep.py" "$DIR" "$@" --rust "${BIN:-$ROOT/target/release/sh2-trace}" --label "${LABEL:-main}" ${EXPLAIN:+--explain}
