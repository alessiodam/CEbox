use cebox_core::{
    Calc,
    debug::{Breakpoint, Expression, Frame, LogEntry, PortWatch},
    disassembler::{Instruction, Symbols, disassemble},
    os::VatEntry,
};

use crate::{
    debugger::{
        arm_state::{ArmSnapshot, ArmView},
        dock_data::dock_data,
        hardware::{LCD_REGISTERS, TIMER_REGISTERS},
        system::StackEntry,
    },
    emulator::Machine,
    layout::Panel,
};

pub const LISTING_LINES: usize = 40;
pub const MEMORY_ROWS: usize = 16;
pub const MEMORY_COLUMNS: usize = 16;
pub const STACK_ENTRIES: usize = 16;
pub const PROFILE_ENTRIES: usize = 40;
pub const LOG_ENTRIES: usize = 200;
const ADDRESS_MASK: u32 = 0xFF_FFFF;
const LONG_WIDTH: u32 = 3;
const SHORT_WIDTH: u32 = 2;

pub struct Register {
    pub name: &'static str,
    pub value: u32,
    pub digits: usize,
}

pub struct Line {
    pub instruction: Instruction,
    pub bytes: Vec<u8>,
    pub label: Option<String>,
}

pub struct BasicSnapshot {
    pub name: String,
    pub source: String,
    pub line: usize,
    pub breakpoints: Vec<usize>,
}

#[derive(Default)]
pub struct DockData {
    pub memory: Vec<u8>,
    pub console: String,
    pub op_registers: Vec<(String, String)>,
    pub vat: Vec<(VatEntry, String)>,
    pub peripherals: Vec<(&'static str, String)>,
    pub timer_registers: [u32; TIMER_REGISTERS],
    pub lcd_registers: [u32; LCD_REGISTERS],
    pub floating_stack: Vec<StackEntry>,
    pub operator_stack: Vec<StackEntry>,
    pub basic: Option<BasicSnapshot>,
    pub history: Vec<(Line, u64)>,
    pub profile: Vec<(u32, u64, Option<String>)>,
    pub arm: Option<ArmSnapshot>,
}

pub struct Snapshot {
    pub running: bool,
    pub registers: Vec<Register>,
    pub flags: u8,
    pub modes: Vec<(&'static str, String)>,
    pub pc: u32,
    pub cycles: u64,
    pub instructions: u64,
    pub listing: Vec<Line>,
    pub breakpoints: Vec<Breakpoint>,
    pub ports: Vec<(u16, PortWatch)>,
    pub basic_breakpoints: Vec<(String, usize)>,
    pub break_on_reset: bool,
    pub break_on_nmi: bool,
    pub frames: Vec<Frame>,
    pub stack: Vec<(u32, u32)>,
    pub stack_pointer: u32,
    pub watches: Vec<Result<i64, String>>,
    pub log: Vec<LogEntry>,
    pub dropped_log_entries: u64,
    pub cycle_mark: u64,
    pub profiling: bool,
    pub dock: DockData,
}

pub struct Request<'a> {
    pub listing_address: Option<u32>,
    pub memory_address: u32,
    pub panels: &'a [Panel],
    pub symbols: &'a Symbols,
    pub watches: &'a [String],
    pub arm: &'a ArmView,
}

pub fn register_list(calc: &Calc) -> Vec<Register> {
    let cpu = &calc.cpu;
    let register = |name, value, digits| Register {
        name,
        value,
        digits,
    };
    vec![
        register("AF", u32::from(cpu.af()), 4),
        register("BC", cpu.bc, 6),
        register("DE", cpu.de, 6),
        register("HL", cpu.hl(), 6),
        register("IX", cpu.ix(), 6),
        register("IY", cpu.iy(), 6),
        register("SPL", cpu.spl, 6),
        register("SPS", u32::from(cpu.sps), 4),
        register("PC", cpu.pc, 6),
        register("MB", u32::from(cpu.mbase), 2),
        register("AF'", u32::from(cpu.alternate_af), 4),
        register("BC'", cpu.alternate_bc, 6),
        register("DE'", cpu.alternate_de, 6),
        register("HL'", cpu.alternate_hl(), 6),
        register("I", u32::from(cpu.i), 4),
        register("R", u32::from(cpu.r), 2),
    ]
}

pub fn set_register(calc: &mut Calc, name: &str, value: u32) {
    let cpu = &mut calc.cpu;
    let long = value & ADDRESS_MASK;
    match name {
        "AF" => {
            cpu.a = (value >> 8) as u8;
            cpu.f = value as u8;
        }
        "BC" => cpu.bc = long,
        "DE" => cpu.de = long,
        "HL" => cpu.index[0] = long,
        "IX" => cpu.index[2] = long,
        "IY" => cpu.index[3] = long,
        "SPL" => cpu.spl = long,
        "SPS" => cpu.sps = value as u16,
        "PC" => {
            let adl = cpu.adl;
            calc.jump(long, adl);
        }
        "AF'" => cpu.alternate_af = value as u16,
        "BC'" => cpu.alternate_bc = long,
        "DE'" => cpu.alternate_de = long,
        "HL'" => cpu.index[1] = long,
        "I" => cpu.i = value as u16,
        "R" => cpu.r = value as u8,
        "MB" => cpu.mbase = value as u8,
        _ => {}
    }
}

pub fn decode(calc: &Calc, address: u32, adl: bool, symbols: &Symbols) -> Line {
    let mut read = |address: u32| calc.peek(address);
    let instruction = disassemble(&mut read, address, adl, symbols);
    Line {
        bytes: calc.peek_range(address, usize::from(instruction.length)),
        label: symbols.name(address).map(str::to_string),
        instruction,
    }
}

pub fn stack_pointer(calc: &Calc) -> u32 {
    if calc.cpu.adl {
        calc.cpu.spl
    } else {
        u32::from(calc.cpu.mbase) << 16 | u32::from(calc.cpu.sps)
    }
}

fn stack(calc: &Calc) -> Vec<(u32, u32)> {
    let width = if calc.cpu.adl {
        LONG_WIDTH
    } else {
        SHORT_WIDTH
    };
    let base = stack_pointer(calc);
    (0..STACK_ENTRIES as u32)
        .map(|index| {
            let address = base.wrapping_add(index * width) & ADDRESS_MASK;
            let value = if calc.cpu.adl {
                calc.peek_long(address)
            } else {
                u32::from(calc.peek(address)) | u32::from(calc.peek(address + 1)) << 8
            };
            (address, value)
        })
        .collect()
}

fn modes(calc: &Calc) -> Vec<(&'static str, String)> {
    let cpu = &calc.cpu;
    let interrupt_mode = match cpu.im {
        0 => "0",
        2 => "1",
        _ => "2",
    };
    vec![
        ("ADL", u8::from(cpu.adl).to_string()),
        ("MADL", u8::from(cpu.madl).to_string()),
        ("IEF1", u8::from(calc.schedule.ief1).to_string()),
        ("IEF2", u8::from(cpu.ief2).to_string()),
        ("IM", interrupt_mode.to_string()),
        ("HALT", u8::from(cpu.halted).to_string()),
    ]
}

pub fn capture(machine: &Machine, request: &Request) -> Snapshot {
    let calc = &machine.calc;
    let cpu = &calc.cpu;
    let mut listing = Vec::with_capacity(LISTING_LINES);
    let mut address = request.listing_address.unwrap_or(cpu.pc);
    for _ in 0..LISTING_LINES {
        let line = decode(calc, address, cpu.adl, request.symbols);
        address = address.wrapping_add(u32::from(line.instruction.length.max(1))) & ADDRESS_MASK;
        listing.push(line);
    }
    Snapshot {
        running: machine.running,
        registers: register_list(calc),
        flags: cpu.f,
        modes: modes(calc),
        pc: cpu.pc,
        cycles: calc.schedule.total_cycles(),
        instructions: calc.instructions,
        listing,
        breakpoints: calc
            .debug
            .breakpoints()
            .iter()
            .filter(|breakpoint| !breakpoint.temporary)
            .cloned()
            .collect(),
        ports: calc.debug.port_watches().to_vec(),
        basic_breakpoints: calc
            .debug
            .basic_breakpoints()
            .iter()
            .map(|breakpoint| (breakpoint.program.clone(), breakpoint.line))
            .collect(),
        break_on_reset: calc.debug.break_on_reset,
        break_on_nmi: calc.debug.break_on_nmi,
        frames: calc.debug.frames.clone(),
        stack: stack(calc),
        stack_pointer: stack_pointer(calc),
        watches: request
            .watches
            .iter()
            .map(|text| {
                Expression::parse(text, request.symbols)
                    .map(|expression| calc.evaluate(&expression))
                    .map_err(|error| error.to_string())
            })
            .collect(),
        log: calc
            .debug
            .log()
            .iter()
            .rev()
            .take(LOG_ENTRIES)
            .cloned()
            .collect(),
        dropped_log_entries: calc.debug.dropped_log_entries(),
        cycle_mark: calc.debug.cycle_mark(),
        profiling: calc.debug.profiling(),
        dock: dock_data(calc, request),
    }
}
