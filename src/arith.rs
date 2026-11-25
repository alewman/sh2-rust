// SPDX-License-Identifier: MIT
//! Arithmetic between registers: ADD, SUB and their carry/overflow forms, CMP, DIV0/DIV1,
//! DT, EXTS/EXTU, NEG/NEGC.
//!
//! sh2-python's `_arith.py`. PM 6.2-6.4, 6.16-6.19, 6.22-6.24, 6.41-6.42, 6.62-6.64 (the
//! multiplier's instructions are in ``multiply.rs``). T is SR bit 0; Q is bit 8 and M
//! bit 9 (PM 2.2). Every result is a 32-bit two's-complement value; comparisons read
//! their operands as signed or unsigned as the mnemonic says (PM 6.16, table 6.x of
//! CMP/cond).

use crate::bus::Bus;
use crate::cpu::Sh7604;

pub const T: u32 = 0x001;
pub const Q: u32 = 0x100;
pub const M: u32 = 0x200;

fn s32(value: u32) -> i64 {
    value as i32 as i64
}

impl<B: Bus> Sh7604<B> {
    pub(crate) fn set_t(&mut self, condition: bool) {
        self.sr = if condition { self.sr | T } else { self.sr & !T };
    }

    // -- addition, subtraction -----------------------------------------------------

    /// ADD Rm,Rn -- Rn + Rm -> Rn (PM 6.2).
    pub(crate) fn op_add(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.r[n] = self.r[n].wrapping_add(self.r[((op >> 4) & 15) as usize]);
    }

    /// ADD #imm,Rn -- Rn + the sign-extended 8-bit immediate -> Rn (PM 6.2).
    pub(crate) fn op_add_imm(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let imm = op & 0xFF;
        self.r[n] = self.r[n].wrapping_add(imm as u8 as i8 as i32 as u32);
    }

    /// ADDC Rm,Rn -- Rn + Rm + T -> Rn, the carry -> T (PM 6.3).
    pub(crate) fn op_addc(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let total = self.r[n] as u64 + self.r[((op >> 4) & 15) as usize] as u64 + (self.sr & T) as u64;
        self.r[n] = total as u32;
        self.set_t(total > 0xFFFF_FFFF);
    }

    /// ADDV Rm,Rn -- Rn + Rm -> Rn, signed overflow -> T (PM 6.4).
    pub(crate) fn op_addv(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let total = s32(self.r[n]) + s32(self.r[((op >> 4) & 15) as usize]);
        self.r[n] = total as u32;
        self.set_t(!(-0x8000_0000..=0x7FFF_FFFF).contains(&total));
    }

    /// SUB Rm,Rn -- Rn - Rm -> Rn (PM 6.62).
    pub(crate) fn op_sub(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.r[n] = self.r[n].wrapping_sub(self.r[((op >> 4) & 15) as usize]);
    }

    /// SUBC Rm,Rn -- Rn - Rm - T -> Rn, the borrow -> T (PM 6.63).
    pub(crate) fn op_subc(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let difference = self.r[n] as i64 - self.r[((op >> 4) & 15) as usize] as i64 - (self.sr & T) as i64;
        self.r[n] = difference as u32;
        self.set_t(difference < 0);
    }

    /// SUBV Rm,Rn -- Rn - Rm -> Rn, signed underflow -> T (PM 6.64).
    pub(crate) fn op_subv(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let difference = s32(self.r[n]) - s32(self.r[((op >> 4) & 15) as usize]);
        self.r[n] = difference as u32;
        self.set_t(!(-0x8000_0000..=0x7FFF_FFFF).contains(&difference));
    }

    /// NEG Rm,Rn -- 0 - Rm -> Rn (PM 6.41).
    pub(crate) fn op_neg(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.r[((op >> 4) & 15) as usize].wrapping_neg();
    }

    /// NEGC Rm,Rn -- 0 - Rm - T -> Rn, the borrow -> T (PM 6.42).
    pub(crate) fn op_negc(&mut self, op: u32) {
        let difference = -(self.r[((op >> 4) & 15) as usize] as i64) - (self.sr & T) as i64;
        self.r[((op >> 8) & 15) as usize] = difference as u32;
        self.set_t(difference < 0);
    }

    /// DT Rn -- Rn - 1 -> Rn; T = 1 when the result is 0 (PM 6.22).
    pub(crate) fn op_dt(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.r[n] = self.r[n].wrapping_sub(1);
        let zero = self.r[n] == 0;
        self.set_t(zero);
    }

    // -- comparisons (PM 6.16) ----------------------------------------------------------

    /// CMP/EQ Rm,Rn -- T = 1 when Rn = Rm (PM 6.16).
    pub(crate) fn op_cmp_eq(&mut self, op: u32) {
        let c = self.r[((op >> 8) & 15) as usize] == self.r[((op >> 4) & 15) as usize];
        self.set_t(c);
    }

    /// CMP/EQ #imm,R0 -- T = 1 when R0 = the sign-extended immediate (PM 6.16).
    pub(crate) fn op_cmp_eq_imm(&mut self, op: u32) {
        let imm = op & 0xFF;
        let c = self.r[0] == if imm & 0x80 != 0 { imm | 0xFFFFFF00 } else { imm };
        self.set_t(c);
    }

    /// CMP/HS Rm,Rn -- T = 1 when Rn >= Rm, unsigned (PM 6.16).
    pub(crate) fn op_cmp_hs(&mut self, op: u32) {
        let c = self.r[((op >> 8) & 15) as usize] >= self.r[((op >> 4) & 15) as usize];
        self.set_t(c);
    }

    /// CMP/GE Rm,Rn -- T = 1 when Rn >= Rm, signed (PM 6.16).
    pub(crate) fn op_cmp_ge(&mut self, op: u32) {
        let c = s32(self.r[((op >> 8) & 15) as usize]) >= s32(self.r[((op >> 4) & 15) as usize]);
        self.set_t(c);
    }

    /// CMP/HI Rm,Rn -- T = 1 when Rn > Rm, unsigned (PM 6.16).
    pub(crate) fn op_cmp_hi(&mut self, op: u32) {
        let c = self.r[((op >> 8) & 15) as usize] > self.r[((op >> 4) & 15) as usize];
        self.set_t(c);
    }

    /// CMP/GT Rm,Rn -- T = 1 when Rn > Rm, signed (PM 6.16).
    pub(crate) fn op_cmp_gt(&mut self, op: u32) {
        let c = s32(self.r[((op >> 8) & 15) as usize]) > s32(self.r[((op >> 4) & 15) as usize]);
        self.set_t(c);
    }

    /// CMP/PZ Rn -- T = 1 when Rn >= 0, signed (PM 6.16).
    pub(crate) fn op_cmp_pz(&mut self, op: u32) {
        let c = self.r[((op >> 8) & 15) as usize] & 0x80000000 == 0;
        self.set_t(c);
    }

    /// CMP/PL Rn -- T = 1 when Rn > 0, signed (PM 6.16).
    pub(crate) fn op_cmp_pl(&mut self, op: u32) {
        let value = self.r[((op >> 8) & 15) as usize];
        self.set_t(value != 0 && value & 0x80000000 == 0);
    }

    /// CMP/STR Rm,Rn -- T = 1 when any byte of Rn equals the same byte of Rm (PM 6.16).
    pub(crate) fn op_cmp_str(&mut self, op: u32) {
        let x = self.r[((op >> 8) & 15) as usize] ^ self.r[((op >> 4) & 15) as usize];
        self.set_t(x & 0xFF000000 == 0 || x & 0x00FF0000 == 0 || x & 0x0000FF00 == 0 || x & 0x000000FF == 0);
    }

    // -- extension -----------------------------------------------------------------------

    /// EXTS.B Rm,Rn -- Rm's low byte, sign-extended -> Rn (PM 6.23).
    pub(crate) fn op_exts_b(&mut self, op: u32) {
        let v = self.r[((op >> 4) & 15) as usize] & 0xFF;
        self.r[((op >> 8) & 15) as usize] = if v & 0x80 != 0 { v | 0xFFFFFF00 } else { v };
    }

    /// EXTS.W Rm,Rn -- Rm's low word, sign-extended -> Rn (PM 6.23).
    pub(crate) fn op_exts_w(&mut self, op: u32) {
        let v = self.r[((op >> 4) & 15) as usize] & 0xFFFF;
        self.r[((op >> 8) & 15) as usize] = if v & 0x8000 != 0 { v | 0xFFFF0000 } else { v };
    }

    /// EXTU.B Rm,Rn -- Rm's low byte, zero-extended -> Rn (PM 6.24).
    pub(crate) fn op_extu_b(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.r[((op >> 4) & 15) as usize] & 0xFF;
    }

    /// EXTU.W Rm,Rn -- Rm's low word, zero-extended -> Rn (PM 6.24).
    pub(crate) fn op_extu_w(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.r[((op >> 4) & 15) as usize] & 0xFFFF;
    }

    // -- division steps ----------------------------------------------------------------

    /// DIV0S Rm,Rn -- Rn's MSB -> Q, Rm's MSB -> M, M xor Q -> T (PM 6.17).
    pub(crate) fn op_div0s(&mut self, op: u32) {
        let q = self.r[((op >> 8) & 15) as usize] >> 31;
        let m = self.r[((op >> 4) & 15) as usize] >> 31;
        self.sr = (self.sr & !(T | Q | M)) | (q << 8) | (m << 9) | (q ^ m);
    }

    /// DIV0U -- 0 -> M, Q, T (PM 6.18).
    pub(crate) fn op_div0u(&mut self, _op: u32) {
        self.sr &= !(T | Q | M);
    }

    /// DIV1 Rm,Rn -- one step of the non-restoring division of Rn by Rm (PM 6.19).
    ///
    /// PM 6.19's code, transcribed: shift Rn left taking T in; subtract Rm when the old
    /// Q equals M, else add it; the new Q is the shifted-out bit, flipped by the
    /// carry or borrow as the four cases say; T = (Q == M).
    pub(crate) fn op_div1(&mut self, op: u32) {
        let (n, m) = (((op >> 8) & 15) as usize, ((op >> 4) & 15) as usize);
        let sr = self.sr;
        let (rn, q, t) = div1_step(self.r[n], self.r[m], sr & T, (sr >> 8) & 1, (sr >> 9) & 1, n == m);
        self.r[n] = rn;
        self.sr = (sr & !(T | Q)) | (q << 8) | t;
    }
}

/// One DIV1 step on plain values (PM 6.19): returns the new (Rn, Q, T).
///
/// Shared by DIV1 and by the DIVU's model of its first division steps (``divu.rs``).
/// ``same`` is DIV1 Rn,Rn, which divides by the shifted value.
pub fn div1_step(rn: u32, rm: u32, t: u32, old_q: u32, mm: u32, same: bool) -> (u32, u32, u32) {
    let mut q = rn >> 31;
    let rn = (rn << 1) | t;
    // PM's code shifts R[n] in place before reading R[m]: DIV1 Rn,Rn divides by the
    // shifted value (MAME agrees; jgenesis reads Rm first: overrides.json).
    let rm = if same { rn } else { rm };
    let result;
    let carry;
    if old_q == mm {
        // Subtract; tmp1 is the borrow (R[n] > tmp0 after the subtraction).
        result = rn.wrapping_sub(rm);
        carry = result > rn;
    } else {
        // Add; tmp1 is the carry (R[n] < tmp0 after the addition).
        result = rn.wrapping_add(rm);
        carry = result < rn;
    }
    // The new Q from the shifted-out bit and the carry/borrow, in PM's four cases.
    let flipped = if old_q == 0 && mm == 0 {
        if q == 0 {
            carry
        } else {
            !carry
        }
    } else if old_q == 0 && mm == 1 {
        if q == 0 {
            !carry
        } else {
            carry
        }
    } else if old_q == 1 && mm == 0 {
        if q == 0 {
            carry
        } else {
            !carry
        }
    } else if q == 0 {
        !carry
    } else {
        carry
    };
    q = flipped as u32;
    (result, q, (q == mm) as u32)
}
