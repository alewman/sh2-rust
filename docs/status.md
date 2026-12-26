<!-- SPDX-License-Identifier: MIT -->
# Status

The current state first (written 2026-12-25), then the log: one section for
each change carried down from sh2-python, newest first, each kept as it was written with its
run. Where the log and the table differ, the table is right. "The reference" is sh2-python, the
Python specification; "the pin" is the reference commit this crate transcribes
(`SH2_PYTHON_PIN` in `scripts/env.sh`); a "repin" moves it; a "rung" is one numbered check; the
"ladder" is `scripts/ladder.sh`, which runs them in order.

## Every check

Every row compares this crate with the reference, or runs the reference's own cases. None is
evidence about the real chip: that is the reference's docs/validation.md.

| Check | Command | Count | Commit (reference) | Date |
| --- | --- | --- | --- | --- |
| Format and lints | in `scripts/ladder.sh` | clean | `d380e13` (`5738e25`) | 2026-12-25 |
| `cargo test` | `cargo test --release` | 76 passed (src/read_cycles_tests.rs 26, src/middle_tests.rs 11, rung0.rs 29, frt_capture.rs 3, trap_fetch.rs 1, rung3i.rs 3, standby_instruction.rs 3) | `d380e13` | 2026-12-25 |
| Rung 0: the decode and class tables, all 65,536 words | `scripts/rung0.sh` | 66,078 lines identical | `d380e13` (`5738e25`) | 2026-12-25 |
| Rung 1: the reference's corpus | `scripts/rung1.sh` | 16,600 of 16,600; bus lockstep identical | `d380e13` (`5738e25`) | 2026-12-25 |
| Rung 2: four MAME 0.285 traces of 32X games replayed in full, and their first 2,000,000 instructions side by side | `scripts/rung2.sh` | 129 M instructions, no unexplained difference; 4 of 4 prefixes identical | `d380e13` (`5738e25`) | 2026-12-25 |
| Rung 3: pipeline figures and programs; the trap's third fetch; the read cycles | `scripts/rung3.sh` | 268 of 268, 44 of 44 and 106 of 106 scenarios identical; trap plain/fresh 20 of 20 and rcrand plain/fresh 40 of 40 pairs identical | `d380e13` (`5738e25`) | 2026-12-25 |
| Rung 4: write buffer, purge, 32xspd's loop, Dunkley's loops; the timer's input capture | `scripts/rung4.sh` | 204 of 204 (168 + 36) | `d380e13` (`5738e25`) | 2026-12-25 |
| Rung 5: generated programs and edge cases | `SEED=1 scripts/rung5.sh`, `SEED=2 scripts/rung5.sh` | 115 of 115 and 50 of 50 | `d380e13` (`5738e25`) | 2026-12-25 |
| Rung 3i: the instruction timing level | `scripts/rung3i.sh` | 803 of 803 (697 + 106) | `d380e13` (`5738e25`) | 2026-12-25 |
| Rung 3m: the middle timing level | `scripts/rung3m.sh` | 803 of 803 (697 + 106) | `d380e13` (`5738e25`) | 2026-12-25 |
| Rung 6: faults put in on purpose | `scripts/seeded_faults.py --jobs 2` | 226 listed; 221 of 221 counted caught, two of them as hangs; 5 noted as changing nothing visible | `d380e13` (`5738e25`) | 2026-12-25 |

That scenario is a DIVU overflow whose interrupt nothing else requests (the reference's
`test_divu_overflow_requests_its_interrupt`), with a fault of its own, 145; the whole ladder was
rerun with it.

Earlier on 2026-12-23 the whole ladder was rerun, rungs 2 and 6 included, with the
counts of then (rung 5 114, rung 3i 696, rung 6 139 of 139), on `src/`, `tests/` and `Cargo.toml` as at `83789b0`.
`scripts/seeded_faults.py` gained two errors for that run (exit 2, each made to fire): every
fault's text is checked before anything starts, and faults that a stopped worker left unjudged
fail the run. Before, a stale text ended a worker silently and dropped the rest of its queue;
none was stale here.

## What has not been rerun, and what that leaves open

- **Rung 2, closed on 2026-12-23.** The five repins of 2026-12-17 to 2026-12-19 (`bd8fad8`,
  `5eca310`, `f3283c3`, `ad6955c`, `19249d5`) were gated on a machine without the MAME traces, so
  rung 2 was skipped from 2026-12-04 on. It now passes at the pin `19249d5`: the four full
  replays with no unexplained difference, and the first 2,000,000 instructions of each side by
  side with the reference.
- **Rung 6's hang, bounded on 2026-12-23.** Fault 117 (the last access left open at retire) hangs
  a test binary. It cost an hour, the script's one limit of 3,600 s; now each rung's limit is ten
  times what the unbroken copy took there, and never under 60 s (sh2-rust-fast's rule since
  2026-12-11), so it is caught in about a minute, as "cargo test (hang)". Fault 34 (a sleeping
  CPU idling a whole event's states) runs away the same way and is caught as "rung 3 (hang)".
- **Fault 104, "the INTC resets before the cache",** changes nothing visible here, and rung 5
  catches it in sh2-rust-fast and sh2-rust-turbo; the difference is theirs (found 2026-12-23).
  They skip the timers' service while nothing can see it, and settle what was skipped when the
  bus controller's reset reschedules. In the reversed order that happens after the FRT and WDT
  were reset, and moves the fresh timers. With the settling put before the reversed resets, their
  rung 5 is identical again (114 of 114 and 50 of 50). This crate skips no service, runs the same
  scenarios, and each module's reset writes only its own fields, so there is no case to carry.
- **Speed.** Reported by each ladder run, never a gate. The table under "Speed" is of
  2026-11-25 on a shared machine at load about 80; the 2026-12-20 runs on the second machine at
  load about 9 gave 56 to 66 M instructions a second natively and about 36 M as wasm.

## Upstream and downstream

| Who | State on 2026-12-25 | Read from |
| --- | --- | --- |
| sh2-python (upstream) | this crate transcribes `5738e25` (`main`; the middle level's two commits `4c1e8d8`, `5738e25` and the read cycles before them) | `scripts/env.sh` |
| waiting to travel down | the reference's fetch filter (its request S2, `d4afab5`, 2026-12-07) is inside the pin's history but has no counterpart in `src/`. It is an optional hook, absent by default, so no rung exercises it | a search of `src/` for it, 2026-12-22 |
| sh2-rust-fast | merges from this repository; its history contains `83789b0` | `git merge-base --is-ancestor` |
| sh2-rust-turbo | merges from sh2-rust-fast; its local history did not contain `83789b0` | `git cat-file` in its checkout |
| saturn-rust | builds on `83789b0` | its `Cargo.toml` comment and its checkout |
| sega32x-rust | its `Cargo.toml` comment names `a7deabe` plus branch `board-context-v2`; its checkout of this crate was at `c1ce576` (branch `s1-frt-capture`). Which is meant is that repository's to say | its `Cargo.toml`, its checkout |

## Branches

`main` is the line and was the same commit as the public `main` on 2026-12-22.
`board-context-v2`, `instruction-level`, `repin-9817fc8` and `s1-frt-capture` are ancestors of
`main`. `board-context` reached `main` by cherry-pick and `rung6-2026-11-29` is one status commit
beside it; neither is an ancestor (`git merge-base --is-ancestor`), and the log below says what
each carried. This documentation pass (2026-12-22) is on `main`.

## Owed

- The fetch filter, transcribed, with its scenarios and faults.
- NOTICE still says "at 9817fc8"; the pin has moved six times since (provenance.md).
- Not run, as the log's "Where to pick up" already says: the cache-on replays of Knuckles'
  Chaotix and Virtua Racing Deluxe; a quiet-machine speed measurement.

## The log (history, newest first; every section below this line)

Each section below was written at the time of its change and is kept as written, apart from one
host name replaced by "the author's machine" on 2026-12-22.

## The repin to sh2-python `5738e25` (2026-12-25): the middle timing level, a state names its level, state layout 4

**The pin is sh2-python `5738e2552863c7aa771071e68943c2806e74cc10`** (`scripts/env.sh`).
`f6669f2..5738e25` carries two commits, `4c1e8d8` and `5738e25`: the third timing
level `middle` (`src/sh2_python/middle.py`; its `docs/middle-level.md` is the record)
and `ChipState.timing`, with the pipeline state's PC. The code is the reference's
`src/` diff f6669f2..5738e25, transcribed literally; it adds nothing to the chip's
claims. **Middle is OBSERVED against our own pipeline level, not against hardware, and
no text calls it equal to the pipeline level** (the reference's rule; its evidence is
67 of 68 MEASURED CPS-3 loops within the measured spread, with the same one outside,
and 32xspd's loop at its 11 states).

- `src/middle.rs` (new; `middle.py`): the instruction level, and three values one
  instruction leaves the next, held in the pipeline's own fields: `p_lu_slot` (1 when
  the last MA is in this EX's slot), `p_lu_dest` (the register it loads, a mask),
  `p_mm_end` (the multiplier's free clock). `middle_reset`, `step_middle`,
  `ma_next_middle`, `ma_close_middle`, `exception_middle`; `middle_new` and
  `middle_split`. The rules: one state before EX when that slot splits (PM 7.5
  load-use, PM 7.4 a new longword's fetch on a longword boundary or a delay slot
  whose branch goes to a second half, not where `stall` holds the ID); one state
  inside a multi-slot instruction whose own MA meets such a fetch; a multiplier MA
  lasts until the running `mm` ends (PM 7.7.2); every access at its own MA slot from
  EX (`p_ex + slot + i_extra`, the clock stepping back at the end); a fetch's first
  state lies under an earlier slot (`clock -= 1` after it). `MAC` takes 2 states (table
  7.2's 3, one being a split: OBSERVED). Left out as at the instruction level: overrun
  fetches, multi-state fetches under another slot, words fetched ahead, exception
  accesses in their own slots (`middle.py`'s docstring; the reference's
  docs/not-kept.md has the two additions tried and not kept).
- `src/instruction.rs`: `Timing::Middle` and `Timing::name()` (`pipeline`, `middle`,
  `instruction`). `src/core.rs` `step`/`exception` and `src/pipeline.rs` `ma_next`
  dispatch Middle. `src/cpu.rs`: `m_plan`, `m_split`; `Options.timing` documents the
  level.
- `src/pipeline.rs`: `pipeline_restart` sets `p_lu_slot` to -1; `pipeline_state`
  appends `p_pc` (the PC the in-flight slots belong to; a host may move `pc` before a
  capture) and `load_pipeline_state` restores it from the end of the tuple (the
  reference's `ring[48]`), for every level.
- `src/state.rs`, `src/cpu.rs`: `ChipState.timing` (the level's name; empty in a
  hand-built state claims nothing), `STATE_VERSION` 4; `restore_state` refuses, before
  writing anything, a state with something in flight that was saved at another level
  (`a state of the "pipeline" level, this chip runs "middle"`); `capture_state` names
  the level.
- `src/bin/sh2-trace.rs`: the `timing: "middle"` option.
- `src/middle_tests.rs` (`#[cfg(test)]`, 11 tests): the reference's
  `tests/test_middle.py` transcribed, with a small xorshift generator for the random
  loops instead of Python's `random` (the same pieces and properties: loops equal the
  pipeline level and the instruction level differs on most; data cycles at the
  pipeline's intervals; the pinned differences pipeline/middle/instruction 34/29/27,
  10/12/9, 24/18/17; a line past a taken branch; a store seen at once; interrupt
  pushes 7/9/8; the carried values in a saved state and the level's name; a moved PC
  before a capture at every level; an exception leaves nothing carried; foreign levels
  refused; a bare state). The reference's CPS-3 and 32xspd middle loops and its
  random-program restore test are rung 3m's `rung4` and `fuzz`/`fresh` families at
  middle against the reference. `tests/rung0.rs` layout 4.
- `scripts/make_scenarios.py`: `--timing middle` (prefix `m-`); `scripts/rung3m.sh`
  (new): rung 3m, the families of rung 3i at middle, seed 2 also `--no-refresh`;
  `scripts/ladder.sh` runs it after rung 3i.
- `scripts/seeded_faults.py`: the reference's 19 `middle: ...` faults and "a state
  forgets that the host moved the PC" (20 new; 226 listed), rung 3m judged.
- `scripts/env.sh`: `SH2_PYTHON_PIN` 5738e25.

Gate, 2026-12-25 23:30:22-23:54:25 UTC (1,438.64 s, job-budget slot 1, cpus 8-15, 8 GiB
cap with `--ulimit-v-kb 12582912`; peak 8,192.14 MiB, oom 0; PyPy 3.11; load 2.28 2.70
3.19 at the start), at `d380e13` (docs follow):

- `FAULTS=1 JOBS=4 FAULT_JOBS=2 scripts/ladder.sh`: fmt and clippy clean; cargo test
  passed (76); rung 0 66,078 lines identical; rung 1 16,600 of 16,600 and lockstep
  identical; rung 2 four full replays, the reference's counts unchanged (BC Racers
  30,164,032 instructions, 25,200 interrupts injected, mame-interrupt-after-ldc=58;
  Doom 34,555,701 / 80 / -; Knuckles' Chaotix 32,543,515 / 61 / dma-writes=1387;
  Virtua Racing Deluxe 31,791,810 / 0 / -), and their 2,000,000-instruction prefix
  locksteps identical (BC Racers 6,926,880 bus callbacks, the other three 6,726,309);
  rung 3 268 of 268, 44 of 44 and 106 of 106 (62,250 lines), trap plain/fresh 20 of 20
  and rcrand plain/fresh 40 of 40; rung 4 204 of 204; rung 5 115 of 115 and 50 of 50;
  rung 3i 803 of 803 (92,574 lines); **rung 3m 803 of 803 (92,574 lines)**; rung 6
  **221 of 221 counted faults caught** (226 listed; 5 equivalent, not counted: 101,
  104, 130, "MOV.L @Rm+,Rm increments too", "BSRF writes PR before reading Rm"; first
  catches cargo test 129, rung 0 6, rung 1 12, rung 3 19, rung 4 12, rung 5 36, rung
  3i 5, build 1, rung 3 (hang) 1); **ladder passed**. Speed reported (load ~5.7,
  shared machine): native best 69.9 / 75.4 / 61.6 / 68.6 M instructions/s (off / on /
  32X off / 32X on); wasm under Node 22.19.0 37.7 / 39.8 M. The one fault first caught by
  the build is "middle: a state does not name its level": its mutation leaves a required
  field out of the `ChipState` literal in `capture_state_with`, which Rust refuses to
  compile; the ladder's build rung counts it as caught.
- The first run of this gate (at `0af493e`, 23:16:21Z) passed rungs 0-3m and was then
  killed by job-budget's 8 GiB cgroup cap in rung 6 (`oom_kill` 1; dmesg: a
  `middle_tests` test at 8.15 GiB RSS). The fault was not the core's: under "the
  exception pushes PC before SR" a TRAPA in a random loop returned to a wrong PC, and
  `data_cycles_come_at_the_pipelines_intervals`' `while R14 > 20 { step() }` ran for
  ever, logging a cache-through access a step. `d380e13` bounds that test's waits
  (and two others' in `middle_tests.rs`) with step caps; no verdict of the unbroken
  code changed (cargo test 76). Logs of the first run kept as `attempt1-*`.

## The repin to sh2-python `f6669f2` (2026-12-25): the read cycles (HM 7.11.2, 7.9), a state without pipeline data, state layout 3

**The pin is sh2-python `f6669f2641dc49a2f7a4dfdd2d82e700700e38ae`** (`scripts/env.sh`).
`d95d35b..f6669f2` carries four commits: `e161b01` (a state without pipeline data
drops the clocks of what was in flight), `28bd45a` (the read cycles), and two
documentation commits (`294aa61`, `f6669f2`). The reference's `docs/read-cycles.md`
is the record; its three rules:
1. A CPU read or fetch that does not ask the cache (cache-through area, the cache
   area with the cache off, `TAS.B`) costs one state before its bus cycle. A cache
   miss costs one before the fill, ID/OD set or not. A hit costs none.
2. Behind a buffered write the state comes after the write's end, not beside it
   (FITTED, U26: 56 of the 57 timed loops of one CPS-3 that tell the two apart).
3. Idle states after a read: before a read of another area or any write, WCR's IW
   number for the area that was read (a write one at least; states the bus was
   free are subtracted; none after a write). DMA pays rule 3 and not rule 1; an
   external vector fetch pays none; a slave chip makes none; `bsc.bus_released()`
   clears what is owed. On-chip reads have none (not built; docs/read-cycles.md).
`read_cycles: false` leaves all three out. The reference tags rules 1, 2 and the
idle count DOC (HM 7.11.2, 7.9); where the state sits behind a buffered write is
FITTED (U26); the cache area with the cache off, where the idle count starts,
slave mode, IW = 11 as 2 and the vector fetch are HYPOTHESIS. "Matches the
Python" is not "matches the hardware": one photograph of a 32X (32xspd) goes
against rules 1 and 2 in runs of reads (about half a state a read), and the
reference fitted nothing to it.

- `src/core.rs`: `through_read` (rule 1; `read_fetch`'s two callers, `tas8`,
  `read`'s two); the search state in `cache_read`; `idle` (rule 3) called in
  `cache_read`'s fill, `bus_read`, `write_cycles` and `dma_read_unit`; the
  `access_width` a callback reads; `Options.read_cycles` (default true; false
  leaves all three out; idle cycles only in master mode).
- `src/bsc.rs`: `idles` from WCR's IW bits (11 as 2, 2 after reset);
  `idle_area`/`idle_from` (the reference's chip fields `_idle_area`/`_idle_from`,
  kept here on the BSC so `bsc.bus_released()` clears the area itself), appended
  to the BSC's internal state (layout 3); `forget_times`.
- `src/cpu.rs`, `src/pipeline.rs`, `src/bus.rs`, `src/state.rs`: `access_width` in
  `BusContext`; `restore_state` clears the last read and `forget_times`, and a
  state without pipeline data drops the clocks of what was in flight (`e161b01`:
  `wb_end`, `ccr_at`, `p_mm_end`); a state loaded into a chip that makes no idle
  cycles has the area cleared; `STATE_VERSION` 3.
- `src/read_cycles_tests.rs` (`#[cfg(test)]`, compiled with the crate because it
  calls `_read_fetch`, `_tas8`, `_dma_read` and the in-flight clocks a host does
  not see): the reference's `tests/test_read_cycles.py` (25 functions, 54 cases)
  and `tests/test_state.py`'s
  `test_a_state_built_by_hand_drops_the_clocks_of_what_was_in_flight`.
- `tests/rung0.rs`: the speed loop at the reference's states (490,014 cache off
  and 266,596 cache on over 200,000 steps; before 378,287 and 266,590), the wait
  states 11 (rule 1's state included), RTCOR H'5B for the refresh-boundary case
  without the cache, layout 3.
- `scripts/make_scenarios.py`: the `rc-*` family (the reference's
  `read_cycle_scenarios.py`: 26 fixed + 40 `rcrand` x `-plain`/`-fresh` = 106
  scenarios); `figure_scenario` and the `pipeline-*` built on it take
  `read_cycles: false` as the reference's `_board` does.
- `scripts/reference_trace.py`, `src/bin/sh2-trace.rs`: the `read_cycles` option.
- `scripts/rung3.sh`, `scripts/rung3i.sh`: the `rc-*` family in rungs 3 and 3i;
  the `rcrand` plain/fresh pairs checked as the trap's are (40 of 40).
- `scripts/seeded_faults.py`: the reference's 47 read-cycle faults where they have
  a Rust place (45 new; "a trap's third fetch is not made" and "... in a slot
  that is over" are the two trap faults already here), 206 listed; TAS.B's MA
  fault re-anchored to `through_read`.

Gate, 2026-12-25 18:15:25-18:38:41 UTC (1,392.71 s, job-budget slot 1, cpus 8-15,
8 GiB cap with `--ulimit-v-kb 12582912` so the reported wasm speed could run; peak
8,192.2 MiB, oom 0; PyPy 3.11; load 17.34 13.81 10.80 at the start), at `70a0c1b` (docs
follow):

- `FAULTS=1 JOBS=4 FAULT_JOBS=2 scripts/ladder.sh`: fmt and clippy clean; cargo
  test passed (65); rung 0 66,078 lines identical; rung 1 16,600 of 16,600 and
  lockstep identical; rung 2 four full replays, the reference's counts unchanged
  (BC Racers 30,164,032 instructions, 25,200 interrupts injected,
  mame-interrupt-after-ldc=58; Doom 34,555,701 / 80 / -; Knuckles' Chaotix
  32,543,515 / 61 / dma-writes=1387; Virtua Racing Deluxe 31,791,810 / 0 / -),
  and their 2,000,000-instruction prefix locksteps identical (BC Racers 6,926,880
  bus callbacks, the other three 6,726,309: the read cycles move refresh and idle
  timing); rung 3 268 of 268, 44 of 44 and 106 of 106 (62,250 lines), trap
  plain/fresh 20 of 20 and rcrand plain/fresh 40 of 40; rung 4 204 of 204; rung 5
  115 of 115 and 50 of 50; rung 3i 803 of 803 (92,574 lines); rung 6 **201 of 201
  counted faults caught** (206 listed; 5 equivalent, not counted: 101, 104, 130,
  "MOV.L @Rm+,Rm increments too", "BSRF writes PR before reading Rm"; first catches
  cargo test 98, rung 0 7, rung 1 18, rung 3 24, rung 4 12, rung 5 36, rung 3i 5,
  rung 3 (hang) 1); **ladder passed**. Speed reported (load ~12): native best 58.9 /
  51.0 / 47.0 / 57.2 M instructions/s (off / on / 32X off / 32X on); wasm under Node
  22.19.0 37.6 / 43.4 M.

## The repin to sh2-python `d95d35b` (2026-12-25): the third instruction's fetch of TRAPA and undefined code, in its own slot

**The pin is sh2-python `d95d35b3529effdf4d3042fb706662be800f65d7`** (`scripts/env.sh`).
`05c1c1f..d95d35b` carries sh2-python's fix for the trap's third fetch (the read-cycles
branch's first commit only; the two commits after it, a state without pipeline data and
the read cycles, are not carried). PM figures 7.93 and 7.97 put the third instruction's
IF beside the first EX, before the pushes. Until 2026-12-24 `retire` placed it after the
sequence's memory accesses, when the slot was over: the bus cycle was missing at the trap
and, if no later fetch overwrote the entry, made 64 slots later; a chip loading a state
cleared the ring and never made it (the two then ran differently: 7 of 20 random programs
of the trap family). The fault was shared with sh2-python 19249d5, so the lockstep alone
did not see it.
- `src/pipeline.rs`: `issue` places `ex` for `KIND_TRAP` (`else if p.kind == KIND_TRAP`);
  `retire`'s last `else` loses its `if kind == KIND_TRAP { self.place(ex); }`.
- `scripts/make_scenarios.py`: the `trap-*` family (4 fixed: TRAPA `C320h` and `FFFFh` at
  4n and 4n + 2; 20 random programs x `-plain`/`-fresh` = 44 scenarios).
- `scripts/rung3.sh`: generates and locksteps `external/scenarios/trap` (44 of 44) after
  the 268, and checks that each `trap-seed-<n>-plain` trace equals its `-fresh` one (20 of
  20 pairs; a fault both sides shared would pass the lockstep alone).
- `tests/trap_fetch.rs`: `a_trap_fetches_the_third_instruction_in_its_own_slot` (the
  reference's test_state.py test: both words, trap at 4n, fetches 1000, 1004, 2000, 2004
  and the fetch before the push; it fails on the old source).
- `scripts/seeded_faults.py`: "TRAPA overruns one fetch fewer" re-anchored to the new
  line, and a new fault, "TRAPA's third fetch lands three slots early" (`self.place(ex)`
  becomes `self.place(ex - 3)`), 161 listed.

Gate, 2026-12-25 (02:48:56-03:08:56 UTC, 1,200 s, job-budget slot 2, 8 GiB cap with
`--ulimit-v-kb 12582912` so the reported wasm speed could run; PyPy 3.11; load 9-14), at
`b52af6c` (code same as the gated `96ee6e2`; docs follow):

- `FAULTS=1 JOBS=4 FAULT_JOBS=2 scripts/ladder.sh`: fmt and clippy clean; cargo test
  passed (39); rung 0 66,078 lines identical; rung 1 16,600 of 16,600 and lockstep
  identical; rung 2 four full replays and their 2,000,000-instruction prefix locksteps
  identical (BC Racers 6,920,644 bus callbacks, the other three 6,721,083); rung 3 268
  of 268 and 44 of 44, trap plain/fresh 20 of 20; rung 4 204 of 204; rung 5 115 of 115
  and 50 of 50 (seed 1 now 28,951 trace lines); rung 3i 697 of 697; rung 6 **156 of 156
  counted faults caught** (161 listed; 5 equivalent, not counted: 101, 104, 130, "MOV.L
  @Rm+,Rm increments too", "BSRF writes PR before reading Rm"; first catches cargo test
  50, rung 0 7, rung 1 20, rung 3 17, rung 4 13, rung 5 36, rung 3i 11, cargo test (hang)
  1, rung 3 (hang) 1); **ladder passed**. Speed reported (load ~13.6): native best 54.0 /
  57.8 / 45.7 / 49.2 M instructions/s (off / on / 32X off / 32X on); wasm under Node
  22.19.0 29.8 / 31.0 M.

## The repin to sh2-python `042d60f` (2026-12-25): RSTCSR keys, WTCNT at TME = 0, read-latched flags, OCRA/OCRB read directly, NMIF, and a state's layout number

**The pin is sh2-python `042d60f9bb1dbaad05050a625cc9094a2719190a`** (`scripts/env.sh`).
`19249d5..042d60f` carries sh2-python's U16, the review sitting of 2026-12-23 (the SH-2
half of the Saturn board's decisions 7-70 to 7-83):
- S2, RSTCSR keys (`src/wdt.rs`): H'5A writes RSTE and RSTS and leaves WOVF; H'A5 with
  H'00 clears WOVF and leaves them (DOC: HM 12.2.4, figure 12.3; OBSERVED alike on Ymir
  0.4.3 and Mednafen 1.32.1). Until 2026-12-23 the two keys were swapped here.
- S1, WTCNT at TME = 0 (`src/wdt.rs`): a WTCSR write with TME = 0 sets WTCNT to 0, and
  with TME = 0 the counter is held at H'00 so a WTCNT write then does not stay (DOC: HM
  12.2.1, 12.2.2; OBSERVED alike on both emulators; HYPOTHESIS for the chip).
- S5, OVF and WOVF (`src/wdt.rs`): each clears only when 0 is written after it was read
  as 1 (DOC: HM 12.2.2, 12.2.3); the fields `ovf_read` and `wovf_read` join the WDT's
  internal state, now 3 values: `clock, ovf_read, wovf_read`.
- S6, a watchdog overflow with RSTE = 0 (`src/wdt.rs`): WTCSR 18h, WTCNT 0 and
  `ovf_read` 0, so the timer stops after one overflow (DOC: HM 12.2.3, 12.4.5; OBSERVED
  on Mednafen; Ymir counts on).
- S4, OCRA and OCRB reads (`src/frt.rs`): read directly, both bytes, TEMP untouched (DOC:
  HM 11.3); writes still go through TEMP.
- S5, read latches (`src/frt.rs`, `src/dmac.rs`, `src/sci.rs`): `flags_read`,
  `ae_nmif_read`, `te_read` and `ssr_read` drop a flag when it is cleared, so a flag set
  again must be read again (DOC: HM 9.2.4, 9.2.7, 11.2.4, 12.2.2, 12.2.3, 13.2.7).
- S3, NMIF (`src/core.rs`, `src/instruction.rs`, `src/dmac.rs`): an NMI sets
  DMAOR.NMIF and stops the channels at a step boundary, the DMAC running or idle, but not
  the NMI that ends standby (DOC: HM 9.2.7, 9.3.8, 9.5 note 3; OBSERVED for the idle case
  on Mednafen 1.32.1, Ymir 0.4.3 leaves NMIF 0; HYPOTHESIS for the standby edge). Until
  2026-12-23 NMIF was never set.
- State (`src/state.rs`, `src/cpu.rs`): `ChipState` has a layout number, `version`
  (`STATE_VERSION = 2`); `restore_state` returns `Err` for another layout before it
  writes anything. The FRT no longer takes a two-value state.
- Tests: `tests/test_modules.py`'s new cases, `tests/test_state.py`'s NMI cases and
  `tests/test_standby_instruction.py` are transcribed in `tests/rung0.rs` (29 tests) and
  `tests/standby_instruction.rs`; `tests/frt_capture.rs` drops its layout-1 case.
  `scripts/seeded_faults.py`: the stale WDT, FRT and DMAC texts repaired, 15 faults added
  (160 listed), one or more for each rule above.

Gate, 2026-12-25 (02:24:50-02:43:47 UTC, 1,137 s, job-budget slot 2, 8 GiB cap; PyPy 3.11 as
the reference interpreter; load 9-14):

- `FAULTS=1 JOBS=4 FAULT_JOBS=2 scripts/ladder.sh`: fmt and clippy clean; cargo test
  passed (38); rung 0 66,078 lines identical; rung 1 16,600 of 16,600 and lockstep
  identical; rung 2 four full replays (BC Racers 30,164,032 instructions, 25,200
  interrupts injected, attributed `mame-interrupt-after-ldc=58`; Doom 34,555,701, 80,
  none; Knuckles' Chaotix 32,543,515, 61, `dma-writes=1387`; Virtua Racing Deluxe
  31,791,810, 0, none) and their 2,000,000-instruction prefix locksteps identical (BC
  Racers 6,920,644 bus callbacks, the other three 6,721,083); rung 3 268 of 268; rung 4
  204 of 204; rung 5 115 of 115 and 50 of 50; rung 3i **697 of 697**; rung 6 **155 of
  155 counted faults caught** (160 listed; 5 equivalent, not counted: 101, 104, 130, and
  "MOV.L @Rm+,Rm increments too" and "BSRF writes PR before reading Rm"; first catches
  cargo test 48, rung 0 7, rung 1 20, rung 3 15, rung 4 15, rung 5 37, rung 3i 11, cargo
  test (hang) 1, rung 3 (hang) 1). Every gate rung passed. The script exited 1 only at
  its last step, the reported-only speed report's wasm part: Node's WebAssembly
  instantiate failed to allocate memory inside the 8 GiB job-budget limit (peak 8,192
  MiB), so no "ladder: passed" line was printed. The wasm speed was rerun outside the
  budget (2026-12-25 02:45Z, load ~9-12): best 23.7 M instructions/s cache off, 34.0 M on
  (median 22.0 / 30.9 M); the native runs before the failure, at load ~13: best 52.1 /
  63.6 / 46.3 / 54.9 M (off / on / 32X off / 32X on). Reported, not a gate.

## The repin to sh2-python `19249d5` (2026-12-19): a word at CCR reads it in both bytes and writes its lower byte

**The pin is sh2-python `19249d5ad5c47e3dd36e259c685a5151afe6db72`** (`scripts/env.sh`).
`ad6955c..19249d5` carries sh2-python's U16 (decision 7-44): at the cache control
register CCR (H'FFFFFE92, an 8-bit register), a word read gives CCR in both bytes, a byte
read at H'FFFFFE93 gives CCR, a word write at FE92 writes its lower byte to CCR and its
upper byte nowhere (CP there purges nothing), and a byte write at FE93 writes nothing
(DOC: HM table 4.6 allows word access to H'FFFFFE00-H'FFFFFEFF and does not say what it
does at a byte register; OBSERVED: Ymir 0.4.3 without and with its SH-2 cache, and
Mednafen 1.32.1 agree on every word of `validation/ccr_word.py`; provisional, Saturn
decision 7-44; *Lunacy* and *Torico* purge with `MOV.W @Rn,R0; OR #10h,R0; MOV.W R0,@Rn`;
the other byte registers keep two byte accesses). Transcribed line for line in `83789b0`:
- `src/cache.rs`: `cache_module_read` (a word returns CCR in both bytes), `cache_module_write`
  (a word writes its lower byte, a byte at FE93 writes nothing), `cache_read8` returns
  CCR (the claim covers FE92 and FE93).
- `src/cpu.rs`: the on-chip map claims H'FFFFFE92-H'FFFFFE93 for `ModuleId::Cache`;
  `module_read` and `module_write` dispatch the Cache module to those two methods.
- `tests/rung0.rs`: `a_word_at_ccr_reads_it_twice_and_writes_its_lower_byte`.

Gate, 2026-12-20 (PyPy 3.11 as the reference interpreter; job-budget slot 0, 8 GiB
cgroup cap, `--ulimit-v-kb 12582912`; 02:06:10-02:22:51 UTC, 1001 s, load ~9):

- `FAULTS=1 JOBS=1 FAULT_JOBS=2 scripts/ladder.sh`: fmt and clippy clean; cargo test
  passed; rung 0 66,078 lines identical; rung 1 16,600 of 16,600 and lockstep identical;
  rung 2 skipped (no MAME traces on this PC); rung 3 268 of 268; rung 4 204 of 204;
  rung 5 114 of 114 and 50 of 50; rung 3i 696 of 696; rung 6 **139 of 139 counted faults
  caught** (144 listed; equivalents 101, 104 and 130; first catches cargo test 28, rung 0
  7, rung 1 20, rung 3 15, rung 4 15, rung 5 42, rung 3i 12); **ladder passed**. As at
  7-42, fault 34 ("a sleeping CPU idles a whole event's states") ran away on rung 3's
  lockstep on `external/scenarios/pipeline/figure-7.87-drawn.json` and its batch was
  stopped at lockstep.py's 4-minute limit (caught by rung 3); fault 117 ("the last access
  is left open at retire", instruction.rs) hung cargo test's rung3i test binary, stopped
  by hand at 219 s (the clean binary runs in seconds; the script's own limit is 3,600 s)
  and counted caught by cargo test.
  Speed reported (load ~9.1): native best wall 65.8 / 59.4 / 55.8 / 63.7 M instructions/s
  (off / on cache / 32X off / 32X on); wasm under Node 22.19.0 35.9 / 35.9 M (off / on).

## The repin to sh2-python `ad6955c` (2026-12-19): a 16-byte DMAC count ends at TCR 0, standby initializes the FRT, SCI and DMAC control

**The pin is sh2-python `ad6955c778063ffb7f302b534d0aa800019b4b2d`** (`scripts/env.sh`).
`f3283c3..ad6955c` carries sh2-python's U25 (decision 7-42, sh2-python `98c9002`): a
16-byte DMAC transfer's count is taken 1 off TCR per long word written and the transfer
ends when TCR reaches 0 inside the unit, the rest of the unit unwritten (DOC: HM figure
9.2's "TCR - 1" and "TCR = 0?" after each transfer; OBSERVED on Ymir 0.4.3 and Mednafen
1.32.1 where they agree — CHCR, TCR, SAR — and they split on the last unit's writes,
Mednafen and the figure taken; provisional, Saturn decision 7-42; Blazing Heroes's TCR
49Eh), and U18 (decision 7-43, sh2-python `ad6955c`): SLEEP with SBYCR.SBY = 1 enters
standby, which initializes the FRT and the SCI whole, the DMAC's CHCR0, CHCR1 and DMAOR,
WTCSR bits 7-5 and RSTCSR, and keeps the rest (DOC: HM 14.4.1, table 14.3; OBSERVED on
both detectors, Saturn decision 7-43; Battle Stations's clock change). Transcribed line
for line in `98b0ee4`:
- `src/dmac.rs`: the 16-byte unit (`dmac_transfer`): SAR +16 when the unit is read, each
  long word written takes 1 off TCR and steps DAR +4 (DM = 1) or -4 (DM = 2), and the
  transfer breaks when TCR reaches 0; `Dmac::standby()` clears CHCR0, CHCR1, DMAOR, the
  TE and AE-NMI reads, active and wants.
- `src/frt.rs` `Frt::standby(clock)` (reset, keeping the FTOA/FTOB levels), `src/sci.rs`
  `Sci::standby()` (reset), `src/wdt.rs` `Wdt::standby()` (WTCSR bits 7-5 and RSTCSR
  1Fh cleared, CKS and WTCNT kept).
- `src/core.rs` `enter_standby()` (FRT caught up then reset, SCI reset, DMAC control
  cleared, WDT caught up then cleared, INTC update, reschedule), called at the end of
  the step that ran SLEEP with SBY = 1, in `src/core.rs`'s pipeline step and in
  `src/instruction.rs`'s instruction level.
- `tests/rung0.rs`: the 16-byte case ending inside the unit, and the standby tests;
  `scripts/seeded_faults.py`: the two DMA anchors moved to the new lines.

Gate, 2026-12-20 (PyPy 3.11 as the reference interpreter; job-budget slot 0, 8 GiB
cgroup cap, `--ulimit-v-kb 12582912`; 01:49:35-02:06:02 UTC, 987 s, load ~8.5):

- `FAULTS=1 JOBS=1 FAULT_JOBS=2 scripts/ladder.sh`: fmt and clippy clean; cargo test
  passed; rung 0 66,078 lines identical; rung 1 16,600 of 16,600 and lockstep identical;
  rung 2 skipped (no MAME traces on this PC); rung 3 268 of 268; rung 4 204 of 204;
  rung 5 114 of 114 and 50 of 50; rung 3i 696 of 696; rung 6 **139 of 139 counted faults
  caught** (144 listed; the three equivalent lines kept in the log's last four are 101,
  104, 130; first catches cargo test 28, rung 0 7, rung 1 20, rung 3 15, rung 4 15, rung
  5 42, rung 3i 12); **ladder passed**. Fault 34 ("a sleeping CPU idles a whole event's
  states") ran away on rung 3's lockstep on `external/scenarios/pipeline/figure-7.87-drawn.json`
  and its batch was stopped at lockstep.py's 4-minute limit (counted caught by rung 3;
  the 7-36 gate did not record a hang there). Fault 117 ("the last access is left open at
  retire", instruction.rs) hung cargo test's rung3i test binary; its process was stopped
  by hand at 247 s (the clean binary runs in seconds; the script's own per-command limit
  is 3,600 s) and counted caught by cargo test, as the 2026-12-19 07:39 gate recorded
  for the same fault at 202 s.
  Speed reported (load ~8.5): native best wall 62.0 / 66.4 / 55.5 / 65.3 M instructions/s
  (off / on cache / 32X off / 32X on); wasm under Node 22.19.0 36.0 / 38.7 M (off / on).

## The repin to sh2-python `f3283c3` (2026-12-19): BCR1.A0LW 00 reset, DIVU early state and H'18-3F words

**The pin is sh2-python `f3283c388e9be507ed88005bba8858108a340a1e`** (`scripts/env.sh`).
`5eca310..f3283c3` carries sh2-python's C22 (BCR1.A0LW resets to 00, 3 waits; HM 7.2.1's
A0LW table and the appendix against the bit diagram's H'03F0; provisional, Saturn
decision 7-36), U12 (the overflowing DIVU's early state is three steps of non-restoring
division, as Ymir 0.4.1 and Mednafen 1.32.1 agree; OBSERVED, provisional; Saturn
decision 7-37) and U14 (H'FFFFFF18 and H'FFFFFF1C are the division's end words remainder
and quotient, written without starting anything; H'FFFFFF20-3F repeat H'FFFFFF00-1F;
OBSERVED). Transcribed line for line in `5b630a1`:
- `src/bsc.rs`: BCR1's reset value H'03C0.
- `src/cpu.rs`: the DIVU's claim H'FFFFFF00-3F.
- `src/divu.rs`: `early_state` (non-restoring; three steps), the `at18`/`at1c` fields,
  state entries AT18/AT1C (a load falls back to DVDNTH/DVDNTL for older states), reads
  (0x18/0x1C) and write stores.
- `tests/rung0.rs`: the 11 overflow early states (the function and through the chip),
  the words and mirrors, `board_wait_states_lengthen_the_cycle`,
  `area0_long_wait_resets_to_three_waits` (master and slave), and the speed-loop counts
  378,287 (cache off) and 266,590 (cache on), 6 states fewer than 0d61a66's (the reset's
  two area-0 vector reads at 3 waits).

Gate, 2026-12-19 (PyPy 3.11 as the reference interpreter; job-budget slot 1, 8 GiB
cgroup cap, `--ulimit-v-kb 12582912`; 21:41:40-22:12:45 UTC, 1,865 s, load ~7):

- `FAULTS=1 JOBS=1 FAULT_JOBS=2 scripts/ladder.sh`: fmt and clippy clean; cargo test
  passed; rung 0 66,078 lines identical; rung 1 16,600 of 16,600 and lockstep identical;
  rung 2 skipped (no MAME traces on this PC); rung 3 268 of 268; rung 4 204 of 204;
  rung 5 114 of 114 and 50 of 50; rung 3i 696 of 696; rung 6 **139 of 139 counted faults
  caught** (144 listed; the three equivalent lines kept in the log's last four are 101,
  104, 130; first catches cargo test 26, rung 0 7, rung 1 20, rung 3 15, rung 4 15, rung
  5 44, rung 3i 12); **ladder passed**. One fault ("the last access is left open at
  retire", instruction.rs) hung rung3i's test binary; its process was stopped by hand
  after about 15 minutes (the clean binary runs in seconds; the script's own
  per-command limit is 3,600 s) and counted caught at rung 3i, as the 07:39 gate
  recorded for the same fault at 202 s.
  Speed reported (load ~7): native best wall 63.4 / 65.9 / 56.2 / 67.9 M instructions/s
  (off / on cache / 32X off / 32X on); wasm under Node 22.19.0 36.8 / 37.3 M (off / on).

## The repin to sh2-python `5eca310` (2026-12-19): the WDT's OVF clears on a TME-off write

**The pin is sh2-python `5eca310`** (`scripts/env.sh`; pushed on GitHub). `bd8fad8..5eca310`
is decision 7-31 (U16): a keyed WTCSR write (A5h) with TME = 0 clears OVF whatever bit 7
is written as, after the read-1-write-0 load; A582h leaves WTCSR 1Ah and ITI requested
once, A5A2h keeps OVF and ITI (OBSERVED on Ymir 0.4.1 and Mednafen 1.32.1, saturn-python's
`validation/wdt_iti.py`; HYPOTHESIS for the chip). Transcribed line for line in `2c220eb`:
`src/wdt.rs`'s WTCSR write clears OVF when TME is off; `tests/rung0.rs` adds the
reference's matching test `a_wtcsr_write_with_tme_off_clears_ovf`.

Gate, 2026-12-19 (PyPy 3.11 as the reference interpreter; job-budget slot 1, 8 GiB
cgroup cap; 07:39:41-07:57:36 UTC, 1075 s):

- `FAULTS=1 JOBS=1 FAULT_JOBS=2 scripts/ladder.sh`: fmt and clippy clean; cargo test
  passed; rung 0 66,078 lines identical; rung 1 16,600 of 16,600 and lockstep identical;
  rung 2 skipped (no MAME traces on this PC); rung 3 268 of 268; rung 4 204 of 204;
  rung 5 114 of 114 and 50 of 50; rung 3i 696 of 696; rung 6 **139 of 139 counted faults
  caught** (144 listed; equivalents 101, 104, 130 noted in the log; first catches cargo
  test 24, rung 0 7, rung 1 20, rung 3 15, rung 4 15, rung 5 46, rung 3i 12); **ladder
  passed**. One fault (164, the last access left open at retire) hung cargo test's rung3i
  test binary; its process was stopped at 202 s (the clean binary runs in seconds; the
  script's own per-command limit is 3,600 s) and counted caught by cargo test.
  Speed reported (load ~7 from a concurrent saturn-rust-fast build): native best wall
  66.1 / 71.1 / 61.5 / 69.5 M instructions/s (off / on cache / 32X off / 32X on), wasm
  under Node 22.19 40.0 / 41.9 M (off / on).
- Note on the virtual-memory guard: the first attempt passed every rung the same way
  (rung 6 139/139) but `speed.sh`'s reported wasm step aborted under `ulimit -v 8388608`
  (Node 22 V8 reserves >8 GiB of virtual address space: `WebAssembly.instantiate(): Out of
  memory`); the rerun used `job-budget.py run --ulimit-v-kb 12582912` for this job only
  (actual memory still capped at 8 GiB by the cgroup; peak 706.44 MiB).
## The repin to bd8fad8 (2026-12-17): the BSC's internal carries refresh_at

**The pin is sh2-python `bd8fad8904c9d60d28f0dedfadb8a94b1e501158`** (the author's machine's local main,
not pushed; `scripts/env.sh`). `1e10645..bd8fad8` is one commit: a refresh request that
fell due by the end of a step (`refresh_at <= clock`) is made at the next step's start, but
the registers alone give the next match after it, so the state must carry `refresh_at`
(OBSERVED 2026-12-17: saturn-rust's Virtua Fighter 2 round trip at frame 3,900 differed;
keeping `refresh_at` cleared all 20 differences on the bench route and the 4 on the start
route). Transcribed line for line in `303ee26`: `bsc_internal` appends `refresh_at` as its
28th value and `bsc_load_internal` restores it from `values[27]`; the matching test is
`tests/rung0.rs`'s `a_refresh_request_due_at_the_step_boundary_is_in_the_state` (cache off
and on, the 32x BSC, 400 steps after a fresh-chip restore).

Gate, 2026-12-17 (PyPy 3.11 as the reference interpreter; reference cache warm at the new
pin; load 7-14):

- `scripts/ladder.sh` (rungs 0-5 and 3i, speed reported): fmt and clippy clean; cargo test
  passed; rung 0 66,078 lines identical; rung 1 16,600 of 16,600 cases match expected and
  lockstep identical; rung 2 skipped (no MAME traces on this PC); rung 3 268 of 268; rung 4
  204 of 204; rung 5 114 of 114 (seed 1) and 50 of 50 (seed 2); rung 3i 696 of 696;
  **ladder passed**. Speed (reported, load 7-14): 61-64 M instructions/s off cache, 58-62 M
  on cache, 56-61 M on the 32X bus off cache, 61-64 M on cache; wasm skipped (no target).
- `FAULTS=1 scripts/ladder.sh` (`FAULT_JOBS=6`, 17:15:37-17:23:53 UTC): every rung as above;
  rung 6 **139 of 139 counted faults caught** of 144 (5 equivalent noted; first catches
  cargo test 22, rung 0 7, rung 1 20, rung 3 16, rung 4 15, rung 5 47, rung 3i 12); ladder
  passed. One fault (164, the last access left open at retire) hung cargo test's rung3i test
  binary; its process was stopped at 184 s (the clean binary runs in seconds: a hang, as the
  script's own per-command limit treats it) and counted caught by cargo test.

## The repin to 1e10645 (2026-12-04): S1, the FRT's input capture on FTI

**The pin is sh2-python `1e10645cd590d38e7d305c0fbae58f12ee8469f8`** (its origin/main;
`scripts/env.sh`). `17e33cd..1e10645` is request S1 (`9d0629a`, for the Saturn's
MINIT/SINIT), its docs and SPDX lines. Transcribed line by line:

- `frt.rs`: the pin's level (`Frt::fti`) and the captures in flight (`Frt::captures`, φ
  states, in order); `frt_drive_fti` (the edge TCR.IEDG selects, captured at
  `(t // 4 + 2) * 4`, one capture per drive clock, reschedule); `frt_run_until` makes each
  capture due by then at its own clock (FRC counted up to it first: `frt_count`, the old
  body) and `frt_capture` (FRC to ICR, ICF, the INTC); `next_event` names the next capture;
  an ICR upper-byte read inside a capture's drive clock delays it 4 states (HM figure 11.9);
  `reset` cancels the captures and keeps the pin; `internal` is layout 2 (clock, FTCSR as
  read, the pin, the captures), and `load_internal` still takes layout 1 (two integers: the
  pin at 0, nothing due). The reference's evidence tags (DOC, HYPOTHESIS) are carried in
  the module docs; "matches the Python" is all this crate claims.
- `cpu.rs`: `Sh7604::set_fti(level, clock: Option<i64>)` (the reference's
  `set_fti(level, clock=None)`) and `fti()`. The chip's `fti` field is gone: the FRT keeps
  the level, as the reference's property does. What Rust forced: the reference's
  `chip.fti = level` inside a callback is `pins.fti` in the `BusContext` (or `on_ftoa`'s
  pins), and `set_pins` turns a change into `frt_drive_fti(level, chip.clock)`, the
  property setter. A board that drives another chip's pin (the Saturn) calls that chip's
  `set_fti(level, Some(writer_clock))` after the writer's step: the reference's "edge at a
  clock already counted past" rule covers a target that ran ahead.

**The S1 family** (`make_scenarios.py --only s1`, 36 scenarios, run by `scripts/rung4.sh`
beside rung 4's, and as `i-s1` at the instruction level by `scripts/rung3i.sh`): every case
of the reference's tests/test_frt_capture.py as operations (the clock set, the FRT read),
both edges, the pin through the property path, ICR through TEMP, the delay window's start,
middle, end and a lower-byte read, a read before it, ICF cleared only after a read of 1 and
not set by software, ICI with and without ICIE, captures in turn and one per drive clock, a
narrow pulse, a reset with a capture in flight, the undriven pin, same-chip and fresh-chip
save states with a capture in flight and with the pin high, FRC written before, at and
after a capture's clock, IEDG changed in flight, an edge in the past, the external clock
(no count), a compare match beside a capture; and programs: ICI taken (the handler clears
ICF), with the external clock (no count: only the capture's own event brings ICI), masked,
unmasked later, repeated six times, the pin pulsed from a write callback
(`fti_port`, both edges), FICR read in a loop while 48 edges come (cache off and on). Two
new lockstep operations, `fti` (`set_fti`) and `frt_internal` (the FRT's internal values
and the pin), and the board option `fti_port`. `tests/frt_capture.rs` (4): the undriven
FRT, a layout-1 state, `pins.fti` as an edge at the chip's clock, and the reference's S1
repro with two chips (the master's SINIT write drives the slave's ICI).

`scripts/ladder.sh` at the new pin, sh2-rust `a555178` (src/ and scripts as committed;
docs after), 2026-12-04, load 20-27, the reference cache cold
(`external/reference-cache/1e10645cd590/`; log `external/logs/ladder-1e10645.log`): fmt
and clippy clean; `cargo test` passed (frt_capture 4 among them); rung 0 66,078 lines
identical; rung 1 16,600 of 16,600 and identical; rung 2 the four full replays at the
reference's counts exactly (BC Racers 30,164,032 with 58 `mame-interrupt-after-ldc`, Doom
34,555,701, Knuckles' Chaotix 32,543,515 with 1,387 `dma-writes`, Virtua Racing Deluxe
31,791,810) and 4 of 4 two-million-instruction prefixes identical; rung 3 268 of 268;
**rung 4 203 of 203** (168 + 35 `s1-*`; 204 of 204 with the 36th, below); rung 5 114 of 114 (seed 1) and 50 of 50 (seed 2);
**rung 3i 695 of 695** (660 + 35 `i-s1-*`; 696 of 696 with the 36th). Speed (reported): 47.4/51.4 M instructions/s
native, cache off/on (best wall); 33.9/27.6 M on the 32X bus; 18.8 M wasm (cache off).

Rung 6: 19 new faults (`seeded_faults.py` 126-144: the edge inverted, ICR's lower byte
read without TEMP, ICF never set, the delay window a state late at its start, a state late
and a state early at its end, the delay 3 states, a capture a drive clock early and a state
late, two captures in one drive clock, FRC not counted up to a capture, a capture not an
event with CKS = 3 or before the next count, no ICI request, a reset keeping captures, the
captures and the pin dropped from the state, `pins.fti` ignored, `set_fti`'s default clock
0). First run (18 faults, `external/logs/faults-s1.log`): 16 caught, 2 missed. "A capture
is not an event when the FRT does not count" was a real blind spot (the operations catch
the FRT up by reading it): the program `s1-ici-external-clock` was added. "The window ends
a state late" is equivalent (a read at the capture's own clock catches the FRT up first,
which makes the capture, so nothing at that clock is left to delay): noted, not counted,
and "ends a state early" added in its place. Rerun with `--only 126,...,144` at `eaab32e` (its scripts; src/ as `a555178`)
(`external/logs/faults-s1-2.log`): **18 of 18 counted caught** (cargo test 8, rung 4 10; 1
equivalent noted); the control passes every rung.

**`FAULTS=1 scripts/ladder.sh` at `eaab32e`**, 2026-12-04, load 17-36, the cache warm
(log `external/logs/ladder-faults-1e10645.log`; `JOBS=2 FAULT_JOBS=4`): rungs 0-5 and 3i as
above (rung 4 204 of 204, rung 3i 696 of 696, rung 2's replays at the reference's counts and
4 of 4 prefixes identical); rung 6 the unbroken copy passes every rung, **139 of 139 counted
faults caught** of 144 (the 5 others noted equivalent: the ladder's `tail -4` shows the UBC's
unmapped bytes, the INTC's reset order and the ICR window's late end; MOV.L @Rm+,Rm and BSRF
are the earlier two); first catches cargo test 21, rung 0 7, rung 1 20, rung 3 16, rung 4 15,
rung 5 48, rung 3i 12. Speed (reported, load ~18): 22.8/57.8 M native cache off/on (the
off figure a noisy run), 40.7/58.6 M on the 32X bus, 41.4/39.0 M wasm.

**A board that never drives FTI sees no change** (how it was checked):

- The reference itself: every one of the 1,260 pre-existing scenarios (rungs 3, 4, 5, 3i)
  gives a byte-identical trace at `1e10645` and at `17e33cd` (old and new caches compared by
  scenario name), as do rung 0's tables, rung 1's corpus and rung 2's four
  two-million-instruction replay traces. The scenario files themselves are byte-identical to
  the ones made at `17e33cd`.
- This crate: the same rungs identical to the reference at the new pin (above), so
  identical to its traces at the old pin; rung 2's full replays at the same counts.
- `FRT::next_event` with nothing in flight is the old formula (`tests/frt_capture.rs`).
- **Save states**: `ChipState.internal`'s `frt` entry gains one integer, the pin (0 for a
  board that never drives it), as the reference's does (layout 2). A board that serialises
  `internal` (sega32x-rust's `state.rs` keeps it as a list per module) therefore writes one
  more integer per SH-2 after its repin; its old states still load (layout 1 is accepted).
  Whether that board bumps its state version is its call at its repin (sega32x-python's
  docs on the same change are the model).

## Branch `instruction-level` (2026-11-30): the instruction timing level, on sh2-python 17e33cd

sh2-python `17e33cd` adds a second timing level a board may choose (`timing="instruction"`,
its `instruction.py`: each instruction its PM table 7.2 states, +2 a taken BT/BF, +1 a taken
BT/S or BF/S, plus each access's and a new fetch's states beyond one, or its accesses back to
back if longer; no stage scheduler) and `sdram_refresh=False` (the BSC makes no refresh
request; RTCNT and CMI still count), for sega32x-python's coarse profile. Transcribed:

- `src/instruction.rs`: `instruction.py` line by line (`step_instruction`,
  `fetch_instruction`, `ma_next_instruction`, `retire_instruction`, `exception_instruction`,
  `instruction_reset`) and the `Timing` enum (the reference's `TIMING_LEVELS`).
- The level is a **field and a branch**, not method swapping: `Options.timing` (default
  `Timing::Pipeline`) is kept on the chip, and `step` (core.rs), `exception` (core.rs) and
  `ma_next` (pipeline.rs) branch to the instruction level's first, where the reference binds
  its three methods over the pipeline's on the instance. With the default the pipeline
  level's code runs as before (its rungs, below, unchanged).
- `Tables.states` (`_STATES`: PM table 7.2's states by each opcode's plan); the chip's
  `exception_states`, `i_open`, `i_extra`.
- `bsc.rs`: `refresh` (the chip's `sdram_refresh`), and `schedule_value` gives NEVER when it
  is false, in the reference's order of tests.
- `Options.sdram_refresh` (default true); `sh2-trace` and `reference_trace.py` take
  `"timing"` and `"sdram_refresh"` from a scenario's options.

**Rung 3i** (`scripts/rung3i.sh`, now in the ladder): `make_scenarios.py --timing
instruction [--no-refresh]` writes the families of rungs 3, 4 and 5 (pipeline figures and
programs, the speed loop and its fresh-chip restores, the write-buffer and purge programs,
32xspd, DN's loops, the edges, seed 1's fuzz and fresh families) with `timing:
"instruction"` (named `i-*`), and seed 2's fuzz and fresh families also with
`sdram_refresh: false` (`i-nr-*`): **660 of 660 identical**. The instruction level is live on
both sides (the 32X-bus speed loop: 25,224 states against the pipeline's 30,271 for the same
22,628 steps). `tests/rung3i.rs` (3): the default is the pipeline, every opcode's table
states, the speed loop's registers the same at both levels in fewer states.

`scripts/ladder.sh` on `f53a14a`, 2026-11-30, load 9-10, the reference cache cold
(`external/reference-cache/17e33cde24cf/`; log `external/logs/ladder-instruction-level.log`):
fmt and clippy clean; `cargo test` passed; rung 0 66,078 lines identical; rung 1 16,600 of
16,600 and identical; rung 2 the four full replays at the reference's counts and 4 of 4
two-million-instruction prefixes identical; rung 3 268 of 268; rung 4 168 of 168; rung 5 114 of
114 (seed 1) and 50 of 50 (seed 2); **rung 3i 660 of 660**. Speed (reported): 55.7/58.0 M
instructions/s native, cache off/on; 45.4/45.7 M wasm (Node 22).

Rung 6: 14 new faults (`seeded_faults.py` 112-125: the taken-branch extras, a fetch's and an
access's extra states, the back-to-back end, the open access at retire, the fetched longword
after an exception and a moved PC, LDC's interrupt block, SLEEP's idle, the DMAC's run, the
illegal sequence's states, the refresh flag in the BSC and in the constructor), run with
`--only` on `f53a14a` (log `external/logs/faults-3i.log`): **14 of 14 caught** (rung 3i 12,
`cargo test` 2: "a new fetch pays all its states" by `tests/rung3i.rs`, and "the last access
is left open at retire", whose run outlived the script's hour in `cargo test` as the clock ran
away, which the script counts as caught; the log's "15 of 15" counts fault 125 twice, as
`--only 0` named it too). The other 111 are
unchanged code and were caught at `9817fc8` (below); not re-run.

**Repinned 2026-11-27 to sh2-python `9817fc8bdcc31948ceb01d88f8280ee78d6f7ffe`** (its main,
in its origin/main; no bus cycle changed, see "The repin to 9817fc8" below the table). Before that:
**repinned 2026-11-25 to sh2-python `8824075c090795bfb43813a6def540e12095cb3e`** (its local
main, not pushed: requests R1 and R2 fixed upstream, docs/requests.md), transcribed in
`state.rs`, `cpu.rs`, `cache.rs`, `bsc.rs`, `frt.rs`, `wdt.rs`, `sci.rs`, `dmac.rs` and
`core.rs`; see "The repin to 8824075" below the table for its run. The table's rows are
the runs at the previous pin, `0d61a66`.

**Reference (the table):** sh2-python `0d61a66f2516a596a3c874e1dae79c79347e4ff3` (its main on
2026-11-25), checked by every rung (`scripts/env.sh`: `SH2_PYTHON_PIN`; a different
HEAD or a modified src/ tests/ validation/ refuses to judge). **Measured at:** sh2-rust commits `e62817b` to `b81c7aa` on
2026-11-25: `src/` is the same in all of them (only scenarios, scripts and docs moved,
and `doctest = false`); the machine shared, load average 75-105 on 32 cores throughout.

The gate is `scripts/ladder.sh` (rungs 0-5 and the speed report; `FAULTS=1` adds rung
6). The reference's outputs are cached under `external/reference-cache/<pin>/`, keyed by
scenario and driver; a cold run makes them in about 30 minutes at that load (PyPy,
`nice`, `PYPY_GC_NURSERY=1M`), a warm one re-runs only the Rust side.

| Rung | Command | What | Count |
| --- | --- | --- | --- |
| fmt, clippy | `scripts/ladder.sh` (first lines) | rustup stable, `-D warnings` | clean |
| tests | `cargo test --release` | rung 0's native checks: 53,752 / 11,784 encodings, the speed loop's states, state round trip, harness | 5 passed |
| 0 | `scripts/rung0.sh` | `gen_decode.py --check`; every table entry (65,536 encodings: handler, plan, load-use registers, flags, disassembly at 4n and 4n + 2; 30 classes and plans; 512 on-chip addresses) | 66,078 lines identical |
| 1 | `scripts/rung1.sh` | the reference's rung-1 corpus natively against `expected.txt.gz`, by ruling class; each case's result and bus CRC against the reference's | 16,600 / 16,600 (15,949 agreed, 300 undefined-code, 200 slot-illegal, 100 trapa-saved-pc, 45 mac-l-saturation, 6 div1-same-register); 16,600 identical |
| 2 | `scripts/rung2.sh` | the four MAME 0.285 traces replayed to the end (the reference's replay.py, transcribed); the first 2,000,000 instructions of each in bus lockstep | the reference's counts exactly (below); 4 / 4 identical (6.72-6.92 M bus callbacks each) |
| 3 | `scripts/rung3.sh` | every figure of the reference's tests/test_pipeline.py (109, as drawn and real), its other pipeline programs, the speed loop | 263 scenarios identical (42,088 trace lines) |
| 4 | `scripts/rung4.sh` | tests/test_rung4.py's write-buffer and CCR-purge programs, 32xspd's loop, the 160 runnable DN P2 loops (both samples), DN's purge values | 168 scenarios identical (1.84 M steps) |
| 5 | `SEED=1 scripts/rung5.sh`, `SEED=2 ...` | seeded fuzz, 40 scenarios a seed, 3,000 steps each, and (with seed 1) the 43 edge scenarios: address-error and odd-space paths, held-off interrupts, external vectors, NMI, SLEEP, DIVU overflow, every register-only ALU/shift/multiply form over boundary operands, MAC saturation, the LRU after a purge, an on-chip register sweep | 80 fuzz + 43 edge scenarios identical (241,739 steps, 658,627 bus cycles: 11,128 fills, 11,066 refreshes, 1,581 DMA, 470 vector fetches, 142 SCI bytes, 20 FTOA/FTOB changes, 1,178 WDTOVF) |
| 6 | `python3 scripts/seeded_faults.py` | 93 one-line faults across every file of src/ | 89 of 89 counted caught; 4 equivalent mutants noted (below) |

## Branch `board-context-v2` (2026-11-27): BusContext's BSC waits, on 9817fc8

`board-context` (c5634ef, on `fcb9dae` = sh2-python 8824075) carried onto main `a7deabe` by
cherry-pick (clean): `BusContext` gains `waits` and `wait_pin`, read-only copies of
`chip.bsc.waits` and `chip.bsc.wait_pin`, which sega32x-python's callbacks read from the
chip directly (`sh2side.py`, the WAIT it drives when its own waits exceed the BSC's).
Plumbing: sh2-python already has both lists (`bsc.py`); Python's callbacks reach the
chip, Rust's see only the context, so nothing is added upstream. No bus cycle changes.

`scripts/ladder.sh` on it, 2026-11-27, load 45-62, the reference cache warm (a copy of
`external/reference-cache/9817fc8bdcc3/` and the scenarios): fmt and clippy clean; `cargo
test` passed; rung 0 66,078 lines identical; rung 1 16,600 of 16,600 and identical; rung 2
the four full replays at the reference's counts and 4 of 4 prefixes identical; rung 3 268 of
268; rung 4 168 of 168; rung 5 114 of 114 (seed 1) and 50 of 50 (seed 2). Rung 6 not run:
the new fields are read by no rung here (the reference has no context to compare them
with); a fault in them is sega32x-rust's to catch.

## The repin to 9817fc8 (TAS as one bus method, the light capture, FTOA's tag)

sh2-python `8824075..9817fc8` (branches light-capture, handler-subset, tools-mednafen):

- `_core.py`/`_logic.py`: TAS.B's read and write moved, unchanged, into one bus method
  `_tas8` (HM 7.10: the bus is not released between them). Same order of MAs, observe
  calls, cache write-hit and bus cycles. Transcribed: `tas8` in `core.rs`, `op_tas_b` in
  `logic.rs` calls it; rung 6's two TAS faults (`TAS.B sets bit 6`, `TAS.B reads through
  the cache's MA without its own`) now anchor in `core.rs`, the second's text `let value`.
- `cpu.py`/`state.py`: `capture_state(internal=False)`, a per-step capture without
  `ChipState.internal`, for the reference's debugger and trace. Transcribed as
  `capture_state_with(false)` (`capture_state()` is `capture_state_with(true)`, unchanged
  for boards and save states), with the reference's new test as
  `the_per_step_capture_is_the_save_state_without_internal` (tests/rung0.rs). The
  lockstep still compares the full capture (scripts/reference_trace.py).
- `frt.py`: a comment only, FTOA's reset level tagged DOC for the chip and HYPOTHESIS for
  the 32X (decision B6); carried into `frt.rs`.
- `debug.py`, `trace.py` (schema 4), `scripts/build_referees.py` (Mednafen built by
  emu-tools-gpl2), `scripts/pinned_files.json`, docs and tests: tools, not transcribed.

`FAULTS=1 scripts/ladder.sh` at the new pin, 2026-11-27, load 12-46, the reference cache
cold (`external/reference-cache/9817fc8bdcc3/`): fmt and clippy clean; `cargo test`
passed (7 in rung0.rs); rung 0 66,078 lines identical; rung 1 16,600 of 16,600 and
identical; rung 2 the four full replays at the reference's counts exactly (BC Racers
30,164,032 with 58 `mame-interrupt-after-ldc`, Doom 34,555,701, Knuckles' Chaotix
32,543,515 with 1,387 `dma-writes`, Virtua Racing Deluxe 31,791,810) and 4 of 4
two-million-instruction lockstep prefixes identical; rung 3 268 of 268; rung 4 168 of
168; rung 5 114 of 114 (seed 1) and 50 of 50 (seed 2); rung 6 the unbroken copy passes,
**107 of 107 counted faults caught** (111 faults, 4 equivalent noted: first catches
cargo test 9, rung 0 8, rung 1 20, rung 3 16, rung 4 5, rung 5 49); speed reported
(cache off 41.0 M instructions/s best, load ~46).

## The repin to 8824075 (R1, R2)

`scripts/ladder.sh` at the new pin, 2026-11-25, load 30-45, the reference cache cold
(`external/reference-cache/8824075c0907/`; the old pin's stays in `0d61a66f2516/`):
fmt and clippy clean; `cargo test` passed (6 in rung0.rs, one new: a fresh-chip restore of
the speed loop continues exactly, cache off and on, minimal harness and 32X bus, 267 states
over 200 cached steps as the reference's R1 repro now gives); rung 0 66,078 lines
identical; rung 1 16,600 of 16,600 and identical; rung 2 the four replays at the
reference's counts exactly (BC Racers 30,164,032 with 58 C12, Doom 34,555,701, Knuckles'
Chaotix 32,543,515 with 1,387 `dma-writes`, Virtua Racing Deluxe 31,791,810) and 4 of 4
two-million-instruction lockstep prefixes identical; rung 3 **268 of 268** (263 + 5
`bench-*fresh*`: the speed loop saved half way into a fresh chip, minimal harness and 32X
bus, cache off and on, one with the FRT, WDT and a cycle-steal DMA running); rung 4 168 of
168; rung 5 **114 of 114** with seed 1 (40 fuzz, 64 edges: 43 + 12 `edge-dma-ae-*` + the
DMAC register sweep with DE and DME allowed + 8 `edge-fresh-*`, 10 `fresh-*`: the fuzz
programs with every save-state round trip into a fresh chip) and **50 of 50** with seed 2
(40 + 10 fresh). (The ladder's own run had 106 with seed 1; the 8 `edge-fresh-*` were
added after the fault run below and judged with `SEED=1 scripts/rung5.sh`.)

**Rung 6 at the new pin: the 19 new or changed faults only** (`seeded_faults.py --only`;
the other 92 were last judged at `0d61a66`, above): 18 new faults on the transcribed fix
(a burst running on after an address error, AE not set, a faulting write still made, a
16-byte unit checking word alignment, the byte rule at H'FFFFFF00-, SLEEP not ended,
vector 9, and each field of `internal` dropped or garbled on load) and fault 69 ("a burst
stops after one transfer"), whose text the fix changed. First run: 12 caught (cargo test
4, rung 5 8) and 7 missed: the pending DMA address error, the LRU, the refresh's end,
CMF, SSR and CHCR.TE as last read, the NMI edge detector. A same-chip round trip keeps
those by itself, and the random fresh-chip programs never saved at a moment that needed
them: real blind spots. The 8 `edge-fresh-*` scenarios save at exactly those moments;
rerun, **7 of 7 caught**, all by rung 5. So 19 of 19; the control passes every rung.

**What changed in the reference's traces** (new cache against old, by scenario key): 486
identical, 38 new (the scenarios above), and 74 of the 80 fuzz traces changed. All 74
because of R1, none because of R2: with the reference's `ChipState.internal` left out of
captures (a scratch copy), all 80 fuzz traces are byte for byte the old ones. The cause is
that a round trip into the **same** chip was not exact either: `load_state` set the FRT's
and WDT's catch-up clocks to `chip.clock`, dropping the counts since their last catch-up
(the reference's speed loop: FRC 71 instead of 144 after one round trip at step 300). The
fuzz family's DMA addresses are always aligned, so R2 changes none of them. Rung 2's
replay traces are identical; only their `.json` timing records differ.

## Rung 2: the MAME replays

`sh2-replay` (release, cache off, as the reference's gate), against the reference's
docs/validation.md "Rung 2":

| Cartridge | Instructions | Interrupts injected | Attributed to MAME | First difference | Seconds |
| --- | ---: | ---: | --- | --- | ---: |
| BC Racers (USA) | 30,164,032 | 25,200 | 58 `mame-interrupt-after-ldc` (C12), first at #5292129 (log line 12158434) `0206A4EE LDS R1,MACL` | none | 165 |
| Doom (Japan, USA) | 34,555,701 | 80 | 0 | none | |
| Knuckles' Chaotix (Japan, USA) | 32,543,515 | 61 | 0 (1,387 `dma-writes`, as the reference) | none | |
| Virtua Racing Deluxe (USA) | 31,791,810 | 0 | 0 | none | |

Every number the reference records, exactly. The lockstep window is 2,000,000 instructions
per cart: the first 300,000 are the 32X boot ROM, the same in all four (1,084,366
identical callbacks each), so a shorter window would not reach the games' code. The
seeded faults use the 300,000 window (it is the last rung they reach). The replays are bound by reading the
4-5 GB logs (about 180,000 instructions/s). With the cache on (`--cache`, the master boot
ROM `32x_m_bios.bin` from `MAME_ROMPATH`'s `32x.zip`, extracted to scratch at run time,
`--seed`ed at H'00000000 and the cartridge at H'02000000), as the reference ran them:
BC Racers 30,164,032 instructions, the same 58 C12 events, nothing else (190 s); Doom
34,555,701, nothing attributed (240 s). The same as the reference's cache-on replays.
Knuckles' Chaotix and Virtua Racing Deluxe were not run with the cache (nor were they in
the reference).

## Rung 6: seeded faults

`scripts/seeded_faults.py`: 93 one-line faults (an off-by-one, a swapped case, a dropped
line, a wrong constant) in the scheduler, the core, every instruction family, the cache,
BSC, INTC, DMAC, DIVU, FRT, WDT, SCI, UBC, power, the composition and the disassembler,
each built in a copy with fresh timestamps and judged by the rungs in order of cost.

- **First run** (91 faults, before the edge family): 79 caught. Of the 12 missed, 4 are
  equivalent mutants and 8 were real blind spots: execution from on-chip space; a DMA
  write behind a buffered CPU store when the DMA reads no external memory first; ADDC's
  carry at exactly 2^32 - 1 and SUBV at exactly -2^31; CMP/STR's top byte; the LRU after
  a CCR purge; the associative purge (an edge program that was wrong); a VCR's top bit.
  Random programs and register values never reached them.
- **The blind spots closed:** the edge family (rung 5) was written for them; the 8, two
  replacement faults for the equivalents, and every fault first caught at rung 5 while the
  edge family's reference traces were being rebuilt were judged again: 32 of 32.
- **Result:** 89 of 89 counted faults caught. First catches: cargo test 4, rung 0 8,
  rung 1 20, rung 3 10, rung 4 5, rung 5 42 (rung 2's MAME prefix is never the first: the
  cheaper rungs catch everything it would).
- **Equivalent (noted, not counted):** MOV.L @Rm+,Rm's guarded increment (the load
  overwrites Rm); BSRF writing PR before reading Rm (PR is not a general register); the
  UBC answering unmapped bytes (they can never be written); the modules' reset order
  reversed (by analysis, what the resets compute in between is recomputed after them; not
  proven).

## Speed

Instructions per second on one core, `scripts/speed.sh` (release, best of 5 runs of
20,000,000 instructions, at sh2-rust `b81c7aa`, 2026-11-25), **load average 79-83 on 32
cores** (other agents' work; the CPU-time column is the better estimate, ±2 % from its
10 ms ticks):

| Workload | Wall, best | CPU time, best | States per instruction |
| --- | ---: | ---: | ---: |
| the reference's `harness_speed` loop, cache off | 37.1 M | 42.6 M | 1.891 |
| the same, cache on | 45.3 M | 45.5 M | 1.333 |
| the same loop on the 32X's bus (SDRAM + refresh, 16-bit area 0), cache off | 22.6 M | 23.0 M | 4.200 |
| the same, cache on | 32.2 M | 40.8 M | 1.333 |
| wasm32 under Node 22.19 (V8 12.4), cache off | 21.3 M | | 1.891 |
| wasm32 under Node, cache on | 19.6 M | | 1.333 |

The ladder's own run at `65ed883` (load 52-73, 12 min 54 s for rungs 0-5 warm) gave, by
CPU time: 47.6 M (off), 34.5 M (on), 23.3 M and 46.5 M (32X bus, off / on); wasm 20.7 M
and 21.0 M. Run to run on this shared machine the same build moves by up to a third
(the cache-on loop 30-45 M), so read the rows as ranges.

An earlier wasm run at load ~84 gave 25.7 M / 25.9 M (off / on): the browser's figure is
20-27 M (the rerun at load ~50 below: 27.3 M). The reference on the same loop: PyPy about 0.1 M, CPython about 0.2 M
(its docs/validation.md). The loop is tight and runs from the cache; real 32X code (more
misses, SDRAM bursts, the slave's contention) will sit nearer the 32X-bus rows.

**Against the 32X** (corrected 2026-11-25: the brief's "1.5 M instructions a frame, 90 M a
second" was wrong). Each SH-2 runs at 23.01 MHz and issues at most one instruction a
state, so the pair's ceiling is 46 M instructions a second; the bench's own states per
instruction give the real need: 1.333 states (cache on) is 17.3 M per SH-2, **about 35 M
a second for the pair**; 4.2 states (cache off on the 32X's SDRAM) is about 11 M for the
pair. Real games sit between, and lower when either CPU waits or sleeps. One core of this
interpreter gives 27-45 M natively and 20-27 M as wasm (rerun at load ~50: 42.3 / 44.6 /
37.8 / 27.1 M native, 27.3 / 20.8 M wasm). So natively one core already covers the pair
before the 68000, the VDPs and the board (which can run on other threads, charter
"Domains and channels"); in the browser it is at the edge of the cache-on need, before
the rest of the board. The family's `-fast` forks have won x1.4-x1.9 over their
transcriptions; a cached interpreter in a turbo tier (proposals/2026-11-jit.md) is the
next lever for the browser, recompilation only if those do not pay. Measured here: the
interpreter only; the rest is an estimate.

## Not transcribed

The reference's `debug.py`, `trace.py`, `console.py`, `__main__.py` (tools); the lockstep
has its own trace format (scripts/reference_trace.py).

## Where to pick up

- The reference's `debug.py`/`console.py`/`trace.py` are not transcribed (tools).
- Upstream requests R1 and R2 (docs/requests.md) are fixed in sh2-python `8824075` and
  carried down (the repin above). The next repin goes the same way: change
  `SH2_PYTHON_PIN`, move the reference cache aside (its directory is keyed by the pin, so
  nothing old is reused), transcribe the change, run `FAULTS=1 scripts/ladder.sh`.
- The pin is `19249d5` (`scripts/env.sh` `SH2_PYTHON_PIN`, since 2026-12-19, carried in
  `83789b0`). Before it `ad6955c`, `f3283c3`, `5eca310` (all 2026-12-19), `bd8fad8`
  (2026-12-17), `1e10645` (2026-12-04, S1 transcribed), `17e33cd` (2026-11-30, the
  instruction level). (Corrected 2026-12-22: this bullet still said `bd8fad8`.)
- S1 has travelled: sh2-rust-fast's history contains this repository's `83789b0`, and
  saturn-rust builds on `83789b0` (checked 2026-12-22; "Upstream and downstream" at the top).
  (Until 2026-12-22 this bullet said S1 was not yet in sh2-rust-fast and that sega32x-rust
  pinned `f53a14a`; sega32x-rust's state is in the table at the top.) A board that repins
  across S1 sees no bus cycle change (the pin is never driven) but one more integer in each
  SH-2's saved `internal` (above).
- Branches `board-context` and `board-context-v2` are contained in main (v2 by merge, the
  first by cherry-pick); S1 need not be merged into them: boards repin to main.
- Not run: the cache-on replays of Knuckles' Chaotix and Virtua Racing Deluxe (the
  reference did not run them either); a quiet-machine speed measurement; the A/B layout
  method (that is `-fast`'s, with its scripts/ab.sh).

## History: the README's Certification, Speed and Running sections

> Moved whole from README.md on 2026-12-22 (as they stood at commit `d74371c`), when the README
> was shortened. They are history: the tables at the top of this file are the current state. Two
> things in them were already out of date: the opening "Against sh2-python `1e10645`" (the pin
> was `19249d5`), and "a future `sh2-rust-fast`" (that repository exists and merges from this
> one).

### Certification

Against sh2-python `1e10645` (rungs 0-5 and 3i run in full there on 2026-12-04, with the
FRT's input capture on FTI, request S1, and its 18 new faults; rung 6 in full at `9817fc8`
on 2026-11-27, and the instruction level's 14 at `17e33cd`), the gate
`scripts/ladder.sh` (numbers, commands and commits in [docs/status.md](status.md)).
The chip has two timing levels, as the reference: the **pipeline** level (the default, PM
section 7's stage scheduler) and the **instruction** level (`Options { timing:
Timing::Instruction, .. }`: each instruction its PM table 7.2 states plus its accesses'
extra states, no scheduler; `src/instruction.rs`), and `sdram_refresh: false` leaves the
BSC's refresh cycles out. The instruction level is a coarser model by construction, chosen
by a board (sega32x's coarse profile), not a hardware claim.

| Rung | What | Result |
| --- | --- | --- |
| 0 | the decode table regenerated; every table entry of all 65,536 encodings, 30 classes, 512 on-chip addresses | identical |
| 1 | the reference's 16,600-case corpus natively against its expected results, and each case's bus CRC | 16,600 / 16,600; identical |
| 2 | four MAME 0.285 32X traces (129 M instructions) replayed to the end (two also with the cache on); the first 2,000,000 instructions of each in bus lockstep | the reference's counts exactly; identical |
| 3 | every PM section 7 figure of the reference's tests (as drawn and real) and its other pipeline programs | 268 scenarios identical (5 of them restore half way into a fresh chip) |
| 4 | the write buffer, the CCR purge, 32xspd's loop, 160 DN loops and the purge values; the FRT's input capture on FTI (S1: the reference's tests as operations, ICI programs) | 168 + 36 scenarios identical |
| 5 | seeded fuzz (every form, every module, SDRAM and refresh, DMA, interrupts, resets, save states) and 43 edge scenarios | 80 fuzz + 20 fresh-chip fuzz + 64 edge scenarios identical (DMA address errors among them) |
| 3i | the families of rungs 3, 4 (with S1) and 5 at the instruction level; seed 2's fuzz and fresh-chip families also without refresh | 696 scenarios identical |
| 6 | 144 seeded one-line faults across every file of src/ (14 in the instruction level and the refresh flag, 19 in S1) | 139 of 139 counted caught at `83789b0` (sh2-python `19249d5`, 2026-12-20; also at `98b0ee4`, `5b630a1`, `2c220eb` and `eaab32e`); 5 equivalent noted |

### Speed (one core, this transcription, not optimised)

The reference's harness_speed loop at load ~80 on 32 cores (docs/status.md has the
table): **30-47 M SH-2 instructions/s natively** (23-46 M on the 32X's SDRAM bus), **20-27 M
as wasm32 under Node**. The 32X's pair needs at most 46 M/s (two CPUs at 23 MHz, one
instruction a state at best) and about 11-35 M/s by the bench's states per instruction
(docs/status.md): natively one core covers it, in the browser it is at the edge before
the rest of the board. Cleverness belongs in a future `sh2-rust-fast` (then a cached
interpreter in a turbo tier for the browser, if needed).

### Running

```sh
scripts/ladder.sh               # the gate: rungs 0-5 and the speed report
FAULTS=1 scripts/ladder.sh      # and rung 6
scripts/speed.sh                # instructions per second, native and wasm
```

`scripts/env.sh` names the reference (`SH2_PYTHON`, default `../sh2-python`, at the pin
with its PyPy venv) and the MAME traces (`SH2_MAME_TRACES`). Requests to the reference:
[docs/requests.md](requests.md). Provenance: [docs/provenance.md](provenance.md).

