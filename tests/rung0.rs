// SPDX-License-Identifier: MIT
//! Rung 0, natively: the decode table's counts and the reference's numbers that need no
//! reference to check (sh2-python docs/validation.md, "Rung 0" and "Speed"; the lockstep
//! of every table entry is scripts/rung0.sh).

use sh2::bench;
use sh2::cpu::{tables, Mode};
use sh2::decode::{decode_index, FORMS};
use sh2::divu::early_state;
use sh2::harness::Harness;
use sh2::Options;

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
    // sh2-python, 200,000 steps of benchmarks/harness_speed.py: 378,287 states with the
    // cache off and 266,590 with it on (at f3283c3, C22: 6 states fewer than 0d61a66's
    // 378,293 and 266,596, the reset's two area-0 vector reads at 3 waits instead of 6).
    let mut off = bench::setup(false);
    assert_eq!(bench::run(&mut off, 200_000), 378_287);
    assert_eq!(off.chip.r[0], 0x34);
    let mut on = bench::setup(true);
    assert_eq!(bench::run(&mut on, 200_000), 266_590);
}

#[test]
fn a_state_round_trip_resumes_exactly() {
    let mut a = bench::setup(true);
    bench::run(&mut a, 1_003);
    let saved = a.chip.capture_state();
    let first: Vec<i64> = (0..500).map(|_| a.chip.step()).collect();
    a.chip.restore_state(&saved);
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
        b.chip.restore_state(&saved);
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
        fresh.chip.restore_state(&saved);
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
        h.chip.write(0xFFFFFE80, 16, 0x5AFF);
        h.chip.write(0xFFFFFE80, 16, 0xA522); // interval mode, TME, phi/128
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
    // them the access's (the MA or IF that makes it lasts its cycles, PM 7.2.3).
    assert_eq!(h.chip.clock - start, 2 + 3 + 5);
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
