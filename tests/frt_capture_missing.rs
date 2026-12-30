// SPDX-License-Identifier: MIT
//! The reference's tests/test_frt_capture.py cases that no lockstep scenario (rung 4's and
//! 3i's ``s1-*``) or other test here holds: a fault planted against each rule passed every
//! rung (3, 4, 5, 3i, 3m) and `cargo test`. Expected values from sh2-python 5738e25 (its
//! scenario run there and printed; the snippet is kept beside the notes of the
//! missing-tests audit).

use sh2::{Bus, BusContext, Options, Sh7604};

const TIER: u32 = 0xFFFFFE10;
const FTCSR: u32 = 0xFFFFFE11;
const IPRB: u32 = 0xFFFFFE60;
const VCRC: u32 = 0xFFFFFE66;

struct Nothing;
impl Bus for Nothing {
    fn read(&mut self, _address: u32, _width: u32, _kind: u32, _cx: &mut BusContext) -> u32 {
        0
    }
    fn write(&mut self, _address: u32, _width: u32, _value: u32, _kind: u32, _cx: &mut BusContext) {}
}

fn bare() -> Sh7604<Nothing> {
    Sh7604::new(Nothing, Options::default())
}

#[test]
fn ici_is_requested_with_icie() {
    // HM 11.5, table 11.3: ICF requests ICI only with TIER.ICIE, at IPRB's FRT level and
    // VCRC.FICV's vector. The reference's ``at(chip, 8)`` makes the capture at a step
    // boundary; here the FTCSR read at state 8 makes it (the FRT counts up to the clock of
    // every access to it), and the assertions are the reference's.
    let mut chip = bare();
    chip.write(IPRB, 8, 0x07); // FRTIP = 7
    chip.write(VCRC, 8, 0x41); // FICV = H'41
    chip.set_fti(1, Some(0));
    chip.set_fti(0, Some(0)); // captured at 8
    chip.clock = 8;
    assert_eq!(chip.read(FTCSR, 8), 0x80); // ICF
    assert_eq!(chip.onchip_request(), (0, 0)); // ICIE = 0
    chip.write(TIER, 8, 0x80);
    assert_eq!(chip.onchip_request(), (7, 0x41));
}
