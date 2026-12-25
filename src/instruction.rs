// SPDX-License-Identifier: MIT
//! The instruction timing level: each instruction costs its table states, no stage scheduler.
//!
//! sh2-python's `instruction.py` (17e33cd), transcribed. The chip's default timing is the
//! **pipeline** level (`pipeline.rs`): PM section 7's stage scheduler, every slot placed
//! and timed. This module is the second, coarser level a board may choose instead
//! (``Options { timing: Timing::Instruction, .. }``), for hosts that need speed more than
//! the pipeline's fine timing (the family's charter, axis B: "instruction: results and
//! instruction-level timing"). It is a model of its own, judged against the pipeline level
//! by the board that chooses it, not a faster way to run the pipeline (the reference's
//! docs/timing.md, "The instruction level").
//!
//! **The rule** (DOC: PM table 7.2 and table A.50, the SH-2 column; the counting of PM 7.3).
//! An instruction starts at ``t0``, the clock when the previous one ended, and lasts
//!
//! - its execution states from PM table 7.2 (``pipeline::CLASSES[..].states``: the minimum,
//!   with one-state memory and no contention), plus 2 for a taken ``BT``/``BF`` and 1 for a
//!   taken ``BT/S``/``BF/S`` (PM table A.50: 3/1 and 2/1; ``pipeline::TAKEN_EXTRA``);
//! - plus, for each of its memory accesses, the states that access took beyond one (a cache
//!   hit or an on-chip register costs nothing extra; an external cycle its BSC states and
//!   the board's WAIT; a line fill its whole burst; a store the wait for the write buffer);
//! - plus, when its opcode is in a longword not yet fetched, that fetch's states beyond one;
//! - or, if longer, the time its accesses took back to back (the fetch, then the data
//!   accesses, each starting where the last ended). That happens only when two or more of
//!   them leave the chip: on one-state external memory a load fetched from the bus lasts 2,
//!   as the pipeline level's IF/MA split makes it (PM 7.4.1); a cache hit or an on-chip
//!   access takes no time here, so code run from the cache meets the table exactly.
//!
//! An exception sequence lasts the states PM figures 7.95-7.97 draw from its first EX to
//! the handler's (``pipeline::EXCEPTIONS``: 9 for an interrupt or address error, 8 for an
//! illegal instruction) plus its accesses' extra states, the same way.
//!
//! The accesses themselves are the pipeline level's, unchanged: the same bus cycles through
//! the same cache, BSC, write buffer, refresh and DMAC, in the same order, each at the
//! clock the instruction has reached (the fetch first, then the data accesses in the
//! handler's order). Only when they happen and how long the instruction lasts differ. **Not
//! modelled at this level** (each a difference from the pipeline level, which models it):
//! the overrun fetches of taken branches and exceptions (U11: those bus cycles and line
//! fills are not made), IF/MA slot splits (PM 7.4) beyond the back-to-back rule above (a
//! cache-hit fetch never splits here), load-use stalls (PM 7.5), the multiplier's ``mm``
//! states and the MA they extend (PM 7.7.2), and every slot-level placement of a cycle
//! inside its instruction.
//!
//! **Evidence.** The table is DOC. Whether the SH-2 behaves like this is not the claim: it
//! does not (the pipeline level is the specification of the chip's timing, and the only
//! hardware numbers, DN's and 32xspd's, need its splits and ``mm`` states). The claim is
//! narrower: on PM's own one-state, contention-free case the two levels agree instruction
//! for instruction (the reference's tests/test_instruction.py), and elsewhere this level
//! runs faster than the chip by what the list above leaves out (HYPOTHESIS for any given
//! program; the board that chooses it measures the divergence).
//!
//! **The machinery.** The handlers are the pipeline level's; the only hooks they reach are
//! ``ma_next`` (one per data access, as ``read``/``write`` call it) and ``exception``. The
//! reference binds its three methods over ``step``, ``_ma_next`` and ``_exception`` on the
//! instance when ``timing="instruction"``; here the chip carries the level as a field
//! (``timing``) and those three branch on it first (core.rs ``step`` and ``exception``,
//! pipeline.rs ``ma_next``), so with the default the pipeline level's code runs as before.
//! The fetched longword is kept as the pipeline keeps it (``fl0``/``fv0``), so a state
//! saved at one level holds the same fields (a state does not move between levels:
//! ``ChipState`` says nothing of the level).

use crate::bus::Bus;
use crate::core::{VECTOR_ADDRESS_ERROR, VECTOR_DMA_ADDRESS_ERROR, VECTOR_SLOT_ILLEGAL};
use crate::cpu::Sh7604;
use crate::pipeline::{KIND_COND, KIND_COND_DELAYED};

// The exception sequences, by ``exception_plans`` index (core.rs).
const ADDRESS_ERROR: usize = 1;
const ILLEGAL: usize = 2;

/// The timing levels a chip can be built with (the reference's ``TIMING_LEVELS``).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timing {
    /// PM section 7's stage scheduler (pipeline.rs): the default.
    Pipeline,
    /// The instruction level and the stalls one instruction leaves the next (middle.rs).
    Middle,
    /// Each instruction its PM table 7.2 states plus its accesses' extra states (this file).
    Instruction,
}

impl Timing {
    /// The level's name, as the reference's ``ChipState.timing`` and ``timing="..."`` name it.
    pub fn name(self) -> &'static str {
        match self {
            Timing::Pipeline => "pipeline",
            Timing::Middle => "middle",
            Timing::Instruction => "instruction",
        }
    }
}

impl<B: Bus> Sh7604<B> {
    /// The level's own two values; they are back to these at every step boundary.
    pub(crate) fn instruction_reset(&mut self) {
        // The clock at which the instruction's open access started (-1: none open).
        self.i_open = -1;
        // The states the instruction's accesses took beyond one each, so far.
        self.i_extra = 0;
    }

    /// ``step()`` at the instruction level: one instruction or exception sequence.
    ///
    /// The same order of checks as the pipeline level's ``step`` (core.rs), with each
    /// instruction timed by the rule of the module docstring.
    pub(crate) fn step_instruction(&mut self) -> i64 {
        let start = self.clock;
        if self.pc != self.p_pc {
            // The host moved the PC: the longword fetched last may not be this code's.
            self.fl0 = -1;
            self.fl1 = -1;
        }
        if start >= self.next_event {
            self.service_events();
        }
        if self.dmac.active && !self.dmac_run_disabled {
            if self.nmi != self.nmi_seen {
                self.nmi_edge(); // NMIF stops the channels (HM 9.2.7)
            }
            self.dmac_run(); // its cycles hold the bus: the instruction starts after them
        }
        let target = self.delay_target;
        let tables = self.tables;
        if target < 0 {
            if self.address_error {
                self.address_error = false;
                let pc = self.pc;
                self.exception(VECTOR_ADDRESS_ERROR, pc, -1, ADDRESS_ERROR, -1);
                self.p_pc = self.pc;
                return self.clock - start;
            }
            if self.dma_address_error {
                // As the pipeline level (core.rs): HM 4.1, 4.3.2, 14.3.2.
                self.dma_address_error = false;
                self.sleeping = false;
                let pc = self.pc;
                self.exception(VECTOR_DMA_ADDRESS_ERROR, pc, -1, ADDRESS_ERROR, -1);
                self.p_pc = self.pc;
                return self.clock - start;
            }
            if self.nmi != self.nmi_seen {
                self.nmi_edge();
            }
            if !self.no_interrupt && self.interrupt_due() {
                self.take_interrupt();
                self.p_pc = self.pc;
                return self.clock - start;
            }
            self.no_interrupt = false;
            if self.sleeping {
                // SLEEP (HM 14.3.1): idle in short slices so the board can raise IRL.
                self.clock += (self.next_event - self.clock).max(1).min(16);
                return self.clock - start;
            }
            let pc = self.pc;
            if pc & 1 != 0 || pc >= 0xFFFFFE00 {
                // HM table 4.6, 4.3.2: nothing executed; the saved PC is that address.
                self.exception(VECTOR_ADDRESS_ERROR, pc, -1, ADDRESS_ERROR, -1);
                self.p_pc = self.pc;
                return self.clock - start;
            }
            let t0 = self.clock;
            let op = self.fetch_instruction(pc);
            self.pc = pc + 2;
            let plan = tables.plan[op as usize];
            self.p_ma_left = plan.mas.len();
            self.dispatch(tables.handler[op as usize], op);
            let mut states = tables.states[op as usize];
            let kind = plan.kind;
            if kind == KIND_COND {
                if self.pc != pc + 2 {
                    states += 2; // BT/BF taken: 3 states (PM table A.50)
                }
            } else if kind == KIND_COND_DELAYED && self.delay_target >= 0 {
                states += 1; // BT/S, BF/S taken: 2 states (PM table A.50)
            }
            self.retire_instruction(states, t0);
            self.no_interrupt = tables.blocks[op as usize] != 0;
            if self.sleeping && self.power.sbycr & 0x80 != 0 {
                self.enter_standby(); // as the pipeline level (core.rs)
            }
        } else {
            // The delay slot (HM 4.6.1: no interrupt or address error between it and its
            // branch).
            let pc = self.pc;
            let t0 = self.clock;
            let op = self.fetch_instruction(pc);
            self.delay_target = -1;
            if tables.slot_illegal[op as usize] != 0 {
                // HM 4.5.3: decoded in the slot; the saved PC is the branch target.
                self.exception(VECTOR_SLOT_ILLEGAL, target as u32, -1, ILLEGAL, -1);
                self.p_pc = self.pc;
                return self.clock - start;
            }
            self.pc = target as u32;
            let plan = tables.plan[op as usize];
            self.p_ma_left = plan.mas.len();
            self.dispatch(tables.handler[op as usize], op);
            self.retire_instruction(tables.states[op as usize], t0);
            self.no_interrupt = tables.blocks[op as usize] != 0;
        }
        self.p_pc = self.pc;
        self.clock - start
    }

    /// The opcode at ``pc``: from the longword fetched last, or one longword fetch now
    /// (through the cache and the bus, PM 7.4.2: fetches are longwords), whose states
    /// beyond one the instruction pays.
    fn fetch_instruction(&mut self, pc: u32) -> u32 {
        let line = pc & 0xFFFFFFFC;
        let value;
        if line as i64 == self.fl0 {
            value = self.fv0;
        } else {
            let before = self.clock;
            value = self.read_fetch(line);
            let took = self.clock - before;
            if took > 1 {
                self.i_extra += took - 1;
            }
            self.fl1 = self.fl0;
            self.fv1 = self.fv0;
            self.fl0 = line as i64;
            self.fv0 = value;
        }
        if pc & 2 != 0 {
            value & 0xFFFF
        } else {
            value >> 16
        }
    }

    /// ``ma_next`` at the instruction level: close the open access, open the next.
    pub(crate) fn ma_next_instruction(&mut self) {
        if self.i_open >= 0 {
            let took = self.clock - self.i_open;
            if took > 1 {
                self.i_extra += took - 1;
            }
        }
        self.i_open = self.clock;
        self.p_ma_left -= 1;
    }

    /// The instruction ends at ``t0`` + its states + its accesses' extra states, or where
    /// its last access left the clock if that is later.
    fn retire_instruction(&mut self, states: i64, t0: i64) {
        self.p_ma_left = 0;
        if self.i_open >= 0 {
            let took = self.clock - self.i_open;
            if took > 1 {
                self.i_extra += took - 1;
            }
            self.i_open = -1;
        }
        let end = t0 + states + self.i_extra;
        self.i_extra = 0;
        if end > self.clock {
            self.clock = end;
        }
    }

    /// ``exception`` at the instruction level: the two pushes and the vector read
    /// (``enter``) at the clock reached, then the sequence's states (PM figures
    /// 7.95-7.97). The handler's first fetch is its own instruction's.
    pub(crate) fn exception_instruction(
        &mut self,
        vector: u32,
        saved_pc: u32,
        level: i64,
        sequence: usize,
        external: i64,
    ) {
        let plan = self.exception_plans[sequence];
        let t0 = self.clock;
        self.p_ma_left = plan.mas.len();
        self.enter(vector, saved_pc, level, external);
        self.retire_instruction(self.exception_states[sequence], t0);
        self.fl0 = -1;
        self.fl1 = -1;
    }
}
