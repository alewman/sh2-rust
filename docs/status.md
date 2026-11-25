<!-- SPDX-License-Identifier: MIT -->
# Status

**Reference:** sh2-python `0d61a66f2516a596a3c874e1dae79c79347e4ff3` (its main on
2026-11-25), checked by every rung (`scripts/env.sh`: `SH2_PYTHON_PIN`; a different
HEAD or a modified src/ tests/ validation/ refuses to judge). **Measured at:** sh2-rust
`e62817b` and later commits on 2026-11-25 (the counts below did not change between
them); the machine shared, load average 75-105 on 32 cores throughout.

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
| 5 | `SEED=1 scripts/rung5.sh`, `SEED=2 ...` | seeded fuzz, 40 scenarios a seed, 3,000 steps each | 80 scenarios identical (241,739 steps, 658,627 bus cycles: 11,128 fills, 11,066 refreshes, 1,581 DMA, 470 vector fetches, 142 SCI bytes, 20 FTOA/FTOB changes, 1,178 WDTOVF) |
| 6 | `python3 scripts/seeded_faults.py` | one-line faults (see below) | see below |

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

## Speed

See "Speed" in the report section of README.md; the numbers with their load are below.

## Not transcribed

The reference's `debug.py`, `trace.py`, `console.py`, `__main__.py` (tools); the lockstep
has its own trace format (scripts/reference_trace.py).
