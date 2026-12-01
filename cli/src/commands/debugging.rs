use cebox_core::{
    Calc,
    debug::{AccessMask, Breakpoint, Expression, RunLimit, Template},
    disassembler::disassemble,
};
use serde_json::{Value, json};

use crate::commands::{
    Arguments, CommandError, CommandResult, Kind, Output, Session, Spec, Workspace,
    machine::{describe_stop, status},
    parameter, parse_number,
};

const MAX_READ: u64 = 4096;
const MAX_WRITE: usize = 4096;
const MAX_LISTING: u64 = 200;
const DEFAULT_LISTING: u64 = 20;
const STEP_LIMIT_CYCLES: u64 = 48_000_000 * 60;
const ADDRESS_MASK: u64 = 0xFF_FFFF;

fn address(
    arguments: &Arguments,
    name: &'static str,
    session: &Session,
) -> Result<Option<u32>, CommandError> {
    if let Some(text) = arguments.string(name).ok().flatten()
        && parse_number(text).is_none()
    {
        let expression = Expression::parse(text, &session.symbols)
            .map_err(|error| CommandError::Invalid(name, error.to_string()))?;
        let value = session.calc.evaluate(&expression);
        return u32::try_from(value)
            .ok()
            .filter(|value| u64::from(*value) <= ADDRESS_MASK)
            .map(Some)
            .ok_or_else(|| {
                CommandError::Invalid(name, format!("{text} is {value}, not a 24 bit address"))
            });
    }
    match arguments.number(name)? {
        Some(value) if value > ADDRESS_MASK => Err(CommandError::Invalid(
            name,
            "addresses are 24 bit, at most $FFFFFF".to_string(),
        )),
        other => Ok(other.map(|value| value as u32)),
    }
}

fn registers_json(calc: &Calc) -> Value {
    let cpu = &calc.cpu;
    json!({
        "af": format!("{:04X}", cpu.af()),
        "bc": format!("{:06X}", cpu.bc),
        "de": format!("{:06X}", cpu.de),
        "hl": format!("{:06X}", cpu.hl()),
        "ix": format!("{:06X}", cpu.ix()),
        "iy": format!("{:06X}", cpu.iy()),
        "spl": format!("{:06X}", cpu.spl),
        "sps": format!("{:04X}", cpu.sps),
        "pc": format!("{:06X}", cpu.pc),
        "af'": format!("{:04X}", cpu.alternate_af),
        "bc'": format!("{:06X}", cpu.alternate_bc),
        "de'": format!("{:06X}", cpu.alternate_de),
        "hl'": format!("{:06X}", cpu.alternate_hl()),
        "i": format!("{:04X}", cpu.i),
        "r": format!("{:02X}", cpu.r),
        "mbase": format!("{:02X}", cpu.mbase),
        "adl": cpu.adl,
        "madl": cpu.madl,
        "ief1": calc.schedule.ief1,
        "halted": cpu.halted,
        "flags": format!(
            "{}{}{}{}{}{}",
            if cpu.f & 0x80 != 0 { "S" } else { "s" },
            if cpu.f & 0x40 != 0 { "Z" } else { "z" },
            if cpu.f & 0x10 != 0 { "H" } else { "h" },
            if cpu.f & 0x04 != 0 { "P" } else { "p" },
            if cpu.f & 0x02 != 0 { "N" } else { "n" },
            if cpu.f & 0x01 != 0 { "C" } else { "c" },
        ),
    })
}

fn registers(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let calc = &workspace.session(arguments)?.calc;
    Ok(Output::value(registers_json(calc)))
}

fn set_register(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let name = arguments.required_string("name")?.to_ascii_lowercase();
    let value = arguments.required_number("value")? as u32;
    let calc = &mut workspace.session(arguments)?.calc;
    let long = value & 0xFF_FFFF;
    let cpu = &mut calc.cpu;
    match name.as_str() {
        "a" => cpu.a = value as u8,
        "f" => cpu.f = value as u8,
        "af" => {
            cpu.a = (value >> 8) as u8;
            cpu.f = value as u8;
        }
        "bc" => cpu.bc = long,
        "de" => cpu.de = long,
        "hl" => cpu.index[0] = long,
        "ix" => cpu.index[2] = long,
        "iy" => cpu.index[3] = long,
        "spl" | "sp" => cpu.spl = long,
        "sps" => cpu.sps = value as u16,
        "mbase" => cpu.mbase = value as u8,
        "pc" => {
            let adl = cpu.adl;
            calc.jump(long, adl);
        }
        _ => {
            return Err(CommandError::Invalid(
                "name",
                format!("{name} is not a register this command can set"),
            ));
        }
    }
    Ok(Output::value(registers_json(calc)))
}

fn read_memory(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let session = workspace.session(arguments)?;
    let start = address(arguments, "address", session)?.ok_or(CommandError::Missing("address"))?;
    let length = arguments.number("length")?.unwrap_or(16);
    if length == 0 || length > MAX_READ {
        return Err(CommandError::Invalid(
            "length",
            format!("between 1 and {MAX_READ}"),
        ));
    }
    let calc = &session.calc;
    let bytes = calc.peek_range(start, length as usize);
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    Ok(Output::value(
        json!({ "address": format!("{start:06X}"), "hex": hex }),
    ))
}

fn write_memory(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let session = workspace.session(arguments)?;
    let start = address(arguments, "address", session)?.ok_or(CommandError::Missing("address"))?;
    let hex: String = arguments
        .required_string("hex")?
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if !hex.len().is_multiple_of(2) || hex.len() / 2 > MAX_WRITE {
        return Err(CommandError::Invalid(
            "hex",
            format!("an even number of hex digits, at most {MAX_WRITE} bytes"),
        ));
    }
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16))
        .collect::<Result<_, _>>()
        .map_err(|_| CommandError::Invalid("hex", "only hex digits are allowed".to_string()))?;
    let calc = &mut session.calc;
    for (offset, byte) in bytes.iter().enumerate() {
        calc.poke(start.wrapping_add(offset as u32), *byte);
    }
    Ok(Output::value(json!({ "written": bytes.len() })))
}

fn disassembly(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let count = arguments
        .number("count")?
        .unwrap_or(DEFAULT_LISTING)
        .min(MAX_LISTING);
    let session = workspace.session(arguments)?;
    let start = address(arguments, "address", session)?;
    let calc = &session.calc;
    let symbols = &session.symbols;
    let mut current = start.unwrap_or(calc.cpu.pc);
    let mut lines = Vec::new();
    for _ in 0..count {
        let mut read = |address: u32| calc.peek(address);
        let instruction = disassemble(&mut read, current, calc.cpu.adl, symbols);
        let bytes: String = calc
            .peek_range(current, usize::from(instruction.length))
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect();
        let marker = if current == calc.cpu.pc { ">" } else { " " };
        lines.push(format!(
            "{marker}{current:06X}  {bytes:<12} {}",
            instruction.text
        ));
        current = current.wrapping_add(u32::from(instruction.length.max(1))) & 0xFF_FFFF;
    }
    Ok(Output::value(json!({ "listing": lines.join("\n") })))
}

fn breakpoint_json(breakpoint: &Breakpoint) -> Value {
    json!({
        "id": breakpoint.id,
        "start": format!("{:06X}", breakpoint.start),
        "end": format!("{:06X}", breakpoint.end),
        "read": breakpoint.mask.read,
        "write": breakpoint.mask.write,
        "execute": breakpoint.mask.execute,
        "enabled": breakpoint.enabled,
        "hits": breakpoint.hits,
        "condition": breakpoint.condition.as_ref().map(Expression::text),
        "log": breakpoint.log.as_ref().map(Template::text),
        "hit_target": breakpoint.hit_target,
    })
}

fn add_breakpoint(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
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
    let debug = &mut session.calc.debug;
    let id = debug.add_breakpoint(start, end, mask);
    debug.set_condition(id, condition);
    debug.set_log(id, log);
    debug.set_hit_target(id, hit_target);
    let breakpoint = debug
        .breakpoints()
        .iter()
        .find(|breakpoint| breakpoint.id == id)
        .map(breakpoint_json);
    Ok(Output::value(json!({ "id": id, "breakpoint": breakpoint })))
}

fn remove_breakpoint(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let id = arguments.required_number("id")? as u32;
    let calc = &mut workspace.session(arguments)?.calc;
    if !calc.debug.remove_breakpoint(id) {
        return Err(CommandError::Failed(format!("there is no breakpoint {id}")));
    }
    Ok(Output::value(json!({ "removed": id })))
}

fn breakpoints(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let calc = &workspace.session(arguments)?.calc;
    let list: Vec<Value> = calc
        .debug
        .breakpoints()
        .iter()
        .map(breakpoint_json)
        .collect();
    Ok(Output::value(json!({ "breakpoints": list })))
}

fn step(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let mode = arguments.string("mode")?.unwrap_or("into");
    let session = workspace.session(arguments)?;
    let target = address(arguments, "to", session)?;
    let calc = &mut session.calc;
    let limit = RunLimit::cycles(STEP_LIMIT_CYCLES);
    let reason = match (mode, target) {
        (_, Some(target)) => calc.run_to(target, limit),
        ("into", None) => calc.step_instruction(),
        ("over", None) => calc.step_over(limit),
        ("out", None) => calc.step_out(limit),
        (other, None) => {
            return Err(CommandError::Invalid(
                "mode",
                format!("{other} is not into, over or out"),
            ));
        }
    };
    let mut result = describe_stop(reason);
    result["registers"] = registers_json(calc);
    result["status"] = status(calc);
    Ok(Output::value(result))
}

fn call_stack(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let calc = &workspace.session(arguments)?.calc;
    let frames: Vec<Value> = calc
        .debug
        .frames
        .iter()
        .rev()
        .map(|frame| {
            json!({
                "kind": format!("{:?}", frame.kind),
                "target": format!("{:06X}", frame.target),
                "return": format!("{:06X}", frame.return_address),
                "stack": format!("{:06X}", frame.stack),
            })
        })
        .collect();
    Ok(Output::value(json!({ "frames": frames })))
}

fn console(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let calc = &mut workspace.session(arguments)?.calc;
    let console = calc.debug.take_console();
    Ok(Output::value(json!({
        "output": String::from_utf8_lossy(&console.output),
        "errors": String::from_utf8_lossy(&console.errors),
    })))
}

fn basic(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let step = arguments.flag("step")?;
    let reformat = arguments.flag("reformat")?;
    let calc = &mut workspace.session(arguments)?.calc;
    let reason = step.then(|| calc.step_basic_line(RunLimit::cycles(STEP_LIMIT_CYCLES)));
    let Some(position) = calc.basic_position() else {
        let mut result = json!({ "running": false });
        if let Some(reason) = reason {
            result["stop"] = describe_stop(reason);
        }
        return Ok(Output::value(result));
    };
    let source = cebox_core::basic::detokenize(&position.tokens);
    let numbered: Vec<(usize, String)> = if reformat {
        cebox_core::basic::reformat(&source)
    } else {
        source.lines().map(str::to_string).enumerate().collect()
    };
    let breakpoints: Vec<usize> = calc
        .debug
        .basic_breakpoints()
        .iter()
        .filter(|breakpoint| breakpoint.program == position.name)
        .map(|breakpoint| breakpoint.line)
        .collect();
    let lines: Vec<String> = numbered
        .iter()
        .map(|(index, line)| {
            format!(
                "{}{}{:>4} {line}",
                if *index == position.line { ">" } else { " " },
                if breakpoints.contains(index) {
                    "*"
                } else {
                    " "
                },
                index + 1
            )
        })
        .collect();
    let mut result = json!({
        "running": true,
        "program": position.name,
        "line": position.line + 1,
        "offset": position.offset,
        "listing": lines.join("\n"),
    });
    if let Some(reason) = reason {
        result["stop"] = describe_stop(reason);
    }
    Ok(Output::value(result))
}

fn basic_breakpoint(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let line = arguments.required_number("line")?;
    let remove = arguments.flag("remove")?;
    let named = arguments.string("program")?.map(str::to_ascii_uppercase);
    let calc = &mut workspace.session(arguments)?.calc;
    let Some(line) = line
        .checked_sub(1)
        .and_then(|line| usize::try_from(line).ok())
    else {
        return Err(CommandError::Invalid(
            "line",
            "TI-BASIC lines start at 1".to_string(),
        ));
    };
    let Some(program) = named.or_else(|| calc.basic_position().map(|position| position.name))
    else {
        return Err(CommandError::Invalid(
            "program",
            "no TI-BASIC program is running, name the program".to_string(),
        ));
    };
    calc.debug.set_basic_breakpoint(&program, line, !remove);
    let breakpoints: Vec<Value> = calc
        .debug
        .basic_breakpoints()
        .iter()
        .map(|breakpoint| json!({ "program": breakpoint.program, "line": breakpoint.line + 1 }))
        .collect();
    Ok(Output::value(json!({ "breakpoints": breakpoints })))
}

const SESSION: &str = "session name, default \"main\"";

pub static SPECS: [Spec; 13] = [
    Spec {
        name: "basic",
        description: "Show the running TI-BASIC program with the current line marked, and optionally step to the next line.",
        parameters: &[
            parameter(
                "step",
                Kind::Boolean,
                false,
                "run until the program reaches another line",
            ),
            parameter(
                "reformat",
                Kind::Boolean,
                false,
                "split statements on colons and indent blocks, keeping source line numbers",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: basic,
    },
    Spec {
        name: "basic_breakpoint",
        description: "Set or remove a TI-BASIC source breakpoint. Running stops with \"basic_breakpoint\" when the program enters that line.",
        parameters: &[
            parameter("line", Kind::Integer, true, "source line, starting at 1"),
            parameter(
                "program",
                Kind::String,
                false,
                "program name, default the running program",
            ),
            parameter("remove", Kind::Boolean, false, "remove instead of set"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: basic_breakpoint,
    },
    Spec {
        name: "registers",
        description: "Read every CPU register and the flags.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: registers,
    },
    Spec {
        name: "set_register",
        description: "Change a CPU register (a, f, af, bc, de, hl, ix, iy, sp, spl, sps, mbase, pc).",
        parameters: &[
            parameter("name", Kind::String, true, "register name"),
            parameter(
                "value",
                Kind::Integer,
                true,
                "new value, number or hex string like $D00000",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: set_register,
    },
    Spec {
        name: "read_memory",
        description: "Read bytes from flash or RAM as hex.",
        parameters: &[
            parameter(
                "address",
                Kind::Integer,
                true,
                "start address, for example $D1A881",
            ),
            parameter(
                "length",
                Kind::Integer,
                false,
                "bytes to read, default 16, at most 4096",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: read_memory,
    },
    Spec {
        name: "write_memory",
        description: "Write hex bytes into RAM or flash directly, without the CPU.",
        parameters: &[
            parameter("address", Kind::Integer, true, "start address"),
            parameter(
                "hex",
                Kind::String,
                true,
                "bytes as hex, for example \"3E05C9\"",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: write_memory,
    },
    Spec {
        name: "disassemble",
        description: "Disassemble eZ80 instructions, from the PC by default. The current instruction is marked with >.",
        parameters: &[
            parameter(
                "address",
                Kind::Integer,
                false,
                "start address, default the PC",
            ),
            parameter(
                "count",
                Kind::Integer,
                false,
                "instructions, default 20, at most 200",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: disassembly,
    },
    Spec {
        name: "add_breakpoint",
        description: "Stop emulation when an address range is executed, read or written. Execute is the default. Add a condition to stop only when it holds, a log message to record values without stopping (a logpoint, read them with \"log\"), or a hit target to stop from the Nth hit on.",
        parameters: &[
            parameter(
                "address",
                Kind::Integer,
                true,
                "start address: 123, $D00000, 0xD00000, a loaded symbol or an expression such as \"l[sp]\"",
            ),
            parameter(
                "end",
                Kind::Integer,
                false,
                "last address, default the start",
            ),
            parameter("execute", Kind::Boolean, false, "stop before executing"),
            parameter("read", Kind::Boolean, false, "stop on reads"),
            parameter("write", Kind::Boolean, false, "stop on writes"),
            parameter(
                "condition",
                Kind::String,
                false,
                "expression that must be true, for example \"a == 5 && [hl] != 0\" or \"value > $7F\" for watchpoints",
            ),
            parameter(
                "log",
                Kind::String,
                false,
                "log this message instead of stopping, {expression} or {expression:x} fill in values, for example \"hl={hl:x} a={a}\"",
            ),
            parameter(
                "hit_target",
                Kind::Integer,
                false,
                "stop only from this hit on, counting hits where the condition held",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: add_breakpoint,
    },
    Spec {
        name: "remove_breakpoint",
        description: "Remove a breakpoint by id.",
        parameters: &[
            parameter("id", Kind::Integer, true, "breakpoint id"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: remove_breakpoint,
    },
    Spec {
        name: "breakpoints",
        description: "List breakpoints and watchpoints with their hit counts.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: breakpoints,
    },
    Spec {
        name: "step",
        description: "Step one instruction (into), over a call (over), out of the current call (out), or run to an address.",
        parameters: &[
            parameter(
                "mode",
                Kind::String,
                false,
                "into, over or out, default into",
            ),
            parameter(
                "to",
                Kind::Integer,
                false,
                "run until this address is reached",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: step,
    },
    Spec {
        name: "call_stack",
        description: "Show active calls, restarts and interrupts, innermost first.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: call_stack,
    },
    Spec {
        name: "console",
        description: "Take the text programs printed with dbg_printf (debug output and errors) since the last call.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: console,
    },
];
