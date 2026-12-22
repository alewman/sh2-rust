<!-- SPDX-License-Identifier: MIT -->
# sh2-rust

> **Lineage:** sh2-python → **sh2-rust** → sh2-rust-fast → sh2-rust-turbo ·
> boards: saturn-rust, sega32x-rust ·
> fixes start in sh2-python and flow down by merges ·
> [family charter](https://github.com/alewman/emulator-lineage/blob/main/docs/charter.md)

A Rust **Hitachi SH7604 (SH-2)** core, the CPU of the 32X and the Saturn with its
on-chip cache, BSC (ordinary and synchronous DRAM, refresh, the write buffer), INTC,
DMAC, DIVU, FRT, WDT, SCI, UBC and power-down, transcribed module for module from
[sh2-python](https://github.com/alewman/sh2-python) at `19249d5` (a word at CCR reads
it in both bytes and writes its lower byte, 2026-12-19; before it `ad6955c`'s 16-byte
DMAC count ending at TCR 0 inside the unit and standby initializing the FRT, SCI and
DMAC control, `f3283c3`'s BCR1.A0LW 00 reset, the DIVU's early state and H'18-3F words,
`5eca310`'s WTCSR write with TME off clearing OVF, `bd8fad8`'s BSC internal carrying
`refresh_at`, 2026-12-17, and `1e10645`) and proven equivalent to it: every bus cycle
(address, value, direction, width, kind, the state it starts on), every step's states,
registers and state, and every pipeline-scheduler event identical. Tier `x-rust` of the
charter: "matches the Python" is what this repository proves. How well the Python
matches real SH-2s (the manuals, Dunkley's CPS3 measurements, the 32xspd photograph) is
the reference's `docs/validation.md`; nothing here is a hardware claim.

The crate is `sh2`.

```rust
use sh2::{Bus, BusContext, Options, Sh7604};

struct Ram(Vec<u8>);
impl Bus for Ram {
    fn read(&mut self, address: u32, width: u32, _kind: u32, cx: &mut BusContext) -> u32 {
        cx.wait += 0; // the board's WAIT-pin states for this cycle
        let a = (address & 0xFFFF) as usize;
        (0..width / 8).fold(0, |v, i| (v << 8) | self.0[a + i as usize] as u32)
    }
    fn write(&mut self, address: u32, width: u32, value: u32, _kind: u32, _cx: &mut BusContext) {
        let a = (address & 0xFFFF) as usize;
        for i in 0..width / 8 {
            self.0[a + i as usize] = (value >> (width - 8 * (i + 1))) as u8;
        }
    }
}

let mut chip = Sh7604::new(Ram(vec![0; 0x10000]), Options::default());
chip.reset(true);          // PC and R15 from vectors 0 and 1, through read
let states = chip.step();  // one instruction or exception sequence
```

## What Rust forced (everything else is the reference's names, order and comments)

- The reference's mixins are `impl` blocks of one struct, in files of the same names;
  Python's private `_name` is a private `name`. The dispatch table is a generated match
  (`src/dispatch.rs`), the decode table generated from the reference's (`src/decode.rs`,
  `scripts/gen_decode.py`).
- The board's two callables are the `Bus` trait; inside a callback the board sees the
  chip's clock, wait, `cycle_states` and pins through a `BusContext` (copied back after).
  The FTI pin (the FRT's input capture, request S1) is driven with
  `chip.set_fti(level, Some(clock))` (the reference's `set_fti(level, clock)`; `None` is
  the chip's own clock), or by changing `pins.fti` inside a callback, an edge at the
  chip's clock (the reference's `chip.fti = level`); `chip.fti()` reads it.
  The optional callables (`observe`, `on_ftoa`, ...) are `Bus` methods; the replaceable
  `read_onchip`/`write_onchip` are three hook methods.
- Modules that reach back into the chip (`chip.intc.update()`, `chip._stall`) are chip
  methods named after their module (`frt_read8`); the base classes' byte and longword
  splits are helpers in `src/module.rs`.
- Two seams replace methods the reference's tests and replay patch: `free_fetch`
  (`chip._place`, its "as drawn" figures) and `dmac_run_disabled` (`chip.dmac.run`).
- Python's unbounded integers: `i64` clocks and slots, `i128` in the divider.

The reference's `debug.py`, `trace.py`, `console.py` and `__main__` are tools, not
behaviour, and are not transcribed (the lockstep has its own trace format).

## Certification

Against sh2-python `1e10645` (rungs 0-5 and 3i run in full there on 2026-12-04, with the
FRT's input capture on FTI, request S1, and its 18 new faults; rung 6 in full at `9817fc8`
on 2026-11-27, and the instruction level's 14 at `17e33cd`), the gate
`scripts/ladder.sh` (numbers, commands and commits in [docs/status.md](docs/status.md)).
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

## Speed (one core, this transcription, not optimised)

The reference's harness_speed loop at load ~80 on 32 cores (docs/status.md has the
table): **30-47 M SH-2 instructions/s natively** (23-46 M on the 32X's SDRAM bus), **20-27 M
as wasm32 under Node**. The 32X's pair needs at most 46 M/s (two CPUs at 23 MHz, one
instruction a state at best) and about 11-35 M/s by the bench's states per instruction
(docs/status.md): natively one core covers it, in the browser it is at the edge before
the rest of the board. Cleverness belongs in a future `sh2-rust-fast` (then a cached
interpreter in a turbo tier for the browser, if needed).

## Running

```sh
scripts/ladder.sh               # the gate: rungs 0-5 and the speed report
FAULTS=1 scripts/ladder.sh      # and rung 6
scripts/speed.sh                # instructions per second, native and wasm
```

`scripts/env.sh` names the reference (`SH2_PYTHON`, default `../sh2-python`, at the pin
with its PyPy venv) and the MAME traces (`SH2_MAME_TRACES`). Requests to the reference:
[docs/requests.md](docs/requests.md). Provenance: [docs/provenance.md](docs/provenance.md).

## Licence

MIT (see `LICENSE`, `NOTICE`).
