#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Rung 3: the pipeline. Every figure of sh2-python's tests/test_pipeline.py on its board,
# as drawn and with real fetches, and the programs of that file's other tests (table 7.2's
# states, C18, SLEEP, load-use, overrun fetches, waits, state round trips): every bus
# cycle, every step and every pipeline_log event identical (scripts/lockstep.py). Then
# the trap family (``trap-*``, the third instruction's fetch of TRAPA and undefined
# code) and the read-cycle family (``rc-*``, docs/read-cycles.md): every trace identical,
# and each random program's ``-plain`` trace equal to its ``-fresh`` one (a fault both
# sides share would pass the lockstep alone).
# BIN: another build of sh2-trace; LABEL: where its traces go.
set -euo pipefail
source "$(dirname "$0")/env.sh"
require_reference
[ -n "${BIN:-}" ] || build
DIR="$ROOT/external/scenarios/pipeline"
[ -d "$DIR" ] || "$REFERENCE_PYTHON" "$ROOT/scripts/make_scenarios.py" "$SH2_PYTHON" "$DIR" --only pipeline --only bench > /dev/null
TRAP="$ROOT/external/scenarios/trap"
[ -d "$TRAP" ] || "$REFERENCE_PYTHON" "$ROOT/scripts/make_scenarios.py" "$SH2_PYTHON" "$TRAP" --only trap > /dev/null
RC="$ROOT/external/scenarios/rc"
[ -d "$RC" ] || "$REFERENCE_PYTHON" "$ROOT/scripts/make_scenarios.py" "$SH2_PYTHON" "$RC" --only rc > /dev/null
rc=0
python3 "$ROOT/scripts/lockstep.py" "$DIR" --rust "${BIN:-$ROOT/target/release/sh2-trace}" --label "${LABEL:-main}" ${EXPLAIN:+--explain} || rc=$?
python3 "$ROOT/scripts/lockstep.py" "$TRAP" --rust "${BIN:-$ROOT/target/release/sh2-trace}" --label "${LABEL:-main}" ${EXPLAIN:+--explain} || rc=$?
python3 "$ROOT/scripts/lockstep.py" "$RC" --rust "${BIN:-$ROOT/target/release/sh2-trace}" --label "${LABEL:-main}" ${EXPLAIN:+--explain} || rc=$?
python3 - "$ROOT/external/ours/${LABEL:-main}" <<'PY' || rc=1
import pathlib, sys
d = pathlib.Path(sys.argv[1])
failed = 0
for prefix in ("trap", "rcrand"):
    plain = sorted(d.glob(f"{prefix}-*-plain.trace"))
    fresh = sorted(d.glob(f"{prefix}-*-fresh.trace"))
    bad = [p.name for p in plain
           if p.with_name(p.name.replace("-plain.trace", "-fresh.trace")).read_bytes() != p.read_bytes()]
    print(f"{prefix} plain/fresh: {len(plain) - len(bad)} of {len(plain)} pairs identical")
    if bad or not plain or len(plain) != len(fresh):
        print(f"{prefix} plain/fresh differ: " + ", ".join(bad))
        failed = 1
sys.exit(failed)
PY
exit $rc
