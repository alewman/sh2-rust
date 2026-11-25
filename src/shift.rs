// SPDX-License-Identifier: MIT
//! Shifts and rotates: ROTL, ROTR, ROTCL, ROTCR, SHAL, SHAR, SHLL, SHLR, SHLLn, SHLRn.
//!
//! sh2-python's `_shift.py`. PM 6.46-6.58. The one-bit forms move the bit shifted out
//! into T (PM 6.46-6.55, 6.57); the multi-bit forms SHLL2/8/16 and SHLR2/8/16 leave T
//! alone (PM 6.56, 6.58).

use crate::arith::T;
use crate::bus::Bus;
use crate::cpu::Sh7604;

impl<B: Bus> Sh7604<B> {
    /// ROTL Rn -- T <- Rn <- MSB (PM 6.48).
    pub(crate) fn op_rotl(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let msb = self.r[n] >> 31;
        self.r[n] = (self.r[n] << 1) | msb;
        self.sr = (self.sr & !T) | msb;
    }

    /// ROTR Rn -- LSB -> Rn -> T (PM 6.49).
    pub(crate) fn op_rotr(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let lsb = self.r[n] & 1;
        self.r[n] = (self.r[n] >> 1) | (lsb << 31);
        self.sr = (self.sr & !T) | lsb;
    }

    /// ROTCL Rn -- T <- Rn <- T (PM 6.46).
    pub(crate) fn op_rotcl(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let msb = self.r[n] >> 31;
        self.r[n] = (self.r[n] << 1) | (self.sr & T);
        self.sr = (self.sr & !T) | msb;
    }

    /// ROTCR Rn -- T -> Rn -> T (PM 6.47).
    pub(crate) fn op_rotcr(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let lsb = self.r[n] & 1;
        self.r[n] = (self.r[n] >> 1) | ((self.sr & T) << 31);
        self.sr = (self.sr & !T) | lsb;
    }

    /// SHAL Rn -- T <- Rn <- 0 (PM 6.53).
    pub(crate) fn op_shal(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.sr = (self.sr & !T) | (self.r[n] >> 31);
        self.r[n] <<= 1;
    }

    /// SHAR Rn -- MSB -> Rn -> T (PM 6.54).
    pub(crate) fn op_shar(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let v = self.r[n];
        self.sr = (self.sr & !T) | (v & 1);
        self.r[n] = (v >> 1) | (v & 0x80000000);
    }

    /// SHLL Rn -- T <- Rn <- 0 (PM 6.55).
    pub(crate) fn op_shll(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.sr = (self.sr & !T) | (self.r[n] >> 31);
        self.r[n] <<= 1;
    }

    /// SHLR Rn -- 0 -> Rn -> T (PM 6.57).
    pub(crate) fn op_shlr(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.sr = (self.sr & !T) | (self.r[n] & 1);
        self.r[n] >>= 1;
    }

    /// SHLL2 Rn -- Rn << 2 -> Rn (PM 6.56).
    pub(crate) fn op_shll2(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.r[n] <<= 2;
    }

    /// SHLL8 Rn -- Rn << 8 -> Rn (PM 6.56).
    pub(crate) fn op_shll8(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.r[n] <<= 8;
    }

    /// SHLL16 Rn -- Rn << 16 -> Rn (PM 6.56).
    pub(crate) fn op_shll16(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.r[n] <<= 16;
    }

    /// SHLR2 Rn -- Rn >> 2 -> Rn (PM 6.58).
    pub(crate) fn op_shlr2(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] >>= 2;
    }

    /// SHLR8 Rn -- Rn >> 8 -> Rn (PM 6.58).
    pub(crate) fn op_shlr8(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] >>= 8;
    }

    /// SHLR16 Rn -- Rn >> 16 -> Rn (PM 6.58).
    pub(crate) fn op_shlr16(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] >>= 16;
    }
}
