// SPDX-License-Identifier: MIT
//! Rung 0, natively: the decode table's counts and the reference's numbers that need no
//! reference to check (sh2-python docs/validation.md, "Rung 0" and "Speed"; the lockstep
//! of every table entry is scripts/rung0.sh).

use sh2::bench;
use sh2::cpu::{tables, Mode};
use sh2::decode::{decode_index, FORMS};
use sh2::divu::early_state;
use sh2::harness::Harness;
use sh2::{Bus, BusContext, Options, Pins, Sh7604, Timing};

/// sh2-python's `bare()`: a chip with the minimal harness, reset.
fn bare(mode: Mode) -> Harness {
    let mut image = vec![0u8; 0x200];
    image[..8].copy_from_slice(&[0, 0, 1, 0, 0x06, 0, 0x80, 0]);
    image[0x100..0x104].copy_from_slice(&[0xAF, 0xFE, 0x00, 0x09]); // BRA $; NOP
    let mut h = Harness::new(&image, 0, Vec::new(), Options { mode, ..Options::default() });
    h.chip.reset(true);
    h
}

#[test]
fn the_decode_table_defines_the_references_counts() {
    // "142 forms ... 53,752 encodings are defined, 11,784 undefined, none twice."
    assert_eq!(FORMS.len(), 142);
    let index = decode_index();
    let defined = index.iter().filter(|e| e.is_some()).count();
    assert_eq!(defined, 53_752);
    assert_eq!(index.len() - defined, 11_784);
}

#[test]
fn every_form_has_its_own_handler_and_a_pipeline_class() {
    let mut names: Vec<&str> = FORMS.iter().map(|f| f.handler).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), FORMS.len());
    let t = tables();
    for (op, entry) in t.index.iter().enumerate() {
        if let Some(n) = entry {
            assert_eq!(t.plan[op].name, FORMS[*n as usize].pipeline);
        } else {
            assert_eq!(t.plan[op].name, "illegal");
            assert_eq!(t.slot_illegal[op], 1);
        }
    }
}

#[test]
fn the_speed_loop_runs_at_the_references_states() {
    // sh2-python at f6669f2, 200,000 steps of benchmarks/harness_speed.py: 490,014 states
    // with the cache off and 266,596 with it on. Before the read cycles (f3283c3, C22)
    // they were 378,287 and 266,590 (the reset's two area-0 vector reads at 3 waits
    // instead of 6); the cache-on run moved by 6 states, the first fills' search states.
    let mut off = bench::setup(false);
    assert_eq!(bench::run(&mut off, 200_000), 490_014);
    assert_eq!(off.chip.r[0], 0x34);
    let mut on = bench::setup(true);
    assert_eq!(bench::run(&mut on, 200_000), 266_596);
}

#[test]
fn a_state_round_trip_resumes_exactly() {
    let mut a = bench::setup(true);
    bench::run(&mut a, 1_003);
    let saved = a.chip.capture_state();
    let first: Vec<i64> = (0..500).map(|_| a.chip.step()).collect();
    a.chip.restore_state(&saved).unwrap();
    let again: Vec<i64> = (0..500).map(|_| a.chip.step()).collect();
    assert_eq!(first, again);
}

#[test]
fn a_state_loaded_into_a_fresh_chip_continues_exactly() {
    // The reference's tests/test_state.py (sh2-python 8824075): sh2-rust's request R1 took
    // 267 states over 200 cached steps continuously and 295 after a fresh-chip restore.
    for (cache, bus32x) in [(false, false), (true, false), (false, true), (true, true)] {
        let setup = if bus32x { bench::setup_32x } else { bench::setup };
        let mut a = setup(cache);
        bench::run(&mut a, 1_000);
        let saved = a.chip.capture_state();
        let mut b = setup(cache);
        b.chip.bus.low.copy_from_slice(&a.chip.bus.low);
        b.chip.bus.high.copy_from_slice(&a.chip.bus.high);
        b.chip.restore_state(&saved).unwrap();
        let states = |h: &mut Harness| -> Vec<i64> {
            (0..400)
                .map(|_| {
                    if h.chip.pc == 0x100 + 2 * 13 {
                        h.chip.pc = 0x100;
                    }
                    h.chip.step()
                })
                .collect()
        };
        let (first, again) = (states(&mut a), states(&mut b));
        assert_eq!(first, again);
        if cache && !bus32x {
            assert_eq!(first[..200].iter().sum::<i64>(), 267);
        }
        assert_eq!(a.chip.capture_state(), b.chip.capture_state());
        assert_eq!(a.chip.bus.high, b.chip.bus.high);
    }
}

#[test]
fn a_refresh_request_due_at_the_step_boundary_is_in_the_state() {
    // sh2-python bd8fad8: a refresh request that fell due by the end of a step
    // (refresh_at <= clock) is made at the next step's start; the registers alone give
    // the next match after it, so the state must carry refresh_at (saturn-rust's Virtua
    // Fighter 2 round trip at frame 3,900, the master's request falling at the frame's
    // last step end).
    for cache in [false, true] {
        let mut original = bench::setup_32x(cache);
        if !cache {
            // The loop is periodic: at 89 counts none of its steps ends on a request (one did
            // until the reads had their extra state, 2026-12-24); at 91 one does.
            original.chip.write(0xFFFFFFF8, 32, 0xA55A005B);
        }
        let mut due = false;
        for _ in 0..20_000 {
            if original.chip.pc == 0x11A {
                original.chip.pc = 0x100;
            }
            original.chip.step();
            if original.chip.bsc.refresh_at <= original.chip.clock {
                due = true;
                break;
            }
        }
        assert!(due && original.chip.bsc.refresh_at <= original.chip.clock);
        let saved = original.chip.capture_state();
        let mut fresh = bench::setup_32x(cache);
        fresh.chip.bus.low.copy_from_slice(&original.chip.bus.low);
        fresh.chip.bus.high.copy_from_slice(&original.chip.bus.high);
        fresh.chip.restore_state(&saved).unwrap();
        assert_eq!(fresh.chip.bsc.refresh_at, original.chip.bsc.refresh_at);
        assert_eq!(fresh.chip.capture_state(), original.chip.capture_state());
        let run = |h: &mut Harness| -> (Vec<i64>, Vec<u32>, Vec<u32>) {
            let mut states = Vec::new();
            for _ in 0..400 {
                if h.chip.pc == 0x11A {
                    h.chip.pc = 0x100;
                }
                states.push(h.chip.step());
            }
            (states, h.chip.r.to_vec(), vec![h.chip.pc, h.chip.sr])
        };
        let (a_states, a_r, a_misc) = run(&mut original);
        let (b_states, b_r, b_misc) = run(&mut fresh);
        assert_eq!(b_states, a_states);
        assert_eq!(b_r, a_r);
        assert_eq!(b_misc, a_misc);
        assert_eq!(fresh.chip.capture_state(), original.chip.capture_state());
    }
}

#[test]
fn the_per_step_capture_is_the_save_state_without_internal() {
    // The reference's tests/test_state.py (sh2-python 9817fc8): capture_state(internal=False).
    let mut h = bench::setup_32x(true);
    bench::run(&mut h, 1_000);
    let full = h.chip.capture_state();
    let light = h.chip.capture_state_with(false);
    let has = |name: &str| full.internal.iter().any(|(n, v)| *n == name && !v.is_empty());
    assert!(light.internal.is_empty() && has("cache") && has("bsc"));
    let mut without = full.clone();
    without.internal.clear();
    assert_eq!(light, without);
}

#[test]
fn a_wtcsr_write_with_tme_off_clears_ovf() {
    // sh2-python 5eca310 (U16; Saturn decision 7-31): A582h (TME off, OVF written as 1,
    // WTCSR not read) clears OVF and ITI; A5A2h keeps them (OBSERVED on Ymir and
    // Mednafen, saturn-python's validation/wdt_iti.py).
    let mut image = vec![0u8; 0x200];
    image[..8].copy_from_slice(&[0, 0, 1, 0, 0x06, 0, 0x80, 0]);
    image[0x100..0x104].copy_from_slice(&[0xAF, 0xFE, 0x00, 0x09]); // BRA $; NOP
    for (stop, ovf) in [(0xA582u32, false), (0xA5A2, true), (0xA502, false)] {
        let mut h = Harness::new(&image, 0, Vec::new(), Options::default());
        h.chip.reset(true);
        h.chip.write(0xFFFFFEE3, 8, 0x30); // IPRA.WDTIP = 3
        h.chip.write(0xFFFFFEE4, 8, 0x44); // VCRWDT.WITV
        h.chip.write(0xFFFFFE80, 16, 0xA522); // interval mode, TME, phi/128
        h.chip.write(0xFFFFFE80, 16, 0x5AFF);
        h.chip.clock += 128;
        h.chip.step(); // services the events due at 128
        assert!(h.chip.read(0xFFFFFE80, 8) & 0x80 != 0);
        h.chip.write(0xFFFFFE80, 16, stop);
        assert_eq!(h.chip.read(0xFFFFFE80, 8) & 0x80 != 0, ovf);
        assert_eq!(h.chip.onchip_request().0 != 0, ovf);
    }
}

/// (DVDNTH, DVDNTL, DVSR) -> (DVDNTH, DVDNTL with OVFIE = 1) after the overflow: the
/// values Ymir 0.4.1 and Mednafen 1.32.1 agree on (saturn-python validation/divu_access.py,
/// page `overflow`, 2026-12-19; OBSERVED, U12). The 2^31 / -1 case is not here: the
/// detectors do not overflow it, HM 10.3.3 does (a recorded split).
type DivuCase = ((u32, u32, u32), (u32, u32));
const OVERFLOW_EARLY_STATES: [DivuCase; 11] = [
    ((0x00000001, 0x00000000, 0x00000001), (0xFFFFFFFE, 0x00000004)),
    ((0x00000000, 0x80000000, 0x00000001), (0xFFFFFFFE, 0x00000002)),
    ((0x00000000, 0x00000005, 0x00000000), (0x00000000, 0x0000002F)),
    ((0xFFFFFFFF, 0xFFFFFFFB, 0x00000000), (0xFFFFFFFF, 0xFFFFFFD8)),
    ((0x12345678, 0x9ABCDEF0, 0x00000010), (0x91A2B2E4, 0xD5E6F787)),
    ((0x7FFFFFFF, 0xFFFFFFFF, 0x00000002), (0xFFFFFFEB, 0xFFFFFFFC)),
    ((0x80000000, 0x00000000, 0x00000003), (0x0000001E, 0x00000003)),
    ((0x00000010, 0x00000000, 0xFFFFFFF0), (0xFFFFFFE0, 0x00000003)),
    ((0xFFFFFFF0, 0x00000000, 0x00000010), (0xFFFFFFE0, 0x00000004)),
    ((0x0000000F, 0xFFFFFFFF, 0x0000000F), (0xFFFFFFE9, 0xFFFFFFFC)),
    ((0x00000000, 0x00000000, 0x00000000), (0x00000000, 0x00000007)),
];

#[test]
fn the_early_state_is_what_the_detectors_agree_on() {
    // U12 (OBSERVED, provisional; Saturn decision 7-37): three non-restoring steps. The
    // rule before (the PM 6.19 example-4 routine) gives DVDNTH 1 for the first case,
    // where YabauseUT's "DIV operations" reads FFFFFFFE.
    for (case, expected) in OVERFLOW_EARLY_STATES {
        assert_eq!(early_state(case.0, case.1, case.2, 3), expected, "{case:?}");
        let (high, low, divisor) = case;
        let mut h = bare(Mode::Master);
        for (address, value) in [(0xFFFFFF08u32, 2u32), (0xFFFFFF00, divisor), (0xFFFFFF10, high), (0xFFFFFF14, low)] {
            h.chip.write(address, 32, value);
        }
        let got = (h.chip.read(0xFFFFFF10, 32), h.chip.read(0xFFFFFF14, 32));
        assert_eq!(got, expected, "{case:?}");
    }
}

#[test]
fn the_divu_words_and_mirrors() {
    // U14 (OBSERVED, 2026-12-19): H'FFFFFF20-3F repeat H'FFFFFF00-1F; H'18 and H'1C are
    // words of their own that each division's end writes (remainder, quotient) and a
    // write stores without starting a division. A word access returns the matching half
    // of the longword (a recorded choice; the detectors differ, U14).
    let mut h = bare(Mode::Master);
    h.chip.write(0xFFFFFF08, 32, 0); // DVCR: no OVFIE
    h.chip.write(0xFFFFFF00, 32, 1); // DVSR
    h.chip.write(0xFFFFFF04, 32, 0x12345678); // DVDNT starts the 32/32 division
    assert_eq!(h.chip.read(0xFFFFFF1C, 32), 0x12345678);
    assert_eq!(h.chip.read(0xFFFFFF34, 32), 0x12345678);
    assert_eq!(h.chip.read(0xFFFFFF16, 16), 0x5678);
    assert_eq!(h.chip.read(0xFFFFFF14, 16), 0x1234);
    h.chip.write(0xFFFFFF1C, 32, 0x01020304);
    assert_eq!(h.chip.read(0xFFFFFF1C, 32), 0x01020304);
    assert_eq!(h.chip.read(0xFFFFFF14, 32), 0x12345678);
    assert_eq!(h.chip.read(0xFFFFFF08, 32) & 1, 0); // no division started
    h.chip.write(0xFFFFFF20, 32, 0x10); // DVSR through the repeat
    assert_eq!(h.chip.read(0xFFFFFF00, 32), 0x10);
}

#[test]
fn board_wait_states_lengthen_the_cycle() {
    let mut image = vec![0u8; 0x200];
    image[..8].copy_from_slice(&[0, 0, 1, 0, 0x06, 0, 0x80, 0]);
    image[0x100..0x104].copy_from_slice(&[0xAF, 0xFE, 0x00, 0x09]);
    let mut h = Harness::new(&image, 5, Vec::new(), Options::default());
    h.chip.reset(true);
    let start = h.chip.clock;
    h.chip.read(0x20000000, 32);
    // Reset WCR: area 0 long wait = 3 (BCR1.A0LW = 00, C22); 2 + 3 + 5 states, all of
    // them the access's (the MA or IF that makes it lasts its cycles, PM 7.2.3), after
    // the read's extra state (HM 7.11.2; sh2-python tests/test_modules.py).
    assert_eq!(h.chip.clock - start, 1 + 2 + 3 + 5);
}

#[test]
fn area0_long_wait_resets_to_three_waits() {
    // C22 (provisional): BCR1.A0LW resets to 00, 3 waits (HM 7.2.1's A0LW table and the
    // appendix mark 00 as the initial value; the bit diagram's H'03F0 says 11, 6 waits).
    // Saturn decision 7-36: the slave's start from the boot ROM at reset waits. Fails on
    // the rule before (H'03F0).
    for mode in [Mode::Master, Mode::Slave] {
        let mut h = bare(mode);
        assert_eq!(h.chip.read(0xFFFFFFE0, 32) & 0x7FFF, 0x03C0);
        assert_eq!(h.chip.bsc.cycle_states[0], 2 + 3);
        assert_eq!(h.chip.bsc.cycle_states[1], 2 + 6); // A1LW keeps 11 (HM 7.2.1 agrees)
    }
}

#[test]
fn the_harness_stops_on_a_branch_to_itself() {
    let mut image = vec![0u8; 0x200];
    image[..8].copy_from_slice(&[0, 0, 1, 0, 0x06, 0, 0x80, 0]);
    image[0x100..0x106].copy_from_slice(&[0xE0, 0x2A, 0xAF, 0xFE, 0x00, 0x09]); // MOV #42,R0; BRA $; NOP
    let mut harness = Harness::new(&image, 0, Vec::new(), Options::default());
    harness.chip.reset(true);
    let result = harness.run(10_000, None);
    assert_eq!(result.reason, "branch-to-self");
    assert_eq!(result.r0, 42);
}

/// tests/test_state.py `_dma_chip`: a bus that logs every write and answers the DMA
/// address error's vector (vector 10 at VBR = 0).
struct DmaBus {
    log: Vec<(u32, u32, u32, u32)>, // address, width, value, kind
}

impl Bus for DmaBus {
    fn read(&mut self, address: u32, _width: u32, _kind: u32, _cx: &mut BusContext) -> u32 {
        if address == 0x28 {
            0x06000400
        } else {
            0
        }
    }
    fn write(&mut self, address: u32, width: u32, value: u32, kind: u32, _cx: &mut BusContext) {
        self.log.push((address, width, value, kind));
    }
}

fn dma_chip(sar: u32, dar: u32, tcr: u32, chcr: u32) -> Sh7604<DmaBus> {
    let mut chip = Sh7604::new(DmaBus { log: Vec::new() }, Options::default());
    chip.pc = 0x06000000;
    chip.r[15] = 0x06008000;
    chip.write(0xFFFFFF80, 32, sar); // SAR0
    chip.write(0xFFFFFF84, 32, dar); // DAR0
    chip.write(0xFFFFFF88, 32, tcr); // TCR0
    chip.write(0xFFFFFF8C, 32, chcr); // CHCR0
    chip.write(0xFFFFFFB0, 32, 1); // DMAOR: DME
    chip
}

#[test]
fn a_16_byte_count_not_a_multiple_of_4_ends_inside_the_unit() {
    // U25 (Saturn decision 7-42, provisional): each long word of a 16-byte unit takes 1
    // off TCR and the transfer ends at 0, the rest of the unit unwritten (HM figure 9.2;
    // Mednafen 1.32.1, with Ymir 0.4.3 writing the whole unit: a split). SAR steps 16 a
    // unit read, DAR 4 a long word written. Fails on the rule before (4 a unit, tested at
    // the unit's end: a count of 1, 6 or 49Eh steps over 0 and runs on).
    for (tcr, units, written) in [(4u32, 1u32, 4u32), (8, 2, 8), (1, 1, 1), (6, 2, 6), (0x49E, 296, 0x49E)] {
        let mut chip = dma_chip(0x06010000, 0x06020000, tcr, 0x5E11); // burst, 16-byte, +/+
        chip.step();
        let channel = &chip.dmac.channels[0];
        assert!(channel.tcr == 0 && channel.chcr & 2 != 0);
        assert_eq!(channel.sar, 0x06010000 + 16 * units);
        assert_eq!(channel.dar, 0x06020000 + 4 * written);
        let got: Vec<u32> = chip.bus.log.iter().map(|e| e.0).filter(|&a| a >= 0x06020000).collect();
        let expected: Vec<u32> = (0..written).map(|i| 0x06020000 + 4 * i).collect();
        assert_eq!(got, expected);
    }
}

/// tests/conftest.py `make`: reset vectors at `words` loaded at 0x06000000, then reset.
fn make_words(words: &[u16]) -> Harness {
    let image: Vec<u8> = [0x06000000u32.to_be_bytes(), 0x06008000u32.to_be_bytes()].concat();
    let mut h = Harness::new(&image, 0, Vec::new(), Options::default());
    let code: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
    h.load(0x06000000, &code);
    h.chip.reset(true);
    h
}

const STANDBY_TIER: u32 = 0xFFFFFE10;
const STANDBY_FTCSR: u32 = 0xFFFFFE11;
const STANDBY_TCR: u32 = 0xFFFFFE16;
const STANDBY_TOCR: u32 = 0xFFFFFE17;
const STANDBY_SBYCR: u32 = 0xFFFFFE91;
const STANDBY_IPRB: u32 = 0xFFFFFE60;
const STANDBY_VCRC: u32 = 0xFFFFFE66;
const STANDBY_SAR0: u32 = 0xFFFFFF80;
const STANDBY_CHCR0: u32 = 0xFFFFFF8C;
const STANDBY_DRCR0: u32 = 0xFFFFFE71;
const STANDBY_DMAOR: u32 = 0xFFFFFFB0;
const STANDBY_WTCSR: u32 = 0xFFFFFE80;
const STANDBY_SMR: u32 = 0xFFFFFE00;
const STANDBY_BRR: u32 = 0xFFFFFE01;

/// tests/test_standby.py `_prepared`: SLEEP, NOP, NOP with the modules set up and the
/// FRT's ICF set from an FTI fall, then SLEEP with SBYCR = `sby`.
fn standby_prepared(sby: u32) -> Harness {
    let mut h = make_words(&[0x001B, 0x0009, 0x0009]);
    let chip = &mut h.chip;
    chip.sr = 0xF0; // every interrupt but NMI masked
    chip.set_fti(1, Some(0));
    chip.set_fti(0, Some(8)); // a fall: ICF (HM 11.2.4)
    chip.clock = 40;
    assert!(chip.read(STANDBY_FTCSR, 8) & 0x80 != 0);
    chip.write(STANDBY_TCR, 8, 0x01);
    chip.write(STANDBY_TOCR, 8, 0xE3);
    chip.write(STANDBY_SAR0, 32, 0x06001000);
    chip.write(STANDBY_CHCR0, 32, 0x5E00); // DE = 0: no transfer
    chip.write(STANDBY_DRCR0, 8, 2);
    chip.write(STANDBY_DMAOR, 32, 8); // PR
    chip.write(STANDBY_WTCSR, 16, 0xA563); // WT/IT 1, TME 1, CKS 3
    chip.write(STANDBY_SMR, 8, 0x30);
    chip.write(STANDBY_BRR, 8, 0x10);
    chip.write(STANDBY_SBYCR, 8, sby);
    chip.step(); // SLEEP
    assert!(chip.sleeping);
    h
}

#[test]
fn standby_initializes_the_frt_the_sci_and_dmac_control() {
    // U18 (Saturn decision 7-43, provisional; DOC: HM 14.4.1, table 14.3).
    let mut h = standby_prepared(0x80);
    assert_eq!(h.chip.read(STANDBY_FTCSR, 8), 0); // ICF cleared
    assert_eq!(h.chip.read(STANDBY_TIER, 8), 0x01);
    assert_eq!(h.chip.read(STANDBY_TCR, 8), 0);
    assert_eq!(h.chip.read(STANDBY_TOCR, 8), 0xE0);
    assert_eq!(h.chip.read(STANDBY_CHCR0, 32), 0);
    assert_eq!(h.chip.read(STANDBY_DMAOR, 32), 0);
    assert_eq!(h.chip.read(STANDBY_SAR0, 32), 0x06001000); // kept
    assert_eq!(h.chip.read(STANDBY_DRCR0, 8), 2); // kept
    let wtcsr = h.chip.read(STANDBY_WTCSR, 8);
    assert!(wtcsr & 0xE0 == 0 && wtcsr & 7 == 3);
    assert_eq!(h.chip.read(STANDBY_SMR, 8), 0);
    assert_eq!(h.chip.read(STANDBY_BRR, 8), 0xFF);
    assert_eq!(h.chip.read(STANDBY_SBYCR, 8), 0x80); // kept
}

#[test]
fn sleep_mode_keeps_them() {
    let mut h = standby_prepared(0x00);
    assert!(h.chip.read(STANDBY_FTCSR, 8) & 0x80 != 0);
    assert_eq!(h.chip.read(STANDBY_TCR, 8), 1);
    assert_eq!(h.chip.read(STANDBY_TOCR, 8), 0xE3);
    assert_eq!(h.chip.read(STANDBY_CHCR0, 32), 0x5E00);
    assert_eq!(h.chip.read(STANDBY_DMAOR, 32), 8);
    assert_eq!(h.chip.read(STANDBY_SMR, 8), 0x30);
}

#[test]
fn no_input_capture_interrupt_after_standby() {
    // The boot ROM's order: standby, then ICIE with the FRT at level 15 (OBSERVED, a trace
    // of the board on Battle Stations): no ICI is pending, the ICF having been cleared.
    let mut h = standby_prepared(0x80);
    h.chip.write(STANDBY_IPRB, 16, 0x0F00);
    h.chip.write(STANDBY_VCRC, 16, 0x6400);
    h.chip.write(STANDBY_TIER, 8, 0x81);
    h.chip.sr = 0;
    assert_eq!(h.chip.onchip_request().0, 0);
}

#[test]
fn a_word_at_ccr_reads_it_twice_and_writes_its_lower_byte() {
    // U16 (Saturn decision 7-44, provisional; OBSERVED: Ymir 0.4.3 and Mednafen 1.32.1,
    // saturn-python validation/ccr_word.py): a word read gives CCR in both bytes, a byte
    // read at FE93 gives CCR, a word write writes its lower byte, a byte write at FE93
    // writes nothing; CP in the upper byte purges nothing.
    let mut h = bare(Mode::Master);
    let chip = &mut h.chip;
    chip.write(0xFFFFFE92, 8, 0x41);
    assert_eq!(chip.read(0xFFFFFE92, 16), 0x4141);
    assert_eq!(chip.read(0xFFFFFE93, 8), 0x41);
    chip.write(0xFFFFFE93, 8, 0x00); // a byte at FE93 writes nothing
    assert_eq!(chip.read(0xFFFFFE92, 8), 0x41);
    chip.write(0xFFFFFE92, 16, 0x0100);
    assert_eq!(chip.read(0xFFFFFE92, 8), 0x00);
    chip.write(0xFFFFFE92, 16, 0x0001);
    assert_eq!(chip.read(0xFFFFFE92, 8), 0x01);
    // CP in the upper byte purges nothing; the game's MOV.W / OR #10h / MOV.W purges.
    chip.read(0x00005000, 32);
    chip.write(0xFFFFFE92, 16, 0x1001);
    assert!(chip.cache.lookup(0x00005000) >= 0);
    let value = chip.read(0xFFFFFE92, 16);
    chip.write(0xFFFFFE92, 16, value | 0x10);
    assert!(chip.cache.lookup(0x00005000) < 0);
    assert_eq!(chip.read(0xFFFFFE92, 8), 0x01);
}

// -- the review sitting of 2026-12-23 (sh2-python 19249d5..042d60f) -------------------------

/// The reference's bus-callback tests: words at every read (NOPs, or SLEEPs where it says),
/// vector 11 at H'2C, and the outputs the tests count.
struct TestBus {
    word: u32,
    overflows: Vec<i64>,
    sent: Vec<u32>,
}

impl Default for TestBus {
    fn default() -> Self {
        TestBus { word: 0x0009_0009, overflows: Vec::new(), sent: Vec::new() }
    }
}

impl Bus for TestBus {
    fn read(&mut self, address: u32, width: u32, _kind: u32, _cx: &mut BusContext) -> u32 {
        match address {
            0 => 0x0000_0100,
            4 => 0x0600_8000,
            0x2C => 0x0600_0400, // vector 11
            _ => {
                let mask = if width >= 32 { u32::MAX } else { (1u32 << width) - 1 };
                self.word & mask
            }
        }
    }
    fn write(&mut self, _address: u32, _width: u32, _value: u32, _kind: u32, _cx: &mut BusContext) {}
    fn on_txd(&mut self, byte: u32, _clock: i64, _pins: &mut Pins) {
        self.sent.push(byte);
    }
    fn on_wdtovf(&mut self, clock: i64, _pins: &mut Pins) {
        self.overflows.push(clock);
    }
}

fn test_chip() -> Sh7604<TestBus> {
    let mut chip = Sh7604::new(TestBus::default(), Options::default());
    chip.reset(true);
    chip
}

#[test]
fn divu_overflow_requests_its_interrupt() {
    // HM 10.3.3: OVF with OVFIE requests OVFI, at IPRA's DIVU level (0 masks it) with
    // VCRDIV's vector. The overflow itself is the last thing to touch a register.
    for (ovfie, level, taken) in [(true, 9u32, true), (false, 9, false), (true, 0, false)] {
        let mut h = make_words(&[0x0009, 0x0009, 0x0009, 0x0009]);
        let chip = &mut h.chip;
        chip.sr = 0;
        chip.write(0xFFFFFF0C, 32, 0x60); // VCRDIV
        chip.write(0xFFFFFEE2, 16, level << 12); // IPRA
        chip.write(0xFFFFFF08, 32, if ovfie { 2 } else { 0 }); // DVCR
        chip.write(0xFFFFFF00, 32, 0); // DVSR
        chip.write(0xFFFFFF04, 32, 5); // DVDNT: 5 / 0
        chip.step();
        assert_eq!(((chip.sr >> 4) & 15) == 9, taken);
    }
}

#[test]
fn ocr_reads_do_not_go_through_temp() {
    // HM 11.3: OCRA and OCRB are read directly, both bytes, and leave TEMP to the FRC
    // access they fall inside. Fails on reads through TEMP (before 2026-12-23).
    for ocrs in [0x00u32, 0x10] {
        let mut h = bare(Mode::Master);
        let chip = &mut h.chip;
        chip.write(0xFFFFFE16, 8, 2); // phi/128: FRC stands still through the test
        chip.write(0xFFFFFE17, 8, 0xE0 | ocrs);
        chip.write(0xFFFFFE14, 16, 0x1234);
        chip.write(0xFFFFFE12, 16, 0xAB01);
        chip.read(0xFFFFFE12, 8); // FRC's lower byte, 01h, goes to TEMP
        assert_eq!(chip.read(0xFFFFFE15, 8), 0x34);
        assert_eq!(chip.read(0xFFFFFE14, 8), 0x12);
        assert_eq!(chip.read(0xFFFFFE13, 8), 0x01); // still FRC's
        chip.write(0xFFFFFE12, 8, 0xAB);
        chip.read(0xFFFFFE14, 8);
        chip.write(0xFFFFFE13, 8, 0xCD);
        assert_eq!(chip.read(0xFFFFFE12, 16), 0xABCD);
    }
}

#[test]
fn wtcnt_is_cleared_and_held_at_0_while_tme_is_0() {
    // HM 12.2.1, 12.2.2: WTCNT is initialized when TME is cleared, and with TME = 0 it is
    // at H'00 (so a write then does not stay: OBSERVED alike on Ymir and Mednafen, U16).
    // Until 2026-12-23 the count was kept and an interval timer started again had a short
    // first interval.
    let mut h = bare(Mode::Master);
    let chip = &mut h.chip;
    chip.write(0xFFFFFE80, 16, 0xA51F); // TME 0
    chip.write(0xFFFFFE80, 16, 0x5A85);
    assert_eq!(chip.read(0xFFFFFE81, 8), 0);
    chip.write(0xFFFFFE80, 16, 0xA53F); // TME 1, phi/8192
    assert_eq!(chip.read(0xFFFFFE81, 8), 0);
    chip.write(0xFFFFFE80, 16, 0x5A42);
    chip.write(0xFFFFFE80, 16, 0xA53F); // TME stays 1: kept
    assert_eq!(chip.read(0xFFFFFE81, 8), 0x42);
    chip.write(0xFFFFFE80, 16, 0xA51F);
    assert_eq!(chip.read(0xFFFFFE81, 8), 0);
    chip.write(0xFFFFFE80, 16, 0xA53F);
    assert_eq!(chip.read(0xFFFFFE81, 8), 0);
    assert_eq!(chip.wdt.next_event(), 0x100 * 8192); // a whole interval
}

#[test]
fn rstcsr_write_keys() {
    // HM 12.2.4, figure 12.3: H'5A writes RSTE and RSTS and leaves WOVF; H'A5 with H'00
    // clears WOVF and leaves them (OBSERVED alike on Ymir and Mednafen, U16). Fails on
    // the keys swapped (before 2026-12-23).
    let mut h = bare(Mode::Master);
    let chip = &mut h.chip;
    assert_eq!(chip.read(0xFFFFFE83, 8), 0x1F);
    chip.write(0xFFFFFE82, 16, 0x5A60);
    assert_eq!(chip.read(0xFFFFFE83, 8), 0x7F);
    chip.write(0xFFFFFE82, 16, 0xA500);
    assert_eq!(chip.read(0xFFFFFE83, 8), 0x7F);
    chip.write(0xFFFFFE82, 16, 0x5A00);
    chip.write(0xFFFFFE82, 16, 0xA560);
    assert_eq!(chip.read(0xFFFFFE83, 8), 0x1F);
    chip.write(0xFFFFFE80, 16, 0xA578); // watchdog mode, TME, phi/2
    chip.write(0xFFFFFE80, 16, 0x5AFF);
    chip.clock += 4;
    chip.step();
    assert_eq!(chip.read(0xFFFFFE83, 8), 0x9F); // WOVF
    chip.write(0xFFFFFE82, 16, 0x5A40);
    assert_eq!(chip.read(0xFFFFFE83, 8), 0xDF);
    chip.write(0xFFFFFE82, 16, 0xA500);
    assert_eq!(chip.read(0xFFFFFE83, 8), 0x5F);
}

#[test]
fn a_watchdog_overflow_with_rste_0_resets_the_timer() {
    // HM 12.2.3, 12.4.5: WTCNT and WTCSR are reset, the chip is not (OBSERVED on Mednafen;
    // Ymir counts on). One WDTOVF, however late the chip looks. Fails before 2026-12-23.
    for late in [4i64, 10_000] {
        let mut chip = test_chip();
        chip.write(0xFFFFFE80, 16, 0xA578); // watchdog mode, TME, phi/2
        chip.write(0xFFFFFE80, 16, 0x5AFF);
        let base = chip.clock;
        chip.clock += late;
        for _ in 0..20 {
            chip.step();
            chip.clock += 1000;
        }
        assert!(chip.bus.overflows.len() == 1 && chip.bus.overflows[0] - base <= 4);
        assert_eq!(chip.read(0xFFFFFE80, 8), 0x18);
        assert_eq!(chip.read(0xFFFFFE81, 8), 0);
        assert_eq!(chip.read(0xFFFFFE83, 8), 0x9F); // WOVF
    }
}

// -- "read 1, then write 0" flags (U16) ---------------------------------------------------

fn wtcsr0(chip: &mut Sh7604<TestBus>) {
    chip.write(0xFFFFFE80, 16, 0xA520);
}

fn wtcsr0_watchdog(chip: &mut Sh7604<TestBus>) {
    chip.write(0xFFFFFE82, 16, 0xA500);
}

fn set_ocfa(chip: &mut Sh7604<TestBus>) {
    chip.write(0xFFFFFE12, 16, 0); // FRC
    chip.clock += 8 * 0x20;
    chip.step();
}

fn set_te(chip: &mut Sh7604<TestBus>) {
    chip.write(0xFFFFFF88, 32, 1); // TCR0
    chip.write(0xFFFFFF8C, 32, 0x5A01);
    chip.step();
}

fn set_ae(chip: &mut Sh7604<TestBus>) {
    let (pc, sr, r15) = (chip.pc, chip.sr, chip.r[15]);
    chip.write(0xFFFFFF80, 32, 0x06001002); // SAR0, misaligned for longwords
    chip.write(0xFFFFFF88, 32, 2); // TCR0: AE stops it before the last, so TE stays 0
    chip.write(0xFFFFFF8C, 32, 0x5A01);
    chip.step(); // runs the DMAC, then the DMA address error exception (vector 10)
    chip.pc = pc;
    chip.sr = sr;
    chip.r[15] = r15;
    chip.write(0xFFFFFF80, 32, 0x06001000);
}

fn set_ovf(chip: &mut Sh7604<TestBus>) {
    chip.write(0xFFFFFE80, 16, 0x5AFF);
    chip.clock += 4;
    chip.step();
}

fn set_wovf(chip: &mut Sh7604<TestBus>) {
    chip.write(0xFFFFFE80, 16, 0xA560); // again each time: the overflow resets WTCSR
    set_ovf(chip);
}

fn flag_chip() -> Sh7604<TestBus> {
    let mut chip = test_chip();
    chip.write(0xFFFFFF84, 32, 0x06002000); // DAR0
    chip.write(0xFFFFFF80, 32, 0x06001000); // SAR0
    chip
}

fn one_flag(
    ready: impl Fn(&mut Sh7604<TestBus>),
    raise: impl Fn(&mut Sh7604<TestBus>),
    register: u32,
    width: u32,
    bit: u32,
    clear: impl Fn(&mut Sh7604<TestBus>),
    held: impl Fn(&Sh7604<TestBus>) -> u32,
) {
    let mut chip = flag_chip();
    ready(&mut chip);
    for _ in 0..2 {
        raise(&mut chip);
        assert!(held(&chip) & bit != 0);
        clear(&mut chip);
        assert!(held(&chip) & bit != 0); // unread: kept
        assert!(chip.read(register, width) & bit != 0);
        clear(&mut chip);
        assert!(held(&chip) & bit == 0);
        // No read here: a read of 0 would end the old rule's stale read, and hide it.
    }
}

#[test]
fn a_flag_clears_only_after_a_read_since_it_was_set() {
    // HM 9.2.4, 9.2.7, 11.2.4, 12.2.2, 12.2.3. Before 2026-12-23 the second round's blind 0
    // cleared every one of them, and the first round's the WDT's two.
    one_flag(
        |c| c.write(0xFFFFFE14, 16, 0x0010),
        set_ocfa,
        0xFFFFFE11,
        8,
        0x08,
        |c| c.write(0xFFFFFE11, 8, 0),
        |c| c.frt.ftcsr,
    );
    one_flag(
        |c| c.write(0xFFFFFFB0, 32, 1),
        set_te,
        0xFFFFFF8C,
        32,
        2,
        |c| c.write(0xFFFFFF8C, 32, 0x5A00),
        |c| c.dmac.channels[0].chcr,
    );
    one_flag(
        |c| c.write(0xFFFFFFB0, 32, 1),
        set_ae,
        0xFFFFFFB0,
        32,
        4,
        |c| {
            c.write(0xFFFFFF8C, 32, 0);
            c.write(0xFFFFFFB0, 32, 1);
        },
        |c| c.dmac.dmaor,
    );
    one_flag(wtcsr0, set_ovf, 0xFFFFFE80, 8, 0x80, wtcsr0, |c| c.wdt.wtcsr);
    one_flag(|_| {}, set_wovf, 0xFFFFFE83, 8, 0x80, wtcsr0_watchdog, |c| c.wdt.rstcsr);
}

#[test]
fn an_ssr_flag_clears_only_after_a_read_since_it_was_set() {
    // HM 13.2.7: "cleared to 0 when software reads TDRE after it has been set to 1, then
    // writes 0", RDRF the same. Before 2026-12-23 the first round's read served every
    // later one.
    let mut chip = test_chip();
    let ssr = 0xFFFFFE04;
    chip.write(0xFFFFFE02, 8, 0x30); // SCR: TE, RE
    for n in 1..=3u32 {
        chip.write(0xFFFFFE03, 8, n); // TDR
        chip.sci_receive(n);
        chip.write(ssr, 8, 0);
        assert_eq!((chip.bus.sent.len() as u32, chip.sci.ssr & 0x40), (n - 1, 0x40));
        chip.read(ssr, 8);
        chip.write(ssr, 8, 0);
        assert_eq!((*chip.bus.sent.last().unwrap(), chip.sci.ssr & 0x60), (n, 0));
    }
}

#[test]
fn the_read_flags_are_in_the_save_state() {
    // OVF read as 1, then saved: the loaded chip's 0 clears it, as the original's.
    let mut chip = test_chip();
    wtcsr0(&mut chip);
    set_ovf(&mut chip);
    let unread = chip.capture_state();
    chip.read(0xFFFFFE80, 8);
    let read = chip.capture_state();
    for (state, left) in [(unread, 0x80u32), (read, 0)] {
        let mut other = test_chip();
        other.restore_state(&state).unwrap();
        wtcsr0(&mut other);
        assert_eq!(other.wdt.wtcsr & 0x80, left);
    }
}

// -- NMIF and the NMI (HM 9.2.7, 9.3.8, 9.5 note 3; U16) ----------------------------------

#[test]
fn an_nmi_sets_nmif_and_stops_the_dmac() {
    // HM 9.2.7, 9.3.8, 9.5 note 3: NMIF set by an NMI, the DMAC running or not; no channel
    // transfers until it is read as 1 and written 0; SAR, DAR and TCR stand where the last
    // transfer left them. OBSERVED for the idle case on Mednafen 1.32.1 (Ymir 0.4.3 leaves
    // NMIF 0). Fails before 2026-12-23: NMIF was never set.
    for timing in [Timing::Pipeline, Timing::Instruction] {
        for running in [false, true] {
            let mut chip = Sh7604::new(TestBus::default(), Options { timing, ..Options::default() });
            chip.pc = 0x0600_0100;
            chip.r[15] = 0x0600_8000;
            if !running {
                chip.nmi = 0;
                chip.step();
                assert_eq!(chip.dmac.dmaor, 2);
            }
            for (address, value) in
                [(0xFFFFFF80u32, 0x0600_1000u32), (0xFFFFFF84, 0x0600_1200), (0xFFFFFF88, 4), (0xFFFFFFB0, 1)]
            {
                chip.write(address, 32, value);
            }
            chip.write(0xFFFFFF8C, 32, 0x5A01); // longwords, auto-request, cycle steal
            if running {
                chip.step();
                assert_eq!(chip.read(0xFFFFFF88, 32), 3);
                chip.nmi = 0;
            }
            for _ in 0..10 {
                chip.step();
            }
            let left = if running { 3 } else { 4 };
            assert_eq!(chip.read(0xFFFFFF88, 32), left); // none after the NMI
            chip.write(0xFFFFFFB0, 32, 1); // NMIF not read as 1 yet: kept
            chip.step();
            assert_eq!(chip.read(0xFFFFFF88, 32), left);
            assert_eq!(chip.read(0xFFFFFFB0, 32), 3);
            chip.write(0xFFFFFFB0, 32, 1);
            for _ in 0..6 {
                chip.step();
            }
            assert!(chip.read(0xFFFFFF88, 32) == 0 && chip.read(0xFFFFFF8C, 32) & 2 != 0);
        }
    }
}

#[test]
fn the_nmi_that_ends_standby_leaves_nmif_0() {
    // HM table 14.3: DMAOR is initialized in standby (U16; HYPOTHESIS for the edge that
    // ends it).
    let mut chip = Sh7604::new(TestBus { word: 0x001B_001B, ..TestBus::default() }, Options::default());
    chip.pc = 0x0600_0100;
    chip.r[15] = 0x0600_8000;
    chip.write(0xFFFFFFB0, 32, 1);
    chip.write(0xFFFFFE91, 8, 0x80); // SBYCR.SBY
    chip.step();
    assert!(chip.sleeping);
    chip.nmi = 0;
    chip.step();
    assert!(!chip.sleeping && chip.dmac.dmaor == 0);
}

// -- a state of another layout -------------------------------------------------------------

#[test]
fn a_state_of_another_layout_is_refused_before_anything_is_written() {
    // What `internal` holds has no names, so a state from before the watchdog's two read
    // latches (2026-12-23) or the bus controller's last read (2026-12-24) cannot be read.
    // Fails before `version`: the registers and every module were written, then the
    // watchdog's one value did not unpack.
    for version in [1u32, 2] {
        let mut original = bench::setup_32x(true);
        bench::run(&mut original, 1_000);
        let saved = original.chip.capture_state();
        let mut old = saved.clone();
        for (name, values) in old.internal.iter_mut() {
            if *name == "wdt" {
                values.truncate(1);
            }
        }
        old.version = version;
        let mut fresh = bench::setup_32x(true);
        let before = fresh.chip.capture_state();
        let err = fresh.chip.restore_state(&old).unwrap_err();
        assert_eq!(err, format!("a state of layout {version}, this core reads 4"));
        assert_eq!(fresh.chip.capture_state(), before);
        assert_ne!(before, saved);
    }
}
