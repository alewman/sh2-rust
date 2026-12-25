// SPDX-License-Identifier: MIT
//! The watchdog timer (WDT): an 8-bit counter used as a watchdog or an interval timer.
//!
//! sh2-python's `wdt.py`. HM chapter 12. WTCNT counts the clock WTCSR.CKS2-0 selects
//! (φ/2 up to φ/8192) while WTCSR.TME = 1. On overflow (H'FF -> H'00): in interval-timer
//! mode (WT/IT = 0) WTCSR.OVF is set and the ITI interrupt requested; in watchdog mode
//! (WT/IT = 1) RSTCSR.WOVF is set, the WDTOVF pin pulses, and with RSTCSR.RSTE = 1 the
//! chip resets itself; with RSTE = 0 only WTCSR and WTCNT are reset, which stops the
//! timer.
//!
//! Registers (HM 12.2, U16): WTCSR and WTCNT read at H'FFFFFE80 and H'FFFFFE81 but are
//! written only by a **word** write to H'FFFFFE80 whose upper byte is H'A5 (WTCSR) or
//! H'5A (WTCNT); RSTCSR reads at H'FFFFFE83 and is written by a word write to
//! H'FFFFFE82: H'5A to write RSTE/RSTS, H'A5 with a lower byte of H'00 to clear WOVF (HM
//! 12.2.4, figure 12.3).
//!
//! Rungs 0-2 model the counter, the flags, ITI, and ``on_wdtovf``; the self-reset in
//! watchdog mode is reported through ``on_wdtovf`` but does not reset the chip yet (a
//! later rung, with HM 12.3.2's timing).

use crate::bus::Bus;
use crate::cpu::Sh7604;
use crate::intc::Intc;
use crate::module::{reg, value_of, ModuleState, Register};

pub const DIVIDERS: [i64; 8] = [2, 64, 128, 256, 512, 1024, 4096, 8192]; // WTCSR.CKS2-0 (HM 12.2.2)
pub const NEVER: i64 = 1 << 62;

pub const REGISTERS: [Register; 3] = [
    reg(0xFFFFFE80, "WTCSR", 8, Some(0x18)),
    reg(0xFFFFFE81, "WTCNT", 8, Some(0x00)),
    reg(0xFFFFFE83, "RSTCSR", 8, Some(0x1F)),
];

#[derive(Clone, Debug, Default)]
pub struct Wdt {
    pub wtcsr: u32,
    pub wtcnt: i64,
    pub rstcsr: u32,
    /// OVF and WOVF as read since they were last set (0 written clears only those).
    pub ovf_read: i64,
    pub wovf_read: i64,
    pub clock: i64,
}

impl Wdt {
    pub fn new(clock: i64) -> Wdt {
        let mut wdt = Wdt::default();
        wdt.reset(clock);
        wdt
    }

    /// ``reset``; ``clock`` is the reference's ``getattr(self.chip, "clock", 0)``.
    pub fn reset(&mut self, clock: i64) {
        self.wtcsr = 0x18;
        self.wtcnt = 0;
        self.rstcsr = 0x1F;
        self.ovf_read = 0;
        self.wovf_read = 0;
        self.clock = clock;
    }

    /// Standby mode: WTCSR bits 7-5 (OVF, WT/IT, TME) and RSTCSR initialized, WTCSR's
    /// CKS2-0 and WTCNT kept (DOC: HM table 14.3, HM 12.2.2). The count after an NMI that
    /// times the oscillator's settling (HM 12.3.3) is not modelled: the NMI is taken at
    /// once.
    pub fn standby(&mut self, _clock: i64) {
        self.wtcsr &= 0x1F;
        self.rstcsr = 0x1F;
        self.ovf_read = 0;
        self.wovf_read = 0;
    }

    pub fn next_event(&self) -> i64 {
        if self.wtcsr & 0x20 == 0 {
            return NEVER;
        }
        let div = DIVIDERS[(self.wtcsr & 7) as usize];
        (self.clock.div_euclid(div) + (0x100 - self.wtcnt)) * div
    }

    pub fn requests(&self, intc: &Intc, out: &mut Vec<(u32, u32)>) {
        // ITI: interval-timer overflow (HM 12.3.2), level IPRA.WDTIP, vector VCRWDT.WITV.
        let level = intc.level("wdt");
        if level != 0 && self.wtcsr & 0x80 != 0 && self.wtcsr & 0x40 == 0 {
            out.push((level, intc.vector(0xFFFFFEE4)));
        }
    }

    pub fn state(&self) -> ModuleState {
        vec![("WTCSR", self.wtcsr as i64), ("WTCNT", self.wtcnt), ("RSTCSR", self.rstcsr as i64)]
    }
}

impl<B: Bus> Sh7604<B> {
    pub(crate) fn wdt_run_until(&mut self, clock: i64) {
        let last = self.wdt.clock;
        self.wdt.clock = clock;
        if self.wdt.wtcsr & 0x20 == 0 || clock <= last {
            // TME
            return;
        }
        let div = DIVIDERS[(self.wdt.wtcsr & 7) as usize];
        let ticks = clock.div_euclid(div) - last.div_euclid(div);
        let total = self.wdt.wtcnt + ticks;
        if total <= 0xFF {
            self.wdt.wtcnt = total;
            return;
        }
        self.wdt.wtcnt = total & 0xFF;
        let when = (last.div_euclid(div) + (0x100 - (total - ticks))) * div;
        if self.wdt.wtcsr & 0x40 != 0 {
            // watchdog mode
            self.wdt.rstcsr |= 0x80; // WOVF
            if self.wdt.rstcsr & 0x40 == 0 {
                // RSTE = 0. DOC: HM 12.2.3, "LSI not reset internally, but WTCNT and WTCSR
                // reset within WDT" (12.4.5 says it again): the timer stops after one
                // overflow. Until 2026-12-23 it ran on (U16).
                self.wdt.wtcsr = 0x18;
                self.wdt.wtcnt = 0;
                self.wdt.ovf_read = 0;
            }
            self.pin_out(|bus, pins| bus.on_wdtovf(when, pins));
        } else {
            self.wdt.wtcsr |= 0x80; // OVF: interval timer
            self.intc_update();
        }
    }

    pub(crate) fn wdt_read8(&mut self, address: u32) -> u32 {
        let clock = self.clock;
        self.wdt_run_until(clock);
        if address == 0xFFFFFE80 {
            self.wdt.ovf_read = (self.wdt.wtcsr & 0x80) as i64;
            return self.wdt.wtcsr;
        }
        if address == 0xFFFFFE81 {
            return self.wdt.wtcnt as u32;
        }
        if address == 0xFFFFFE83 {
            self.wdt.wovf_read = (self.wdt.rstcsr & 0x80) as i64;
            return self.wdt.rstcsr;
        }
        // H'FFFFFE82: HM 12.2 lists no register read there (RSTCSR reads at H'FFFFFE83).
        // HYPOTHESIS (own choice): 0, like the core's other undocumented reads.
        0
    }

    pub(crate) fn wdt_write(&mut self, address: u32, width: u32, value: u32) {
        // Byte and longword writes are ignored: only the keyed word writes reach the
        // registers (HM 12.2.4, "cannot be written by byte or longword transfer").
        if width != 16 {
            return;
        }
        let clock = self.clock;
        self.wdt_run_until(clock);
        let (key, data) = (value >> 8, value & 0xFF);
        if address == 0xFFFFFE80 {
            if key == 0xA5 {
                // OVF can only be cleared, by 0 written after it was read as 1 (DOC: HM
                // 12.2.2, "Cleared by reading OVF, then writing 0 in OVF"; U16); bits 4-3
                // read 1. Until 2026-12-23 any write of 0 cleared it.
                let mut ovf = self.wdt.wtcsr & 0x80;
                if data & 0x80 == 0 && self.wdt.ovf_read != 0 {
                    ovf = 0;
                }
                self.wdt.wtcsr = (data & 0x67) | 0x18 | ovf;
                if data & 0x20 == 0 {
                    // A write with TME = 0 clears OVF too, whatever bit 7 says (U16):
                    // OBSERVED on Ymir 0.4.1 and Mednafen 1.32.1 (an ITI handler that
                    // writes A582h leaves WTCSR 1Ah and is entered once; one that writes
                    // A5A2h keeps OVF and is entered again at each RTE); VR Golf '97's ITI
                    // handler writes A582h without reading WTCSR and storms without it. HM
                    // 12.2.2 names only the read-1-write-0 clear: HYPOTHESIS for the chip.
                    self.wdt.wtcsr &= 0x7F;
                    // DOC: HM 12.2.1 (WTCNT is initialized "when the TME bit is cleared
                    // to 0") and 12.2.2 bit 5 (TME = 0: "WTCNT is initialized to H'00 and
                    // count-up stops").
                    self.wdt.wtcnt = 0;
                }
                self.wdt.ovf_read &= self.wdt.wtcsr as i64;
                self.intc_update();
            } else if key == 0x5A && self.wdt.wtcsr & 0x20 != 0 {
                // While TME = 0 the counter is held at H'00, so a WTCNT write then does
                // not stay: the reading of HM 12.2.2 above that Ymir 0.4.3 and Mednafen
                // 1.32.1 both follow (OBSERVED, U16); HYPOTHESIS for the chip.
                self.wdt.wtcnt = data as i64;
            }
        } else if address == 0xFFFFFE82 {
            // DOC: HM 12.2.4 and figure 12.3: H'5A writes RSTE and RSTS and leaves WOVF,
            // H'A5 with H'00 clears WOVF and leaves them (U16; OBSERVED alike on two
            // emulators). Until 2026-12-23 the two keys were swapped here.
            if key == 0x5A {
                self.wdt.rstcsr = (self.wdt.rstcsr & 0x80) | (data & 0x60) | 0x1F;
            } else if key == 0xA5 && data == 0 && self.wdt.wovf_read != 0 {
                // DOC: HM 12.2.3, "Cleared by reading WOVF, then writing 0 in WOVF".
                self.wdt.rstcsr &= 0x7F;
                self.wdt.wovf_read = 0;
            }
        }
        self.reschedule();
    }

    pub(crate) fn wdt_load_state(&mut self, values: &ModuleState) {
        self.wdt.wtcsr = value_of(values, "WTCSR") as u32;
        self.wdt.wtcnt = value_of(values, "WTCNT");
        self.wdt.rstcsr = value_of(values, "RSTCSR") as u32;
        self.wdt.clock = self.clock;
    }
}

impl Wdt {
    /// The clock WTCNT was last counted to, and OVF and WOVF as read (they clear only
    /// after a read of 1).
    pub fn internal(&self) -> Vec<i64> {
        vec![self.clock, self.ovf_read, self.wovf_read]
    }

    pub fn load_internal(&mut self, values: &[i64]) {
        self.clock = values[0];
        self.ovf_read = values[1];
        self.wovf_read = values[2];
    }
}
