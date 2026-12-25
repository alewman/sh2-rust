// SPDX-License-Identifier: MIT
//! The read cycles, natively: sh2-python's tests/test_read_cycles.py (25 test functions,
//! docs/read-cycles.md) and tests/test_state.py's
//! test_a_state_built_by_hand_drops_the_clocks_of_what_was_in_flight.
//!
//! They call the chip's crate-internal methods (``_read_fetch``, ``_tas8``, ``_dma_read``,
//! ``_bus_read``, the buffered-write and refresh clocks), so they live inside the crate
//! as unit tests: `cargo test` runs them with the integration tests in tests/.

use crate::bus::{Bus, BusContext, DMA, VECTOR};
use crate::cpu::{Mode, Options, Sh7604};
use crate::instruction::Timing;
use crate::state::ChipState;

const BCR2: u32 = 0xFFFFFFE4;
const WCR: u32 = 0xFFFFFFE8;
const CCR: u32 = 0xFFFFFE92;
const THROUGH: u32 = 0x20000000;
const AREA: [u32; 4] = [0x00000000, 0x02000000, 0x04000000, 0x06000000];
const NOP: u16 = 0x0009;

/// One bus callback: op ('r' or 'w'), the area bits of the address, width, the clock it
/// started on and the width of the access it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    op: char,
    area: u32,
    width: u32,
    clock: i64,
    access_width: u32,
}

#[derive(Default)]
struct TestBoard {
    words: Vec<u16>,
    log: Vec<Entry>,
}

impl Bus for TestBoard {
    fn read(&mut self, address: u32, width: u32, _kind: u32, cx: &mut BusContext) -> u32 {
        self.log.push(Entry { op: 'r', area: address >> 25, width, clock: cx.clock, access_width: cx.access_width });
        let mut code = self.words.clone();
        code.extend([NOP; 8]);
        let at = (address / 2) as usize;
        let pair = if at + 2 <= code.len() { (code[at], code[at + 1]) } else { (NOP, NOP) };
        if width == 32 {
            ((pair.0 as u32) << 16) | pair.1 as u32
        } else {
            pair.0 as u32
        }
    }

    fn write(&mut self, address: u32, width: u32, _value: u32, _kind: u32, cx: &mut BusContext) {
        self.log.push(Entry { op: 'w', area: address >> 25, width, clock: cx.clock, access_width: cx.access_width });
    }
}

/// A chip and a log of callbacks per access; ``idle`` is WCR's IW field of areas 0 to 3,
/// ``words`` a program at 0.
fn board(idle: [u32; 4], cache: bool, words: &[u16], options: Options) -> Sh7604<TestBoard> {
    let mut chip = Sh7604::new(TestBoard { words: words.to_vec(), log: Vec::new() }, options);
    chip.write(BCR2, 32, 0xA55A0000 | 0b11_10_11_00);
    let wcr: u32 = idle.iter().enumerate().map(|(area, field)| field << (8 + 2 * area)).sum();
    chip.write(WCR, 32, 0xA55A0000 | wcr);
    if cache {
        chip.write(CCR, 8, 0x01);
    }
    chip.bus.log.clear();
    chip
}

fn states<B: Bus>(chip: &mut Sh7604<B>, access: impl FnOnce(&mut Sh7604<B>)) -> i64 {
    let start = chip.clock;
    access(chip);
    chip.clock - start
}

fn started(chip: &Sh7604<TestBoard>) -> Vec<i64> {
    chip.bus.log.iter().map(|e| e.clock).collect()
}

/// How many states after a DMA read of area ``first`` ended ``then`` starts its cycle (the
/// DMAC's cycles have no extra state, so nothing but rule 3 separates them).
fn after_a_read(
    first: usize,
    gap: i64,
    idle: [u32; 4],
    options: Options,
    then: impl FnOnce(&mut Sh7604<TestBoard>),
) -> i64 {
    let mut chip = board(idle, false, &[], options);
    chip.dma_read(AREA[first], 32, DMA);
    let end = chip.clock;
    chip.clock += gap;
    then(&mut chip);
    chip.bus.log.last().unwrap().clock - end
}

fn dma_reads(area: usize) -> impl FnOnce(&mut Sh7604<TestBoard>) {
    move |chip: &mut Sh7604<TestBoard>| {
        chip.dma_read(AREA[area], 32, DMA);
    }
}

fn dma_writes(area: usize) -> impl FnOnce(&mut Sh7604<TestBoard>) {
    move |chip: &mut Sh7604<TestBoard>| {
        chip.write(THROUGH | AREA[area], 32, 0);
    }
}

// -- rule 1 -----------------------------------------------------------------------------------

#[test]
fn a_cache_through_read_starts_one_state_late() {
    for area in 0..4 {
        for width in [8u32, 16, 32] {
            let mut chip = board([0; 4], false, &[], Options::default());
            let cycles = if area == 2 && width == 32 { 2 } else { 1 }; // two halves on 16 bits: one extra state
            let address = THROUGH | AREA[area];
            assert_eq!(
                states(&mut chip, |c| {
                    c.read(address, width);
                }),
                1 + 2 * cycles,
                "area {area} width {width}"
            );
            assert_eq!(chip.bus.log[0].clock, 1);
        }
    }
}

#[test]
fn a_read_with_the_cache_off_and_a_fetch_do_too() {
    let mut chip = board([0; 4], false, &[], Options::default());
    assert_eq!(
        states(&mut chip, |c| {
            c.read(AREA[3], 32);
        }),
        1 + 2
    );
    assert_eq!(
        states(&mut chip, |c| {
            c.read_fetch(AREA[3]);
        }),
        1 + 2
    );
    assert_eq!(
        states(&mut chip, |c| {
            c.read_fetch(THROUGH | AREA[3]);
        }),
        1 + 2
    );
}

#[test]
fn tas_reads_through_the_cache() {
    // Figure 8.7: the read's address is on the internal bus one cycle after the cache bus.
    let mut chip = board([0; 4], true, &[], Options::default());
    chip.read(AREA[3], 32);
    chip.bus.log.clear();
    let start = chip.clock;
    chip.tas8(AREA[3]);
    assert_eq!(started(&chip), vec![start + 1, start + 1 + 2 + 1]); // the write: rule 3's one state
}

#[test]
fn the_extra_state_comes_after_a_buffered_write() {
    // FITTED (U26): one CPS-3's loops of a store and a load; the manual is silent.
    let mut chip = board([0; 4], false, &[], Options::default());
    chip.write(THROUGH | AREA[3], 32, 0); // cycles 0-2, the CPU goes on at 1
    assert_eq!(chip.clock, 1);
    chip.read(THROUGH | AREA[3], 32);
    assert_eq!(started(&chip), vec![0, 3]);
    let mut chip = board([0; 4], true, &[], Options::default());
    chip.write(THROUGH | AREA[3], 32, 0);
    chip.read(AREA[1], 32);
    assert_eq!(&started(&chip)[..2], &[0, 3]);
}

#[test]
fn an_on_chip_register_and_the_data_array_have_none() {
    // The manual names on-chip reads; not built (docs/read-cycles.md says why).
    let mut chip = board([0; 4], false, &[], Options::default());
    assert_eq!(
        states(&mut chip, |c| {
            c.read(0xFFFFFE10, 8);
        }),
        0
    );
    assert_eq!(
        states(&mut chip, |c| {
            c.read(0xC0000000, 32);
        }),
        0
    );
}

#[test]
fn a_dma_read_and_a_vector_fetch_have_none() {
    let mut chip = board([0; 4], false, &[], Options::default());
    assert_eq!(
        states(&mut chip, |c| {
            c.dma_read(AREA[3], 32, DMA);
        }),
        2
    );
    assert_eq!(
        states(&mut chip, |c| {
            c.bus_read(3, 8, VECTOR);
        }),
        2
    );
}

#[test]
fn both_timing_levels_pay_it() {
    // MOV.L @R1,R2 from the data array, so that no fetch leaves the chip.
    for timing in [Timing::Pipeline, Timing::Instruction] {
        let cost = |read_cycles: bool| -> i64 {
            let options = Options { timing, read_cycles, ..Options::default() };
            let mut chip = board([0; 4], false, &[], options);
            for at in (0..32u32).step_by(2) {
                chip.write(0xC0000000 + at, 16, if at == 4 { 0x6212 } else { NOP as u32 });
            }
            chip.r[1] = THROUGH | AREA[3];
            chip.pc = 0xC0000000;
            (0..8).map(|_| chip.step()).sum()
        };
        assert_eq!(cost(true), cost(false) + 1, "{timing:?}");
    }
}

// -- rule 2 -----------------------------------------------------------------------------------

#[test]
fn a_miss_takes_a_state_to_search_and_a_hit_none_beyond_its_own() {
    let mut chip = board([0; 4], true, &[], Options::default());
    assert_eq!(
        states(&mut chip, |c| {
            c.read(AREA[3], 32);
        }),
        1 + 4 * 2
    );
    assert_eq!(started(&chip), vec![1, 3, 5, 7]);
    assert_eq!(
        states(&mut chip, |c| {
            c.read(AREA[3] + 4, 32);
        }),
        0
    );
    assert_eq!(
        states(&mut chip, |c| {
            c.read_fetch(AREA[1]);
        }),
        1 + 4 * 2
    );
}

#[test]
fn a_miss_that_may_not_replace_searched_too() {
    for (ccr, fetch) in [(0x05u32, false), (0x03, true)] {
        // OD: data; ID: instructions (HM 8.4.5)
        let mut chip = board([0; 4], false, &[], Options::default());
        chip.write(CCR, 8, ccr);
        let s = states(&mut chip, |c| {
            if fetch {
                c.read_fetch(AREA[3]);
            } else {
                c.read(AREA[3], 32);
            }
        });
        assert_eq!(s, 1 + 2, "ccr {ccr:#04x}");
    }
}

#[test]
fn a_purge_behind_a_buffered_write_lands_before_the_fill() {
    // A CCR write waits behind a buffered write (U9), and so does the miss.
    let mut chip = board([0; 4], true, &[], Options::default());
    chip.write(THROUGH | AREA[3], 32, 0); // ends at 2
    chip.write(CCR, 8, 0x11);
    assert_eq!((chip.clock, chip.ccr_at), (1, 2));
    chip.read(AREA[1], 32);
    assert_eq!(chip.ccr_at, 0);
    assert_eq!(
        states(&mut chip, |c| {
            c.read(AREA[1], 32);
        }),
        0
    ); // still there
}

#[test]
fn a_cache_switched_off_behind_a_buffered_write_leaves_a_through_read() {
    let mut chip = board([0; 4], true, &[], Options::default());
    chip.write(THROUGH | AREA[3], 32, 0);
    chip.write(CCR, 8, 0x00);
    chip.read(AREA[1], 32);
    assert_eq!(started(&chip), vec![0, 3]);
}

// -- rule 3 -----------------------------------------------------------------------------------

#[test]
fn the_number_is_the_area_reads() {
    // HM 7.9: before a read of another CS space, or any write, the IW field of the space that
    // was read; a write one at least. 11 is reserved (as 2: U26).
    for first in 0..4usize {
        for (field, read, write) in [(0u32, 0i64, 1i64), (1, 1, 1), (2, 2, 2), (3, 2, 2)] {
            let mut idle = [0u32; 4];
            idle[first] = field;
            let other = if first != 1 { (first + 1) % 4 } else { 3 }; // area 2 is 16 bits: its log ends on a half
            assert_eq!(
                after_a_read(first, 0, idle, Options::default(), dma_reads(other)),
                read,
                "first {first} field {field}"
            );
            assert_eq!(
                after_a_read(first, 0, idle, Options::default(), dma_writes(other)),
                write,
                "first {first} field {field}"
            );
            if first != 2 {
                assert_eq!(after_a_read(first, 0, idle, Options::default(), dma_writes(first)), write);
                assert_eq!(after_a_read(first, 0, idle, Options::default(), dma_reads(first)), 0);
            }
        }
    }
}

#[test]
fn a_gap_is_subtracted() {
    let idle = [0, 2, 0, 0];
    let reads: Vec<i64> = (0..4).map(|g| after_a_read(1, g, idle, Options::default(), dma_reads(3))).collect();
    assert_eq!(reads, vec![2, 2, 2, 3]);
    let writes: Vec<i64> = (0..3).map(|g| after_a_read(1, g, [0; 4], Options::default(), dma_writes(3))).collect();
    assert_eq!(writes, vec![1, 1, 2]);
}

#[test]
fn a_cpu_reads_extra_state_is_a_gap() {
    for (field, want) in [(1u32, 1i64), (2, 2)] {
        let mut idle = [0u32; 4];
        idle[1] = field;
        let got = after_a_read(1, 0, idle, Options::default(), |chip| {
            chip.read(THROUGH | AREA[3], 32);
        });
        assert_eq!(got, want, "field {field}");
    }
}

#[test]
fn a_fill_waits_and_is_waited_for() {
    let mut chip = board([0, 2, 0, 2], true, &[], Options::default());
    chip.read(AREA[1], 32); // 1-9
    chip.read(AREA[3], 32); // two states after 9, not three
    assert_eq!(started(&chip)[4], 9 + 2);
    let end = chip.clock;
    chip.write(THROUGH | AREA[3], 32, 0);
    assert_eq!(*started(&chip).last().unwrap(), end + 2);
}

#[test]
fn none_after_a_write_and_none_inside_an_access() {
    let mut chip = board([2; 4], false, &[], Options::default());
    chip.dma_write(AREA[1], 32, 0, DMA);
    chip.dma_read(AREA[3], 32, DMA);
    chip.dma_read(AREA[3], 32, DMA);
    assert_eq!(started(&chip), vec![0, 2, 4]);
    let mut chip = board([2; 4], false, &[], Options::default());
    chip.dma_read(AREA[2], 32, DMA); // two 16-bit halves
    chip.dma_write(AREA[2], 32, 0, DMA);
    assert_eq!(started(&chip), vec![0, 2, 4 + 2, 4 + 2 + 2]);
}

#[test]
fn a_buffered_write_holds_the_idle_states_not_the_cpu() {
    let mut chip = board([0, 0, 0, 2], false, &[], Options::default());
    chip.dma_read(AREA[3], 32, DMA);
    assert_eq!(
        states(&mut chip, |c| {
            c.write(THROUGH | AREA[3], 32, 0);
        }),
        1
    );
    assert_eq!(chip.wb_end, 2 + 2 + 2);
}

#[test]
fn arbitration_takes_their_place() {
    // "an empty cycle is inserted for arbitration, so no wait is inserted" (HM 7.9): a slave
    // asks for the bus at every access (7.10); a master's board says when it gave it away.
    let idle = [2; 4];
    let slave = Options { mode: Mode::Slave, ..Options::default() };
    assert_eq!(after_a_read(1, 0, idle, slave, dma_writes(3)), 0);
    let released = after_a_read(1, 0, idle, Options::default(), |chip| {
        chip.bsc.bus_released();
        chip.dma_read(AREA[3], 32, DMA);
    });
    assert_eq!(released, 0);
}

#[test]
fn a_chip_without_idle_cycles_makes_none_from_a_state_that_owes_them() {
    for options in
        [Options { read_cycles: false, ..Options::default() }, Options { mode: Mode::Slave, ..Options::default() }]
    {
        let mut chip = board([2; 4], false, &[], Options::default());
        chip.read(THROUGH | AREA[1], 32);
        let mut other = board([2; 4], false, &[], options);
        let state = chip.capture_state();
        other.restore_state(&state).unwrap();
        let start = other.clock;
        other.dma_write(AREA[3], 32, 0, DMA);
        assert_eq!(started(&other), vec![start], "{options:?}");
    }
}

#[test]
fn a_vector_fetch_neither_waits_nor_is_waited_for() {
    let mut chip = board([2; 4], false, &[], Options::default());
    chip.dma_read(AREA[3], 32, DMA);
    chip.bus_read(3, 8, VECTOR);
    assert_eq!(started(&chip), vec![0, 2]);
    let mut chip = board([2; 4], false, &[], Options::default());
    chip.bus_read(3, 8, VECTOR);
    chip.dma_read(AREA[3], 32, DMA);
    assert_eq!(started(&chip), vec![0, 2]);
}

#[test]
fn a_16_byte_unit_from_synchronous_dram_waits_and_is_waited_for() {
    let mut chip = board([0, 2, 0, 2], false, &[], Options::default());
    chip.write(0xFFFFFFE0, 32, 0xA55A0001); // BCR1: area 3 synchronous DRAM
    chip.dma_read(AREA[1], 32, DMA);
    chip.dma_read_unit(AREA[3], DMA);
    assert_eq!(started(&chip)[1], 2 + 2);
    let end = chip.clock;
    chip.dma_write(AREA[1], 32, 0, DMA);
    assert_eq!(*started(&chip).last().unwrap(), end + 2);
}

#[test]
fn the_last_read_is_in_the_saved_state() {
    let idle = [0, 2, 0, 0];
    let mut chip = board(idle, false, &[], Options::default());
    chip.dma_read(AREA[1], 32, DMA);
    let saved = chip.capture_state();
    let mut fresh = board(idle, false, &[], Options::default());
    fresh.restore_state(&saved).unwrap();
    fresh.bus.log.clear();
    fresh.dma_read(AREA[3], 32, DMA);
    assert_eq!(started(&fresh), vec![2 + 2]);
}

#[test]
fn a_state_without_internals_owes_no_idle_states() {
    let mut chip = board([2; 4], false, &[], Options::default());
    let early = chip.capture_state_with(false);
    chip.clock = 1000;
    chip.dma_read(AREA[1], 32, DMA);
    chip.restore_state(&early).unwrap();
    assert_eq!(
        states(&mut chip, |c| {
            c.dma_read(AREA[3], 32, DMA);
        }),
        2
    );
}

// -- the option, and the width a callback can read --------------------------------------------

#[test]
fn read_cycles_false_leaves_all_three_out() {
    let options = Options { read_cycles: false, ..Options::default() };
    let mut chip = board([2; 4], true, &[], options);
    assert_eq!(
        states(&mut chip, |c| {
            c.read(THROUGH | AREA[3], 32);
        }),
        2
    );
    assert_eq!(
        states(&mut chip, |c| {
            c.read(AREA[1], 32);
        }),
        4 * 2
    );
    assert_eq!(after_a_read(1, 0, [2; 4], options, dma_writes(3)), 0);
    assert_eq!(Sh7604::new(TestBoard::default(), Options::default()).read_extra, 1);
    // the default has them
}

#[test]
fn a_callback_reads_the_width_of_the_access() {
    let mut chip = board([0; 4], false, &[], Options::default());
    for width in [32u32, 16, 8] {
        chip.read(THROUGH | AREA[2], width);
        chip.access_width = 0; // the write says its own
        chip.write(THROUGH | AREA[2], width, 0);
    }
    let got: Vec<(char, u32, u32)> = chip.bus.log.iter().map(|e| (e.op, e.width, e.access_width)).collect();
    assert_eq!(
        got,
        vec![
            ('r', 16, 32),
            ('r', 16, 32),
            ('w', 16, 32),
            ('w', 16, 32),
            ('r', 16, 16),
            ('w', 16, 16),
            ('r', 8, 8),
            ('w', 8, 8),
        ]
    ); // fmt: skip
    chip.bus.log.clear();
    chip.clock = chip.wb_end; // a CCR write waits behind a buffered one
    chip.write(CCR, 8, 0x01);
    chip.read(AREA[2], 8);
    let got: Vec<(u32, u32)> = chip.bus.log.iter().map(|e| (e.width, e.access_width)).collect();
    assert_eq!(got, vec![(16, 32); 8]); // a fill is four longwords
    chip.bus.log.clear();
    chip.write(0xFFFFFFE0, 32, 0xA55A0001);
    chip.access_width = 8;
    chip.dma_read_unit(AREA[3], DMA);
    assert!(chip.bus.log.iter().all(|e| e.access_width == 32));
}

// -- tests/test_state.py: a state built by hand drops the clocks of what was in flight --------

#[test]
fn a_state_built_by_hand_drops_the_clocks_of_what_was_in_flight() {
    // A state without ``pipeline`` and ``internal`` says nothing was in flight. Until
    // 2026-12-24 the chip kept the ends of its own last accesses, and a state from an
    // earlier clock then waited for them.
    for stale in ["buffered write", "purge behind it", "multiplier", "refresh", "bank"] {
        let mut chip = crate::bench::setup_32x(false).chip;
        let late = 1_000_000i64;
        let modules = chip.capture_state().modules;
        let early = ChipState { pc: 0x100, clock: 5000, modules, ..ChipState::default() };
        match stale {
            "buffered write" => chip.wb_end = late,
            "purge behind it" => {
                chip.ccr_at = late;
                chip.ccr_value = 0x11;
            }
            "multiplier" => chip.p_mm_end = late,
            "refresh" => {
                chip.refresh_end = late;
                chip.bsc_due = 0;
            }
            _ => {
                chip.bsc.ready[3] = [late, late];
                chip.bsc.pre_ok[3] = [late, late];
            }
        }
        chip.restore_state(&early).unwrap();
        assert_eq!(chip.ccr_at, 0);
        chip.read(0x26000000, 32);
        chip.r[1] = 0x06000000;
        for _ in 0..8 {
            // harness_speed's program; it multiplies
            chip.step();
        }
        assert!(chip.p_mm_end < late && chip.clock < 6000, "{stale}");
    }
}
