// SPDX-License-Identifier: MIT
//! The FRT's input capture on FTI (request S1), natively: the reference's
//! tests/test_frt_capture.py cases that need more than the lockstep's operations (a
//! layout-1 save state, the two-chip repro). Every other case of that file is a lockstep
//! scenario (`scripts/make_scenarios.py`, `s1-*`, run by rungs 4 and 3i).

use sh2::harness::{Harness, Memory, AREA_SIZE};
use sh2::{Bus, BusContext, ChipState, Options, Pins, Sh7604};

const TIER: u32 = 0xFFFFFE10;
const FTCSR: u32 = 0xFFFFFE11;
const FICR_H: u32 = 0xFFFFFE18;
const FICR_L: u32 = 0xFFFFFE19;
const IPRB: u32 = 0xFFFFFE60;
const VCRC: u32 = 0xFFFFFE66;
const ICF: u32 = 0x80;
const PROGRAM: u32 = 0x06000100;
const STACK: u32 = 0x06008000;

struct Nothing;
impl Bus for Nothing {
    fn read(&mut self, _address: u32, _width: u32, _kind: u32, _cx: &mut BusContext) -> u32 {
        0
    }
    fn write(&mut self, _address: u32, _width: u32, _value: u32, _kind: u32, _cx: &mut BusContext) {}
}

fn bare() -> Sh7604<Nothing> {
    Sh7604::new(Nothing, Options::default())
}

fn words(ws: &[u16]) -> Vec<u8> {
    ws.iter().flat_map(|w| w.to_be_bytes()).collect()
}

/// tests/conftest.py ``make``: reset vectors at ``words`` loaded at PROGRAM, then reset.
fn make(ws: &[u16], data: &[(u32, Vec<u8>)]) -> Harness {
    let image: Vec<u8> = [PROGRAM.to_be_bytes(), STACK.to_be_bytes()].concat();
    let mut harness = Harness::new(&image, 0, Vec::new(), Options::default());
    harness.load(PROGRAM, &words(ws));
    for (address, blob) in data {
        harness.load(*address, blob);
    }
    harness.chip.reset(true);
    harness
}

fn icr<B: Bus>(chip: &mut Sh7604<B>) -> u32 {
    (chip.read(FICR_H, 8) << 8) | chip.read(FICR_L, 8)
}

#[test]
fn the_undriven_pin_keeps_the_frt_as_it_was() {
    let chip = bare();
    assert_eq!(chip.frt.internal(), vec![chip.frt.clock, 0, 0]);
    assert_eq!(chip.frt.next_event(), 0x10000 * 8); // the overflow, as before S1
}

#[test]
fn a_layout_1_state_loads_with_the_pin_at_0_and_nothing_due() {
    let mut chip = bare();
    chip.set_fti(1, Some(0));
    chip.set_fti(0, Some(30)); // due at 36
    chip.clock = 32;
    let state = chip.capture_state();
    let frt = &state.internal.iter().find(|(name, _)| *name == "frt").unwrap().1;
    assert_eq!(frt[2..], [0, 36]);
    let mut old = bare();
    old.set_fti(1, None);
    let layout1 = ChipState { internal: vec![("frt", vec![32, 0])], clock: 32, ..ChipState::default() };
    old.restore_state(&layout1);
    assert!(old.frt.captures.is_empty());
    assert_eq!(old.fti(), 0);
}

#[test]
fn a_pin_changed_inside_a_callback_is_an_edge_at_the_chips_clock() {
    // The reference's property setter (``chip.fti = level``): here ``pins.fti``.
    let mut chip = bare();
    chip.clock = 40;
    let mut pins = chip.pins();
    pins.fti = 1;
    chip.set_pins(pins);
    pins.fti = 0;
    chip.set_pins(pins); // a fall at 40: captured at 48
    assert_eq!(chip.fti(), 0);
    assert_eq!(chip.frt.captures, vec![48]);
}

/// The master's board: a 16-bit write to SINIT (H'01000000-H'017FFFFF) is recorded with
/// the master's clock; everything else is the harness's memory.
struct MasterBoard {
    memory: Memory,
    edges: Vec<i64>,
}

impl Bus for MasterBoard {
    fn read(&mut self, address: u32, width: u32, kind: u32, cx: &mut BusContext) -> u32 {
        self.memory.read(address, width, kind, cx)
    }
    fn write(&mut self, address: u32, width: u32, value: u32, kind: u32, cx: &mut BusContext) {
        if (0x01000000..0x01800000).contains(&(address & 0x1FFFFFFF)) && width == 16 {
            self.edges.push(cx.clock);
        } else {
            self.memory.write(address, width, value, kind, cx);
        }
    }
    fn on_ftoa(&mut self, _level: u32, _clock: i64, _pins: &mut Pins) {}
}

#[test]
fn s1_repro_a_sinit_write_takes_the_slaves_ici() {
    // The reference's test_s1_repro: the master's write pulses the slave's FTI low for six
    // states at the master's clock (both chips count φ from the same start). Rust's board
    // cannot reach the other chip from inside a callback: it records the edge and drives
    // the slave's pin with that clock afterwards (the reference's "edge given at a clock
    // the FRT has already counted past" path when the slave has run ahead).
    let (handler, table) = (0x06002000u32, 0x06004000u32);
    let mut slave = make(&[0xE000, 0x400E, 0xAFFE, 0x0009], &[(handler, words(&[0xAFFE, 0x0009]))]);
    slave.chip.vbr = table;
    slave.load(table + 0x41 * 4, &handler.to_be_bytes());
    slave.chip.set_fti(1, Some(0)); // the pin idles high (a low pulse: the falling edge captures)
    slave.chip.write(IPRB, 8, 0x07);
    slave.chip.write(VCRC, 8, 0x41);
    slave.chip.write(TIER, 8, 0x80);

    let mut low = vec![0u8; AREA_SIZE];
    low[..8].copy_from_slice(&[PROGRAM.to_be_bytes(), STACK.to_be_bytes()].concat());
    let mut high = vec![0u8; AREA_SIZE];
    let program = words(&[0x2101, 0xAFFE, 0x0009]); // MOV.W R0,@R1; BRA $; NOP
    let at = (PROGRAM & 0x3FFFFF) as usize;
    high[at..at + program.len()].copy_from_slice(&program);
    let memory = Memory { low, high, wait_states: 0, ftoa_log: Vec::new() };
    let mut master = Sh7604::new(MasterBoard { memory, edges: Vec::new() }, Options::default());
    master.reset(true);
    master.r[0] = 0x1234;
    master.r[1] = 0x21000000;
    for _ in 0..4 {
        master.step();
    }
    let edges = master.bus.edges.clone();
    assert_eq!(edges.len(), 1);
    for &t in &edges {
        slave.chip.set_fti(0, Some(t));
        slave.chip.set_fti(1, Some(t + 6));
    }
    let due = (edges[0] / 4 + 2) * 4;
    while slave.chip.clock < due + 40 {
        slave.chip.step();
    }
    assert_ne!(slave.chip.read(FTCSR, 8) & ICF, 0);
    assert_eq!(icr(&mut slave.chip) as i64, due / 8); // FRC at the capture (φ/8 from state 0)
    assert!((handler..=handler + 4).contains(&slave.chip.pc)); // ICI taken through VCRC.FICV
}
