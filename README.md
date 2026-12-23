<!-- SPDX-License-Identifier: MIT -->
# sh2-rust

> **Lineage:** sh2-python → **sh2-rust** → sh2-rust-fast → sh2-rust-turbo ·
> boards: saturn-rust, sega32x-rust ·
> fixes start in sh2-python and flow down by merges ·
> [family charter](https://github.com/alewman/emulator-lineage/blob/main/docs/charter.md)

The Hitachi SH-2 is the 32-bit RISC processor of the Sega 32X and the Sega Saturn (two in each);
the part they carry, the SH7604, adds a cache, a bus controller, a divider, timers, a DMA
controller and a serial port on the same chip. This repository is that chip in Rust, transcribed
module by module from [sh2-python](https://github.com/alewman/sh2-python), the readable Python
reference where the chip's behaviour is defined. It is checked to do exactly what the Python
does: the same registers, the same clock counts, and the same bus accesses in the same order.

**Choose this repository** for an SH-2 in a Rust program. To learn the chip or debug an SH-2
program, start with sh2-python, which has the debugger and the explanations. It is a chip, not a
whole 32X or Saturn.

## What works, and what does not

**Works.** The reference's chip at its commit `19249d5`, but for one hook (below): all 142
instruction forms, delay slots, exceptions, interrupts; the cache; the bus state controller
(ordinary and synchronous-DRAM cycles, refresh, the write buffer); the interrupt and DMA
controllers, divider, timer, watchdog, serial port, sleep and standby; both timing levels; a
disassembler; save states that load into a fresh chip.

**Not here.** The reference's debugger, console and trace tools. Its fetch filter (an optional
hook a board can set to transform fetched instructions, added at its commit `d4afab5`) has no
counterpart here yet; no check below uses it. What the reference leaves out is left out here too
(the user break controller beyond its registers, the timer's external clock pin, bus arbitration
between two chips). Version 0.1.0, not on crates.io; depend on it by git revision.

**Not known.** This repository adds no evidence about the real chip. Every check below compares
it with sh2-python, so it is as right as the reference and no more; the reference's README says
what that rests on (Hitachi's manuals, one CPS-3 board's measurements, one photograph of a 32X
benchmark, and for several module rules the agreement of two other emulators). One check, the
replay of four games' traces, has not been run since 2026-12-04, five reference changes ago.

## A short example

```toml
[dependencies]
sh2 = { git = "https://github.com/alewman/sh2-rust", default-features = false }
```

```rust
use sh2::{Bus, BusContext, Options, Sh7604};

struct Ram(Vec<u8>);
impl Bus for Ram {
    // One external bus cycle; width is 8, 16 or 32 bits.
    fn read(&mut self, address: u32, width: u32, _kind: u32, _cx: &mut BusContext) -> u32 {
        let a = address as usize;
        (0..width as usize / 8).fold(0, |v, i| (v << 8) | self.0[a + i] as u32)
    }
    fn write(&mut self, address: u32, width: u32, value: u32, _kind: u32, _cx: &mut BusContext) {
        let a = address as usize;
        for i in 0..width as usize / 8 {
            self.0[a + i] = (value >> (width as usize - 8 * (i + 1))) as u8;
        }
    }
}

fn main() {
    let mut ram = Ram(vec![0; 0x1000]);
    ram.0[0..8].copy_from_slice(&[0, 0, 1, 0, 0, 0, 8, 0]); // reset vectors: PC, then R15
    ram.0[0x100..0x104].copy_from_slice(&[0xE0, 0x2A, 0x70, 0x01]); // MOV #42,R0; ADD #1,R0
    let mut chip = Sh7604::new(ram, Options::default());
    chip.reset(true); // reads PC and R15 from vectors 0 and 1, through read
    let mut states = chip.step(); // one instruction; returns the clock states it took
    assert_eq!(chip.r[0], 42);
    states += chip.step();
    assert_eq!((chip.r[0], states), (43, 11)); // 6 + 5: each fetch here is a two-state bus cycle
}
```

The host owns the memory and implements `Bus`, called once for each bus cycle the chip makes
outside itself; through the `BusContext` a callback sees the chip's clock and pins and can add
wait states. `default-features = false` leaves out two crates only the checking tools need. Rust
1.85 or newer. It is the same program as in the reference's README.

## How it is tested, and what each test proves

The checks are numbered "rungs", each a script that passes only when its output says so. They
show that this crate is the reference in another language: both run the same input and every bus
cycle (address, value, direction, width, kind, starting state), every step's clock count and the
whole chip state must be identical. They do not show that either matches the chip.

| Rung | What runs on both, side by side | Result |
| --- | --- | --- |
| 0 | the decode table and every table entry for all 65,536 instruction words | 66,078 lines identical |
| 1 | the reference's 16,600 single-instruction cases (their answers: two other emulators and the manuals) | 16,600 of 16,600 |
| 2 | the reference's replay of MAME 0.285 traces of four 32X games, 129 million instructions | the reference's counts exactly, but last run at reference `1e10645`, 2026-12-04 |
| 3, 4 | every pipeline figure of Hitachi's manual; the cache, write buffer and timer programs | 268 and 204 scenarios identical |
| 5 | generated programs with random interrupts, DMA, resets and save states, and hand-written edge cases | 164 scenarios identical |
| 3i | rungs 3 to 5 again at the coarser timing level | 696 scenarios identical |
| 6 | 144 one-line faults put into the code on purpose, one at a time | 139 of 139 counted were caught; 5 change nothing visible |

All but rung 2 were last run in full on 2026-12-20 at commit `83789b0` (reference `19249d5`), on a
second machine that has no MAME traces; nothing in `src/` or `tests/` has changed since, and
`cargo test` passed again on 2026-12-22. Two of the faults hang instead of failing and were
stopped by a time limit or by hand. [docs/status.md](docs/status.md) has every command and count.

```console
cargo test --release      # 25 tests, needs nothing else
scripts/ladder.sh         # format, lints, tests, rungs 0 to 5 and 3i; needs the reference (below)
FAULTS=1 scripts/ladder.sh   # the same, then rung 6
```

The rungs need sh2-python checked out beside this repository at the commit `scripts/env.sh` names
(or `SH2_PYTHON` pointing at it), with a PyPy virtual environment in it; rung 2 also needs MAME
traces made from the reader's own cartridges (`SH2_MAME_TRACES`). There is no continuous
integration. Speed is sh2-rust-fast's work, not this repository's: natively one core ran 23 to 66
million instructions a second on the reference's benchmark loop, by machine, load and bus.

## Where it sits in the family

This is one of a family of emulators that keeps three versions of each part. The Python one is
the specification, where hardware behaviour is defined and corrected; the Rust one (this)
transcribes it line by line and must match it on every bus cycle; the fast one (sh2-rust-fast)
makes that faster without changing a cycle; a turbo one (sh2-rust-turbo) may reorder work but
must keep everything a game or player can observe. So a wrong behaviour found here is not fixed
here: it is reported to sh2-python with a way to reproduce it, fixed there, and carried down.
This crate transcribes sh2-python commit `19249d5` (`scripts/env.sh`). saturn-rust builds on this
crate at `83789b0`; sega32x-rust builds on an earlier revision (docs/status.md); sh2-rust-fast
merges from this repository. None of those three, nor sh2-rust-turbo, is public yet.

## More to read

- [docs/layout.md](docs/layout.md): which Rust file is which Python module, and the few places
  Rust forced a difference (the `Bus` trait, the `BusContext`, two test seams, integer widths).
- [docs/status.md](docs/status.md): the current counts, then the log of every change carried down
  from the reference with its run; speed; what is owed.
- [docs/requests.md](docs/requests.md) (what this transcription found and sent upstream) and
  [docs/provenance.md](docs/provenance.md) (where each file came from).
- The chip itself: sh2-python's `docs/start-here.md`, `docs/timing.md` and `docs/validation.md`.

## Licence and credits

MIT; see [LICENSE](LICENSE) and [NOTICE](NOTICE). Nothing from outside is committed here: the test
cases, the measurements and the game traces are read at run time from the reference's checkout.

The behaviour is sh2-python's, and so are its sources: Hitachi's SH7604 Hardware Manual and
SH-1/SH-2 Programming Manual, Renesas's SH-1/SH-2/SH-DSP Software Manual, and J.R. Dunkley's
CPS-3 measurements (CC-BY-4.0). The reference's comments, carried here, cite MAME's BSD-3-Clause
SH-2 files (copyright-holders Juergen Buchmueller, R. Belmont) for facts; that notice is in
NOTICE. No emulator's source was opened, fetched or run for this repository; the emulator results
its carried comments mention were obtained for the reference, from programs run as closed boxes
([docs/provenance.md](docs/provenance.md)).
