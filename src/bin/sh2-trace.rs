// SPDX-License-Identifier: MIT
//! The Rust side of the lockstep: run scenarios on this crate, write their traces.
//!
//!     sh2-trace OUT_DIR SCENARIO.json [...]
//!
//! The transcription of scripts/reference_trace.py (its docstring has the trace format):
//! the same board, the same operations, the same lines, byte for byte.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use serde_json::Value;
use sh2::bus::{Bus, BusContext, Pins};
use sh2::state::ChipState;
use sh2::{Mode, Options, Sh7604, Timing};

fn crc32(crc: u32, bytes: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for (i, entry) in table.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
            }
            *entry = c;
        }
        table
    });
    let mut c = !crc;
    for &b in bytes {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// The trace: lines straight out, or folded into one CRC-32 per slice.
struct Out {
    text: Vec<u8>,
    slice: u64,
    crc: u32,
    lines: u64,
    number: u64,
}

impl Out {
    fn line(&mut self, text: &str) {
        if self.slice != 0 {
            self.crc = crc32(self.crc, text.as_bytes());
            self.crc = crc32(self.crc, b"\n");
            self.lines += 1;
        } else {
            self.text.extend_from_slice(text.as_bytes());
            self.text.push(b'\n');
        }
    }

    fn close_slice(&mut self, clock: i64, pc: u32) {
        if self.slice != 0 {
            let line = format!("slice {} {} {:08x} {} {:x}\n", self.number, self.lines, self.crc, clock, pc);
            self.text.extend_from_slice(line.as_bytes());
            self.number += 1;
            self.crc = 0;
            self.lines = 0;
        }
    }
}

fn xorshift_fill(size: usize, seed: u32) -> Vec<u8> {
    let mut x = if seed == 0 { 0x12345678u32 } else { seed };
    let mut out = vec![0u8; size];
    let mut i = 0;
    while i < size {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let bytes = x.to_be_bytes();
        let n = 4.min(size - i);
        out[i..i + n].copy_from_slice(&bytes[..n]);
        i += 4;
    }
    out
}

struct Region {
    base: u32,
    size: u32,
    span: u32,
    data: Vec<u8>,
}

/// The scenario's board: regions, waits, and the trace of every callback.
struct Board {
    regions: Vec<Region>,
    area_waits: [i64; 4],
    address_waits: HashMap<u32, i64>,
    pattern: bool,
    write_wait: i64,
    /// A write to this address drives FTI from inside the callback (request S1):
    /// ``pins.fti``, the reference's property setter.
    fti_port: Option<u32>,
    out: Out,
}

fn num(v: &Value) -> i64 {
    v.as_i64().unwrap_or_else(|| panic!("not an integer: {v}"))
}

impl Board {
    fn new(spec: &Value, out: Out) -> Board {
        let mut regions = Vec::new();
        if let Some(list) = spec.get("regions").and_then(|v| v.as_array()) {
            for r in list {
                let base = num(&r["base"]) as u32;
                let size = num(&r["size"]) as u32;
                let span = r.get("span").map(num).unwrap_or(size as i64) as u32;
                let mut data = match r.get("xorshift") {
                    Some(seed) => xorshift_fill(size as usize, num(seed) as u32),
                    None => vec![0u8; size as usize],
                };
                if let Some(chunks) = r.get("chunks").and_then(|v| v.as_array()) {
                    for chunk in chunks {
                        let offset = num(&chunk[0]) as usize;
                        let blob = hex(chunk[1].as_str().unwrap());
                        data[offset..offset + blob.len()].copy_from_slice(&blob);
                    }
                }
                regions.push(Region { base, size, span, data });
            }
        }
        let mut area_waits = [0i64; 4];
        if let Some(list) = spec.get("area_waits").and_then(|v| v.as_array()) {
            for (i, w) in list.iter().enumerate() {
                area_waits[i] = num(w);
            }
        }
        let mut address_waits = HashMap::new();
        if let Some(map) = spec.get("address_waits").and_then(|v| v.as_object()) {
            for (a, w) in map {
                address_waits.insert(a.parse::<u32>().unwrap(), num(w));
            }
        }
        let pattern = spec.get("pattern").and_then(|v| v.as_bool()).unwrap_or(false);
        let write_wait = spec.get("write_wait").map(num).unwrap_or(0);
        let fti_port = spec.get("fti_port").and_then(|v| v.as_i64()).map(|a| a as u32);
        Board { regions, area_waits, address_waits, pattern, write_wait, fti_port, out }
    }

    fn locate(&mut self, address: u32) -> Option<(usize, usize)> {
        for (i, region) in self.regions.iter().enumerate() {
            if region.base <= address && (address as u64) < region.base as u64 + region.span as u64 {
                return Some((i, ((address - region.base) % region.size) as usize));
            }
        }
        None
    }

    fn get(&mut self, address: u32, width: u32) -> u32 {
        let mut value: u32 = 0;
        for i in 0..(width >> 3) {
            let byte = match self.locate(address.wrapping_add(i)) {
                Some((r, offset)) => self.regions[r].data[offset] as u32,
                None => 0,
            };
            value = (value << 8) | byte;
        }
        if self.pattern && self.locate(address).is_none() {
            let mask = if width == 32 { u32::MAX } else { (1u32 << width) - 1 };
            return address.wrapping_mul(0x01010101) & mask;
        }
        value
    }

    fn put(&mut self, address: u32, width: u32, value: u32) {
        let count = width >> 3;
        for i in 0..count {
            if let Some((r, offset)) = self.locate(address.wrapping_add(i)) {
                self.regions[r].data[offset] = ((value as u64 >> (8 * (count - 1 - i))) & 0xFF) as u8;
            }
        }
    }

    fn waits(&self, address: u32) -> i64 {
        self.area_waits[((address >> 25) & 3) as usize] + self.address_waits.get(&address).copied().unwrap_or(0)
    }
}

impl Bus for Board {
    fn read(&mut self, address: u32, width: u32, kind: u32, cx: &mut BusContext) -> u32 {
        let clock = cx.clock;
        cx.wait += self.waits(address);
        let value = self.get(address, width);
        let cs = cx.cycle_states[((address >> 25) & 3) as usize];
        let line = format!("r {:08x} {} {} {} {} {} {:x}", address, width, kind, clock, cs, cx.wait, value);
        self.out.line(&line);
        value
    }

    fn write(&mut self, address: u32, width: u32, value: u32, kind: u32, cx: &mut BusContext) {
        let clock = cx.clock;
        cx.wait += self.waits(address) + self.write_wait;
        self.put(address, width, value);
        let cs = cx.cycle_states[((address >> 25) & 3) as usize];
        let line = format!("w {:08x} {} {} {} {} {} {:x}", address, width, kind, clock, cs, cx.wait, value);
        self.out.line(&line);
        if Some(address) == self.fti_port {
            cx.pins.fti = value & 1;
        }
    }

    fn observe(&mut self, address: u32, width: u32, kind: u32) {
        self.out.line(&format!("o {address:08x} {width} {kind}"));
    }

    fn on_ftoa(&mut self, level: u32, clock: i64, _pins: &mut Pins) {
        self.out.line(&format!("ftoa {level} {clock}"));
    }

    fn on_ftob(&mut self, level: u32, clock: i64, _pins: &mut Pins) {
        self.out.line(&format!("ftob {level} {clock}"));
    }

    fn on_dack(&mut self, channel: u32, clock: i64, _pins: &mut Pins) {
        self.out.line(&format!("dack {channel} {clock}"));
    }

    fn on_txd(&mut self, byte: u32, clock: i64, _pins: &mut Pins) {
        self.out.line(&format!("txd {byte} {clock}"));
    }

    fn on_wdtovf(&mut self, clock: i64, _pins: &mut Pins) {
        self.out.line(&format!("wdtovf {clock}"));
    }
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}

fn state_text(state: &ChipState) -> String {
    let modules: Vec<String> = state
        .modules
        .iter()
        .map(|(name, values)| {
            let fields: Vec<String> = values.iter().map(|(k, v)| format!("{k}={v}")).collect();
            format!("{}:{}", name, fields.join(","))
        })
        .collect();
    let r: Vec<String> = state.r.iter().map(|v| v.to_string()).collect();
    let pipeline: Vec<String> = state.pipeline.iter().map(|v| v.to_string()).collect();
    format!(
        "S r={} sr={} gbr={} vbr={} mach={} macl={} pr={} pc={} dt={} flags={} {} {} {} clock={} pipeline={} modules={}",
        r.join(","),
        state.sr,
        state.gbr,
        state.vbr,
        state.mach,
        state.macl,
        state.pr,
        state.pc,
        state.delay_target,
        state.sleeping as u8,
        state.no_interrupt as u8,
        state.address_error as u8,
        state.nmi_pending as u8,
        state.clock,
        pipeline.join(","),
        modules.join(";")
    )
}

fn step_text(chip: &Sh7604<Board>, states: i64) -> String {
    let r: Vec<String> = chip.r.iter().map(|v| format!("{v:x}")).collect();
    format!(
        "s {} {} {:x} {} {:x} {} {} {:x} {:x} {:x} {:x} {:x}",
        states,
        chip.clock,
        chip.pc,
        chip.delay_target,
        chip.sr,
        chip.sleeping as u8,
        r.join(" "),
        chip.gbr,
        chip.vbr,
        chip.mach,
        chip.macl,
        chip.pr
    )
}

struct Runner {
    chip: Option<Sh7604<Board>>,
    options: Options,
    state_at_slice: bool,
    steps: u64,
}

impl Runner {
    fn chip(&mut self) -> &mut Sh7604<Board> {
        self.chip.as_mut().unwrap()
    }

    fn line(&mut self, text: &str) {
        self.chip().bus.out.line(text);
    }

    fn drain_log(&mut self) {
        let chip = self.chip();
        if let Some(log) = chip.pipeline_log.as_mut() {
            let events: Vec<String> = log.drain(..).map(|e| e.text()).collect();
            for text in events {
                chip.bus.out.line(&text);
            }
        }
    }

    fn one_step(&mut self) {
        let states = self.chip().step();
        self.drain_log();
        let text = step_text(self.chip.as_ref().unwrap(), states);
        self.line(&text);
        self.steps += 1;
        let slice = self.chip().bus.out.slice;
        if slice != 0 && self.steps % slice == 0 {
            if self.state_at_slice {
                let state = self.chip().capture_state();
                self.line(&state_text(&state));
            }
            let chip = self.chip();
            let (clock, pc) = (chip.clock, chip.pc);
            chip.bus.out.close_slice(clock, pc);
        }
    }

    fn set(&mut self, field: &str, value: &Value) {
        let chip = self.chip();
        let v = || num(value);
        match field {
            "pc" => chip.pc = v() as u32,
            "sr" => chip.sr = v() as u32,
            "gbr" => chip.gbr = v() as u32,
            "vbr" => chip.vbr = v() as u32,
            "mach" => chip.mach = v() as u32,
            "macl" => chip.macl = v() as u32,
            "pr" => chip.pr = v() as u32,
            "delay_target" => chip.delay_target = v(),
            "irl" => chip.irl = v() as u32,
            "nmi" => chip.nmi = v() as u32,
            "dreq0" => chip.dreq0 = v() as u32,
            "dreq1" => chip.dreq1 = v() as u32,
            "ftci" => chip.ftci = v() as u32,
            "fti" => chip.set_fti(v() as u32, None),
            "clock" => chip.clock = v(),
            "sleeping" => chip.sleeping = truthy(value),
            "replay_interrupts" => chip.replay_interrupts = truthy(value),
            "pipeline_log" => chip.pipeline_log = if truthy(value) { Some(Vec::new()) } else { None },
            "free_fetch" => chip.free_fetch = truthy(value),
            "dmac_run_disabled" => chip.dmac_run_disabled = truthy(value),
            _ => panic!("unknown field {field}"),
        }
    }

    fn run(&mut self, ops: &[Value]) {
        for op in ops {
            self.op(op.as_array().unwrap());
        }
        self.drain_log();
        let state = self.chip().capture_state();
        self.line(&state_text(&state));
        let steps = self.steps;
        let chip = self.chip();
        let (clock, pc) = (chip.clock, chip.pc);
        chip.bus.out.close_slice(clock, pc);
        let line = format!("end {} {}\n", steps, chip.clock);
        chip.bus.out.text.extend_from_slice(line.as_bytes());
    }

    fn op(&mut self, op: &[Value]) {
        let name = op[0].as_str().unwrap();
        match name {
            "reset" => self.chip().reset(truthy(&op[1])),
            "set" => self.set(op[1].as_str().unwrap(), &op[2]),
            "r" => {
                let n = num(&op[1]) as usize;
                self.chip().r[n] = num(&op[2]) as u32;
            }
            "cycle_states" => {
                let list = op[1].as_array().unwrap();
                for (i, v) in list.iter().enumerate() {
                    self.chip().bsc.cycle_states[i] = num(v);
                }
            }
            "restart" => self.chip().pipeline_restart(),
            "drop_fetched" => self.chip().drop_fetched(),
            "step" => {
                for _ in 0..num(&op[1]) {
                    self.one_step();
                }
            }
            "run_until" => {
                let (stop, limit) = (num(&op[1]) as u32, num(&op[2]));
                let mut count = 0;
                while (self.chip().pc != stop || self.chip().delay_target >= 0) && count < limit {
                    self.one_step();
                    count += 1;
                }
                let clock = self.chip().clock;
                self.line(&format!("= {count} {clock}"));
            }
            "read" => {
                let value = self.chip().read(num(&op[1]) as u32, num(&op[2]) as u32);
                self.drain_log();
                let clock = self.chip().clock;
                self.line(&format!("= {value:x} {clock}"));
            }
            "write" => {
                self.chip().write(num(&op[1]) as u32, num(&op[2]) as u32, num(&op[3]) as u32);
                self.drain_log();
                let clock = self.chip().clock;
                self.line(&format!("= w {clock}"));
            }
            "module_read" => {
                let value = self.chip().module_read_direct(num(&op[1]) as u32, num(&op[2]) as u32);
                let clock = self.chip().clock;
                self.line(&format!("= {value:x} {clock}"));
            }
            "module_write" => {
                self.chip().module_write_direct(num(&op[1]) as u32, num(&op[2]) as u32, num(&op[3]) as u32);
                let clock = self.chip().clock;
                self.line(&format!("= w {clock}"));
            }
            "write_ccr" => self.chip().cache.write_ccr(num(&op[1]) as u32),
            "cache_put" => self.chip().cache.put(num(&op[1]) as u32, num(&op[2]) as u32, num(&op[3]) as u32),
            "sci_receive" => self.chip().sci_receive(num(&op[1]) as u32),
            "bus_released" => self.chip().bsc.bus_released(),
            "inject" => self.chip().inject_interrupt(num(&op[1]) as u32, num(&op[2])),
            "fti" => {
                let clock = op[2].as_i64();
                self.chip().set_fti(num(&op[1]) as u32, clock);
            }
            "frt_internal" => {
                let chip = self.chip();
                let values: Vec<String> = chip.frt.internal().iter().map(|v| v.to_string()).collect();
                let line = format!("= frt {} {}", values.join(","), chip.fti());
                self.line(&line);
            }
            "save_restore" => {
                let state = self.chip().capture_state();
                self.chip().restore_state(&state).unwrap();
            }
            "fresh_restore" => {
                let mut old = self.chip.take().unwrap();
                let state = old.capture_state();
                let log = old.pipeline_log.take();
                let free_fetch = old.free_fetch;
                let mut chip = Sh7604::new(old.into_bus(), self.options);
                chip.pipeline_log = log;
                chip.free_fetch = free_fetch;
                chip.restore_state(&state).unwrap();
                self.chip = Some(chip);
            }
            "state" => {
                let state = self.chip().capture_state();
                self.line(&state_text(&state));
            }
            "poke" => {
                let address = num(&op[1]) as u32;
                let blob = hex(op[2].as_str().unwrap());
                for (i, byte) in blob.iter().enumerate() {
                    self.chip().bus.put(address.wrapping_add(i as u32), 8, *byte as u32);
                }
            }
            _ => panic!("unknown operation {name}"),
        }
    }
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
        _ => false,
    }
}

/// Rung 0: every table the core decodes with (scripts/tables_reference.py's format).
fn tables(out: &Path) {
    use sh2::cpu::tables;
    use sh2::decode::FORMS;
    use sh2::disasm::disassemble_word;
    use sh2::pipeline::{plan_index, plans, CLASSES, EXCEPTIONS};
    let t = tables();
    let mut text = String::new();
    let target = |i: &sh2::disasm::Instruction| i.target.map(|v| v as i64).unwrap_or(-1);
    for op in 0..0x10000usize {
        let name = match t.index[op] {
            Some(n) => FORMS[n as usize].handler,
            None => "_illegal",
        };
        let a = disassemble_word(op as u32, 0x06001000);
        let b = disassemble_word(op as u32, 0x06001002);
        text += &format!(
            "{:04x} {} {} {} {} {} {} [{}] {} [{}] {}\n",
            op,
            name,
            t.plan[op].name,
            t.load_dest[op],
            t.uses[op],
            t.slot_illegal[op],
            t.blocks[op],
            a.text(),
            target(&a),
            b.text(),
            target(&b)
        );
    }
    for c in CLASSES.iter().chain(EXCEPTIONS.iter()) {
        let p = &plans()[plan_index(c.name)];
        let mas: Vec<String> = p.mas.iter().map(|m| m.to_string()).collect();
        text += &format!(
            "class {} [{}] [{}] {} {} {} [{}] plan [{}] {} {} {} {} {}\n",
            c.name,
            c.category,
            c.stages,
            c.states,
            c.next_id_stall,
            c.mm,
            c.figure,
            mas.join(","),
            p.stall,
            p.mul,
            p.mm,
            p.kind,
            p.tail
        );
    }
    let out_text = Out { text: Vec::new(), slice: 0, crc: 0, lines: 0, number: 0 };
    let chip = Sh7604::new(Board::new(&Value::Null, out_text), Options::default());
    for i in 0..512u32 {
        let name = chip.module_at(0xFFFFFE00 + i).map(|m| m.name()).unwrap_or("-");
        text += &format!("onchip {:08x} {}\n", 0xFFFFFE00 + i, name);
    }
    fs::write(out, text).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args[1] == "--tables" {
        tables(Path::new(&args[2]));
        return;
    }
    let out_dir = Path::new(&args[1]);
    fs::create_dir_all(out_dir).unwrap();
    for path in &args[2..] {
        let path = Path::new(path);
        let scenario: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        let o = scenario.get("options").cloned().unwrap_or(Value::Null);
        let options = Options {
            mode: if o.get("mode").and_then(|v| v.as_str()) == Some("slave") { Mode::Slave } else { Mode::Master },
            area0_width: o.get("area0_width").map(num).unwrap_or(32) as u32,
            undefined: o.get("undefined").map(num).unwrap_or(0) as u32,
            observe: o.get("observe").map(truthy).unwrap_or(false),
            timing: match o.get("timing").and_then(|v| v.as_str()) {
                None | Some("pipeline") => Timing::Pipeline,
                Some("middle") => Timing::Middle,
                Some("instruction") => Timing::Instruction,
                Some(other) => panic!("timing must be \"pipeline\", \"middle\" or \"instruction\", not {other}"),
            },
            sdram_refresh: o.get("sdram_refresh").map(truthy).unwrap_or(true),
            read_cycles: o.get("read_cycles").map(truthy).unwrap_or(true),
        };
        let slice = scenario.get("slice").map(num).unwrap_or(0) as u64;
        let out = Out { text: Vec::new(), slice, crc: 0, lines: 0, number: 0 };
        let board = Board::new(scenario.get("board").unwrap_or(&Value::Null), out);
        let state_at_slice = scenario.get("state_at_slice").map(truthy).unwrap_or(true);
        let mut runner = Runner { chip: Some(Sh7604::new(board, options)), options, state_at_slice, steps: 0 };
        runner.run(scenario["ops"].as_array().unwrap());
        let text = std::mem::take(&mut runner.chip().bus.out.text);
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let mut file = fs::File::create(out_dir.join(format!("{stem}.trace"))).unwrap();
        file.write_all(&text).unwrap();
    }
}
