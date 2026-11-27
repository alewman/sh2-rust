// SPDX-License-Identifier: MIT
//! The 16-bit free-running timer (FRT): FRC, two output compares with FTOA/FTOB, input
//! capture.
//!
//! sh2-python's `frt.py`. HM chapter 11. FRC counts φ/8, φ/32 or φ/128 (TCR.CKS1-0 = 00,
//! 01, 10) or rising edges on FTCI (11). On each count:
//!
//! - if FRC equalled OCRA, compare match A: FTCSR.OCFA = 1, the FTOA pin takes
//!   TOCR.OLVLA, and with FTCSR.CCLRA = 1 FRC becomes H'0000 instead of counting on (HM
//!   11.4.2, 11.4.3; 11.4.6: "the compare match signal is generated in the last state in
//!   which the values matched (at the timing for updating the count value that matched
//!   the FRC)");
//! - likewise OCRB and OCFB, FTOB and OLVLB (no clear);
//! - if FRC was H'FFFF, it overflows to H'0000 and sets OVF (HM 11.4.7).
//!
//! The CPU reaches FRC, OCRA/OCRB and FICR one byte at a time through the 8-bit TEMP
//! register, upper byte first (HM 11.3): writing the upper byte stores it in TEMP,
//! writing the lower byte writes both; reading the upper byte copies the lower into TEMP.
//!
//! The 32X wires FTOA to IRL0 and its software "bumps" the FRT to toggle it (U17); the
//! board sees FTOA through ``on_ftoa(level, clock)``, called whenever the pin changes.
//!
//! Time is lazy: the module remembers the clock it last caught up to and counts the
//! timer's input clocks since, jumping from event to event (a compare match, an
//! overflow), so a long gap costs a few operations, not one per count. The chip asks
//! ``next_event`` for the clock of the next flag change and calls ``run_until``.
//!
//! Not modelled yet (rung 5): the external clock FTCI and input capture on FTI (the pins
//! exist as ``chip.ftci``/``chip.fti`` but are not sampled), the one-clock input-capture
//! delay of HM figure 11.9, module standby.

use crate::bus::Bus;
use crate::cpu::Sh7604;
use crate::intc::Intc;
use crate::module::{reg, value_of, ModuleState, Register};

pub const DIVIDERS: [i64; 4] = [8, 32, 128, 0]; // TCR.CKS1-0; 0 = external clock (FTCI)
pub const NEVER: i64 = 1 << 62;

pub const ICF: u32 = 0x80;
pub const OCFA: u32 = 0x08;
pub const OCFB: u32 = 0x04;
pub const OVF: u32 = 0x02;
pub const CCLRA: u32 = 0x01;

pub const REGISTERS: [Register; 8] = [
    reg(0xFFFFFE10, "TIER", 8, Some(0x01)),
    reg(0xFFFFFE11, "FTCSR", 8, Some(0x00)),
    reg(0xFFFFFE12, "FRC", 16, Some(0x0000)),
    reg(0xFFFFFE14, "OCRA", 16, Some(0xFFFF)),
    reg(0xFFFFFE14, "OCRB", 16, Some(0xFFFF)),
    reg(0xFFFFFE16, "TCR", 8, Some(0x00)),
    reg(0xFFFFFE17, "TOCR", 8, Some(0xE0)),
    reg(0xFFFFFE18, "FICR", 16, Some(0x0000)),
];

#[derive(Clone, Debug, Default)]
pub struct Frt {
    pub tier: u32,
    pub ftcsr: u32,
    pub frc: i64,
    pub ocra: i64,
    pub ocrb: i64,
    pub tcr: u32,
    pub tocr: u32,
    pub icr: i64,
    pub temp: u32,
    pub ftoa: u32,
    pub ftob: u32,
    /// FTCSR as last read: a flag clears only after being read as 1.
    pub flags_read: u32,
    pub clock: i64,
}

impl Frt {
    pub fn new(clock: i64) -> Frt {
        let mut frt = Frt::default();
        frt.reset(clock);
        frt
    }

    /// ``reset``; ``clock`` is the reference's ``getattr(self.chip, "clock", 0)``.
    pub fn reset(&mut self, clock: i64) {
        self.tier = 0x01;
        self.ftcsr = 0;
        self.frc = 0;
        self.ocra = 0xFFFF;
        self.ocrb = 0xFFFF;
        self.tcr = 0;
        self.tocr = 0xE0;
        self.icr = 0;
        self.temp = 0;
        // FTOA's level from reset to the first compare match A: 0. For the chip HM says
        // so (DOC: HM 11.2.2, "After a reset, FTOA and FTOB output 0 until the first
        // compare match occurs"; appendix A table A.1, FTOA L in both resets; HM 11.7
        // note 6: unreliable at power-on until the oscillator settles). HYPOTHESIS for the
        // 32X, the machine that reads it (the reference's decision B6, 2026-11-25): the 32X
        // ties FTOA to /IRL0, and 19 early titles (Gnu Sierra, Golf betas 2-10, Motocross
        // betas 1-7, Doom betas 2 and 4) run at interrupt mask 0 with FTOA low and stall in
        // an endless level-1 interrupt. Their dev units may have differed (another SH-2
        // revision, U20, or another tie); no 32X is at hand to probe. Kept at the manual's
        // 0 (sh2-python docs/validation.md, "The FTOA reset level").
        self.ftoa = 0;
        self.ftob = 0;
        self.flags_read = 0;
        self.clock = clock;
    }

    pub fn divider(&self) -> i64 {
        DIVIDERS[(self.tcr & 3) as usize]
    }

    /// The clock of the next count that sets a flag or changes a pin, or NEVER.
    pub fn next_event(&self) -> i64 {
        let div = self.divider();
        if div == 0 {
            return NEVER;
        }
        let frc = self.frc;
        let k = ((self.ocra - frc) & 0xFFFF).min((self.ocrb - frc) & 0xFFFF).min(0xFFFF - frc);
        (self.clock.div_euclid(div) + k + 1) * div
    }

    // -- interrupts (HM 11.5, table 11.3) -------------------------------------------

    pub fn requests(&self, intc: &Intc, out: &mut Vec<(u32, u32)>) {
        let level = intc.level("frt");
        if level == 0 {
            return;
        }
        let (tier, ftcsr) = (self.tier, self.ftcsr);
        if tier & 0x80 != 0 && ftcsr & ICF != 0 {
            out.push((level, intc.vector(0xFFFFFE66))); // ICI: VCRC.FICV
        }
        if (tier & 0x08 != 0 && ftcsr & OCFA != 0) || (tier & 0x04 != 0 && ftcsr & OCFB != 0) {
            out.push((level, intc.vector(0xFFFFFE67))); // OCI: VCRC.FOCV
        }
        if tier & 0x02 != 0 && ftcsr & OVF != 0 {
            out.push((level, intc.vector(0xFFFFFE68))); // OVI: VCRD.FOVV
        }
    }

    pub fn state(&self) -> ModuleState {
        vec![
            ("TIER", self.tier as i64),
            ("FTCSR", self.ftcsr as i64),
            ("FRC", self.frc),
            ("OCRA", self.ocra),
            ("OCRB", self.ocrb),
            ("TCR", self.tcr as i64),
            ("TOCR", self.tocr as i64),
            ("FICR", self.icr),
            ("TEMP", self.temp as i64),
            ("FTOA", self.ftoa as i64),
            ("FTOB", self.ftob as i64),
        ]
    }
}

impl<B: Bus> Sh7604<B> {
    // -- counting ---------------------------------------------------------------

    /// Count every timer input clock up to ``clock`` (φ states since reset).
    pub(crate) fn frt_run_until(&mut self, clock: i64) {
        let div = self.frt.divider();
        let last = self.frt.clock;
        self.frt.clock = clock;
        if div == 0 || clock <= last {
            return;
        }
        let mut ticks = clock.div_euclid(div) - last.div_euclid(div);
        while ticks > 0 {
            let mut frc = self.frt.frc;
            // Counts until FRC equals each target; the count after that is the event.
            let k = ((self.frt.ocra - frc) & 0xFFFF).min((self.frt.ocrb - frc) & 0xFFFF).min(0xFFFF - frc);
            if ticks <= k {
                self.frt.frc = (frc + ticks) & 0xFFFF;
                return;
            }
            frc += k;
            ticks -= k + 1;
            self.frt.frc = frc;
            let when = (clock.div_euclid(div) - ticks) * div; // the clock of this event's count
            self.frt_event_count(when);
        }
    }

    fn frt_event_count(&mut self, when: i64) {
        let frc = self.frt.frc;
        let mut flags = 0;
        let mut nxt = (frc + 1) & 0xFFFF;
        if frc == self.frt.ocra {
            flags |= OCFA;
            self.frt_set_ftoa((self.frt.tocr >> 1) & 1, when);
            if self.frt.ftcsr & CCLRA != 0 {
                nxt = 0;
            }
        }
        if frc == self.frt.ocrb {
            flags |= OCFB;
            self.frt_set_ftob(self.frt.tocr & 1, when);
        }
        if frc == 0xFFFF && nxt == 0 {
            flags |= OVF;
        }
        self.frt.frc = nxt;
        if flags & !self.frt.ftcsr != 0 {
            self.frt.ftcsr |= flags;
            self.intc_update();
        }
    }

    fn frt_set_ftoa(&mut self, level: u32, when: i64) {
        if level != self.frt.ftoa {
            self.frt.ftoa = level;
            self.pin_out(|bus, pins| bus.on_ftoa(level, when, pins));
        }
    }

    fn frt_set_ftob(&mut self, level: u32, when: i64) {
        if level != self.frt.ftob {
            self.frt.ftob = level;
            self.pin_out(|bus, pins| bus.on_ftob(level, when, pins));
        }
    }

    // -- registers (HM 11.2, 11.3) ------------------------------------------------------

    pub(crate) fn frt_read8(&mut self, address: u32) -> u32 {
        let clock = self.clock;
        self.frt_run_until(clock);
        let frt = &mut self.frt;
        if address == 0xFFFFFE10 {
            return frt.tier;
        }
        if address == 0xFFFFFE11 {
            frt.flags_read = frt.ftcsr;
            return frt.ftcsr;
        }
        if address == 0xFFFFFE12 || address == 0xFFFFFE14 || address == 0xFFFFFE18 {
            let word = match address {
                0xFFFFFE12 => frt.frc,
                0xFFFFFE18 => frt.icr,
                _ => {
                    if frt.tocr & 0x10 != 0 {
                        frt.ocrb
                    } else {
                        frt.ocra
                    }
                }
            };
            frt.temp = (word & 0xFF) as u32;
            return (word >> 8) as u32;
        }
        if address == 0xFFFFFE13 || address == 0xFFFFFE15 || address == 0xFFFFFE19 {
            return frt.temp;
        }
        if address == 0xFFFFFE16 {
            return frt.tcr;
        }
        if address == 0xFFFFFE17 {
            return frt.tocr;
        }
        0
    }

    pub(crate) fn frt_write8(&mut self, address: u32, value: u32) {
        let clock = self.clock;
        self.frt_run_until(clock);
        if address == 0xFFFFFE10 {
            // ICIE (7), OCIAE (3), OCIBE (2), OVIE (1); bit 0 reads 1 (initial H'01).
            self.frt.tier = (value & 0x8E) | 0x01;
            self.intc_update();
        } else if address == 0xFFFFFE11 {
            // Flags clear only where 0 is written after the flag was read as 1; CCLRA
            // is an ordinary read/write bit (table 11.2 note 1).
            let cleared = !value & self.frt.flags_read & (ICF | OCFA | OCFB | OVF);
            self.frt.ftcsr = (self.frt.ftcsr & !cleared & !CCLRA) | (value & CCLRA);
            self.intc_update();
        } else if address == 0xFFFFFE12 || address == 0xFFFFFE14 {
            self.frt.temp = value;
        } else if address == 0xFFFFFE13 {
            self.frt.frc = ((self.frt.temp << 8) | value) as i64;
        } else if address == 0xFFFFFE15 {
            if self.frt.tocr & 0x10 != 0 {
                self.frt.ocrb = ((self.frt.temp << 8) | value) as i64;
            } else {
                self.frt.ocra = ((self.frt.temp << 8) | value) as i64;
            }
        } else if address == 0xFFFFFE16 {
            // A new clock source starts counting from the current clock.
            self.frt.tcr = value & 0x83;
        } else if address == 0xFFFFFE17 {
            // Bits 7-5 read 1, bits 3-2 read 0 (HM 11.2.7).
            self.frt.tocr = (value & 0x13) | 0xE0;
        }
        self.reschedule();
    }

    pub(crate) fn frt_load_state(&mut self, values: &ModuleState) {
        let frt = &mut self.frt;
        frt.tier = value_of(values, "TIER") as u32;
        frt.ftcsr = value_of(values, "FTCSR") as u32;
        frt.frc = value_of(values, "FRC");
        frt.ocra = value_of(values, "OCRA");
        frt.ocrb = value_of(values, "OCRB");
        frt.tcr = value_of(values, "TCR") as u32;
        frt.tocr = value_of(values, "TOCR") as u32;
        frt.icr = value_of(values, "FICR");
        frt.temp = value_of(values, "TEMP") as u32;
        frt.ftoa = value_of(values, "FTOA") as u32;
        frt.ftob = value_of(values, "FTOB") as u32;
        frt.clock = self.clock;
    }
}

impl Frt {
    /// The clock FRC was last counted to, and FTCSR as last read.
    pub fn internal(&self) -> Vec<i64> {
        vec![self.clock, self.flags_read as i64]
    }

    pub fn load_internal(&mut self, values: &[i64]) {
        self.clock = values[0];
        self.flags_read = values[1] as u32;
    }
}
