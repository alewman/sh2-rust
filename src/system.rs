// SPDX-License-Identifier: MIT
//! System control: CLRT, SETT, CLRMAC, NOP, LDC, LDS, STC, STS (and their .L forms), RTE,
//! SLEEP, TRAPA.
//!
//! sh2-python's `_system.py`. PM 6.14-6.15, 6.27-6.28, 6.43, 6.50, 6.52, 6.59-6.61, 6.67.
//! SR keeps only its defined bits, M Q I3-I0 S T (``SR_MASK``; PM 2.2: the others "always
//! read 0 ... write 0"). After LDC, LDC.L, STC, STC.L, LDS, LDS.L, STS and STS.L no
//! interrupt is accepted before the next instruction (HM 4.6.2); ``cpu.rs`` marks them in
//! ``blocks_interrupt`` and ``step()`` applies it, so the handlers here need not.

use crate::arith::T;
use crate::bus::Bus;
use crate::cpu::Sh7604;

pub const SR_MASK: u32 = 0x3F3;

impl<B: Bus> Sh7604<B> {
    /// CLRT -- 0 -> T (PM 6.15).
    pub(crate) fn op_clrt(&mut self, _op: u32) {
        self.sr &= !T;
    }

    /// SETT -- 1 -> T (PM 6.52).
    pub(crate) fn op_sett(&mut self, _op: u32) {
        self.sr |= T;
    }

    /// CLRMAC -- 0 -> MACH, MACL (PM 6.14).
    pub(crate) fn op_clrmac(&mut self, _op: u32) {
        self.mach = 0;
        self.macl = 0;
    }

    /// NOP -- no operation (PM 6.43).
    pub(crate) fn op_nop(&mut self, _op: u32) {}

    // -- LDC / STC: SR, GBR, VBR (PM 6.27, 6.60) ------------------------------------

    /// LDC Rm,SR -- Rm -> SR (PM 6.27).
    pub(crate) fn op_ldc_sr(&mut self, op: u32) {
        self.sr = self.r[((op >> 8) & 15) as usize] & SR_MASK;
    }

    /// LDC Rm,GBR -- Rm -> GBR (PM 6.27).
    pub(crate) fn op_ldc_gbr(&mut self, op: u32) {
        self.gbr = self.r[((op >> 8) & 15) as usize];
    }

    /// LDC Rm,VBR -- Rm -> VBR (PM 6.27).
    pub(crate) fn op_ldc_vbr(&mut self, op: u32) {
        self.vbr = self.r[((op >> 8) & 15) as usize];
    }

    /// LDC.L @Rm+,SR -- (Rm) -> SR; Rm + 4 -> Rm (PM 6.27).
    pub(crate) fn op_ldc_l_sr(&mut self, op: u32) {
        let m = ((op >> 8) & 15) as usize;
        let value = self.read32(self.r[m]);
        self.r[m] = self.r[m].wrapping_add(4);
        self.sr = value & SR_MASK;
    }

    /// LDC.L @Rm+,GBR -- (Rm) -> GBR; Rm + 4 -> Rm (PM 6.27).
    pub(crate) fn op_ldc_l_gbr(&mut self, op: u32) {
        let m = ((op >> 8) & 15) as usize;
        let value = self.read32(self.r[m]);
        self.r[m] = self.r[m].wrapping_add(4);
        self.gbr = value;
    }

    /// LDC.L @Rm+,VBR -- (Rm) -> VBR; Rm + 4 -> Rm (PM 6.27).
    pub(crate) fn op_ldc_l_vbr(&mut self, op: u32) {
        let m = ((op >> 8) & 15) as usize;
        let value = self.read32(self.r[m]);
        self.r[m] = self.r[m].wrapping_add(4);
        self.vbr = value;
    }

    /// STC SR,Rn -- SR -> Rn (PM 6.60).
    pub(crate) fn op_stc_sr(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.sr;
    }

    /// STC GBR,Rn -- GBR -> Rn (PM 6.60).
    pub(crate) fn op_stc_gbr(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.gbr;
    }

    /// STC VBR,Rn -- VBR -> Rn (PM 6.60).
    pub(crate) fn op_stc_vbr(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.vbr;
    }

    fn push(&mut self, op: u32, value: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.r[n] = self.r[n].wrapping_sub(4);
        self.write32(self.r[n], value);
    }

    /// STC.L SR,@-Rn -- Rn - 4 -> Rn; SR -> (Rn) (PM 6.60).
    pub(crate) fn op_stc_l_sr(&mut self, op: u32) {
        self.push(op, self.sr);
    }

    /// STC.L GBR,@-Rn -- Rn - 4 -> Rn; GBR -> (Rn) (PM 6.60).
    pub(crate) fn op_stc_l_gbr(&mut self, op: u32) {
        self.push(op, self.gbr);
    }

    /// STC.L VBR,@-Rn -- Rn - 4 -> Rn; VBR -> (Rn) (PM 6.60).
    pub(crate) fn op_stc_l_vbr(&mut self, op: u32) {
        self.push(op, self.vbr);
    }

    // -- LDS / STS: MACH, MACL, PR (PM 6.28, 6.61) -------------------------------------

    /// LDS Rm,MACH -- Rm -> MACH (PM 6.28).
    pub(crate) fn op_lds_mach(&mut self, op: u32) {
        self.mach = self.r[((op >> 8) & 15) as usize];
    }

    /// LDS Rm,MACL -- Rm -> MACL (PM 6.28).
    pub(crate) fn op_lds_macl(&mut self, op: u32) {
        self.macl = self.r[((op >> 8) & 15) as usize];
    }

    /// LDS Rm,PR -- Rm -> PR (PM 6.28).
    pub(crate) fn op_lds_pr(&mut self, op: u32) {
        self.pr = self.r[((op >> 8) & 15) as usize];
    }

    fn pop(&mut self, op: u32) -> u32 {
        let m = ((op >> 8) & 15) as usize;
        let value = self.read32(self.r[m]);
        self.r[m] = self.r[m].wrapping_add(4);
        value
    }

    /// LDS.L @Rm+,MACH -- (Rm) -> MACH; Rm + 4 -> Rm (PM 6.28).
    pub(crate) fn op_lds_l_mach(&mut self, op: u32) {
        self.mach = self.pop(op);
    }

    /// LDS.L @Rm+,MACL -- (Rm) -> MACL; Rm + 4 -> Rm (PM 6.28).
    pub(crate) fn op_lds_l_macl(&mut self, op: u32) {
        self.macl = self.pop(op);
    }

    /// LDS.L @Rm+,PR -- (Rm) -> PR; Rm + 4 -> Rm (PM 6.28).
    pub(crate) fn op_lds_l_pr(&mut self, op: u32) {
        self.pr = self.pop(op);
    }

    /// STS MACH,Rn -- MACH -> Rn (PM 6.61).
    pub(crate) fn op_sts_mach(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.mach;
    }

    /// STS MACL,Rn -- MACL -> Rn (PM 6.61).
    pub(crate) fn op_sts_macl(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.macl;
    }

    /// STS PR,Rn -- PR -> Rn (PM 6.61).
    pub(crate) fn op_sts_pr(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.pr;
    }

    /// STS.L MACH,@-Rn -- Rn - 4 -> Rn; MACH -> (Rn) (PM 6.61).
    pub(crate) fn op_sts_l_mach(&mut self, op: u32) {
        self.push(op, self.mach);
    }

    /// STS.L MACL,@-Rn -- Rn - 4 -> Rn; MACL -> (Rn) (PM 6.61).
    pub(crate) fn op_sts_l_macl(&mut self, op: u32) {
        self.push(op, self.macl);
    }

    /// STS.L PR,@-Rn -- Rn - 4 -> Rn; PR -> (Rn) (PM 6.61).
    pub(crate) fn op_sts_l_pr(&mut self, op: u32) {
        self.push(op, self.pr);
    }

    // -- RTE, SLEEP, TRAPA ----------------------------------------------------------------

    /// RTE -- delayed branch to the PC popped from the stack; then SR popped (PM 6.50).
    pub(crate) fn op_rte(&mut self, _op: u32) {
        let target = self.read32(self.r[15]);
        self.r[15] = self.r[15].wrapping_add(4);
        let sr = self.read32(self.r[15]);
        self.r[15] = self.r[15].wrapping_add(4);
        self.sr = sr & SR_MASK;
        self.delay_target = target as i64;
    }

    /// SLEEP -- enter sleep (or standby) until an interrupt or reset (PM 6.59; HM 14.3).
    ///
    /// The saved PC of the interrupt that ends it is the instruction after SLEEP. With
    /// SBYCR.SBY = 1 the step that ran it enters standby (``enter_standby``).
    pub(crate) fn op_sleep(&mut self, _op: u32) {
        self.sleeping = true;
    }

    /// TRAPA #imm -- push SR and PC, jump to the vector at VBR + imm x 4 (PM 6.67; HM
    /// 4.5.2).
    ///
    /// The saved PC is the address of the instruction after TRAPA; the jump is not a
    /// delayed branch.
    pub(crate) fn op_trapa(&mut self, op: u32) {
        let pc = self.pc;
        self.enter(op & 0xFF, pc, -1, -1);
    }
}
