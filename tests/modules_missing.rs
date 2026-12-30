// SPDX-License-Identifier: MIT
//! The reference's tests/test_modules.py cases that no lockstep scenario or other test
//! here holds: a fault planted against each rule passed every rung (3, 4, 5, 3i, 3m) and
//! `cargo test`. Expected values from sh2-python 5738e25 (its scenario run there and
//! printed; the snippet is kept beside the notes of the missing-tests audit).

use sh2::{Bus, BusContext, Options, Pins, Sh7604};

/// tests/test_modules.py ``bare()``: a bus that logs every cycle and reads a pattern
/// (address-derived); the chip is not reset. ``sent`` is ``on_txd``'s bytes.
#[derive(Default)]
struct Pattern {
    log: Vec<(char, u32, u32, u32)>, // op, address, width, kind
    sent: Vec<u32>,
}

impl Bus for Pattern {
    fn read(&mut self, address: u32, width: u32, kind: u32, _cx: &mut BusContext) -> u32 {
        self.log.push(('r', address, width, kind));
        let mask = if width >= 32 { u32::MAX } else { (1u32 << width) - 1 };
        address.wrapping_mul(0x01010101) & mask
    }
    fn write(&mut self, address: u32, width: u32, _value: u32, kind: u32, _cx: &mut BusContext) {
        self.log.push(('w', address, width, kind));
    }
    fn on_txd(&mut self, byte: u32, _clock: i64, _pins: &mut Pins) {
        self.sent.push(byte);
    }
}

fn bare() -> Sh7604<Pattern> {
    Sh7604::new(Pattern::default(), Options::default())
}

// -- DIVU (HM chapter 10; U12-U14) ---------------------------------------------------

/// tests/test_modules.py ``divide64``: (DVDNTL, DVDNTH, DVCR.OVF, the states DVDNTH's read
/// waited from the start write).
fn divide64(chip: &mut Sh7604<Pattern>, dividend: i64, divisor: i64) -> (u32, u32, u32, i64) {
    chip.write(0xFFFFFF08, 32, 0); // DVCR
    chip.write(0xFFFFFF00, 32, divisor as u32); // DVSR
    chip.write(0xFFFFFF10, 32, (dividend >> 32) as u32); // DVDNTH
    let start = chip.clock;
    chip.write(0xFFFFFF14, 32, dividend as u32); // DVDNTL: starts 64 / 32
    let high = chip.read(0xFFFFFF10, 32);
    let states = chip.clock - start;
    (chip.read(0xFFFFFF14, 32), high, chip.read(0xFFFFFF08, 32) & 1, states)
}

#[test]
fn divu_quotient_range_is_signed_32_bits() {
    // HM 10.3.3: only a quotient outside the signed 32-bit range overflows; H'80000000
    // itself fits, whichever operand is negative.
    let mut chip = bare();
    assert_eq!(divide64(&mut chip, -(1 << 31), 1), (0x80000000, 0, 0, 39));
    assert_eq!(divide64(&mut chip, 1 << 31, -1), (0x80000000, 0, 0, 39));
    assert_eq!(divide64(&mut chip, 1 << 31, 1), (0x7FFFFFFF, 0xFFFFFFFE, 1, 6));
    assert_eq!(divide64(&mut chip, -(1 << 31) - 1, 1), (0x80000000, 1, 1, 6));
}

#[test]
fn divu_most_negative_by_minus_one_overflows() {
    // HM 10.3.3: H'80000000 / -1 = +2^31 is outside the range: OVF, 6 states, and with
    // OVFIE = 0 the positive maximum in DVDNTL and DVDNT (DVDNTH: the early state, U12).
    let mut chip = bare();
    chip.write(0xFFFFFF08, 32, 0); // DVCR
    chip.write(0xFFFFFF00, 32, 0xFFFFFFFF); // DVSR = -1
    let start = chip.clock;
    chip.write(0xFFFFFF04, 32, 0x80000000); // DVDNT: starts 32 / 32
    let quotient = chip.read(0xFFFFFF14, 32);
    assert_eq!((quotient, chip.read(0xFFFFFF10, 32), chip.clock - start), (0x7FFFFFFF, 0xFFFFFFFE, 6));
    assert_eq!(chip.read(0xFFFFFF04, 32), 0x7FFFFFFF);
    assert_eq!(chip.read(0xFFFFFF08, 32), 1); // OVF
}

#[test]
fn divu_negative_by_negative_maximum_with_remainder_overflows() {
    // HM 10.3.3's parenthesis, read literally: both negative, quotient H'7FFFFFFF and a
    // (negative) remainder.
    let mut chip = bare();
    assert_eq!(divide64(&mut chip, -0xFFFFFFFF, -2), (0x7FFFFFFF, 0xFFFFFFFC, 1, 6));
    assert_eq!(divide64(&mut chip, -0xFFFFFFFE, -2), (0x7FFFFFFF, 0, 0, 39)); // exact: no overflow
}

// -- "read 1, then write 0" flags (U16): the SCI's SSR --------------------------------------

const SCR: u32 = 0xFFFFFE02;
const TDR: u32 = 0xFFFFFE03;
const SSR: u32 = 0xFFFFFE04;
const RDR: u32 = 0xFFFFFE05;

#[test]
fn clearing_one_read_ssr_flag_keeps_the_other_armed() {
    // HM 13.2.7: a read arms every flag that is 1 at it; a write of 0 clears the armed
    // flags it names and leaves the other armed flags armed for a later write.
    let mut chip = bare();
    chip.write(SCR, 8, 0x30); // TE, RE
    chip.write(TDR, 8, 0x55);
    chip.sci_receive(0xAA); // RDRF: SSR = C4h (TDRE, RDRF, TEND)
    assert_eq!(chip.read(SSR, 8), 0xC4); // arms TDRE, RDRF, TEND
    chip.write(SSR, 8, 0x40); // write 0 to TDRE alone, 1 to the rest: sends 55h
    assert_eq!((chip.bus.sent.clone(), chip.sci.ssr), (vec![0x55], 0xC4)); // RDRF kept; TDRE set again
    chip.write(SSR, 8, 0); // RDRF was read as 1 and not cleared: it clears now
    assert_eq!(chip.sci.ssr, 0x84); // TDRE set again is unarmed
    assert_eq!(chip.bus.sent, vec![0x55]);
}

#[test]
fn an_error_flag_needs_its_read_too() {
    // HM 13.2.7: ORER (as FER and PER) clears only after being read as 1 and then written
    // 0, as RDRF does.
    let mut chip = bare();
    chip.write(SCR, 8, 0x10); // RE
    chip.sci_receive(1);
    chip.sci_receive(2); // RDRF was still set: ORER set, RDR kept
    assert_eq!((chip.sci.ssr, chip.sci.rdr), (0xE4, 1));
    chip.write(SSR, 8, 0); // unread: nothing clears
    assert_eq!(chip.sci.ssr, 0xE4);
    chip.read(SSR, 8);
    chip.write(SSR, 8, 0);
    assert_eq!(chip.sci.ssr, 0x04);
}

#[test]
fn a_read_of_rdr_arms_nothing() {
    // HM 13.2.7: only a read of SSR arms its flags; a read of RDR alone (or of SCR and TDR
    // beside it) arms nothing.
    let mut chip = bare();
    chip.write(SCR, 8, 0x30); // TE, RE
    chip.write(TDR, 8, 0x5A);
    chip.sci_receive(0xA5); // RDRF: SSR = C4h
    assert_eq!(chip.read(RDR, 8), 0xA5);
    assert_eq!(chip.read(SCR, 16), 0x305A); // SCR and TDR: arms nothing either
    chip.write(SSR, 8, 0);
    assert_eq!(chip.sci.ssr, 0xC4); // TDRE and RDRF unread: kept
    assert!(chip.bus.sent.is_empty());
}
