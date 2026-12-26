// SPDX-License-Identifier: MIT
//! The middle timing level, natively: sh2-python's tests/test_middle.py (5738e25).
//!
//! The judge is our own pipeline level, so what passes here is OBSERVED against it, not
//! against a chip; the hardware loops (rung 4's, one CPS-3 and one 32X) are run at this
//! level as well (rung 3m's rung4 family against the reference). The programs where the
//! two levels part are pinned with both counts: a limit that moves must be seen.
//!
//! The Python tests draw their random loops with `random.Random(seed)`; a Rust test has no
//! Python generator, so the same kinds of pieces are drawn here with a small xorshift
//! generator. Every loop is still checked against the pipeline level, and the instruction
//! level must still differ on most of them.

use crate::bus::{Bus, BusContext};
use crate::cpu::{Options, Sh7604};
use crate::instruction::Timing;

const LEVELS: [Timing; 3] = [Timing::Pipeline, Timing::Middle, Timing::Instruction];
const CODE: u32 = 0x0601_0000;
const DATA: u32 = 0x0602_0000;
const STACK: u32 = 0x0602_1000;
const VECTORS: u32 = 0x0601_8000;
const CALLED: u32 = CODE + 0x800;
const HANDLER: u32 = CODE + 0x840;
const MIRROR: u32 = 0x2000_0000;
const DT_R14: u16 = 0x4E10;
const NOP: u16 = 0x0009;
const RTS: u16 = 0x000B;
const RTE: u16 = 0x002B;

/// One bus callback's log line: the clock, 'r' or 'w', and the address.
type Entry = (i64, char, u32);

/// The test's board: memory at CODE (H'20000 bytes), the fetch and data waits, and the log.
struct MiddleBoard {
    memory: Vec<u8>,
    log: Vec<Entry>,
    fetch: i64,
    data: i64,
}

impl Bus for MiddleBoard {
    fn read(&mut self, address: u32, width: u32, _kind: u32, cx: &mut BusContext) -> u32 {
        let at = (address & 0x1FFF_FFFF) as i64 - CODE as i64;
        cx.wait += if (0..0x10000).contains(&at) { self.fetch } else { self.data };
        self.log.push((cx.clock, 'r', address));
        if (0..0x20000).contains(&at) {
            let o = at as usize;
            let n = (width >> 3) as usize;
            let mut value = 0u32;
            for byte in &self.memory[o..o + n] {
                value = (value << 8) | *byte as u32;
            }
            value
        } else {
            0
        }
    }

    fn write(&mut self, address: u32, width: u32, value: u32, _kind: u32, cx: &mut BusContext) {
        let at = (address & 0x1FFF_FFFF) as i64 - CODE as i64;
        cx.wait += self.data;
        self.log.push((cx.clock, 'w', address));
        if (0x10000..0x20000).contains(&at) || (0..0x100).contains(&at) {
            let o = at as usize;
            let n = (width >> 3) as usize;
            let bytes = value.to_be_bytes();
            self.memory[o..o + n].copy_from_slice(&bytes[4 - n..]);
        }
    }
}

/// The options of `_chip` in test_middle.py.
#[derive(Clone, Copy)]
struct BoardOpts {
    offset: u32,
    cache: bool,
    fetch: i64,
    data: i64,
    mirror: bool,
    reads: bool,
}

impl BoardOpts {
    fn new() -> BoardOpts {
        BoardOpts { offset: 0, cache: true, fetch: 0, data: 0, mirror: false, reads: true }
    }
}

fn put(chip: &mut Sh7604<MiddleBoard>, address: u32, values: &[u16]) {
    let o = (address - CODE) as usize;
    for (i, w) in values.iter().enumerate() {
        chip.bus.memory[o + 2 * i..o + 2 * i + 2].copy_from_slice(&w.to_be_bytes());
    }
}

/// `words` at CODE + ``opts.offset`` on a board that adds ``fetch`` or ``data`` states.
fn chip(words: &[u16], level: Timing, opts: BoardOpts) -> Sh7604<MiddleBoard> {
    let board = MiddleBoard { memory: vec![0; 0x20000], log: Vec::new(), fetch: opts.fetch, data: opts.data };
    let options = Options { timing: level, sdram_refresh: false, read_cycles: opts.reads, ..Options::default() };
    let mut c = Sh7604::new(board, options);
    c.bsc.cycle_states = [1; 4];
    put(&mut c, CODE + opts.offset, words);
    put(&mut c, CALLED, &[RTS, NOP]);
    put(&mut c, HANDLER, &[NOP, RTE, NOP]);
    for vector in 0..256u32 {
        put(&mut c, VECTORS + 4 * vector, &[(HANDLER >> 16) as u16, (HANDLER & 0xFFFF) as u16]);
    }
    if opts.cache {
        c.cache.write_ccr(0x11);
    }
    let through = if opts.mirror { MIRROR } else { 0 };
    let mut r = [3u32, 5, 7, 9, 11, 13, 15, 17, 0, 0, 0, 0, 0, 0, 0, 0];
    for i in 0..8u32 {
        r[8 + i as usize] = DATA + through + 0x40 * i;
    }
    r[13] = CALLED;
    r[14] = 60;
    r[15] = STACK + through;
    c.r = r;
    c.gbr = DATA + through + 0x400;
    c.vbr = VECTORS;
    c.sr = 0xF0;
    c.pc = CODE + opts.offset;
    c.pipeline_restart();
    c
}

/// The states of one turn of ``body`` closed by DT R14, BF; the mean of twelve.
fn turn(body: &[u16], level: Timing, opts: BoardOpts) -> f64 {
    let mut words = body.to_vec();
    words.push(DT_R14);
    let back = 0x8B00 | ((-(words.len() as i32 + 2)) & 0xFF) as u16;
    words.push(back);
    words.extend([NOP; 6]);
    let mut c = chip(&words, level, opts);
    let first = c.pc;
    let mut heads: Vec<i64> = Vec::new();
    let mut steps = 0;
    while heads.len() < 44 {
        if c.pc == first && c.delay_target < 0 {
            heads.push(c.clock);
        }
        c.step();
        steps += 1;
        assert!(c.clock < 40_000 && steps < 40_000, "the loop did not return to its head");
    }
    (heads[43] - heads[31]) as f64 / 12.0
}

// -- random loops ------------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }

    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }

    fn range(&mut self, a: u32, b: u32) -> u32 {
        a + self.below(b - a)
    }
}

fn rr(rng: &mut Rng, base: u16, n: Option<u32>, m: Option<u32>) -> u16 {
    let n = n.unwrap_or_else(|| rng.below(8)) as u16;
    let m = m.unwrap_or_else(|| rng.below(8)) as u16;
    base | n << 8 | m << 4
}

/// Instructions by kind, on pointers R8-R11 that nothing changes.
fn pieces(rng: &mut Rng) -> Vec<u16> {
    let pointer = rng.range(8, 12);
    let single: [u16; 22] = [
        rr(rng, 0x300C, None, None),
        rr(rng, 0x2009, None, None),
        rr(rng, 0x6003, None, None),
        0x7001 | (rng.below(8) as u16) << 8,
        NOP,
        rr(rng, 0x6002, None, Some(pointer)),
        rr(rng, 0x6001, None, Some(pointer)),
        rr(rng, 0x5000, None, Some(pointer)),
        rr(rng, 0x2002, Some(pointer), None),
        rr(rng, 0x2002, Some(pointer), None),
        0xCDFF,
        rr(rng, 0x200F, None, None),
        rr(rng, 0x200E, None, None),
        rr(rng, 0x0007, None, None),
        rr(rng, 0x300D, None, None),
        rr(rng, 0x3005, None, None),
        0x000A | (rng.below(8) as u16) << 8,
        0x001A | (rng.below(8) as u16) << 8,
        0x400A,
        0x401A,
        0x4CCF,
        0x0CCF,
    ];
    let one = |rng: &mut Rng| single[rng.below(single.len() as u32) as usize];
    let several = |rng: &mut Rng| -> Vec<u16> {
        match rng.below(16) {
            0 => vec![0x0028],
            1 => vec![0x4B1B],
            2 => vec![0x4F13, 0x7F04],
            3 => vec![0x7FFC, 0x4F17],
            4 => vec![0x4F22, 0x7F04],
            5 => vec![0x4F12, 0x7F04],
            6 => vec![0x7FFC, 0x4F26],
            7 => vec![0x7FFC, 0x4F16],
            8 => {
                let s = one(rng);
                vec![0xA000, s]
            }
            9 => {
                let s = one(rng);
                vec![0xA001, s, NOP]
            }
            10 => {
                let s = one(rng);
                vec![0x8F00, s]
            }
            11 => {
                let s = one(rng);
                vec![0x8D00, s]
            }
            12 => {
                let s = one(rng);
                vec![0x4D0B, s]
            }
            13 => vec![0x8B00, NOP],
            14 => vec![0x8900, NOP],
            _ => vec![0xC321],
        }
    };
    let a = vec![one(rng)];
    let b = vec![one(rng)];
    let c = several(rng);
    match rng.below(3) {
        0 => a,
        1 => b,
        _ => c,
    }
}

fn loops(seed: u64, count: usize) -> Vec<(Vec<u16>, u32)> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::new();
    for _ in 0..count {
        let mut body = Vec::new();
        for _ in 0..rng.range(2, 8) {
            body.extend(pieces(&mut rng));
        }
        let offset = if rng.below(2) == 0 { 0 } else { 2 };
        out.push((body, offset));
    }
    out
}

#[test]
fn loops_in_the_cache_take_the_pipelines_states() {
    // No loop differs. The instruction level is wrong in most.
    for reads in [true, false] {
        for (data, mirror) in [(0i64, false), (3, false), (3, true)] {
            let mut coarse = 0;
            for (body, offset) in loops(24, 40) {
                let opts = BoardOpts { offset, data, mirror, reads, ..BoardOpts::new() };
                let want = turn(&body, Timing::Pipeline, opts);
                assert_eq!(turn(&body, Timing::Middle, opts), want, "{body:x?}");
                if turn(&body, Timing::Instruction, opts) != want {
                    coarse += 1;
                }
            }
            assert!(coarse > 20, "reads {reads} data {data} mirror {mirror}: {coarse}");
        }
    }
}

#[test]
fn data_cycles_come_at_the_pipelines_intervals() {
    // Not the turn's length alone: each access is in its own MA slot.
    for (body, offset) in loops(25, 30) {
        let mut times = Vec::new();
        for level in [Timing::Pipeline, Timing::Middle] {
            let mut words = body.clone();
            words.push(DT_R14);
            let back = 0x8B00 | ((-(words.len() as i32 + 2)) & 0xFF) as u16;
            words.push(back);
            words.extend([NOP; 6]);
            let opts = BoardOpts { offset, mirror: true, ..BoardOpts::new() };
            let mut c = chip(&words, level, opts);
            c.r[14] = 40;
            let mut steps = 0;
            while c.r[14] > 20 {
                c.step();
                steps += 1;
                assert!(steps < 10_000, "the loop did not count down");
            }
            c.bus.log.clear();
            steps = 0;
            while c.r[14] > 5 {
                c.step();
                steps += 1;
                assert!(steps < 10_000, "the loop did not count down");
            }
            let cycles: Vec<Entry> = c.bus.log.iter().copied().filter(|e| e.2 != 0).take(60).collect();
            let gaps: Vec<(i64, char, u32)> =
                cycles.windows(2).map(|w| (w[1].0 - w[0].0, w[1].1, w[1].2)).take(40).collect();
            times.push(gaps);
        }
        assert_eq!(times[0], times[1], "{body:x?}");
    }
}

// -- where the levels part (docs/middle-level.md) ----------------------------------------------

fn no_cache(offset: u32) -> BoardOpts {
    BoardOpts { offset, cache: false, fetch: 3, data: 3, reads: false, ..BoardOpts::new() }
}

fn one_state(offset: u32) -> BoardOpts {
    BoardOpts { offset, cache: false, reads: false, ..BoardOpts::new() }
}

#[test]
fn known_differences() {
    let cases: [(&[u16], BoardOpts, [f64; 3]); 3] = [
        (&[0x4B1B, 0x4B1B], no_cache(0), [34.0, 29.0, 27.0]),
        (&[0x4F12, 0x7F04, 0x4F22, 0x7F04], one_state(2), [10.0, 12.0, 9.0]),
        (&[0x0028, 0x8B00, NOP], no_cache(2), [24.0, 18.0, 17.0]),
    ];
    for (body, opts, states) in cases {
        let got = LEVELS.map(|level| turn(body, level, opts));
        assert_eq!(got, states, "{body:x?}");
    }
}

#[test]
fn a_line_past_a_taken_branch_is_filled_by_the_pipeline_alone() {
    // BT taken at a line's last word (PM 7.7.5): the next line's fetch is dropped.
    for level in LEVELS {
        let mut words = vec![NOP; 6];
        words.push(0x0018);
        words.push(0x8900 | ((0x100 - 0x0E - 4) / 2) as u16);
        let mut c = chip(&words, level, BoardOpts::new());
        put(&mut c, CODE + 0x100, &[NOP; 8]);
        for _ in 0..12 {
            c.step();
        }
        let lines: Vec<u32> = c.bus.log.iter().filter(|e| e.1 == 'r').map(|e| e.2 & !15).collect();
        assert_eq!(lines.contains(&(CODE + 0x10)), level == Timing::Pipeline, "{level:?}");
    }
}

#[test]
fn a_store_over_the_next_words_is_seen_at_once() {
    for ahead in [2u32, 3] {
        let mut ran = Vec::new();
        for level in LEVELS {
            let mut words = vec![0x2811];
            words.extend([NOP; 8]);
            let mut c = chip(&words, level, BoardOpts::new()); // MOV.W R1,@R8: ADD #1,R0 over a NOP
            c.r[1] = 0x7001;
            c.r[8] = CODE + 2 * ahead;
            for _ in 0..8 {
                c.step();
            }
            ran.push(c.r[0]);
        }
        assert_eq!(ran, vec![3, 4, 4], "ahead {ahead}");
    }
}

#[test]
fn an_interrupts_pushes_come_early() {
    // From the PC push to the first store of the handler: PM figure 7.95 gives 7.
    for (level, states) in [(Timing::Pipeline, 7), (Timing::Middle, 9), (Timing::Instruction, 8)] {
        let opts = BoardOpts { mirror: true, reads: false, ..BoardOpts::new() };
        let mut c = chip(&[0xAFFE, NOP], level, opts);
        put(&mut c, HANDLER, &[0x2802, NOP, RTE, NOP]);
        c.sr = 0;
        c.irl = 8;
        for _ in 0..40 {
            // the handler and the vector are in the cache
            c.step();
        }
        c.irl = 0;
        for _ in 0..40 {
            c.step();
        }
        c.bus.log.clear();
        c.irl = 8;
        for _ in 0..1000 {
            if c.bus.log.len() >= 3 {
                break;
            }
            c.step();
        }
        assert!(c.bus.log.len() >= 3, "{level:?}: the handler's stores");
        assert!(c.bus.log[..3].iter().all(|e| e.1 == 'w'), "{level:?}");
        assert_eq!(c.bus.log[2].0 - c.bus.log[1].0, states, "{level:?}");
    }
}

// -- the carried values ------------------------------------------------------------------------

const LOAD: u16 = 0x6082; // MOV.L @R8,R0
const USE: u16 = 0x7001; // ADD #1,R0

/// A chip at the ADD that uses the register the load before it brings.
fn before_the_use(level: Timing) -> Sh7604<MiddleBoard> {
    let opts = BoardOpts { offset: 2, ..BoardOpts::new() };
    let mut c = chip(&[NOP, LOAD, USE, NOP, USE, NOP], level, opts);
    put(&mut c, CODE, &[NOP]);
    let warm = c.r;
    for _ in 0..6 {
        c.step();
    }
    c.r = warm;
    c.pc = CODE + 2;
    c.pipeline_restart();
    c.step();
    c.step();
    c
}

#[test]
fn a_saved_state_holds_the_carried_values_and_names_its_level() {
    let mut c = before_the_use(Timing::Middle);
    let saved = c.capture_state();
    assert_eq!(saved.timing, "middle");
    // The multiplier's end, the loaded register, the last MA in the next EX's slot.
    assert_eq!(&saved.pipeline[6..9], &[0, 1, 1]);
    let mut fresh = before_the_use(Timing::Middle);
    fresh.step();
    fresh.restore_state(&saved).unwrap();
    let got = fresh.step();
    let want = c.step();
    assert_eq!(got, 2);
    assert_eq!(want, 2);
    let mut dropped = saved.clone();
    dropped.pipeline[8] = 0;
    fresh.restore_state(&dropped).unwrap();
    assert_eq!(fresh.step(), 1); // so two turns of a loop are the same only with them equal
}

#[test]
fn a_moved_pc_and_a_bare_state_carry_nothing() {
    let mut c = before_the_use(Timing::Middle);
    let saved = c.capture_state();
    c.pc = CODE + 10; // the host's: another ADD on the register, in the same line
    assert_eq!(c.step(), 1);
    c.restore_state(&saved).unwrap();
    let mut bare = saved.clone();
    bare.pc = CODE + 8;
    bare.pipeline = Vec::new();
    bare.timing = String::new();
    c.restore_state(&bare).unwrap(); // at a new longword, which would split a carried MA's slot
    assert_eq!(c.step(), 1);
}

#[test]
fn a_pc_moved_before_the_capture_is_moved_in_the_state() {
    // Every level: nothing fetched for the old stream may run at the new address.
    for level in LEVELS {
        let mut c = before_the_use(level);
        let mut fresh = before_the_use(level);
        c.pc = CODE + 8; // ADD #1,R0: the load's result, and another longword
        fresh.restore_state(&c.capture_state()).unwrap();
        fresh.bsc.cycle_states = c.bsc.cycle_states; // the test's own, not a register's
        assert_eq!(fresh.capture_state(), c.capture_state(), "{level:?}");
        let mut turns = Vec::new();
        for chip in [&mut c, &mut fresh] {
            let mut run = Vec::new();
            for _ in 0..6 {
                let states = chip.step();
                run.push((states, chip.clock, chip.pc, chip.r[0]));
            }
            turns.push(run);
        }
        assert_eq!(turns[0], turns[1], "{level:?}");
    }
}

#[test]
fn an_exception_leaves_the_handler_nothing_carried() {
    let mut states = Vec::new();
    for after_the_load in [true, false] {
        let mut c = before_the_use(Timing::Middle);
        if !after_the_load {
            c.step();
        }
        c.read_fetch(HANDLER); // its line is in the cache
        c.sr = 0;
        c.irl = 8;
        c.step();
        assert_eq!(c.pc, HANDLER);
        states.push(c.step());
    }
    assert_eq!(states, vec![1, 1]);
}

#[test]
fn a_state_goes_back_only_to_its_own_level() {
    for level in LEVELS {
        for other in LEVELS {
            let saved = before_the_use(level).capture_state();
            let mut c = before_the_use(other);
            let before = c.capture_state();
            if level == other {
                c.restore_state(&saved).unwrap();
                continue;
            }
            let err = c.restore_state(&saved).unwrap_err();
            assert_eq!(err, format!("a state of the \"{}\" level, this chip runs \"{}\"", level.name(), other.name()));
            assert_eq!(c.capture_state(), before);
            let mut bare = saved.clone();
            bare.pipeline = Vec::new(); // nothing in flight: welcome
            c.restore_state(&bare).unwrap();
        }
    }
}
