// SPDX-License-Identifier: MIT
//! Data transfer instructions: MOV in all its addressing modes, MOVA, MOVT, SWAP, XTRCT.
//!
//! sh2-python's `_transfer.py`. PM 6.32-6.37, 6.65, 6.70. Loads of bytes and words
//! sign-extend into the register (PM 6.32: "the loaded data is sign-extended to 32
//! bits"). The ``@Rm+`` loads increment Rm after the read and the ``@-Rn`` stores
//! decrement Rn before the write; when the loaded register is the address register
//! itself (``MOV.L @Rm+,Rm``) the loaded value wins (PM 6.32's code: ``R[n]=...; if
//! (n!=m) R[m]+=4;``). A store of the address register through ``@-Rn`` (``MOV.L
//! Rn,@-Rn``) stores its value from before the decrement (PM 6.32's code:
//! ``Write_Long(R[n]-4,R[m]); R[n]-=4;``).
//!
//! PC-relative forms use ``self.pc + 2``: the instruction's address + 4, or the branch
//! target + 2 in a delay slot (U1). The longword forms clear the PC's low two bits first
//! (PM 6.33: "(disp x 4 + PC) & H'FFFFFFFC" is written ``PC & 0xFFFFFFFC``).

use crate::bus::Bus;
use crate::cpu::Sh7604;

fn sext8(value: u32) -> u32 {
    if value & 0x80 != 0 {
        value | 0xFFFFFF00
    } else {
        value
    }
}

fn sext16(value: u32) -> u32 {
    if value & 0x8000 != 0 {
        value | 0xFFFF0000
    } else {
        value
    }
}

impl<B: Bus> Sh7604<B> {
    // -- register to register ------------------------------------------------------

    /// MOV Rm,Rn -- Rm -> Rn (PM 6.32).
    pub(crate) fn op_mov(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.r[((op >> 4) & 15) as usize];
    }

    /// MOV #imm,Rn -- the sign-extended 8-bit immediate -> Rn (PM 6.33).
    pub(crate) fn op_mov_imm(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = sext8(op & 0xFF);
    }

    /// MOVA @(disp,PC),R0 -- disp x 4 + (PC & ~3) -> R0 (PM 6.36; U1 in a slot).
    pub(crate) fn op_mova(&mut self, op: u32) {
        self.r[0] = (self.pc.wrapping_add(2) & !3).wrapping_add((op & 0xFF) << 2);
    }

    /// MOVT Rn -- T -> Rn (PM 6.37).
    pub(crate) fn op_movt(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.sr & 1;
    }

    /// SWAP.B Rm,Rn -- Rm with the two bytes of its lower word swapped -> Rn (PM 6.65).
    pub(crate) fn op_swap_b(&mut self, op: u32) {
        let v = self.r[((op >> 4) & 15) as usize];
        self.r[((op >> 8) & 15) as usize] = (v & 0xFFFF0000) | ((v & 0xFF) << 8) | ((v >> 8) & 0xFF);
    }

    /// SWAP.W Rm,Rn -- Rm with its two words swapped -> Rn (PM 6.65).
    pub(crate) fn op_swap_w(&mut self, op: u32) {
        let v = self.r[((op >> 4) & 15) as usize];
        self.r[((op >> 8) & 15) as usize] = ((v & 0xFFFF) << 16) | (v >> 16);
    }

    /// XTRCT Rm,Rn -- the middle 32 bits of Rm:Rn -> Rn (PM 6.70).
    pub(crate) fn op_xtrct(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        self.r[n] = ((self.r[((op >> 4) & 15) as usize] & 0xFFFF) << 16) | (self.r[n] >> 16);
    }

    // -- loads --------------------------------------------------------------------------

    /// MOV.W @(disp,PC),Rn -- the word at disp x 2 + PC, sign-extended -> Rn (PM 6.33).
    pub(crate) fn op_mov_w_load_pc(&mut self, op: u32) {
        let address = self.pc.wrapping_add(2).wrapping_add((op & 0xFF) << 1);
        self.r[((op >> 8) & 15) as usize] = sext16(self.read16(address));
    }

    /// MOV.L @(disp,PC),Rn -- the longword at disp x 4 + (PC & ~3) -> Rn (PM 6.33).
    pub(crate) fn op_mov_l_load_pc(&mut self, op: u32) {
        let address = (self.pc.wrapping_add(2) & !3).wrapping_add((op & 0xFF) << 2);
        self.r[((op >> 8) & 15) as usize] = self.read32(address);
    }

    /// MOV.B @Rm,Rn -- the byte at Rm, sign-extended -> Rn (PM 6.32).
    pub(crate) fn op_mov_b_load(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = sext8(self.read8(self.r[((op >> 4) & 15) as usize]));
    }

    /// MOV.W @Rm,Rn -- the word at Rm, sign-extended -> Rn (PM 6.32).
    pub(crate) fn op_mov_w_load(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = sext16(self.read16(self.r[((op >> 4) & 15) as usize]));
    }

    /// MOV.L @Rm,Rn -- the longword at Rm -> Rn (PM 6.32).
    pub(crate) fn op_mov_l_load(&mut self, op: u32) {
        self.r[((op >> 8) & 15) as usize] = self.read32(self.r[((op >> 4) & 15) as usize]);
    }

    /// MOV.B @Rm+,Rn -- the byte at Rm, sign-extended -> Rn; Rm + 1 -> Rm (PM 6.32).
    pub(crate) fn op_mov_b_load_postinc(&mut self, op: u32) {
        let (n, m) = (((op >> 8) & 15) as usize, ((op >> 4) & 15) as usize);
        let value = sext8(self.read8(self.r[m]));
        if n != m {
            self.r[m] = self.r[m].wrapping_add(1);
        }
        self.r[n] = value;
    }

    /// MOV.W @Rm+,Rn -- the word at Rm, sign-extended -> Rn; Rm + 2 -> Rm (PM 6.32).
    pub(crate) fn op_mov_w_load_postinc(&mut self, op: u32) {
        let (n, m) = (((op >> 8) & 15) as usize, ((op >> 4) & 15) as usize);
        let value = sext16(self.read16(self.r[m]));
        if n != m {
            self.r[m] = self.r[m].wrapping_add(2);
        }
        self.r[n] = value;
    }

    /// MOV.L @Rm+,Rn -- the longword at Rm -> Rn; Rm + 4 -> Rm (PM 6.32).
    pub(crate) fn op_mov_l_load_postinc(&mut self, op: u32) {
        let (n, m) = (((op >> 8) & 15) as usize, ((op >> 4) & 15) as usize);
        let value = self.read32(self.r[m]);
        if n != m {
            self.r[m] = self.r[m].wrapping_add(4);
        }
        self.r[n] = value;
    }

    /// MOV.B @(disp,Rm),R0 -- the byte at disp + Rm, sign-extended -> R0 (PM 6.35).
    pub(crate) fn op_mov_b_load_disp(&mut self, op: u32) {
        let address = self.r[((op >> 4) & 15) as usize].wrapping_add(op & 15);
        self.r[0] = sext8(self.read8(address));
    }

    /// MOV.W @(disp,Rm),R0 -- the word at disp x 2 + Rm, sign-extended -> R0 (PM 6.35).
    pub(crate) fn op_mov_w_load_disp(&mut self, op: u32) {
        let address = self.r[((op >> 4) & 15) as usize].wrapping_add((op & 15) << 1);
        self.r[0] = sext16(self.read16(address));
    }

    /// MOV.L @(disp,Rm),Rn -- the longword at disp x 4 + Rm -> Rn (PM 6.35).
    pub(crate) fn op_mov_l_load_disp(&mut self, op: u32) {
        let address = self.r[((op >> 4) & 15) as usize].wrapping_add((op & 15) << 2);
        self.r[((op >> 8) & 15) as usize] = self.read32(address);
    }

    /// MOV.B @(R0,Rm),Rn -- the byte at R0 + Rm, sign-extended -> Rn (PM 6.32).
    pub(crate) fn op_mov_b_load_indexed(&mut self, op: u32) {
        let address = self.r[0].wrapping_add(self.r[((op >> 4) & 15) as usize]);
        self.r[((op >> 8) & 15) as usize] = sext8(self.read8(address));
    }

    /// MOV.W @(R0,Rm),Rn -- the word at R0 + Rm, sign-extended -> Rn (PM 6.32).
    pub(crate) fn op_mov_w_load_indexed(&mut self, op: u32) {
        let address = self.r[0].wrapping_add(self.r[((op >> 4) & 15) as usize]);
        self.r[((op >> 8) & 15) as usize] = sext16(self.read16(address));
    }

    /// MOV.L @(R0,Rm),Rn -- the longword at R0 + Rm -> Rn (PM 6.32).
    pub(crate) fn op_mov_l_load_indexed(&mut self, op: u32) {
        let address = self.r[0].wrapping_add(self.r[((op >> 4) & 15) as usize]);
        self.r[((op >> 8) & 15) as usize] = self.read32(address);
    }

    /// MOV.B @(disp,GBR),R0 -- the byte at disp + GBR, sign-extended -> R0 (PM 6.34).
    pub(crate) fn op_mov_b_load_gbr(&mut self, op: u32) {
        self.r[0] = sext8(self.read8(self.gbr.wrapping_add(op & 0xFF)));
    }

    /// MOV.W @(disp,GBR),R0 -- the word at disp x 2 + GBR, sign-extended -> R0 (PM 6.34).
    pub(crate) fn op_mov_w_load_gbr(&mut self, op: u32) {
        self.r[0] = sext16(self.read16(self.gbr.wrapping_add((op & 0xFF) << 1)));
    }

    /// MOV.L @(disp,GBR),R0 -- the longword at disp x 4 + GBR -> R0 (PM 6.34).
    pub(crate) fn op_mov_l_load_gbr(&mut self, op: u32) {
        self.r[0] = self.read32(self.gbr.wrapping_add((op & 0xFF) << 2));
    }

    // -- stores ---------------------------------------------------------------------------

    /// MOV.B Rm,@Rn -- the low byte of Rm -> the byte at Rn (PM 6.32).
    pub(crate) fn op_mov_b_store(&mut self, op: u32) {
        self.write8(self.r[((op >> 8) & 15) as usize], self.r[((op >> 4) & 15) as usize]);
    }

    /// MOV.W Rm,@Rn -- the low word of Rm -> the word at Rn (PM 6.32).
    pub(crate) fn op_mov_w_store(&mut self, op: u32) {
        self.write16(self.r[((op >> 8) & 15) as usize], self.r[((op >> 4) & 15) as usize]);
    }

    /// MOV.L Rm,@Rn -- Rm -> the longword at Rn (PM 6.32).
    pub(crate) fn op_mov_l_store(&mut self, op: u32) {
        self.write32(self.r[((op >> 8) & 15) as usize], self.r[((op >> 4) & 15) as usize]);
    }

    /// MOV.B Rm,@-Rn -- Rn - 1 -> Rn; the low byte of Rm -> the byte at Rn (PM 6.32).
    pub(crate) fn op_mov_b_store_predec(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let value = self.r[((op >> 4) & 15) as usize];
        self.r[n] = self.r[n].wrapping_sub(1);
        self.write8(self.r[n], value);
    }

    /// MOV.W Rm,@-Rn -- Rn - 2 -> Rn; the low word of Rm -> the word at Rn (PM 6.32).
    pub(crate) fn op_mov_w_store_predec(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let value = self.r[((op >> 4) & 15) as usize];
        self.r[n] = self.r[n].wrapping_sub(2);
        self.write16(self.r[n], value);
    }

    /// MOV.L Rm,@-Rn -- Rn - 4 -> Rn; Rm -> the longword at Rn (PM 6.32).
    pub(crate) fn op_mov_l_store_predec(&mut self, op: u32) {
        let n = ((op >> 8) & 15) as usize;
        let value = self.r[((op >> 4) & 15) as usize];
        self.r[n] = self.r[n].wrapping_sub(4);
        self.write32(self.r[n], value);
    }

    /// MOV.B R0,@(disp,Rn) -- the low byte of R0 -> the byte at disp + Rn (PM 6.35).
    pub(crate) fn op_mov_b_store_disp(&mut self, op: u32) {
        self.write8(self.r[((op >> 4) & 15) as usize].wrapping_add(op & 15), self.r[0]);
    }

    /// MOV.W R0,@(disp,Rn) -- the low word of R0 -> the word at disp x 2 + Rn (PM 6.35).
    pub(crate) fn op_mov_w_store_disp(&mut self, op: u32) {
        self.write16(self.r[((op >> 4) & 15) as usize].wrapping_add((op & 15) << 1), self.r[0]);
    }

    /// MOV.L Rm,@(disp,Rn) -- Rm -> the longword at disp x 4 + Rn (PM 6.35).
    pub(crate) fn op_mov_l_store_disp(&mut self, op: u32) {
        let address = self.r[((op >> 8) & 15) as usize].wrapping_add((op & 15) << 2);
        self.write32(address, self.r[((op >> 4) & 15) as usize]);
    }

    /// MOV.B Rm,@(R0,Rn) -- the low byte of Rm -> the byte at R0 + Rn (PM 6.32).
    pub(crate) fn op_mov_b_store_indexed(&mut self, op: u32) {
        self.write8(self.r[0].wrapping_add(self.r[((op >> 8) & 15) as usize]), self.r[((op >> 4) & 15) as usize]);
    }

    /// MOV.W Rm,@(R0,Rn) -- the low word of Rm -> the word at R0 + Rn (PM 6.32).
    pub(crate) fn op_mov_w_store_indexed(&mut self, op: u32) {
        self.write16(self.r[0].wrapping_add(self.r[((op >> 8) & 15) as usize]), self.r[((op >> 4) & 15) as usize]);
    }

    /// MOV.L Rm,@(R0,Rn) -- Rm -> the longword at R0 + Rn (PM 6.32).
    pub(crate) fn op_mov_l_store_indexed(&mut self, op: u32) {
        self.write32(self.r[0].wrapping_add(self.r[((op >> 8) & 15) as usize]), self.r[((op >> 4) & 15) as usize]);
    }

    /// MOV.B R0,@(disp,GBR) -- the low byte of R0 -> the byte at disp + GBR (PM 6.34).
    pub(crate) fn op_mov_b_store_gbr(&mut self, op: u32) {
        self.write8(self.gbr.wrapping_add(op & 0xFF), self.r[0]);
    }

    /// MOV.W R0,@(disp,GBR) -- the low word of R0 -> the word at disp x 2 + GBR (PM 6.34).
    pub(crate) fn op_mov_w_store_gbr(&mut self, op: u32) {
        self.write16(self.gbr.wrapping_add((op & 0xFF) << 1), self.r[0]);
    }

    /// MOV.L R0,@(disp,GBR) -- R0 -> the longword at disp x 4 + GBR (PM 6.34).
    pub(crate) fn op_mov_l_store_gbr(&mut self, op: u32) {
        self.write32(self.gbr.wrapping_add((op & 0xFF) << 2), self.r[0]);
    }
}
