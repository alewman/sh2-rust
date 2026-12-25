#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Rung 6: can the gate fail? One-line faults seeded into the transcription, each caught.

    python3 scripts/seeded_faults.py [--jobs 4] [--only N,N,...]

Each fault is one textual change to a file of src/, the kind of slip a transcription
makes (an off-by-one, a swapped case, a dropped line, a wrong constant). It is applied to
a copy of the crate under the git-ignored external/faults/<worker>/ with fresh
timestamps (methodology: a copy with old timestamps can let cargo reuse a stale build),
built there, and judged by the rungs in order of cost: cargo test, rung 0 (tables),
rung 1 (corpus, natively and in lockstep), rung 3 (pipeline), rung 4 (DN, 32xspd, the
write buffer), rung 5 (fuzz), rung 3i (the instruction level and the BSC without refresh),
rung 2's prefix lockstep (MAME code). The first rung that
fails catches it. The unbroken copy (fault 0) is judged first and must pass all of them;
its time on each rung sets that rung's limit for the faults (10 times, at least 60 s): a
rung past its limit is stopped and catches, as a hang.
The reference's traces must be in the cache already (scripts/ladder.sh fills it).
Exit status 1 if the unbroken copy fails or any fault goes uncaught; 2 if a fault's text no
longer occurs exactly once (checked before anything runs) or a worker stopped and left faults
unjudged.
"""

from __future__ import annotations

import argparse
import os
import queue
import shutil
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "external" / "faults"

# (what is broken, file, text to find, replacement); the text must occur exactly once.
FAULTS: tuple[tuple[str, str, str, str], ...] = (
    # -- the scheduler (pipeline.rs) --
    ("an 'if' needs the previous longword's line", "pipeline.rs", "let request = if address & 2 != 0 && line == self.p_fetch_line {", "let request = if address & 2 != 0 {"),
    ("a fetch slot lasts its cycles with no minimum", "pipeline.rs", "length = ma + if fetched > 1 { fetched } else { 1 };", "length = ma + fetched;"),
    ("a load-use split is never made", "pipeline.rs", "self.p_lu[ring(ex)] = 1; // PM 7.5", "self.p_lu[ring(ex)] = 0; // PM 7.5"),
    ("a load-use split lasts the MA alone", "pipeline.rs", "length = ma + 1;\n                    split = true;", "length = ma;\n                    split = true;"),
    ("the multiplier's mm starts at the MA's start", "pipeline.rs", "self.p_mm_end = t0 + length + self.p_mm;", "self.p_mm_end = t0 + self.p_mm;"),
    ("a multiplier MA does not wait for mm", "pipeline.rs", "if self.p_mm_end - t0 > length {", "if false && self.p_mm_end - t0 > length {"),
    ("a taken BT/BF discards one fetch, not two", "pipeline.rs", "self.place(ex + 1);\n                    self.place(ex + 2);\n                    self.p_next_ex = ex + 3;", "self.place(ex + 1);\n                    self.p_next_ex = ex + 2;"),
    ("a delayed branch's slot is not stalled", "pipeline.rs", "self.place(ex + p.stall);\n                self.p_next_ex = ex + 1 + p.stall;\n            } else if kind == KIND_COND_DELAYED", "self.place(ex);\n                self.p_next_ex = ex + 1;\n            } else if kind == KIND_COND_DELAYED"),
    ("a taken BT/S makes no discarded fetch", "pipeline.rs", "self.place(ex); // PM figure 7.80", "// PM figure 7.80"),
    ("TRAPA overruns one fetch fewer", "pipeline.rs", "            // ``retire``: the sequence's MAs have left this slot by then.\n            self.place(ex);", "            // ``retire``: the sequence's MAs have left this slot by then."),
    ("SLEEP's next stall is table 7.2's 3", "pipeline.rs", "let stall = if pclass.name == \"sleep\" { 2 } else { pclass.next_id_stall };", "let stall = if pclass.name == \"sleep\" { 3 } else { pclass.next_id_stall };"),
    ("MAC.W's multiplier runs three states", "pipeline.rs", "\"IF ID EX MA MA mm mm\", 3, 1, 2,", "\"IF ID EX MA MA mm mm\", 3, 1, 3,"),
    ("MAC.L's first MA waits for the multiplier", "pipeline.rs", "        \"mac_l\" => 1,", "        \"mac_l\" => 0,"),
    ("RTE's slot stalls one slot", "pipeline.rs", "c(\"rte\", \"RTE\", \"IF ID EX MA MA\", 4, 3, 0,", "c(\"rte\", \"RTE\", \"IF ID EX MA MA\", 4, 1, 0,"),
    ("the saved pipeline forgets the write buffer", "pipeline.rs", "        self.wb_end = values[13];\n", "        self.wb_end = 0;\n"),
    # -- the core (core.rs) --
    ("a buffered write releases the CPU two states later", "core.rs", "self.clock = taken + 1;", "self.clock = taken + 2;"),
    ("a read does not wait for a buffered write", "core.rs", "    pub(crate) fn bus_read(&mut self, address: u32, width: u32, kind: u32) -> u32 {\n        if self.clock < self.wb_end {", "    pub(crate) fn bus_read(&mut self, address: u32, width: u32, kind: u32) -> u32 {\n        if false && self.clock < self.wb_end {"),
    ("a line fills in address order", "core.rs", "for step in [4, 8, 12, 0] {", "for step in [0, 4, 8, 12] {"),
    ("a fill's first cycle is not marked", "core.rs", "let mut flag = FIRST;", "let mut flag = 0;"),
    ("IRL at the mask level is accepted", "core.rs", "self.irl > mask || self.onchip_level > mask", "self.irl >= mask || self.onchip_level > mask"),
    ("IRL n takes vector 64 + n", "core.rs", "self.exception(IRL_VECTOR_BASE + (level >> 1), pc, level as i64, INTERRUPT, -1);", "self.exception(IRL_VECTOR_BASE + level, pc, level as i64, INTERRUPT, -1);"),
    ("an on-chip source wins a tie with IRL", "core.rs", "if irl >= self.onchip_level {", "if irl > self.onchip_level {"),
    ("LDC and friends do not block an interrupt (outside a slot)", "core.rs", "            self.retire(plan, pc as i64 + 2);\n            self.no_interrupt = tables.blocks[op as usize] != 0;", "            self.retire(plan, pc as i64 + 2);\n            self.no_interrupt = false;"),
    ("a fetch from on-chip space executes", "core.rs", "if pc & 1 != 0 || pc >= 0xFFFFFE00 {", "if pc & 1 != 0 {"),
    ("the exception pushes PC before SR", "core.rs", "        self.write32(self.r[15], sr);\n        self.r[15] = self.r[15].wrapping_sub(4);\n        self.write32(self.r[15], saved_pc);", "        self.write32(self.r[15], saved_pc);\n        self.r[15] = self.r[15].wrapping_sub(4);\n        self.write32(self.r[15], sr);"),
    ("the illegal instruction saves the next address", "core.rs", "let saved = self.pc.wrapping_sub(2);", "let saved = self.pc;"),
    ("a slot-illegal saves the slot's address", "core.rs", "self.exception(VECTOR_SLOT_ILLEGAL, target as u32, -1, ILLEGAL, -1);", "self.exception(VECTOR_SLOT_ILLEGAL, pc, -1, ILLEGAL, -1);"),
    ("a refresh cycle is a state longer", "core.rs", "let end = start + length + self.wait;\n        self.bsc.refresh_end(end);", "let end = start + length + 1 + self.wait;\n        self.bsc.refresh_end(end);"),
    ("a short SDRAM read drops the burst's unused cycles", "core.rs", "let unused = self.bsc.burst[area] - calls.len() as i64;", "let unused = 0;"),
    ("a longword read of the 8-bit on-chip half is allowed", "core.rs", "if (width == 8 && address >= 0xFFFFFF00) || (width == 32 && address < 0xFFFFFF00) {\n            self.address_error = true; // HM table 4.6", "if width == 8 && address >= 0xFFFFFF00 {\n            self.address_error = true; // HM table 4.6"),
    ("a cache-area write with the cache on is marked THROUGH", "core.rs", "let kind = if !self.cache.enabled { THROUGH } else { DATA };", "let kind = THROUGH;"),
    ("ID stops data replacement", "core.rs", "if self.cache.ccr & (if kind & FETCH != 0 { CCR_ID } else { CCR_OD }) != 0 {", "if self.cache.ccr & CCR_ID != 0 {"),
    ("a DMA write does not wait for the CPU's buffered write", "core.rs", "            if self.clock < self.wb_end {\n                self.clock = self.wb_end;\n            }\n            self.write_cycles(address, width, value, kind);\n            self.wb_end = self.clock;", "            self.write_cycles(address, width, value, kind);\n            self.wb_end = self.clock;"),
    ("a sleeping CPU idles a whole event's states", "core.rs", "let idle = (self.next_event - self.clock).max(1).min(16);", "let idle = (self.next_event - self.clock).max(1);"),
    # -- the instructions --
    ("ADDC carries at 2^32 - 1", "arith.rs", "self.set_t(total > 0xFFFF_FFFF);", "self.set_t(total >= 0xFFFF_FFFF);"),
    ("SUBV's range is one short", "arith.rs", "        let difference = s32(self.r[n]) - s32(self.r[((op >> 4) & 15) as usize]);\n        self.r[n] = difference as u32;\n        self.set_t(!(-0x8000_0000..=0x7FFF_FFFF).contains(&difference));", "        let difference = s32(self.r[n]) - s32(self.r[((op >> 4) & 15) as usize]);\n        self.r[n] = difference as u32;\n        self.set_t(!(-0x7FFF_FFFF..=0x7FFF_FFFF).contains(&difference));"),
    ("DIV1's case Q=1 M=0 flips the other way", "arith.rs", "    } else if old_q == 1 && mm == 0 {\n        if q == 0 {\n            carry\n        } else {\n            !carry\n        }", "    } else if old_q == 1 && mm == 0 {\n        if q == 0 {\n            !carry\n        } else {\n            carry\n        }"),
    ("DIV1 Rn,Rn divides by the unshifted value", "arith.rs", "let rm = if same { rn } else { rm };", "let rm = if same { rm } else { rm };"),
    ("CMP/STR misses the top byte", "arith.rs", "self.set_t(x & 0xFF000000 == 0 || x & 0x00FF0000 == 0", "self.set_t(x & 0x00FF0000 == 0"),
    ("MOV.L @Rm+,Rm increments too", "transfer.rs", "        let value = self.read32(self.r[m]);\n        if n != m {\n            self.r[m] = self.r[m].wrapping_add(4);", "        let value = self.read32(self.r[m]);\n        if true {\n            self.r[m] = self.r[m].wrapping_add(4);"),
    ("MOVA does not clear the PC's low bits", "transfer.rs", "self.r[0] = (self.pc.wrapping_add(2) & !3).wrapping_add((op & 0xFF) << 2);", "self.r[0] = self.pc.wrapping_add(2).wrapping_add((op & 0xFF) << 2);"),
    ("MOV.W @(disp,PC) scales by 4", "transfer.rs", "let address = self.pc.wrapping_add(2).wrapping_add((op & 0xFF) << 1);", "let address = self.pc.wrapping_add(2).wrapping_add((op & 0xFF) << 2);"),
    ("BSRF writes PR before reading Rm", "branch.rs", "        let target = pc.wrapping_add(self.r[((op >> 8) & 15) as usize]); // Rm read before PR is written\n        self.pr = pc;", "        self.pr = pc;\n        let target = pc.wrapping_add(self.r[((op >> 8) & 15) as usize]); // Rm read before PR is written"),
    ("BT/S's displacement is not doubled", "branch.rs", "    let d = (op & 0xFF) as u8 as i8 as i32;\n    (d << 1) as u32", "    let d = (op & 0xFF) as u8 as i8 as i32;\n    d as u32"),
    ("MAC.W with S saturates at the top minus one", "multiply.rs", "            if total > 0x7FFFFFFF {\n                total = 0x7FFFFFFF;", "            if total > 0x7FFFFFFE {\n                total = 0x7FFFFFFE;"),
    ("MAC.L with S does not sign-extend MAC's 48 bits", "multiply.rs", "                low48 -= 1 << 48;", "                low48 -= 0;"),
    ("MAC.W reads @Rm first", "multiply.rs", "        let tn = s16(self.read16(self.r[n]));\n        self.r[n] = self.r[n].wrapping_add(2);\n        let tm = s16(self.read16(self.r[m]));\n        self.r[m] = self.r[m].wrapping_add(2);", "        let tm = s16(self.read16(self.r[m]));\n        self.r[m] = self.r[m].wrapping_add(2);\n        let tn = s16(self.read16(self.r[n]));\n        self.r[n] = self.r[n].wrapping_add(2);"),
    ("SR keeps a reserved bit", "system.rs", "pub const SR_MASK: u32 = 0x3F3;", "pub const SR_MASK: u32 = 0x3F7;"),
    ("RTE pops SR before PC", "system.rs", "        let target = self.read32(self.r[15]);\n        self.r[15] = self.r[15].wrapping_add(4);\n        let sr = self.read32(self.r[15]);", "        let sr = self.read32(self.r[15]);\n        self.r[15] = self.r[15].wrapping_add(4);\n        let target = self.read32(self.r[15]);"),
    ("TAS.B sets bit 6", "core.rs", "self.bus_write(address, 8, value | 0x80, THROUGH);", "self.bus_write(address, 8, value | 0x40, THROUGH);"),
    ("TAS.B reads through the cache's MA without its own", "core.rs", "            let value = self.through_read(address, 8, THROUGH);\n            if self.p_ma_left != 0 {\n                self.ma_next();\n            }", "            let value = self.through_read(address, 8, THROUGH);"),
    # -- the cache --
    ("way 1's LRU update sets the wrong bit", "cache.rs", "pub const LRU_SET: [u32; 4] = [0x00, 0x20, 0x14, 0x0B];", "pub const LRU_SET: [u32; 4] = [0x00, 0x10, 0x14, 0x0B];"),
    ("two-way mode replaces way 1", "cache.rs", "return if lru & 1 != 0 { 2 } else { 3 };", "return if lru & 1 != 0 { 1 } else { 3 };"),
    ("a CCR purge keeps the LRU", "cache.rs", "        self.valid = [0; 256];\n        self.lru = [0; 64];", "        self.valid = [0; 256];"),
    ("the associative purge never invalidates", "cache.rs", "                self.valid[base + way] = 0;", "                self.valid[base + way] = 1;"),
    ("a CCR write does not wait behind a buffered write", "cache.rs", "if self.wb_end > self.clock {\n            self.ccr_at = self.wb_end;", "if false && self.wb_end > self.clock {\n            self.ccr_at = self.wb_end;"),
    # -- the BSC --
    ("BCR2's 01 is a 16-bit port", "bsc.rs", "pub const PORT_WIDTHS: [u32; 4] = [32, 8, 16, 32];", "pub const PORT_WIDTHS: [u32; 4] = [32, 16, 16, 32];"),
    ("the long waits start at 4", "bsc.rs", "pub const LONG_WAITS: [i64; 4] = [3, 4, 5, 6];", "pub const LONG_WAITS: [i64; 4] = [4, 4, 5, 6];"),
    ("a BSC write needs no key", "bsc.rs", "if width == 32 && value & 0xFFFF0000 == KEY {", "if width == 32 {"),
    ("a bank-active read of the open row costs a Tr", "bsc.rs", "            if self.rows[area][bank] == row {\n                if cas == 1 {", "            if self.rows[area][bank] == row && false {\n                if cas == 1 {"),
    ("an SDRAM write in an open row costs two states", "bsc.rs", "                states = 1; // Tc (figure 7.23)", "                states = 2; // Tc (figure 7.23)"),
    ("the refresh timer counts one tick late", "bsc.rs", "        if ticks < need {\n            self.bsc.count = (self.bsc.count + ticks) & 0xFF;", "        if ticks <= need {\n            self.bsc.count = (self.bsc.count + ticks) & 0xFF;"),
    ("BCR1.MASTER reads 0 in slave mode", "bsc.rs", "value = (value & 0x7FFF) | if self.bsc.slave { 0x8000 } else { 0 };", "value &= 0x7FFF;"),
    # -- the INTC, DMAC, DIVU, FRT, WDT, SCI, UBC, power --
    ("IPRA's WDT nibble is the low one", "intc.rs", "\"wdt\" => self.get(0xFFFFFEE3) >> 4,", "\"wdt\" => self.get(0xFFFFFEE3) & 15,"),
    ("the last source at a level wins", "intc.rs", "            if level > best_level {", "            if level >= best_level {"),
    ("a VCR keeps its top bit", "intc.rs", "    (0xFFFFFE62, 0x7F),\n    (0xFFFFFE63, 0x7F),", "    (0xFFFFFE62, 0xFF),\n    (0xFFFFFE63, 0x7F),"),
    ("TE clears without being read", "dmac.rs", "if merged & 2 == 0 && te_read[channel.number as usize] != 0 {", "if merged & 2 == 0 {"),
    ("a 16-byte unit steps SAR by SM", "dmac.rs", "self.dmac.channels[number].sar = src.wrapping_add(16);", "self.dmac.channels[number].sar = if sm == 1 { src.wrapping_add(16) } else if sm == 2 { src.wrapping_sub(16) } else { src };"),
    ("a burst stops after one transfer", "dmac.rs", "if self.dmac.channels[number].chcr & 2 != 0 || burst == 0 || self.dmac.dmaor & 4 != 0 {", "if true {"),
    ("TCR counts 16-byte units by one", "dmac.rs", "                channel.tcr = channel.tcr.wrapping_sub(1) & 0xFFFFFF;", "                channel.tcr = channel.tcr.wrapping_sub(if i == 3 { 1 } else { 0 }) & 0xFFFFFF;"),
    # -- the reference's R1 and R2 fixes (sh2-python 8824075) --
    ("a burst runs on after a DMA address error", "dmac.rs", "|| burst == 0 || self.dmac.dmaor & 4 != 0 {", "|| burst == 0 {"),
    ("a DMA address error does not set AE", "dmac.rs", "            self.dmac.dmaor |= 4; // AE", "            self.dmac.dmaor |= 0; // AE"),
    ("a faulting DMA write is still made", "dmac.rs", "            if !write_fault {\n                self.dma_write(dst, width, value, kind);", "            if true {\n                self.dma_write(dst, width, value, kind);"),
    ("a 16-byte unit checks only word alignment", "dmac.rs", "let width = if unit == 16 { 32 } else { unit * 8 };", "let width = if unit == 16 { 16 } else { unit * 8 };"),
    ("a byte DMA at H'FFFFFF00- is no address error", "core.rs", "return (width == 8 && address >= 0xFFFFFF00) || (width == 32 && address < 0xFFFFFF00);", "return width == 32 && address < 0xFFFFFF00;"),
    ("a DMA address error does not end SLEEP", "core.rs", "                self.dma_address_error = false;\n                self.sleeping = false;", "                self.dma_address_error = false;"),
    ("a DMA address error takes vector 9", "core.rs", "pub const VECTOR_DMA_ADDRESS_ERROR: u32 = 10; // HM table 4.3", "pub const VECTOR_DMA_ADDRESS_ERROR: u32 = 9; // HM table 4.3"),
    ("a pending DMA address error is not in the state", "cpu.rs", "            dma_address_error: self.dma_address_error,\n            internal,", "            dma_address_error: false,\n            internal,"),
    ("the cache's LRU is not in the state", "cache.rs", "        for (i, v) in values[4608..4672].iter().enumerate() {\n            self.lru[i] = *v as u32;\n        }", ""),
    ("the cache's tags load one entry off", "cache.rs", "        for (i, v) in values[4096..4352].iter().enumerate() {\n            self.tags[i] = *v as u32;", "        for (i, v) in values[4097..4353].iter().enumerate() {\n            self.tags[i] = *v as u32;"),
    ("an SDRAM bank's ready and precharge swap in the state", "bsc.rs", "            self.bsc.ready[area] = [row[2], row[3]];\n            self.bsc.pre_ok[area] = [row[4], row[5]];", "            self.bsc.ready[area] = [row[4], row[5]];\n            self.bsc.pre_ok[area] = [row[2], row[3]];"),
    ("the refresh's end is not in the state", "bsc.rs", "        self.refresh_end = values[25];\n", ""),
    ("RTCSR.CMF as last read is not in the state", "bsc.rs", "        self.bsc.cmf_read = values[24] != 0;\n", ""),
    ("the FRT's catch-up clock is not in the state", "frt.rs", "        self.clock = values[0];\n        self.flags_read = values[1] as u32;", "        self.flags_read = values[1] as u32;"),
    ("the WDT's catch-up clock is not in the state", "wdt.rs", "        self.clock = values[0];\n        self.ovf_read = values[1];", "        self.ovf_read = values[1];"),
    ("SSR as last read is not in the state", "sci.rs", "        self.ssr_read = values[0] as u32;", "        let _ = values;"),
    ("CHCR.TE as last read is not in the state", "dmac.rs", "        self.te_read = [values[0] as u32, values[1] as u32];", "        let _ = values;"),
    ("the NMI edge detector is not in the state", "cpu.rs", "            self.nmi_seen = values[0] as u32;", "            let _ = values;"),
    ("a division takes 38 states", "divu.rs", "pub const DIVIDE_STATES: i64 = 39;", "pub const DIVIDE_STATES: i64 = 38;"),
    ("an overflow saturates the other way", "divu.rs", "self.divu.dvdntl = if (dividend < 0) != (divisor < 0) { 0x8000_0000 } else { 0x7FFF_FFFF };", "self.divu.dvdntl = if (dividend < 0) == (divisor < 0) { 0x8000_0000 } else { 0x7FFF_FFFF };"),
    ("the early state runs two steps", "divu.rs", "let (dvdnth, partial_low) = early_state(high, low, self.divu.dvsr, 3);", "let (dvdnth, partial_low) = early_state(high, low, self.divu.dvsr, 2);"),
    ("an access during a division does not wait", "divu.rs", "        if remaining > 0 {\n            self.stall(remaining);", "        if remaining > 0 && false {\n            self.stall(remaining);"),
    ("CCLRA does not clear FRC", "frt.rs", "            if self.frt.ftcsr & CCLRA != 0 {\n                nxt = 0;", "            if self.frt.ftcsr & CCLRA != 0 {\n                nxt = (frc + 1) & 0xFFFF;"),
    ("FTOA takes OLVLB", "frt.rs", "self.frt_set_ftoa((self.frt.tocr >> 1) & 1, when);", "self.frt_set_ftoa(self.frt.tocr & 1, when);"),
    ("reading FRC's high byte does not latch the low", "frt.rs", "            frt.temp = (word & 0xFF) as u32;\n            return (word >> 8) as u32;", "            return (word >> 8) as u32;"),
    ("φ/32 counts at φ/16", "frt.rs", "pub const DIVIDERS: [i64; 4] = [8, 32, 128, 0];", "pub const DIVIDERS: [i64; 4] = [8, 16, 128, 0];"),
    ("the WDT's WTCSR key is H'5A", "wdt.rs", "            if key == 0xA5 {\n                // OVF can only be cleared", "            if key == 0x5A {\n                // OVF can only be cleared"),
    ("φ/64 counts at φ/32 in the WDT", "wdt.rs", "pub const DIVIDERS: [i64; 8] = [2, 64, 128,", "pub const DIVIDERS: [i64; 8] = [2, 32, 128,"),
    ("a transmitted byte leaves TDRE clear", "sci.rs", "                self.sci.ssr |= TDRE | TEND;", "                self.sci.ssr |= TEND;"),
    ("an overrun overwrites RDR", "sci.rs", "        if self.sci.ssr & RDRF != 0 {\n            self.sci.ssr |= ORER;\n        } else {", "        if false {\n            self.sci.ssr |= ORER;\n        } else {"),
    ("the UBC answers unmapped bytes", "ubc.rs", "            Some(i) if self.present[i] => self.bytes[i],", "            Some(i) => self.bytes[i],"),
    ("SBYCR keeps its reserved bit", "power.rs", "self.sbycr = value & 0xDF;", "self.sbycr = value & 0xFF;"),
    # -- the composition (cpu.rs, module.rs) --
    ("the FRT's map stops at H'FFFFFE18", "cpu.rs", "claim(0xFFFFFE10, 0xFFFFFE19, ModuleId::Frt);", "claim(0xFFFFFE10, 0xFFFFFE18, ModuleId::Frt);"),
    ("the INTC resets before the cache", "cpu.rs", "        for id in MODULES {\n            self.module_reset(id);\n        }", "        for id in MODULES.iter().rev() {\n            self.module_reset(*id);\n        }"),
    ("PR is not a use of RTS", "cpu.rs", "const IMPLICIT_PR: [&str; 4] = [\"RTS\", \"BSR\", \"BSRF\", \"JSR\"];", "const IMPLICIT_PR: [&str; 3] = [\"BSR\", \"BSRF\", \"JSR\"];"),
    ("STS is not interrupt-blocking", "cpu.rs", "pub const INTERRUPT_DISABLING: [&str; 8] = [\"LDC\", \"LDC.L\", \"STC\", \"STC.L\", \"LDS\", \"LDS.L\", \"STS\", \"STS.L\"];", "pub const INTERRUPT_DISABLING: [&str; 7] = [\"LDC\", \"LDC.L\", \"STC\", \"STC.L\", \"LDS\", \"LDS.L\", \"STS.L\"];"),
    ("a byte split writes low byte first", "module.rs", "write8(address.wrapping_add(offset), (((value as u64) >> (8 * (count - 1 - offset))) & 0xFF) as u32);", "write8(address.wrapping_add(offset), (((value as u64) >> (8 * offset)) & 0xFF) as u32);"),
    ("a restored state keeps the old SR bits", "cpu.rs", "        self.sr = state.sr & SR_MASK;\n        self.gbr = state.gbr;", "        self.gbr = state.gbr;"),
    # Replacements for two equivalent mutants found by the first run (40: MOV.L @Rm+,Rm's
    # increment is overwritten by the load; 43: PR is not a general register), kept above
    # as recorded and not counted.
    ("MOV.B @Rm+ steps Rm by 2", "transfer.rs", "self.r[m] = self.r[m].wrapping_add(1);", "self.r[m] = self.r[m].wrapping_add(2);"),
    ("JSR saves the slot's address", "branch.rs", "self.pr = self.pc.wrapping_add(2);", "self.pr = self.pc;"),
    ("the disassembler prints GBR byte displacements in four digits", "disasm.rs", "let shown = if scale == 1 { format!(\"${value:02X}\") } else { format!(\"${value:04X}\") };", "let shown = format!(\"${value:04X}\");"),
    # -- the instruction level (instruction.rs) and the BSC without refresh: rung 3i --
    ("a taken BT/BF costs 2 at the instruction level", "instruction.rs", "states += 2; // BT/BF taken", "states += 1; // BT/BF taken"),
    ("a taken BT/S costs 1 at the instruction level", "instruction.rs", "states += 1; // BT/S, BF/S taken", "states += 0; // BT/S, BF/S taken"),
    ("a new fetch pays all its states", "instruction.rs", "self.i_extra += took - 1;\n            }\n            self.fl1 = self.fl0;", "self.i_extra += took;\n            }\n            self.fl1 = self.fl0;"),
    ("a closed access's states beyond one are dropped", "instruction.rs", "                self.i_extra += took - 1;\n            }\n        }\n        self.i_open = self.clock;", "            }\n        }\n        self.i_open = self.clock;"),
    ("the instruction ends at its table time even if its accesses ran later", "instruction.rs", "        if end > self.clock {\n            self.clock = end;", "        if true {\n            self.clock = end;"),
    ("the last access is left open at retire", "instruction.rs", "            self.i_open = -1;\n        }\n        let end", "        }\n        let end"),
    ("an exception keeps the fetched longword", "instruction.rs", "self.retire_instruction(self.exception_states[sequence], t0);\n        self.fl0 = -1;", "self.retire_instruction(self.exception_states[sequence], t0);"),
    ("a moved PC keeps the fetched longword", "instruction.rs", "            self.fl0 = -1;\n            self.fl1 = -1;\n        }\n        if start >= self.next_event {", "        }\n        if start >= self.next_event {"),
    ("LDC does not block an interrupt at the instruction level", "instruction.rs", "            self.retire_instruction(states, t0);\n            self.no_interrupt = tables.blocks[op as usize] != 0;", "            self.retire_instruction(states, t0);\n            self.no_interrupt = false;"),
    ("SLEEP idles 15 at the instruction level", "instruction.rs", "self.clock += (self.next_event - self.clock).max(1).min(16);", "self.clock += (self.next_event - self.clock).max(1).min(15);"),
    ("the DMAC does not run at the instruction level", "instruction.rs", "            self.dmac_run(); // its cycles hold the bus", "            // its cycles hold the bus"),
    ("an illegal-instruction sequence lasts the address error's states", "cpu.rs", "exception_states: [EXCEPTIONS[0].states, EXCEPTIONS[1].states, EXCEPTIONS[2].states],", "exception_states: [EXCEPTIONS[0].states, EXCEPTIONS[1].states, EXCEPTIONS[1].states],"),
    ("the BSC ignores sdram_refresh", "bsc.rs", "} else if !self.refresh {", "} else if false && !self.refresh {"),
    ("the chip never passes sdram_refresh to the BSC", "cpu.rs", "options.area0_width, options.sdram_refresh, clock)", "options.area0_width, true, clock)"),
    # -- the FRT's input capture on FTI (request S1, sh2-python 1e10645) --
    ("the capture edge is inverted", "frt.rs", "if level != self.frt.tcr >> 7 {", "if level == self.frt.tcr >> 7 {"),
    ("ICR's lower byte is read without TEMP", "frt.rs", "        if address == 0xFFFFFE13 || address == 0xFFFFFE19 {\n            return frt.temp;", "        if address == 0xFFFFFE19 {\n            return (frt.icr & 0xFF) as u32;\n        }\n        if address == 0xFFFFFE13 {\n            return frt.temp;"),
    ("a capture never sets ICF", "frt.rs", "self.frt.ftcsr |= ICF;", "self.frt.ftcsr |= 0;"),
    ("the ICR-read window starts a state late", "frt.rs", "if *c - 4 <= clock && clock < *c {", "if *c - 3 <= clock && clock < *c {"),
    ("the ICR-read window ends a state late", "frt.rs", "if *c - 4 <= clock && clock < *c {", "if *c - 4 <= clock && clock <= *c {"),
    ("the ICR-read window ends a state early", "frt.rs", "if *c - 4 <= clock && clock < *c {", "if *c - 4 <= clock && clock < *c - 1 {"),
    ("a delayed capture moves three states", "frt.rs", "                    *c += 4;", "                    *c += 3;"),
    ("an edge is captured a drive clock early", "frt.rs", "let mut at = (clock.div_euclid(4) + 2) * 4;", "let mut at = (clock.div_euclid(4) + 1) * 4;"),
    ("an edge is captured a state late", "frt.rs", "let mut at = (clock.div_euclid(4) + 2) * 4;", "let mut at = (clock.div_euclid(4) + 2) * 4 + 1;"),
    ("two captures may share a drive clock", "frt.rs", "                at = last + 4; // HYPOTHESIS", "                at = last; // HYPOTHESIS"),
    ("FRC is not counted up to a capture", "frt.rs", "            if at > self.frt.clock {\n                self.frt_count(at);", "            if false {\n                self.frt_count(at);"),
    ("a capture is not an event when the FRT does not count", "frt.rs", "return if let Some(&first) = self.captures.first() { first } else { NEVER };", "return NEVER;"),
    ("a capture before the next count is not the next event", "frt.rs", "            if first < when {\n                return first;", "            if false {\n                return first;"),
    ("a capture does not request ICI", "frt.rs", "            self.frt.ftcsr |= ICF;\n            self.intc_update();", "            self.frt.ftcsr |= ICF;"),
    ("a reset keeps the captures in flight", "frt.rs", "        self.captures.clear();\n", ""),
    ("the captures in flight are not in the state", "frt.rs", "        self.captures = values[3..].to_vec();", "        self.captures.clear();"),
    ("the FTI level is not in the state", "frt.rs", "        self.fti = values[2] as u32;", "        self.fti = 0;"),
    ("a pin changed in a callback is not an edge", "cpu.rs", "        let clock = self.clock;\n        self.frt_drive_fti(pins.fti, clock);", "        let _ = pins.fti;"),
    ("set_fti's default clock is 0", "cpu.rs", "let clock = clock.unwrap_or(self.clock);", "let clock = clock.unwrap_or(0);"),
    ("a DIVU overflow does not update the INTC", "divu.rs", "        self.divu.busy_until = self.clock + OVERFLOW_STATES;\n        self.intc_update();", "        self.divu.busy_until = self.clock + OVERFLOW_STATES;"),
    # -- the review sitting of 2026-12-23 (sh2-python 19249d5..042d60f, U16) --
    ("RSTCSR's two write keys are swapped back", "wdt.rs", "            if key == 0x5A {\n                self.wdt.rstcsr = (self.wdt.rstcsr & 0x80) | (data & 0x60) | 0x1F;", "            if key == 0xA5 {\n                self.wdt.rstcsr = (self.wdt.rstcsr & 0x80) | (data & 0x60) | 0x1F;"),
    ("a WTCSR write with TME off keeps WTCNT", "wdt.rs", "                    // count-up stops\").\n                    self.wdt.wtcnt = 0;", "                    // count-up stops\")."),
    ("a WTCNT write while TME is 0 stays", "wdt.rs", "            } else if key == 0x5A && self.wdt.wtcsr & 0x20 != 0 {", "            } else if key == 0x5A {"),
    ("a WTCSR write of 0 clears OVF without a read", "wdt.rs", "                if data & 0x80 == 0 && self.wdt.ovf_read != 0 {", "                if data & 0x80 == 0 {"),
    ("a WOVF write of 0 clears it without a read", "wdt.rs", "            } else if key == 0xA5 && data == 0 && self.wdt.wovf_read != 0 {", "            } else if key == 0xA5 && data == 0 {"),
    ("a watchdog overflow with RSTE 0 runs on", "wdt.rs", "            if self.wdt.rstcsr & 0x40 == 0 {\n                // RSTE = 0.", "            if false {\n                // RSTE = 0."),
    ("OCRA and OCRB reads go through TEMP", "frt.rs", "            let word = if frt.tocr & 0x10 != 0 { frt.ocrb } else { frt.ocra };\n            return if address & 1 != 0", "            let word = if frt.tocr & 0x10 != 0 { frt.ocrb } else { frt.ocra };\n            frt.temp = (word & 0xFF) as u32;\n            return if address & 1 != 0"),
    ("FTCSR's read latch serves every later clear", "frt.rs", "            self.frt.flags_read &= !cleared;\n            self.intc_update();", "            self.intc_update();"),
    ("DMAOR's read latch serves every later clear", "dmac.rs", "            self.ae_nmif_read &= !cleared; // set again, it must be read again\n", ""),
    ("CHCR.TE's read latch serves every later clear", "dmac.rs", "                    self.te_read[channel.number as usize] = 0;\n", ""),
    ("an NMI does not set DMAC NMIF", "core.rs", "                self.dmac.nmi();\n                self.dmac_update();", "                self.dmac_update();"),
    ("SSR's read latch serves every later clear", "sci.rs", "            self.sci.ssr_read &= !cleared; // a flag set again must be read again\n", ""),
    ("a state of another layout is not refused", "cpu.rs", "        if state.version != STATE_VERSION {\n            return Err(format!(\"a state of layout {}, this core reads {}\", state.version, STATE_VERSION));\n        }\n", ""),
    ("SLEEP with SBY does not enter standby at the instruction level", "instruction.rs", "            if self.sleeping && self.power.sbycr & 0x80 != 0 {", "            if false {"),
    ("SLEEP in a slot enters standby at the instruction level", "instruction.rs", "            self.retire_instruction(tables.states[op as usize], t0);\n            self.no_interrupt = tables.blocks[op as usize] != 0;\n", "            self.retire_instruction(tables.states[op as usize], t0);\n            self.no_interrupt = tables.blocks[op as usize] != 0;\n            if self.sleeping && self.power.sbycr & 0x80 != 0 {\n                self.enter_standby();\n            }\n"),
    # -- the trap's third fetch (sh2-python d95d35b) --
    ("TRAPA's third fetch lands three slots early", "pipeline.rs", "            // ``retire``: the sequence's MAs have left this slot by then.\n            self.place(ex);", "            // ``retire``: the sequence's MAs have left this slot by then.\n            self.place(ex - 3);"),
    # -- the read cycles (sh2-python f6669f2, docs/read-cycles.md; the reference's own pair
    # "a trap's third fetch is not made" and "... in a slot that is over" are the two above) --
    ("the read cycles: no extra state on a cache-through read", "core.rs", "        self.clock += self.read_extra;\n        self.bus_read(address, width, kind)", "        self.bus_read(address, width, kind)"),
    ("the read cycles: the extra state beside the buffered write", "core.rs", "        if self.clock < self.wb_end {\n            self.clock = self.wb_end;\n        }\n        self.clock += self.read_extra;\n        self.bus_read(address, width, kind)", "        if self.clock < self.wb_end {\n            self.clock = self.wb_end - 1;\n        }\n        self.clock += self.read_extra;\n        self.bus_read(address, width, kind)"),
    ("the read cycles: a fetch with the cache off skips it", "core.rs", "            if self.cache.enabled {\n                return self.cache_read(address, 32, FETCH);\n            }\n            return self.through_read(address, 32, FETCH | THROUGH);", "            if self.cache.enabled {\n                return self.cache_read(address, 32, FETCH);\n            }\n            return self.bus_read(address, 32, FETCH | THROUGH);"),
    ("the read cycles: a cache-through fetch skips it", "core.rs", "        if space == 1 {\n            return self.through_read(address, 32, FETCH | THROUGH);\n        }", "        if space == 1 {\n            return self.bus_read(address, 32, FETCH | THROUGH);\n        }"),
    ("the read cycles: a data read with the cache off skips it", "core.rs", "            if self.cache.enabled {\n                return self.cache_read(address, width, DATA);\n            }\n            return self.through_read(address, width, THROUGH);", "            if self.cache.enabled {\n                return self.cache_read(address, width, DATA);\n            }\n            return self.bus_read(address, width, THROUGH);"),
    ("the read cycles: a cache-through data read skips it", "core.rs", "        if space == 1 {\n            return self.through_read(address, width, THROUGH);\n        }", "        if space == 1 {\n            return self.bus_read(address, width, THROUGH);\n        }"),
    ("the read cycles: TAS skips it", "core.rs", "            let value = self.through_read(address, 8, THROUGH);", "            let value = self.bus_read(address, 8, THROUGH);"),
    ("the read cycles: a DMA read pays it", "core.rs", "            return self.bus_read(address, width, kind); // DMA never uses the cache", "            return self.through_read(address, width, kind); // DMA never uses the cache"),
    ("the read cycles: no search state on a miss", "core.rs", "        self.clock += self.read_extra;\n        if self.cache.ccr & (if kind & FETCH != 0 { CCR_ID } else { CCR_OD }) != 0 {", "        if self.cache.ccr & (if kind & FETCH != 0 { CCR_ID } else { CCR_OD }) != 0 {"),
    ("the read cycles: the search state after ID and OD are asked", "core.rs", "        self.clock += self.read_extra;\n        if self.cache.ccr & (if kind & FETCH != 0 { CCR_ID } else { CCR_OD }) != 0 {", "        if self.cache.ccr & (CCR_ID | CCR_OD) == 0 {\n            self.clock += self.read_extra;\n        }\n        if self.cache.ccr & (if kind & FETCH != 0 { CCR_ID } else { CCR_OD }) != 0 {"),
    ("the read cycles: a cache switched off behind a write: no extra state", "core.rs", "                if !self.cache.enabled {\n                    self.clock += self.read_extra;\n                    return self.bus_read(address, width, kind | THROUGH);\n                }", "                if !self.cache.enabled {\n                    return self.bus_read(address, width, kind | THROUGH);\n                }"),
    ("the read cycles: idle states on the same area", "core.rs", "        } else if area as i64 == self.bsc.idle_area {\n            return;", "        } else if false {\n            return;"),
    ("the read cycles: a write needs none at IW = 0", "core.rs", "            if states == 0 {\n                states = 1;\n            }\n", "            if states == 0 {\n                states = 0;\n            }\n"),
    ("the read cycles: a write always takes one", "core.rs", "            if states == 0 {\n                states = 1;\n            }\n", "            states = 1;\n"),
    ("the read cycles: the number of the area that comes", "core.rs", "        let mut states = self.bsc.idles[self.bsc.idle_area as usize];", "        let mut states = self.bsc.idles[area];"),
    ("the read cycles: the gap is not subtracted", "core.rs", "        if self.clock < self.bsc.idle_from + states {\n            self.clock = self.bsc.idle_from + states;\n        }", "        self.clock += states;"),
    ("the read cycles: a fill does not wait", "core.rs", "        if self.bsc.idle_area >= 0 {\n            self.idle(area, false);\n        }\n        self.access_width = 32;\n        if self.bsc.sdram[area] {", "        self.access_width = 32;\n        if self.bsc.sdram[area] {"),
    ("the read cycles: a fill is not waited for", "core.rs", "        if self.idle_cycles {\n            self.bsc.idle_area = area as i64;\n            self.bsc.idle_from = self.clock;\n        }\n        if self.clock >= self.bsc_due {\n            self.refresh_after();\n        }\n        self.cache.get(base | (address & 15), width)", "        self.bsc.idle_area = -1;\n        if self.clock >= self.bsc_due {\n            self.refresh_after();\n        }\n        self.cache.get(base | (address & 15), width)"),
    ("the read cycles: a read does not wait", "core.rs", "        if self.bsc.idle_area >= 0 && kind & VECTOR == 0 {", "        if false {"),
    ("the read cycles: a vector fetch waits", "core.rs", "        if self.bsc.idle_area >= 0 && kind & VECTOR == 0 {", "        if self.bsc.idle_area >= 0 {"),
    ("the read cycles: a read is not waited for", "core.rs", "        if self.idle_cycles && kind & VECTOR == 0 {", "        if false {"),
    ("the read cycles: a vector fetch is waited for", "core.rs", "        if self.idle_cycles && kind & VECTOR == 0 {", "        if self.idle_cycles {"),
    ("the read cycles: a write does not wait", "core.rs", "            self.idle(area, true);\n", ""),
    ("the read cycles: a DMA unit does not wait", "core.rs", "            if self.bsc.idle_area >= 0 {\n                self.idle(area, false);\n            }\n            self.access_width = 32;\n            let port = self.bsc.widths[area];", "            self.access_width = 32;\n            let port = self.bsc.widths[area];"),
    ("the read cycles: a DMA unit is not waited for", "core.rs", "            if self.idle_cycles {\n                self.bsc.idle_area = area as i64;\n                self.bsc.idle_from = self.clock;\n            }", "            if false {\n                self.bsc.idle_area = area as i64;\n                self.bsc.idle_from = self.clock;\n            }"),
    ("the read cycles: the width of a read", "core.rs", "        self.access_width = width;\n        let value;", "        let value;"),
    ("the read cycles: the width of a write", "core.rs", "        self.access_width = width;\n        let sdram = self.bsc.sdram[area];", "        let sdram = self.bsc.sdram[area];"),
    ("the read cycles: the width of a fill", "core.rs", "        self.access_width = 32;\n        if self.bsc.sdram[area] {", "        if self.bsc.sdram[area] {"),
    ("the read cycles: the width of a DMA unit", "core.rs", "            self.access_width = 32;\n            let port = self.bsc.widths[area];", "            let port = self.bsc.widths[area];"),
    ("the read cycles: IW read one area off", "bsc.rs", "            self.idles[area] = (((wcr >> (8 + 2 * area)) & 3) as i64).min(2);", "            self.idles[area] = (((wcr >> (6 + 2 * area)) & 3) as i64).min(2);"),
    ("the read cycles: IW = 11 as three", "bsc.rs", "            self.idles[area] = (((wcr >> (8 + 2 * area)) & 3) as i64).min(2);", "            self.idles[area] = (((wcr >> (8 + 2 * area)) & 3) as i64);"),
    ("the read cycles: a release leaves the last read", "bsc.rs", "        self.close_banks();\n        self.idle_area = -1;\n    }", "        self.close_banks();\n    }"),
    ("the read cycles: the last read not loaded", "bsc.rs", "        self.bsc.idle_area = values[28];\n        self.bsc.idle_from = values[29];\n", ""),
    ("the read cycles: a bare state keeps the last read", "cpu.rs", "        self.bsc.idle_area = -1;\n        self.bsc_forget_times();", "        self.bsc_forget_times();"),
    ("the read cycles: a bare state keeps the buffered write", "cpu.rs", "            self.wb_end = 0;\n            self.ccr_at = 0;\n            self.p_mm_end = 0;\n            self.p_slot = 0;\n            self.pipeline_restart();", "            self.ccr_at = 0;\n            self.p_mm_end = 0;\n            self.p_slot = 0;\n            self.pipeline_restart();"),
    ("the read cycles: a bare state keeps the purge behind it", "cpu.rs", "            self.wb_end = 0;\n            self.ccr_at = 0;\n            self.p_mm_end = 0;\n            self.p_slot = 0;\n            self.pipeline_restart();", "            self.wb_end = 0;\n            self.p_mm_end = 0;\n            self.p_slot = 0;\n            self.pipeline_restart();"),
    ("the read cycles: a bare state keeps the multiplier", "cpu.rs", "            self.wb_end = 0;\n            self.ccr_at = 0;\n            self.p_mm_end = 0;\n            self.p_slot = 0;\n            self.pipeline_restart();", "            self.wb_end = 0;\n            self.ccr_at = 0;\n            self.p_slot = 0;\n            self.pipeline_restart();"),
    ("the read cycles: a bare state keeps the banks and the refresh", "cpu.rs", "        self.bsc_forget_times();\n", ""),
    ("the read cycles: a bare state keeps the refresh", "bsc.rs", "        self.bsc.forget_times();\n        self.refresh_end = 0;\n    }", "        self.bsc.forget_times();\n    }"),
    ("the read cycles: a bare state keeps the banks", "bsc.rs", "        self.ready = [[0, 0]; 4];\n        self.pre_ok = [[0, 0]; 4];\n", ""),
    ("the read cycles: idle cycles from another chip's state", "cpu.rs", "        if !self.idle_cycles {\n            self.bsc.idle_area = -1; // a state from a chip that makes them, in one that does not\n        }", "        if false {\n            self.bsc.idle_area = -1; // a state from a chip that makes them, in one that does not\n        }"),
    ("the read cycles: a slave has idle states", "cpu.rs", "            idle_cycles: read_cycles && options.mode == Mode::Master,", "            idle_cycles: read_cycles,"),
    ("the read cycles: off by default", "cpu.rs", "            read_cycles: true,\n", "            read_cycles: false,\n"),
    ("the read cycles: read_cycles=False keeps the extra state", "cpu.rs", "            read_extra: if read_cycles { 1 } else { 0 },", "            read_extra: 1,"),
    ("the read cycles: read_cycles=False keeps the idle states", "cpu.rs", "            idle_cycles: read_cycles && options.mode == Mode::Master,", "            idle_cycles: options.mode == Mode::Master,"),
    # -- the middle timing level (sh2-python 5738e25, docs/middle-level.md; tests in
    # src/middle_tests.rs and rung 3m's lockstep) --
    ("middle: the last MA is not carried", "middle.rs",
     "self.p_lu_slot = if mas.last() == Some(&(1 + stall)) { 1 } else { 0 };", "self.p_lu_slot = 0;"),
    ("middle: the carried values are not in a loaded state", "pipeline.rs",
     "        self.p_mm_end = values[6];\n        self.p_lu_dest = values[7] as u32;\n        self.p_lu_slot = values[8];",
     "        self.p_mm_end = 0;\n        self.p_lu_dest = 0;\n        self.p_lu_slot = 0;"),
    ("middle: the loaded register is not carried", "middle.rs",
     "self.p_lu_dest = tables.load_dest[op as usize];", "self.p_lu_dest = 0;"),
    ("middle: the multiplier's end is not carried", "middle.rs",
     "self.p_mm_end = opened + took + plan.mm;", ""),
    ("middle: the multiplier's end is that of its MA", "middle.rs",
     "self.p_mm_end = opened + took + plan.mm;", "self.p_mm_end = opened + took;"),
    ("middle: no load-use split", "middle.rs",
     "self.tables.uses[op as usize] & self.p_lu_dest != 0", "false"),
    ("middle: no split with a fetch", "middle.rs",
     "(middle_new(pc, target) && plan.stall == 0)", "false"),
    ("middle: a split where the next ID is held", "middle.rs",
     "(middle_new(pc, target) && plan.stall == 0)", "middle_new(pc, target)"),
    ("middle: a slot's fetch by its own address", "middle.rs",
     "    if target >= 0 {\n        target & 2 != 0\n    } else {\n        pc & 2 == 0\n    }", "    pc & 2 == 0"),
    ("middle: no split inside an instruction", "middle.rs",
     "self.m_split = if new && stall != 0 && plain { stall } else { -1 };", "self.m_split = -1;"),
    ("middle: MAC at table 7.2's 3 states", "middle.rs",
     "let mut states = if plain { 1 + stall } else { tables.states[op as usize] };",
     "let mut states = tables.states[op as usize];"),
    ("middle: the accesses back to back", "middle.rs",
     "        self.clock = self.p_ex + slot + self.i_extra;\n        self.i_open = self.clock;",
     "        self.i_open = self.clock;"),
    ("middle: the clock does not step back", "middle.rs",
     "self.clock = ex + states + self.i_extra;", "self.clock = self.clock.max(ex + states + self.i_extra);"),
    ("middle: a fetch pays its first state", "middle.rs",
     "                self.clock -= 1; // its first state is under an earlier instruction's slot\n", ""),
    ("middle: a moved PC keeps the carried values", "middle.rs",
     "            self.fl1 = -1;\n            self.p_lu_slot = 0;\n        }", "            self.fl1 = -1;\n        }"),
    ("middle: an exception keeps them", "middle.rs",
     "        self.exception_instruction(vector, saved_pc, level, sequence, external);\n        self.p_lu_slot = 0;",
     "        self.exception_instruction(vector, saved_pc, level, sequence, external);"),
    ("middle: a refetch keeps them", "pipeline.rs",
     "        self.p_lu_dest = 0;\n        self.p_lu_slot = -1;\n        self.fl0 = -1;", "        self.p_lu_dest = 0;\n        self.fl0 = -1;"),
    ("a state forgets that the host moved the PC", "pipeline.rs",
     "self.p_pc = ring_values[48] as u32;", "self.p_pc = self.pc;"),
    ("middle: a state does not name its level", "cpu.rs",
     "            timing: self.timing.name().to_string(),\n", ""),
    ("middle: another level's state is taken", "cpu.rs",
     "if !state.pipeline.is_empty() && !state.timing.is_empty() && state.timing != self.timing.name() {",
     "if false {"),
)  # fmt: skip

# Faults whose change no program can observe (methodology: noted, not counted).
EQUIVALENT = {
    "the ICR-read window ends a state late": "a read at the capture's own clock catches the FRT up first (read8's run_until), which makes the capture, so no capture at that clock is left to delay",
    "MOV.L @Rm+,Rm increments too": "the load writes Rm after the increment: R[n] = value overwrites it",
    "BSRF writes PR before reading Rm": "PR is not one of R0-R15, so reading Rm after writing PR reads the same value",
    "the UBC answers unmapped bytes": "an unmapped byte is never written (write8 checks the map), so it reads 0 either way",
    "the INTC resets before the cache": "each reset writes its own module's fields only, and what two of them compute "
    "from the others (INTC.update, the BSC's reschedule) reset() computes again after them; the vector reads in "
    "between can only see an earlier next event, and a service made early changes no count. sh2-rust-fast's rung 5 "
    "does catch this change, and only there is it one: its BSC reset makes the timer service it had put off, which "
    "must come before the FRT and WDT reset (docs/status.md, 2026-12-23)",
}

RUNGS = ("cargo test", "rung 0", "rung 1", "rung 3", "rung 4", "rung 5", "rung 3i", "rung 3m", "rung 2 prefix")


def apply(worker: Path, fault: tuple | None) -> None:
    """A fresh copy of the crate in ``worker``, with ``fault`` applied."""
    src = worker / "src"
    if src.exists():
        aside = WORK / "aside" / f"{os.getpid()}-{worker.name}-{len(list((WORK / 'aside').glob('*'))) if (WORK / 'aside').exists() else 0}"
        aside.parent.mkdir(parents=True, exist_ok=True)
        shutil.move(str(src), str(aside))  # the previous copy is set aside, never deleted
    shutil.copytree(ROOT / "src", src)
    for part in ("tests",):
        if (worker / part).exists():
            shutil.move(str(worker / part), str(WORK / "aside" / f"{os.getpid()}-{worker.name}-{part}-{id(fault)}"))
        shutil.copytree(ROOT / part, worker / part)
    for name in ("Cargo.toml", "Cargo.lock"):
        shutil.copy2(ROOT / name, worker / name)
    if fault:
        _, file, find, replacement = fault
        path = src / file
        text = path.read_text()
        if text.count(find) != 1:
            raise SystemExit(f"fault {fault[0]!r}: its text occurs {text.count(find)} times in {file}")
        path.write_text(text.replace(find, replacement))
    for path in list(src.rglob("*")) + list((worker / "tests").rglob("*")) + [worker / "Cargo.toml"]:
        if path.is_file():
            os.utime(path)


#: Per-rung time limits (sh2-rust-fast's, 2026-12-11): the unbroken copy runs first and alone;
#: each rung's limit is ``HANG_FACTOR`` times its time there (at least ``HANG_FLOOR_S``). A
#: fault's rung that runs past it is stopped and catches, as a hang: a fault that makes the
#: core loop forever changed what can be observed. A fault cannot make a rung that ends ten
#: times slower, and a machine that busy shows as "(hang)" in the verdict. Before the control
#: has set a rung's limit (and for the build, where a cold one is not a hang), an hour.
HANG_FACTOR = 10
HANG_FLOOR_S = 60.0
LIMITS: dict[str, float] = {}


def run(cmd: list, env: dict, rung: str, control: bool) -> str | None:
    """None if ``cmd`` passes; else ``rung``, tagged "(hang)" when it ran past its limit.
    ``cmd`` runs in its own process group, and the whole group is killed at the limit: killing
    cargo alone left its test binary spinning as an orphan (four found on 2026-12-21, up to 3.4
    days old)."""
    started = time.monotonic()
    process = subprocess.Popen(cmd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                               start_new_session=True)  # fmt: skip
    try:
        code = process.wait(timeout=LIMITS.get(rung, 3600.0))
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()
        return f"{rung} (hang)"
    if control:
        LIMITS[rung] = max(HANG_FLOOR_S, HANG_FACTOR * (time.monotonic() - started))
    return None if code == 0 else rung


def judge(worker: Path, label: str, control: bool = False) -> str | None:
    """The first rung that fails on ``worker``'s build, or None. ``control``: the unbroken
    copy, whose times set every rung's limit."""
    env = {**os.environ, "CARGO_TARGET_DIR": str(worker / "target")}
    stable = Path.home() / ".rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin"
    if (stable / "cargo").exists():
        env["PATH"] = f"{stable}:{env['PATH']}"
    manifest = ["--manifest-path", str(worker / "Cargo.toml")]
    release = worker / "target" / "release"
    out = worker / "out"
    out.mkdir(exist_ok=True)
    scripts = ROOT / "scripts"
    rung_env = {**env, "BIN": str(release / "sh2-trace"), "OUT": str(out), "LABEL": label}
    steps = [
        ("build", ["nice", "-n", "19", "cargo", "build", "--release", "-q", "-j", "2", *manifest], env),
        ("cargo test", ["nice", "-n", "19", "cargo", "test", "--release", "-q", "-j", "2", *manifest], env),
        ("rung 0", [str(scripts / "rung0.sh")], rung_env),
        ("rung 1", [str(scripts / "rung1.sh")], {**rung_env, "BIN": str(release)}),
        ("rung 3", [str(scripts / "rung3.sh")], rung_env),
        ("rung 4", [str(scripts / "rung4.sh")], rung_env),
        ("rung 5", [str(scripts / "rung5.sh")], rung_env),
        ("rung 3i", [str(scripts / "rung3i.sh")], rung_env),
        ("rung 3m", [str(scripts / "rung3m.sh")], rung_env),
        ("rung 2 prefix", [str(scripts / "rung2.sh")], {**rung_env, "BIN": str(release), "FULL": "0", "PREFIX": "300000"}),
    ]  # fmt: skip
    for rung, cmd, step_env in steps:
        verdict = run(cmd, step_env, rung, control and rung != "build")
        if verdict is not None:
            return verdict
    return None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--only", help="fault numbers, e.g. 1,5,9 (1-based; 0 is the unbroken copy)")
    args = parser.parse_args()
    numbers = [int(n) for n in args.only.split(",")] if args.only else list(range(1, len(FAULTS) + 1))
    # Every anchor first: a fault whose text no longer occurs exactly once is an error here,
    # before anything runs. (It used to raise in a worker thread, which ended that worker
    # without a word and left the rest of its queue unjudged.)
    stale = [
        f"{n} ({name}): its text occurs {count} times in {file}"
        for n in numbers
        for name, file, find, _ in [FAULTS[n - 1]]
        if (count := (ROOT / "src" / file).read_text().count(find)) != 1
    ]
    if stale:
        print("rung 6: STALE ANCHORS, nothing run: " + "; ".join(stale))
        return 2
    WORK.mkdir(parents=True, exist_ok=True)
    base = WORK / "w0"
    apply(base, None)
    verdict = judge(base, "faults-w0", control=True)
    print("  limits: " + ", ".join(f"{k} {v:.0f} s" for k, v in LIMITS.items()), flush=True)
    print(f"  0 unbroken copy: {'passes every rung' if verdict is None else 'FAILS ' + verdict}", flush=True)
    if verdict is not None:
        return 1
    jobs: queue.Queue = queue.Queue()
    for n in numbers:
        jobs.put(n)
    results: dict[int, str | None] = {}
    lock = threading.Lock()

    def worker(index: int) -> None:
        place = WORK / f"w{index}"
        if not place.exists() and base.exists():
            shutil.copytree(base / "target", place / "target", symlinks=True)  # a warm build directory
        while True:
            try:
                n = jobs.get_nowait()
            except queue.Empty:
                return
            fault = FAULTS[n - 1]
            apply(place, fault)
            caught = judge(place, f"faults-w{index}")
            with lock:
                results[n] = caught
                print(f"{n:3} {fault[0]}: {'caught by ' + caught if caught else 'MISSED'}", flush=True)

    threads = [threading.Thread(target=worker, args=(i + 1,)) for i in range(args.jobs)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    if unjudged := sorted(set(numbers) - set(results)):
        print(f"rung 6: a worker stopped; {len(unjudged)} faults not judged: {unjudged}")
        return 2
    for n in list(results):
        if FAULTS[n - 1][0] in EQUIVALENT and not results[n]:
            print(f"{n:3} {FAULTS[n - 1][0]}: equivalent ({EQUIVALENT[FAULTS[n - 1][0]]}), not counted")
            del results[n]
    caught = sum(1 for v in results.values() if v)
    by_rung: dict[str, int] = {}
    for v in results.values():
        if v:
            by_rung[v] = by_rung.get(v, 0) + 1
    print(f"rung 6: {caught} of {len(results)} seeded faults caught; first catches: "
          + ", ".join(f"{k} {by_rung[k]}" for k in (*RUNGS, "build", *(f"{r} (hang)" for r in RUNGS)) if k in by_rung))  # fmt: skip
    missed = [n for n, v in results.items() if not v]
    if missed:
        print("missed: " + ", ".join(f"{n} ({FAULTS[n - 1][0]})" for n in sorted(missed)))
    return 0 if caught == len(results) else 1


if __name__ == "__main__":
    sys.exit(main())
