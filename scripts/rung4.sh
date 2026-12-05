#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Rung 4: the hardware numbers' programs. tests/test_rung4.py's write-buffer and CCR-purge
# programs, 32xspd's cached-read loop, every runnable DN P2 loop (160, both samples) and
# the purge-order values on validation/rung4/dn.py's CPS3-like board: every bus cycle and
# step identical to the reference's (whose own tests check those against DN and 32xspd).
# With them the S1 family (``s1-*``, the FRT's input capture on FTI: the reference's
# tests/test_frt_capture.py as operations, and programs taking ICI).
set -euo pipefail
source "$(dirname "$0")/env.sh"
require_reference
[ -n "${BIN:-}" ] || build
DIR="$ROOT/external/scenarios/rung4"
[ -d "$DIR" ] || "$REFERENCE_PYTHON" "$ROOT/scripts/make_scenarios.py" "$SH2_PYTHON" "$DIR" --only rung4 > /dev/null
S1="$ROOT/external/scenarios/s1"
[ -d "$S1" ] || "$REFERENCE_PYTHON" "$ROOT/scripts/make_scenarios.py" "$SH2_PYTHON" "$S1" --only s1 > /dev/null
exec python3 "$ROOT/scripts/lockstep.py" "$DIR" "$S1" --rust "${BIN:-$ROOT/target/release/sh2-trace}" --label "${LABEL:-main}" ${EXPLAIN:+--explain}
