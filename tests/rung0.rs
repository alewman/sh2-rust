// SPDX-License-Identifier: MIT
//! Rung 0, natively: the decode table's counts and the reference's numbers that need no
//! reference to check (sh2-python docs/validation.md, "Rung 0" and "Speed"; the lockstep
//! of every table entry is scripts/rung0.sh).

use sh2::bench;
use sh2::cpu::{tables, Mode};
use sh2::decode::{decode_index, FORMS};
use sh2::divu::early_state;
use sh2::harness::Harness;
use sh2::{Bus, BusContext, Options, Sh7604};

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
