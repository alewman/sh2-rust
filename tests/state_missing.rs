// SPDX-License-Identifier: MIT
//! The reference's tests/test_state.py cases that no lockstep scenario or other test here
//! holds: a fault planted against each rule passed every rung (3, 4, 5, 3i, 3m) and
//! `cargo test`. Expected values from sh2-python 5738e25 (its scenario run there and
//! printed; the snippet is kept beside the notes of the missing-tests audit).

use sh2::bench;
use sh2::ChipState;

#[test]
fn a_state_built_by_hand_keeps_what_the_chip_holds() {
    // No ``internal`` (a state built by hand): the cache keeps its lines. The reference's
    // ``_new(True, "plain", False)`` is bench::setup(true) (tests/rung0.rs), its ``_run``
    // bench::run.
    let mut original = bench::setup(true);
    bench::run(&mut original, 1000);
    let saved = original.chip.capture_state();
    let lines = original.chip.cache.valid;
    let valid: Vec<usize> = (0..256).filter(|&i| lines[i] != 0).collect();
    assert_eq!(valid, vec![3, 67, 71, 75]);
    let by_hand = ChipState { r: saved.r, pc: saved.pc, clock: saved.clock, ..ChipState::default() };
    original.chip.restore_state(&by_hand).unwrap();
    assert_eq!(original.chip.cache.valid, lines);
}
