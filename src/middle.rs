// SPDX-License-Identifier: MIT
//! The middle timing level: the instruction level, and what one instruction leaves the next.
//!
//! sh2-python's `middle.py` (5738e25), transcribed. A board chooses it with
//! ``Options { timing: Timing::Middle, .. }``. The instruction level (`instruction.rs`)
//! counts each instruction by itself, so code that loads, stores and multiplies runs faster
//! than at the **pipeline** level (`pipeline.rs`), the chip's specification. This level
//! carries three values from one instruction to the next and with them charges the stalls
//! that a stage scheduler makes in code run from the cache. It is a better instruction
//! level. It is **not** the pipeline level and must not be called equal to it.
//!
//! **What is carried** (in the pipeline's own fields, so a saved state holds them):
//!
//! - ``p_lu_slot``: 1 when the last instruction's last MA lies in this instruction's EX slot;
//! - ``p_lu_dest``: the register that MA loads (a mask, 0 for none);
//! - ``p_mm_end``: the clock at which the multiplier is free.
//!
//! **The rule**, on top of the instruction level's. The first three are DOC, by the pipeline
//! level's reading of the sections named (docs/timing.md). The last three say how this level
//! places states without a slot table; no manual says them: OBSERVED against the pipeline level.
//!
//! - One state before EX when the last MA is in EX's slot and that slot splits: EX uses the
//!   loaded register (PM 7.5), or a new longword is fetched in it (PM 7.4). A longword is new at
//!   an instruction on a longword boundary, or in a delay slot whose branch goes to the second
//!   half of one; an instruction that holds the next one's ID (``stall``) has no such fetch.
//! - One state inside an instruction of several slots whose own MA meets such a fetch (PM 7.4).
//! - An MA that needs the multiplier lasts until the running ``mm`` ends (PM 7.7.2).
//! - OBSERVED: ``MAC`` takes its slots (2) and pays its splits by the rules above. Table 7.2
//!   gives 3; that the third is one split is our reading.
//! - OBSERVED: every access is made at its own MA slot, counted from EX, and the instruction
//!   ends its states after EX: the clock may step back over an access that runs on in the next
//!   slot, as the pipeline's cursor does.
//! - OBSERVED: a fetch's first state lies under an earlier instruction's slots; its others are
//!   this one's.
//!
//! **Left out**, as at the instruction level: the words fetched and dropped after a taken branch,
//! ``TRAPA`` or an exception (PM 7.7.5, 7.7.7: their bus cycles and line fills are not made), a
//! fetch of several states under other instructions' slots, words fetched ahead (a store over the
//! next two or three instructions is seen at once), an exception's accesses in their own slots.
//! docs/middle-level.md has each with a program and its count, and two additions tried and not
//! kept.
//!
//! **Evidence.** OBSERVED against our own pipeline level, which meets 67 of 68 loops MEASURED on
//! one CPS-3 and one MEASURED on a 32X; those loops meet this level directly too
//! (the reference's tests/test_middle.py; here rung 3m's rung4 family and tests in
//! `middle_tests.rs`). No other claim about hardware.
//!
//! **The machinery.** As the instruction level's: the reference binds its `_step_middle`,
//! `_ma_next_middle` and `_exception_middle` over ``step``, ``_ma_next`` and ``_exception``
//! on the instance; here the chip carries the level as a field (``timing``) and those three
//! branch on it first (core.rs ``step`` and ``exception``, pipeline.rs ``ma_next``). The other
//! two levels do not reach this module.

use crate::bus::Bus;
use crate::core::{VECTOR_ADDRESS_ERROR, VECTOR_DMA_ADDRESS_ERROR, VECTOR_SLOT_ILLEGAL};
use crate::cpu::Sh7604;
use crate::pipeline::{KIND_COND, KIND_COND_DELAYED, KIND_PLAIN};

// The exception sequences, by ``exception_plans`` index (core.rs).
const ADDRESS_ERROR: usize = 1;
const ILLEGAL: usize = 2;

/// Whether the fetch in the instruction's EX slot is of a new longword (PM 7.4.2): an
/// instruction on a longword boundary, or a delay slot whose branch goes to the second half
/// of one.
#[inline(always)]
pub(crate) fn middle_new(pc: u32, target: i64) -> bool {
    if target >= 0 {
        target & 2 != 0
    } else {
        pc & 2 == 0
    }
}

impl<B: Bus> Sh7604<B> {
    /// The level's own two values; they are back to these at every step boundary.
    pub(crate) fn middle_reset(&mut self) {
        // The plan of the instruction whose handler runs; None outside one and in an
        // exception sequence, whose accesses follow the instruction level's rule.
        self.m_plan = None;
        // The slot in which the instruction's own MA meets the fetch of a new longword, or -1.
        self.m_split = -1;
    }

    /// The states this instruction waits before its EX: the last instruction's MA is in this
    /// EX's slot and the slot splits (PM 7.5: this EX uses the loaded register; PM 7.4: a
    /// longword fetch is in it too).
    #[inline(always)]
    pub(crate) fn middle_split(&self, op: u32, pc: u32, target: i64) -> i64 {
        let plan = self.tables.plan[op as usize];
        (self.p_lu_slot == 1
            && (self.tables.uses[op as usize] & self.p_lu_dest != 0 || (middle_new(pc, target) && plan.stall == 0)))
            as i64
    }

    /// ``step()`` at the middle level: one instruction or exception sequence.
    ///
    /// The same order of checks as the other levels' (core.rs, instruction.rs).
    pub(crate) fn step_middle(&mut self) -> i64 {
        let start = self.clock;
        let pc = self.pc;
        if pc != self.p_pc {
            // The host moved the PC: nothing fetched or in flight belongs to this code.
            self.fl0 = -1;
            self.fl1 = -1;
            self.p_lu_slot = 0;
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
                self.exception(VECTOR_ADDRESS_ERROR, pc, -1, ADDRESS_ERROR, -1);
                self.p_pc = self.pc;
                return self.clock - start;
            }
            if self.dma_address_error {
                // As the pipeline level (core.rs): HM 4.1, 4.3.2, 14.3.2.
                self.dma_address_error = false;
                self.sleeping = false;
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
            if pc & 1 != 0 || pc >= 0xFFFFFE00 {
                // HM table 4.6, 4.3.2: nothing executed; the saved PC is that address.
                self.exception(VECTOR_ADDRESS_ERROR, pc, -1, ADDRESS_ERROR, -1);
                self.p_pc = self.pc;
                return self.clock - start;
            }
        }
        let line = (pc & 0xFFFFFFFC) as i64;
        let value;
        if line == self.fl0 {
            value = self.fv0;
        } else {
            let before = self.clock;
            value = self.read_fetch(line as u32);
            if self.clock > before {
                self.clock -= 1; // its first state is under an earlier instruction's slot
            }
            self.fl1 = self.fl0;
            self.fv1 = self.fv0;
            self.fl0 = line;
            self.fv0 = value;
        }
        let op = if pc & 2 != 0 { value & 0xFFFF } else { value >> 16 };
        let plan = tables.plan[op as usize];
        let kind = plan.kind;
        let stall = plan.stall;
        // Is a longword fetched in this instruction's EX slot (PM 7.4.2: every second one)?
        let new = middle_new(pc, target);
        self.clock += self.middle_split(op, pc, target);
        let ex = self.clock;
        self.p_ex = ex;
        if target >= 0 {
            // The delay slot (HM 4.6.1: no interrupt or address error between it and its
            // branch).
            self.delay_target = -1;
            if tables.slot_illegal[op as usize] != 0 {
                // HM 4.5.3: decoded in the slot; the saved PC is the branch target.
                self.exception(VECTOR_SLOT_ILLEGAL, target as u32, -1, ILLEGAL, -1);
                self.p_pc = self.pc;
                return self.clock - start;
            }
            self.pc = target as u32;
        } else {
            self.pc = pc + 2;
        }
        let plain = kind == KIND_PLAIN;
        self.m_plan = Some(plan);
        self.m_split = if new && stall != 0 && plain { stall } else { -1 };
        self.p_ma_i = 0;
        self.p_ma_left = plan.mas.len();
        self.dispatch(tables.handler[op as usize], op);
        while self.p_ma_left != 0 {
            self.ma_next_middle(); // an MA with no data access: the multiplier's, a fault's
        }
        if self.i_open >= 0 {
            self.ma_close_middle();
        }
        let mut states = if plain { 1 + stall } else { tables.states[op as usize] };
        if target < 0 {
            if kind == KIND_COND {
                if self.pc != pc + 2 {
                    states += 2; // BT/BF taken: 3 states (PM table A.50)
                }
            } else if kind == KIND_COND_DELAYED && self.delay_target >= 0 {
                states += 1; // BT/S, BF/S taken: 2 states (PM table A.50)
            }
        }
        self.clock = ex + states + self.i_extra;
        self.i_extra = 0;
        self.m_plan = None;
        let mas = &plan.mas;
        self.p_lu_slot = if mas.last() == Some(&(1 + stall)) { 1 } else { 0 };
        self.p_lu_dest = tables.load_dest[op as usize];
        self.no_interrupt = tables.blocks[op as usize] != 0;
        if target < 0 && self.sleeping && self.power.sbycr & 0x80 != 0 {
            self.enter_standby(); // as the pipeline level (core.rs)
        }
        self.p_pc = self.pc;
        self.clock - start
    }

    /// ``ma_next`` at this level: close the open MA, open the next in its own slot.
    pub(crate) fn ma_next_middle(&mut self) {
        let Some(plan) = self.m_plan else {
            self.ma_next_instruction();
            return;
        };
        if self.i_open >= 0 {
            self.ma_close_middle();
        }
        let slot = plan.mas[self.p_ma_i];
        self.p_ma_i += 1;
        self.p_ma_left -= 1;
        self.clock = self.p_ex + slot + self.i_extra;
        self.i_open = self.clock;
    }

    /// Fix the open MA's states: its access's, or the wait for the multiplier.
    fn ma_close_middle(&mut self) {
        let plan = self.m_plan.unwrap();
        let index = self.p_ma_i - 1;
        let opened = self.i_open;
        let mut took = (self.clock - opened).max(1);
        if index as i64 == plan.mul {
            // PM 7.7.2: extended until the running mm ends; then its own begins.
            took = took.max(self.p_mm_end - opened);
            if plan.mm != 0 {
                self.p_mm_end = opened + took + plan.mm;
            }
        }
        self.i_extra += took - 1;
        if plan.mas[index] == self.m_split {
            self.i_extra += 1; // PM 7.4: a longword's fetch in the same slot
        }
        self.i_open = -1;
    }

    /// ``exception`` at this level: the instruction level's sequence, and nothing of the
    /// instruction before it left for the handler's first. docs/middle-level.md has the
    /// accesses in PM figure 7.95's own slots, tried and not kept.
    pub(crate) fn exception_middle(&mut self, vector: u32, saved_pc: u32, level: i64, sequence: usize, external: i64) {
        self.exception_instruction(vector, saved_pc, level, sequence, external);
        self.p_lu_slot = 0;
    }
}
