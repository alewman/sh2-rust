// SPDX-License-Identifier: MIT
//! Standby at the instruction level (the reference's U18). tests/rung0.rs runs the reference's
//! test_standby.py on the pipeline level only; these are the cases of its
//! test_standby_instruction.py at the instruction level.

use sh2::harness::Harness;
use sh2::{Options, Timing};

const TCR: u32 = 0xFFFF_FE16;
const TOCR: u32 = 0xFFFF_FE17;
const DMAOR: u32 = 0xFFFF_FFB0;
const SBYCR: u32 = 0xFFFF_FE91;

/// TCR, TOCR and DMAOR (three registers standby initializes, set before) after `steps`
/// steps of `words` at the instruction level with SBYCR = `sby`; the last step runs SLEEP.
fn registers(words: &[u16], steps: usize, sby: u32) -> [u32; 3] {
    let image: Vec<u8> = [0x0600_0000u32.to_be_bytes(), 0x0600_8000u32.to_be_bytes()].concat();
    let mut h = Harness::new(&image, 0, Vec::new(), Options { timing: Timing::Instruction, ..Options::default() });
    let code: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
    h.load(0x0600_0000, &code);
    h.chip.reset(true);
    let chip = &mut h.chip;
    chip.sr = 0xF0;
    chip.write(TCR, 8, 0x01);
    chip.write(TOCR, 8, 0xE3);
    chip.write(DMAOR, 32, 8); // PR
    chip.write(SBYCR, 8, sby);
    for _ in 0..steps {
        chip.step();
    }
    assert!(chip.sleeping);
    [chip.read(TCR, 8), chip.read(TOCR, 8), chip.read(DMAOR, 32)]
}

#[test]
fn sleep_with_sby_enters_standby() {
    assert_eq!(registers(&[0x001B, 0x0009, 0x0009], 1, 0x80), [0, 0xE0, 0]);
}

#[test]
fn sleep_without_sby_does_not() {
    assert_eq!(registers(&[0x001B, 0x0009, 0x0009], 1, 0x00), [1, 0xE3, 8]);
}

/// BRA with SLEEP in its slot: the step enters standby after an instruction outside a slot
/// only (core.rs and the reference do the same; nothing here says the chip does).
#[test]
fn sleep_in_a_slot_does_not() {
    assert_eq!(registers(&[0xA001, 0x001B, 0x0009, 0x0009], 2, 0x80), [1, 0xE3, 8]);
}
