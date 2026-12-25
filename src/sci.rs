// SPDX-License-Identifier: MIT
//! The serial communication interface (SCI): one channel, asynchronous or clocked.
//!
//! sh2-python's `sci.py`. HM chapter 13. The 32X links its two SH-2s' SCIs; the Saturn
//! uses them too. Decided granularity (open decision 10, the recommendation):
//! **byte-level** frames. A byte written to TDR with SCR.TE = 1 is sent when software
//! clears SSR.TDRE (HM 13.3.2), and the board receives it through ``on_txd(byte,
//! clock)``; the board delivers a received byte with ``receive``.
//!
//! Registers (HM 13.2, appendix B): SMR H'FFFFFE00, BRR H'FFFFFE01 (H'FF), SCR
//! H'FFFFFE02, TDR H'FFFFFE03 (H'FF), SSR H'FFFFFE04 (H'84: TDRE and TEND), RDR
//! H'FFFFFE05.
//!
//! Rungs 0-2 send each byte at once (TDRE and TEND set again immediately) and do not
//! model the frame time from SMR/BRR, the clocked mode, multiprocessor bits, or the ERI
//! sources; those belong to rung 5 with a board that uses the link.

use crate::bus::Bus;
use crate::cpu::Sh7604;
use crate::intc::Intc;
use crate::module::{reg, value_of, ModuleState, Register};

pub const TDRE: u32 = 0x80;
pub const RDRF: u32 = 0x40;
pub const ORER: u32 = 0x20;
pub const FER: u32 = 0x10;
pub const PER: u32 = 0x08;
pub const TEND: u32 = 0x04;

pub const REGISTERS: [Register; 6] = [
    reg(0xFFFFFE00, "SMR", 8, Some(0x00)),
    reg(0xFFFFFE01, "BRR", 8, Some(0xFF)),
    reg(0xFFFFFE02, "SCR", 8, Some(0x00)),
    reg(0xFFFFFE03, "TDR", 8, Some(0xFF)),
    reg(0xFFFFFE04, "SSR", 8, Some(0x84)),
    reg(0xFFFFFE05, "RDR", 8, Some(0x00)),
];

#[derive(Clone, Debug, Default)]
pub struct Sci {
    pub smr: u32,
    pub brr: u32,
    pub scr: u32,
    pub tdr: u32,
    pub ssr: u32,
    pub rdr: u32,
    pub ssr_read: u32,
}

impl Sci {
    pub fn new() -> Sci {
        let mut sci = Sci::default();
        sci.reset();
        sci
    }

    pub fn reset(&mut self) {
        self.smr = 0;
        self.brr = 0xFF;
        self.scr = 0;
        self.tdr = 0xFF;
        self.ssr = 0x84;
        self.rdr = 0;
        self.ssr_read = 0;
    }

    /// Standby mode: "all registers" initialized (DOC: HM table 14.3, 13.2).
    pub fn standby(&mut self) {
        self.reset();
    }

    pub fn requests(&self, intc: &Intc, out: &mut Vec<(u32, u32)>) {
        let level = intc.level("sci");
        if level == 0 {
            return;
        }
        let (scr, ssr) = (self.scr, self.ssr);
        if scr & 0x40 != 0 && ssr & (ORER | FER | PER) != 0 {
            out.push((level, intc.vector(0xFFFFFE62))); // ERI: VCRA.SERV
        }
        if scr & 0x40 != 0 && ssr & RDRF != 0 {
            out.push((level, intc.vector(0xFFFFFE63))); // RXI: VCRA.SRXV
        }
        if scr & 0x80 != 0 && ssr & TDRE != 0 {
            out.push((level, intc.vector(0xFFFFFE64))); // TXI: VCRB.STXV
        }
        if scr & 0x04 != 0 && ssr & TEND != 0 {
            out.push((level, intc.vector(0xFFFFFE65))); // TEI: VCRB.STEV
        }
    }

    pub fn read8(&mut self, address: u32) -> u32 {
        if address == 0xFFFFFE04 {
            self.ssr_read = self.ssr;
        }
        match address {
            0xFFFFFE00 => self.smr,
            0xFFFFFE01 => self.brr,
            0xFFFFFE02 => self.scr,
            0xFFFFFE03 => self.tdr,
            0xFFFFFE04 => self.ssr,
            0xFFFFFE05 => self.rdr,
            _ => 0xFF,
        }
    }

    pub fn state(&self) -> ModuleState {
        vec![
            ("SMR", self.smr as i64),
            ("BRR", self.brr as i64),
            ("SCR", self.scr as i64),
            ("TDR", self.tdr as i64),
            ("SSR", self.ssr as i64),
            ("RDR", self.rdr as i64),
        ]
    }

    pub fn load_state(&mut self, values: &ModuleState) {
        self.smr = value_of(values, "SMR") as u32;
        self.brr = value_of(values, "BRR") as u32;
        self.scr = value_of(values, "SCR") as u32;
        self.tdr = value_of(values, "TDR") as u32;
        self.ssr = value_of(values, "SSR") as u32;
        self.rdr = value_of(values, "RDR") as u32;
    }

    /// SSR as last read (its flags clear only after being read as 1).
    pub fn internal(&self) -> Vec<i64> {
        vec![self.ssr_read as i64]
    }

    pub fn load_internal(&mut self, values: &[i64]) {
        self.ssr_read = values[0] as u32;
    }
}

impl<B: Bus> Sh7604<B> {
    /// A byte arrives on RxD: RDR, SSR.RDRF (ORER if RDRF was still set; HM 13.3.2).
    pub fn sci_receive(&mut self, byte: u32) {
        if self.sci.scr & 0x10 == 0 {
            // RE
            return;
        }
        if self.sci.ssr & RDRF != 0 {
            self.sci.ssr |= ORER;
        } else {
            self.sci.rdr = byte & 0xFF;
            self.sci.ssr |= RDRF;
        }
        self.intc_update();
    }

    pub(crate) fn sci_write8(&mut self, address: u32, value: u32) {
        if address == 0xFFFFFE00 {
            self.sci.smr = value;
        } else if address == 0xFFFFFE01 {
            self.sci.brr = value;
        } else if address == 0xFFFFFE02 {
            self.sci.scr = value;
        } else if address == 0xFFFFFE03 {
            self.sci.tdr = value;
        } else if address == 0xFFFFFE04 {
            // TDRE, RDRF, ORER, FER, PER clear only where 0 is written after reading 1;
            // TEND and MPB are read-only; MPBT is read/write (HM 13.2.7).
            let cleared = !value & self.sci.ssr_read & 0xF8;
            self.sci.ssr_read &= !cleared; // a flag set again must be read again
            self.sci.ssr = (self.sci.ssr & !cleared & !0x01) | (value & 0x01);
            if cleared & TDRE != 0 && self.sci.scr & 0x20 != 0 {
                // TE: the byte in TDR goes out
                let (tdr, clock) = (self.sci.tdr, self.clock);
                self.pin_out(|bus, pins| bus.on_txd(tdr, clock, pins));
                self.sci.ssr |= TDRE | TEND;
            }
        }
        self.intc_update();
    }
}
