#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""The lockstep gate: every scenario on sh2-python and on this crate, traces compared.

    lockstep.py SCENARIO_DIR [--jobs N] [--rust BIN] [--label NAME] [--explain]

The reference's traces (``scripts/reference_trace.py`` on its PyPy) are cached under
``external/reference-cache/<pin>/``, keyed by each scenario's SHA-256, so a Rust change
re-runs only the Rust side (the methodology's ``--reference-cache``); when the reference
changes, the pin in the path changes with it and nothing old is reused or deleted. The
Rust traces (``target/release/sh2-trace``, or ``--rust``) go to
``external/ours/<label>/``. A scenario passes when the two files are identical. With
``--explain``, the first failing scenario is run again on both sides with every line
written (``slice`` 0) and the first differing line printed.

Environment: SH2_PYTHON (the reference checkout), REFERENCE_PYTHON (its interpreter),
SH2_PYTHON_PIN (the commit the cache is keyed by); scripts/env.sh sets all three.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NICE = ["nice", "-n", "19"]


def batches(items: list, size: int) -> list[list]:
    return [items[i : i + size] for i in range(0, len(items), size)]


def reference_traces(scenarios: list[Path], cache: Path, jobs: int) -> dict[Path, Path]:
    """The reference's trace of every scenario, from the cache or made now."""
    reference = os.environ["SH2_PYTHON"]
    python = os.environ["REFERENCE_PYTHON"]
    wanted: dict[Path, Path] = {}
    missing: dict[str, list[Path]] = {}
    # The key is the scenario and the reference's driver: a change to either re-runs it.
    driver = (ROOT / "scripts" / "reference_trace.py").read_bytes()
    for scenario in scenarios:
        digest = hashlib.sha256(scenario.read_bytes() + driver).hexdigest()[:16]
        target = cache / f"{scenario.stem}-{digest}.trace"
        wanted[scenario] = target
        if not target.exists():
            missing.setdefault(digest, []).append(scenario)
    if missing:
        work = Path(tempfile.mkdtemp(prefix="sh2-ref-", dir=ROOT / "external"))
        staged = []
        for digest, paths in missing.items():
            for path in paths:
                link = work / f"{path.stem}-{digest}.json"
                link.write_bytes(path.read_bytes())
                staged.append(link)
        env = {**os.environ, "PYPY_GC_NURSERY": "1M"}

        def run(group: list[Path]) -> int:
            result = subprocess.run(
                [*NICE, python, str(ROOT / "scripts" / "reference_trace.py"), reference, str(cache), *map(str, group)],
                env=env, capture_output=True, text=True,
            )  # fmt: skip
            if result.returncode:
                sys.stderr.write(result.stderr[-2000:])
            return result.returncode

        cache.mkdir(parents=True, exist_ok=True)
        with ThreadPoolExecutor(jobs) as pool:
            failures = sum(pool.map(run, batches(staged, max(1, len(staged) // (4 * jobs) or 1))))
        if failures:
            raise SystemExit("the reference failed on some scenarios")
    return wanted


def rust_traces(scenarios: list[Path], binary: Path, out: Path, jobs: int) -> None:
    out.mkdir(parents=True, exist_ok=True)

    def run(group: list[Path]) -> int:
        try:
            result = subprocess.run([*NICE, str(binary), str(out), *map(str, group)], capture_output=True,
                                    text=True, timeout=600)  # fmt: skip
        except subprocess.TimeoutExpired:
            sys.stderr.write("the Rust side ran away (10 minutes)\n")
            return 1
        if result.returncode:
            sys.stderr.write(result.stderr[-2000:])
        return result.returncode

    with ThreadPoolExecutor(jobs) as pool:
        list(pool.map(run, batches(scenarios, max(1, len(scenarios) // (4 * jobs) or 1))))


def explain(scenario: Path, binary: Path) -> None:
    """Run one scenario on both sides with every line written; print the first difference."""
    data = json.loads(scenario.read_text())
    data["slice"] = 0
    work = Path(tempfile.mkdtemp(prefix="sh2-explain-", dir=ROOT / "external"))
    full = work / scenario.name
    full.write_text(json.dumps(data))
    env = {**os.environ, "PYPY_GC_NURSERY": "1M"}
    subprocess.run([os.environ["REFERENCE_PYTHON"], str(ROOT / "scripts" / "reference_trace.py"),
                    os.environ["SH2_PYTHON"], str(work / "ref"), str(full)], env=env, check=True)  # fmt: skip
    subprocess.run([str(binary), str(work / "ours"), str(full)], check=False)
    ref = (work / "ref" / (scenario.stem + ".trace")).read_text().splitlines()
    ours_path = work / "ours" / (scenario.stem + ".trace")
    ours = ours_path.read_text().splitlines() if ours_path.exists() else []
    for n, (a, b) in enumerate(zip(ref, ours)):
        if a != b:
            print(f"{scenario.stem}: first difference at line {n + 1}")
            for line in ref[max(0, n - 6) : n]:
                print(f"    {line[:200]}")
            print(f"  ref  {a[:300]}")
            print(f"  rust {b[:300]}")
            return
    print(f"{scenario.stem}: {len(ref)} reference lines, {len(ours)} ours, equal as far as both go")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("scenarios", type=Path, nargs="+")
    parser.add_argument("--jobs", type=int, default=int(os.environ.get("JOBS", "8")))
    parser.add_argument("--rust", type=Path, default=ROOT / "target" / "release" / "sh2-trace")
    parser.add_argument("--label", default="main")
    parser.add_argument("--explain", action="store_true")
    parser.add_argument("--quiet", action="store_true")
    args = parser.parse_args()
    paths: list[Path] = []
    for item in args.scenarios:
        paths += sorted(item.glob("*.json")) if item.is_dir() else [item]
    pin = os.environ.get("SH2_PYTHON_PIN", "unpinned")[:12]
    cache = ROOT / "external" / "reference-cache" / pin
    wanted = reference_traces(paths, cache, args.jobs)
    out = ROOT / "external" / "ours" / args.label
    rust_traces(paths, args.rust, out, args.jobs)
    same = 0
    failed: list[Path] = []
    lines = 0
    for scenario in paths:
        ref = wanted[scenario].read_bytes()
        ours = out / (scenario.stem + ".trace")
        lines += ref.count(b"\n")
        if ours.exists() and ours.read_bytes() == ref:
            same += 1
        else:
            failed.append(scenario)
    for scenario in failed[:20]:
        if not args.quiet:
            print(f"DIFFERENT {scenario.stem}")
    print(f"{same} of {len(paths)} scenarios identical ({lines:,} trace lines)")
    if failed and args.explain:
        explain(failed[0], args.rust)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
