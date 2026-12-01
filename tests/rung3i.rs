// SPDX-License-Identifier: MIT
//! Rung 3i, natively: the instruction level's table and choice (the reference's
//! tests/test_instruction.py; the lockstep of every family at that level is
//! scripts/rung3i.sh).

use sh2::bench;
use sh2::cpu::tables;
use sh2::harness::Harness;
use sh2::pipeline::{CLASSES, EXCEPTIONS};
use sh2::{Options, Timing};

#[test]
fn the_level_is_chosen_at_construction_and_the_pipeline_is_the_default() {
    let options = Options::default();
    assert_eq!(options.timing, Timing::Pipeline);
    assert!(options.sdram_refresh);
}

#[test]
fn every_opcode_takes_its_classes_table_states() {
    // ``_STATES``: PM table 7.2's states by each opcode's plan (undefined codes: the
    // illegal sequence's 8, PM figure 7.97).
    let t = tables();
    for (op, plan) in t.plan.iter().enumerate() {
        let class = CLASSES.iter().chain(EXCEPTIONS.iter()).find(|c| c.name == plan.name).unwrap();
        assert_eq!(t.states[op], class.states);
        if t.index[op].is_none() {
            assert_eq!(t.states[op], 8);
        }
    }
}

#[test]
fn the_speed_loop_runs_its_results_at_fewer_states_than_the_pipeline() {
    // The same program, the same registers: the level changes time, not values (no
    // overrun fetches, splits, load-use stalls or multiplier states at this level).
    for cache in [false, true] {
        let mut pipeline = bench::setup(cache);
        let pipeline_states = bench::run(&mut pipeline, 200_000);
        let options = Options { timing: Timing::Instruction, ..Options::default() };
        let mut instruction = Harness::new(&bench::program(), 0, Vec::new(), options);
        instruction.chip.reset(true);
        instruction.chip.write(0xFFFFFFE8, 32, 0xA55A0000);
        if cache {
            instruction.chip.write(0xFFFFFE92, 8, 0x11);
        }
        let instruction_states = bench::run(&mut instruction, 200_000);
        assert_eq!(instruction.chip.r, pipeline.chip.r);
        assert!(instruction_states < pipeline_states, "{instruction_states} vs {pipeline_states}");
    }
}
