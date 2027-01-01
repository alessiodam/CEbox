use std::fs;

use cebox_core::{
    Calc,
    coprocessor::{ArmBreakpoint, ArmStop, Coprocessor, FLASH_BYTES, ImageError, disassemble_arm},
    debug::{AccessMask, Expression, RunLimit, StopReason, Template},
};
use serde_json::{Value, json};

use crate::commands::{
    Arguments, CommandError, CommandResult, Kind, Output, Session, Spec, Workspace,
    machine::{describe_stop, status},
    parameter, parse_number, read_file,
};

pub const MAX_FIRMWARE_BYTES: u64 = 2 * FLASH_BYTES as u64;

const REGISTER_NAMES: [&str; 16] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr",
    "pc",
];
const MAX_READ: u64 = 4096;
const MAX_WRITE: usize = 4096;
const MAX_LISTING: u64 = 200;
const DEFAULT_LISTING: u64 = 20;
const MAX_STEPS: u64 = 48_000_000;
const MAX_HISTORY: usize = 256;
const DEFAULT_HISTORY: u64 = 32;
const STEP_LIMIT_CYCLES: u64 = 48_000_000 * 60;
const SESSION: &str = "session name, default \"main\"";
const UNMAPPED: u8 = 0xFF;

fn absent() -> CommandError {
    CommandError::Failed(ImageError::NoCoprocessor.to_string())
}

fn chip(calc: &Calc) -> Result<&Coprocessor, CommandError> {
    calc.coprocessor.as_deref().ok_or_else(absent)
}

fn chip_mut(calc: &mut Calc) -> Result<&mut Coprocessor, CommandError> {
    calc.coprocessor.as_deref_mut().ok_or_else(absent)
}

fn address(
    arguments: &Arguments,
    name: &'static str,
    session: &Session,
) -> Result<Option<u32>, CommandError> {
    let invalid = |message: String| CommandError::Invalid(name, message);
    let value = match arguments.string(name).ok().flatten() {
        Some(text) if parse_number(text).is_none() => {
            let expression = Expression::parse(text, &session.symbols)
                .map_err(|error| invalid(error.to_string()))?;
            Some(session.calc.evaluate(&expression))
        }
        _ => arguments
            .number(name)?
            .map(|value| i64::try_from(value).unwrap_or(i64::MAX)),
    };
    value
        .map(|value| {
            u32::try_from(value).map_err(|_| invalid(format!("{value} is not a 32 bit address")))
        })
        .transpose()
}

pub fn status_json(chip: &Coprocessor) -> Value {
    let monitor = &chip.monitor;
    json!({
        "mode": chip.mode().name(),
        "pc": format!("{:08X}", chip.cpu.pc),
        "cycles": chip.cycles,
        "instructions": chip.instructions,
        "firmware": chip.has_firmware(),
        "bootloader": if chip.has_own_bootloader() { "flash" } else { "built in" },
        "last_reset": chip.reset_cause.name(),
        "resets": monitor.resets,
        "watchdog_resets": monitor.watchdog_resets,
        "faults": monitor.faults,
        "last_fault": monitor.last_fault.map(|fault| json!({
            "pc": format!("{:08X}", fault.address),
            "reason": fault.kind.to_string(),
        })),
        "flash_erases": monitor.flash_erases,
        "flash_writes": monitor.flash_writes,
        "spi_frames": monitor.spi_frames,
        "unmodelled_accesses": monitor.unmodelled_accesses,
        "last_unmodelled": monitor.last_unmodelled.map(|address| format!("{address:08X}")),
        "stop_on_fault": chip.debug.stop_on_fault,
        "stop_on_reset": chip.debug.stop_on_reset,
    })
}

fn arm_status(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let stop_on_fault = arguments.string("stop_on_fault").is_err();
    let stop_on_reset = arguments.string("stop_on_reset").is_err();
    let fault = arguments.flag("stop_on_fault")?;
    let reset = arguments.flag("stop_on_reset")?;
    let chip = chip_mut(&mut workspace.session(arguments)?.calc)?;
    if stop_on_fault {
        chip.debug.stop_on_fault = fault;
    }
    if stop_on_reset {
        chip.debug.stop_on_reset = reset;
    }
    Ok(Output::value(status_json(chip)))
}

fn registers_json(chip: &Coprocessor) -> Value {
    let cpu = &chip.cpu;
    let mut value = json!({
        "psr": format!("{:08X}", cpu.status()),
        "msp": format!("{:08X}", cpu.main_stack),
        "psp": format!("{:08X}", cpu.process_stack),
        "primask": cpu.interrupts_masked,
        "control": cpu.control,
        "exception": cpu.exception,
        "vtor": format!("{:08X}", cpu.vector_table),
        "interrupts_enabled": format!("{:08X}", cpu.enabled_interrupts()),
        "interrupts_pending": format!("{:08X}", cpu.pending_interrupts()),
        "flags": format!(
            "{}{}{}{}",
            if cpu.negative { "N" } else { "n" },
            if cpu.zero { "Z" } else { "z" },
            if cpu.carry { "C" } else { "c" },
            if cpu.overflow { "V" } else { "v" },
        ),
    });
    for (index, name) in REGISTER_NAMES.iter().enumerate() {
        value[*name] = json!(format!("{:08X}", cpu.register(index)));
    }
    value
}

fn arm_registers(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let chip = chip(&workspace.session(arguments)?.calc)?;
    Ok(Output::value(registers_json(chip)))
}

pub fn set_register(chip: &mut Coprocessor, name: &str, value: u32) -> bool {
    let name = name.to_ascii_lowercase();
    let cpu = &mut chip.cpu;
    match name.as_str() {
        "msp" => cpu.main_stack = value & !3,
        "psp" => cpu.process_stack = value & !3,
        "psr" => cpu.set_flags(value),
        "primask" => cpu.interrupts_masked = value & 1 != 0,
        _ => match REGISTER_NAMES.iter().position(|known| *known == name) {
            Some(index) => cpu.set_register(index, value),
            None => return false,
        },
    }
    true
}

fn arm_set_register(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let name = arguments.required_string("name")?;
    let value = u32::try_from(arguments.required_number("value")?)
        .map_err(|_| CommandError::Invalid("value", "at most 32 bits".to_string()))?;
    let chip = chip_mut(&mut workspace.session(arguments)?.calc)?;
    if !set_register(chip, name, value) {
        return Err(CommandError::Invalid(
            "name",
            format!("{name} is not r0 to r12, sp, lr, pc, msp, psp, psr or primask"),
        ));
    }
    Ok(Output::value(registers_json(chip)))
}

fn arm_read_memory(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let session = workspace.session(arguments)?;
    let start = address(arguments, "address", session)?.ok_or(CommandError::Missing("address"))?;
    let length = arguments.number("length")?.unwrap_or(16);
    if length == 0 || length > MAX_READ {
        return Err(CommandError::Invalid(
            "length",
            format!("between 1 and {MAX_READ}"),
        ));
    }
    let chip = chip(&session.calc)?;
    let mut unmapped = 0;
    let hex: String = (0..length as u32)
        .map(|offset| {
            let byte = chip.peek(start.wrapping_add(offset)).unwrap_or_else(|| {
                unmapped += 1;
                UNMAPPED
            });
            format!("{byte:02X}")
        })
        .collect();
    Ok(Output::value(json!({
        "address": format!("{start:08X}"),
        "hex": hex,
        "unmapped": unmapped,
    })))
}

pub fn write_bytes(chip: &mut Coprocessor, start: u32, bytes: &[u8]) -> Result<(), String> {
    let inside = bytes
        .iter()
        .enumerate()
        .all(|(offset, byte)| chip.poke(start.wrapping_add(offset as u32), *byte));
    if inside {
        return Ok(());
    }
    let value = bytes
        .iter()
        .rev()
        .take(4)
        .fold(0, |value, byte| value << 8 | u32::from(*byte));
    chip.poke_device(start, bytes.len() as u32, value)
        .map_err(|fault| {
            format!("{fault}; registers take 1, 2 or 4 aligned bytes, flash and ram any number")
        })
}

fn parse_hex(text: &str) -> Result<Vec<u8>, CommandError> {
    let digits: Vec<u32> = text
        .chars()
        .filter(|character| !character.is_whitespace())
        .map(|character| character.to_digit(16))
        .collect::<Option<_>>()
        .ok_or_else(|| CommandError::Invalid("hex", "only hex digits are allowed".to_string()))?;
    if digits.is_empty() || !digits.len().is_multiple_of(2) || digits.len() / 2 > MAX_WRITE {
        return Err(CommandError::Invalid(
            "hex",
            format!("an even number of hex digits, 1 to {MAX_WRITE} bytes"),
        ));
    }
    Ok(digits
        .chunks(2)
        .map(|pair| (pair[0] << 4 | pair[1]) as u8)
        .collect())
}

fn arm_write_memory(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let bytes = parse_hex(arguments.required_string("hex")?)?;
    let session = workspace.session(arguments)?;
    let start = address(arguments, "address", session)?.ok_or(CommandError::Missing("address"))?;
    write_bytes(chip_mut(&mut session.calc)?, start, &bytes).map_err(CommandError::Failed)?;
    Ok(Output::value(json!({ "written": bytes.len() })))
}

fn listing_line(chip: &Coprocessor, address: u32) -> (String, u32) {
    let read = |address| chip.peek_half(address);
    let instruction = disassemble_arm(&read, address);
    let bytes: String = (0..u32::from(instruction.length))
        .step_by(2)
        .map(|offset| format!("{:04X} ", read(address.wrapping_add(offset))))
        .collect();
    let marker = if address == chip.cpu.pc { ">" } else { " " };
    (
        format!("{marker}{address:08X}  {bytes:<10} {}", instruction.text),
        u32::from(instruction.length),
    )
}

fn arm_disassemble(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let count = arguments
        .number("count")?
        .unwrap_or(DEFAULT_LISTING)
        .min(MAX_LISTING);
    let session = workspace.session(arguments)?;
    let start = address(arguments, "address", session)?;
    let chip = chip(&session.calc)?;
    let mut current = start.unwrap_or(chip.cpu.pc) & !1;
    let mut lines = Vec::new();
    for _ in 0..count {
        let (line, length) = listing_line(chip, current);
        lines.push(line);
        current = current.wrapping_add(length);
    }
    Ok(Output::value(json!({ "listing": lines.join("\n") })))
}

fn breakpoint_json(point: &ArmBreakpoint) -> Value {
    json!({
        "id": point.id,
        "start": format!("{:08X}", point.start),
        "end": format!("{:08X}", point.end),
        "read": point.mask.read,
        "write": point.mask.write,
        "execute": point.mask.execute,
        "enabled": point.enabled,
        "hits": point.hits,
        "condition": point.condition.as_ref().map(Expression::text),
        "log": point.log.as_ref().map(Template::text),
        "hit_target": point.hit_target,
    })
}

fn arm_add_breakpoint(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let session = workspace.session(arguments)?;
    let start = address(arguments, "address", session)?.ok_or(CommandError::Missing("address"))?;
    let end = address(arguments, "end", session)?.unwrap_or(start);
    let mut mask = AccessMask {
        read: arguments.flag("read")?,
        write: arguments.flag("write")?,
        execute: arguments.flag("execute")?,
    };
    if mask == AccessMask::default() {
        mask.execute = true;
    }
    let condition = arguments
        .string("condition")?
        .map(|text| Expression::parse(text, &session.symbols))
        .transpose()
        .map_err(|error| CommandError::Invalid("condition", error.to_string()))?;
    let log = arguments
        .string("log")?
        .map(|text| Template::parse(text, &session.symbols))
        .transpose()
        .map_err(|error| CommandError::Invalid("log", error.to_string()))?;
    let hit_target = arguments.number("hit_target")?.unwrap_or(0);
    let debug = &mut chip_mut(&mut session.calc)?.debug;
    let start = if mask.execute { start & !1 } else { start };
    let id = debug.add_breakpoint(start, end, mask);
    let point = debug.breakpoint_mut(id).map(|point| {
        point.condition = condition;
        point.log = log;
        point.hit_target = hit_target;
        breakpoint_json(point)
    });
    Ok(Output::value(json!({ "id": id, "breakpoint": point })))
}

fn arm_remove_breakpoint(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let id = arguments.required_number("id")? as u32;
    let chip = chip_mut(&mut workspace.session(arguments)?.calc)?;
    if !chip.debug.remove_breakpoint(id) {
        return Err(CommandError::Failed(format!(
            "there is no arm breakpoint {id}"
        )));
    }
    Ok(Output::value(json!({ "removed": id })))
}

fn arm_breakpoints(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let chip = chip(&workspace.session(arguments)?.calc)?;
    let list: Vec<Value> = chip
        .debug
        .breakpoints()
        .iter()
        .map(breakpoint_json)
        .collect();
    Ok(Output::value(json!({ "breakpoints": list })))
}

pub fn step(calc: &mut Calc, mode: &str, count: u64) -> Option<StopReason> {
    let limit = RunLimit::cycles(STEP_LIMIT_CYCLES);
    Some(match mode {
        "into" => calc.step_arm(count, limit),
        "over" => calc.step_arm_over(limit),
        "out" => calc.step_arm_out(limit),
        _ => return None,
    })
}

fn arm_step(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let mode = arguments.string("mode")?.unwrap_or("into");
    let count = arguments.number("count")?.unwrap_or(1);
    if count == 0 || count > MAX_STEPS {
        return Err(CommandError::Invalid(
            "count",
            format!("between 1 and {MAX_STEPS}"),
        ));
    }
    let session = workspace.session(arguments)?;
    let target = address(arguments, "to", session)?;
    let calc = &mut session.calc;
    chip(calc)?;
    let reason = match target {
        Some(target) => calc.run_arm_to(target, RunLimit::cycles(STEP_LIMIT_CYCLES)),
        None => step(calc, mode, count).ok_or_else(|| {
            CommandError::Invalid("mode", format!("{mode} is not into, over or out"))
        })?,
    };
    let mut result = describe_stop(reason);
    let chip = chip(calc)?;
    result["instruction"] = json!(listing_line(chip, chip.cpu.pc).0);
    result["registers"] = registers_json(chip);
    result["mode"] = json!(chip.mode().name());
    result["status"] = status(calc);
    Ok(Output::value(result))
}

fn arm_history(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let count = arguments.number("count")?.unwrap_or(DEFAULT_HISTORY);
    let chip = chip(&workspace.session(arguments)?.calc)?;
    let history = chip.debug.history();
    let count = usize::try_from(count).map_or(MAX_HISTORY, |count| count.min(MAX_HISTORY));
    let lines: Vec<String> = history[history.len().saturating_sub(count)..]
        .iter()
        .map(|(address, cycles)| format!("{} ({cycles})", listing_line(chip, *address).0))
        .collect();
    let frames: Vec<Value> = chip
        .debug
        .frames
        .iter()
        .rev()
        .map(|frame| {
            json!({
                "target": format!("{:08X}", frame.target),
                "return": format!("{:08X}", frame.return_address),
                "stack": format!("{:08X}", frame.stack),
                "exception": frame.exception,
            })
        })
        .collect();
    Ok(Output::value(
        json!({ "history": lines.join("\n"), "frames": frames }),
    ))
}

fn arm_load_firmware(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let path = arguments.required_string("path")?;
    let image = read_file(path, MAX_FIRMWARE_BYTES)?;
    let calc = &mut workspace.session(arguments)?.calc;
    calc.load_arm_firmware(&image)
        .map_err(|error| CommandError::Failed(format!("{path}: {error}")))?;
    Ok(Output::value(status_json(chip(calc)?)))
}

fn arm_save_flash(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let path = arguments.required_string("path")?;
    let chip = chip(&workspace.session(arguments)?.calc)?;
    fs::write(path, &chip.flash)
        .map_err(|error| CommandError::Failed(format!("failed to write {path}: {error}")))?;
    Ok(Output::value(
        json!({ "saved": path, "bytes": chip.flash.len() }),
    ))
}

fn arm_reset(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let calc = &mut workspace.session(arguments)?.calc;
    calc.reset_arm();
    Ok(Output::value(status_json(chip(calc)?)))
}

pub fn describe_arm_stop(stop: ArmStop) -> Value {
    match stop {
        ArmStop::Breakpoint { id, address } => json!({
            "stopped": "arm_breakpoint",
            "id": id,
            "address": format!("{address:08X}"),
        }),
        ArmStop::Watchpoint {
            id,
            address,
            access,
            value,
        } => json!({
            "stopped": "arm_watchpoint",
            "id": id,
            "address": format!("{address:08X}"),
            "access": format!("{access:?}").to_lowercase(),
            "value": format!("{value:X}"),
        }),
        ArmStop::Step => json!({ "stopped": "arm_step" }),
        ArmStop::Fault => json!({ "stopped": "arm_fault" }),
        ArmStop::Reset(cause) => json!({ "stopped": "arm_reset", "cause": cause.name() }),
    }
}

pub static SPECS: [Spec; 14] = [
    Spec {
        name: "arm_status",
        description: "State of the ARM coprocessor of a Python edition: off, bootloader, running, sleeping or locked up, resets, faults, flash writes and accesses to hardware that is not emulated. Can also set whether faults and resets stop emulation.",
        parameters: &[
            parameter(
                "stop_on_fault",
                Kind::Boolean,
                false,
                "stop emulation when the ARM takes a HardFault",
            ),
            parameter(
                "stop_on_reset",
                Kind::Boolean,
                false,
                "stop emulation when the ARM resets itself",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_status,
    },
    Spec {
        name: "arm_registers",
        description: "Read the ARM coprocessor registers, flags and interrupt state.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: arm_registers,
    },
    Spec {
        name: "arm_set_register",
        description: "Change one ARM coprocessor register.",
        parameters: &[
            parameter(
                "name",
                Kind::String,
                true,
                "r0 to r12, sp, lr, pc, msp, psp, psr (flags) or primask",
            ),
            parameter("value", Kind::Integer, true, "32 bit value"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_set_register,
    },
    Spec {
        name: "arm_read_memory",
        description: "Read ARM coprocessor memory as hex without side effects: flash from 0, RAM from $20000000, peripheral registers from $40000000, system registers from $E000E000.",
        parameters: &[
            parameter(
                "address",
                Kind::Integer,
                true,
                "32 bit address or an expression such as arm_sp",
            ),
            parameter(
                "length",
                Kind::Integer,
                false,
                "bytes, default 16, at most 4096",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_read_memory,
    },
    Spec {
        name: "arm_write_memory",
        description: "Write ARM coprocessor flash or RAM, or one register of 1, 2 or 4 bytes with its normal side effects.",
        parameters: &[
            parameter(
                "address",
                Kind::Integer,
                true,
                "32 bit address or an expression",
            ),
            parameter("hex", Kind::String, true, "bytes as hex, lowest first"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_write_memory,
    },
    Spec {
        name: "arm_disassemble",
        description: "Disassemble Thumb code of the ARM coprocessor.",
        parameters: &[
            parameter("address", Kind::Integer, false, "start, default the ARM pc"),
            parameter(
                "count",
                Kind::Integer,
                false,
                "instructions, default 20, at most 200",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_disassemble,
    },
    Spec {
        name: "arm_add_breakpoint",
        description: "Stop emulation when the ARM coprocessor executes, reads or writes an address. Default is execute. Conditions can use ARM and eZ80 state: arm_r0 to arm_pc, arm[addr], armw[addr], arml[addr], value, address, hits.",
        parameters: &[
            parameter("address", Kind::Integer, true, "first address"),
            parameter("end", Kind::Integer, false, "last address, default address"),
            parameter("read", Kind::Boolean, false, "stop on reads"),
            parameter("write", Kind::Boolean, false, "stop on writes"),
            parameter("execute", Kind::Boolean, false, "stop before execution"),
            parameter(
                "condition",
                Kind::String,
                false,
                "only stop when this expression is true",
            ),
            parameter(
                "log",
                Kind::String,
                false,
                "record this message instead of stopping, {expression} or {expression:x} are filled in",
            ),
            parameter(
                "hit_target",
                Kind::Integer,
                false,
                "only stop from this hit on",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_add_breakpoint,
    },
    Spec {
        name: "arm_remove_breakpoint",
        description: "Remove an ARM breakpoint or watchpoint.",
        parameters: &[
            parameter(
                "id",
                Kind::Integer,
                true,
                "identifier from arm_add_breakpoint",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_remove_breakpoint,
    },
    Spec {
        name: "arm_breakpoints",
        description: "List ARM breakpoints and watchpoints.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: arm_breakpoints,
    },
    Spec {
        name: "arm_step",
        description: "Step the ARM coprocessor: into (default), over, out, a number of instructions, or to an address. The eZ80 keeps running beside it.",
        parameters: &[
            parameter("mode", Kind::String, false, "into, over or out"),
            parameter(
                "count",
                Kind::Integer,
                false,
                "instructions for into, default 1",
            ),
            parameter("to", Kind::Integer, false, "run until this address"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_step,
    },
    Spec {
        name: "arm_history",
        description: "The last ARM instructions with their cycles, and the ARM call stack.",
        parameters: &[
            parameter(
                "count",
                Kind::Integer,
                false,
                "instructions, default 32, at most 256",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_history,
    },
    Spec {
        name: "arm_load_firmware",
        description: "Put firmware into the ARM coprocessor's flash and restart it: a UF2 file, a raw image for address $2000, or a full 256 KB flash image.",
        parameters: &[
            parameter("path", Kind::String, true, "firmware file"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_load_firmware,
    },
    Spec {
        name: "arm_save_flash",
        description: "Save the ARM coprocessor's whole 256 KB flash to a file.",
        parameters: &[
            parameter("path", Kind::String, true, "file to write"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: arm_save_flash,
    },
    Spec {
        name: "arm_reset",
        description: "Pulse the reset line of the ARM coprocessor.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: arm_reset,
    },
];
