// SPDX-License-Identifier: MIT
//! Logic operations: AND, OR, XOR, NOT, TST, their GBR-indexed memory forms, and TAS.B.
//!
//! sh2-python's `_logic.py`. PM 6.5, 6.44, 6.45, 6.66, 6.68, 6.69. The ``#imm`` forms take
//! the 8-bit immediate zero-extended (PM 6.5: "#imm ... zero-extended"). The ``.B
//! #imm,@(R0,GBR)`` forms read the byte at GBR + R0, operate, and (except TST.B) write it
//! back: a read-modify-write of two bus cycles (PM 7.7.3, figure 7.75).
//!
//! ``TAS.B @Rn`` reads the byte "cache-through even when the cache area is accessed",
//! sets T when it is 0, and writes it back with bit 7 set, updating a cache line that
//! holds it (HM 8.4.4, figure 8.7); on the bus it is a read then a write.

use crate::arith::T;
use crate::bus::{Bus, THROUGH, WRITE};
use crate::cpu::Sh7604;

impl<B: Bus> Sh7604<B> {
    /// AND Rm,Rn -- Rn & Rm -> Rn (PM 6.5).
    pub(crate) fn op_and(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] &= self.r[((op >> 4) & 15) as usize];
    }

    /// AND #imm,R0 -- R0 & the zero-extended immediate -> R0 (PM 6.5).
    pub(crate) fn op_and_imm(&mut self, op: u32) {
        self.r[0] &= op & 0xFF;
    }

    /// AND.B #imm,@(R0,GBR) -- (R0 + GBR) & imm -> (R0 + GBR) (PM 6.5).
    pub(crate) fn op_and_b(&mut self, op: u32) {
        let address = self.r[0].wrapping_add(self.gbr);
        let value = self.read8(address) & (op & 0xFF);
        self.write8(address, value);
    }

    /// OR Rm,Rn -- Rn | Rm -> Rn (PM 6.45).
    pub(crate) fn op_or(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] |= self.r[((op >> 4) & 15) as usize];
    }

    /// OR #imm,R0 -- R0 | the zero-extended immediate -> R0 (PM 6.45).
    pub(crate) fn op_or_imm(&mut self, op: u32) {
        self.r[0] |= op & 0xFF;
    }

    /// OR.B #imm,@(R0,GBR) -- (R0 + GBR) | imm -> (R0 + GBR) (PM 6.45).
    pub(crate) fn op_or_b(&mut self, op: u32) {
        let address = self.r[0].wrapping_add(self.gbr);
        let value = self.read8(address) | (op & 0xFF);
        self.write8(address, value);
    }

    /// XOR Rm,Rn -- Rn ^ Rm -> Rn (PM 6.69).
    pub(crate) fn op_xor(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] ^= self.r[((op >> 4) & 15) as usize];
    }

    /// XOR #imm,R0 -- R0 ^ the zero-extended immediate -> R0 (PM 6.69).
    pub(crate) fn op_xor_imm(&mut self, op: u32) {
        self.r[0] ^= op & 0xFF;
    }

    /// XOR.B #imm,@(R0,GBR) -- (R0 + GBR) ^ imm -> (R0 + GBR) (PM 6.69).
    pub(crate) fn op_xor_b(&mut self, op: u32) {
        let address = self.r[0].wrapping_add(self.gbr);
        let value = self.read8(address) ^ (op & 0xFF);
        self.write8(address, value);
    }

    /// NOT Rm,Rn -- ~Rm -> Rn (PM 6.44).
    pub(crate) fn op_not(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = !self.r[((op >> 4) & 15) as usize];
    }

    /// TST Rm,Rn -- T = 1 when Rn & Rm is 0 (PM 6.68).
    pub(crate) fn op_tst(&mut self, op: u32) {
        let zero = self.r[((op >> 8) & 15) as usize] & self.r[((op >> 4) & 15) as usize] == 0;
        self.sr = if zero { self.sr | T } else { self.sr & !T };
    }

    /// TST #imm,R0 -- T = 1 when R0 & the zero-extended immediate is 0 (PM 6.68).
    pub(crate) fn op_tst_imm(&mut self, op: u32) {
        let zero = self.r[0] & op & 0xFF == 0;
        self.sr = if zero { self.sr | T } else { self.sr & !T };
    }

    /// TST.B #imm,@(R0,GBR) -- T = 1 when (R0 + GBR) & imm is 0 (PM 6.68).
    pub(crate) fn op_tst_b(&mut self, op: u32) {
        let address = self.r[0].wrapping_add(self.gbr);
        let zero = self.read8(address) & op & 0xFF == 0;
        self.sr = if zero { self.sr | T } else { self.sr & !T };
    }

    /// TAS.B @Rn -- T = 1 when (Rn) is 0; bit 7 of (Rn) set (PM 6.66; HM 8.4.4).
    pub(crate) fn op_tas_b(&mut self, op: u32) {
        let address = self.r[((op >> 8) & 15) as usize];
        let space = address >> 29;
        let value;
        if space == 0 || space == 1 {
            // HM 8.4.4: the read is cache-through whatever the area; the write goes
            // through and updates a hit line. Each is one of its MAs (PM figure 7.76).
            if self.p_ma_left != 0 {
                self.ma_next();
            }
            if self.observe {
                self.bus.observe(address, 8, THROUGH);
            }
            value = self.bus_read(address, 8, THROUGH);
            if self.p_ma_left != 0 {
                self.ma_next();
            }
            if self.observe {
                self.bus.observe(address, 8, WRITE);
            }
            if space == 0 && self.cache.enabled {
                self.cache.write_hit(address, 8, value | 0x80);
            }
            self.bus_write(address, 8, value | 0x80, THROUGH);
        } else {
            // HM table 4.6: TAS.B on the purge, address-array, data-array or I/O
            // spaces is an address error.
            self.address_error = true;
            value = 1;
        }
        self.sr = if value == 0 { self.sr | T } else { self.sr & !T };
    }
}
