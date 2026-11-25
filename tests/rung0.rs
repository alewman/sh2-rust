// SPDX-License-Identifier: MIT
//! Rung 0, natively: the decode table's counts and the reference's numbers that need no
//! reference to check (sh2-python docs/validation.md, "Rung 0" and "Speed"; the lockstep
//! of every table entry is scripts/rung0.sh).

use sh2::bench;
use sh2::cpu::tables;
use sh2::decode::{decode_index, FORMS};
use sh2::harness::Harness;
use sh2::Options;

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
    // sh2-python, 200,000 steps of benchmarks/harness_speed.py: 378,293 states with the
    // cache off and 266,596 with it on (PyPy 3.11, 0d61a66).
    let mut off = bench::setup(false);
    assert_eq!(bench::run(&mut off, 200_000), 378_293);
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
    a.chip.restore_state(&saved);
    let again: Vec<i64> = (0..500).map(|_| a.chip.step()).collect();
    assert_eq!(first, again);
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
