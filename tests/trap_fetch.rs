// SPDX-License-Identifier: MIT
//! The trap's third fetch (the reference's tests/test_state.py,
//! test_a_trap_fetches_the_third_instruction_in_its_own_slot): PM figures 7.93 and 7.97,
//! TRAPA and an undefined instruction fetch the third instruction beside their first EX,
//! before the pushes.

use sh2::{Bus, BusContext, Options, Sh7604};

struct LogBus {
    word: u32,
    log: Vec<(u8, u32)>,
}

impl Bus for LogBus {
    fn read(&mut self, address: u32, width: u32, _kind: u32, _cx: &mut BusContext) -> u32 {
        self.log.push((b'r', address));
        let value = if address < 0x400 {
            0x2000 // every vector
        } else if address == 0x1000 {
            self.word << 16 | 0x0009
        } else {
            0x0009_0009
        };
        let mask = if width >= 32 { u32::MAX } else { (1u32 << width) - 1 };
        value & mask
    }

    fn write(&mut self, address: u32, _width: u32, _value: u32, _kind: u32, _cx: &mut BusContext) {
        self.log.push((b'w', address));
    }
}

#[test]
fn a_trap_fetches_the_third_instruction_in_its_own_slot() {
    // PM figures 7.93 and 7.97: the third instruction's IF stands beside the first EX, before
    // the pushes. From the pipeline's first day until 2026-12-24 it was put in that slot after
    // the sequence had left it: missing here, and made at some later time out of nowhere.
    for word in [0xC320u32, 0xFFFF] {
        let mut chip = Sh7604::new(LogBus { word, log: Vec::new() }, Options::default());
        chip.r[15] = 0x4000;
        chip.pc = 0x1000;
        chip.pipeline_restart();
        for _ in 0..100 {
            // the trap at 4n, then the handler's NOPs
            chip.step();
        }
        let log = chip.bus.log;
        let fetches: Vec<u32> =
            log.iter().filter(|e| e.0 == b'r' && e.1 >= 0x400).map(|e| e.1).collect();
        assert!(fetches[..4] == [0x1000, 0x1004, 0x2000, 0x2004]);
        assert!(fetches[2..].windows(2).all(|w| w[1] - w[0] == 4));
        let read = log.iter().position(|e| *e == (b'r', 0x1004)).unwrap();
        let push = log.iter().position(|e| *e == (b'w', 0x3FFC)).unwrap();
        assert!(read < push, "word {word:#06x}: the fetch at 1004 comes after the push");
    }
}
