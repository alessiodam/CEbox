use cebox_core::{
    debug::{Expression, RunLimit, StopReason},
    disassembler::{disassemble, parse_include},
};
use serde_json::{Value, json};

use crate::commands::{
    Arguments, CommandError, CommandResult, Kind, Output, Spec, Workspace,
    machine::{describe_stop, status},
    parameter, read_file,
};

const MAX_EXPRESSIONS: usize = 64;
const MAX_SYMBOL_FILE_BYTES: u64 = 16 << 20;
const FRAMES_PER_SECOND: u64 = 60;
const DEFAULT_UNTIL_FRAMES: u64 = 60 * FRAMES_PER_SECOND;
const MAX_UNTIL_FRAMES: u64 = 60 * 60 * FRAMES_PER_SECOND;
const ADDRESS_MASK: i64 = 0xFF_FFFF;
const VALUE_MASK: i64 = 0xFFFF_FFFF;
const DEFAULT_TRACE: u64 = 32;
const MAX_TRACE: u64 = 2000;
const DEFAULT_SHOWN: [&str; 4] = ["af", "bc", "de", "hl"];
const SESSION: &str = "session name, default \"main\"";

fn evaluate(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let texts = arguments.strings("expressions")?;
    if texts.is_empty() || texts.len() > MAX_EXPRESSIONS {
        return Err(CommandError::Invalid(
            "expressions",
            format!("give 1 to {MAX_EXPRESSIONS} expressions"),
        ));
    }
    let session = workspace.session(arguments)?;
    let results: Vec<Value> = texts
        .iter()
        .map(|text| match Expression::parse(text, &session.symbols) {
            Ok(expression) => {
                let value = session.calc.evaluate(&expression);
                json!({
                    "expression": text,
                    "value": value,
                    "hex": format!("{:X}", if (0..=VALUE_MASK).contains(&value) { value } else { value & ADDRESS_MASK }),
                    "symbol": session.symbols.name((value & ADDRESS_MASK) as u32),
                })
            }
            Err(error) => json!({ "expression": text, "error": error.to_string() }),
        })
        .collect();
    Ok(Output::value(json!({ "results": results })))
}

fn run_until(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let text = arguments.required_string("condition")?;
    let frames = arguments.number("frames")?.unwrap_or(DEFAULT_UNTIL_FRAMES);
    if frames > MAX_UNTIL_FRAMES {
        return Err(CommandError::Invalid(
            "frames",
            format!("at most {MAX_UNTIL_FRAMES} frames per call"),
        ));
    }
    let session = workspace.session(arguments)?;
    let expression = Expression::parse(text, &session.symbols)
        .map_err(|error| CommandError::Invalid("condition", error.to_string()))?;
    let reason = session.calc.run_until(expression, RunLimit::frames(frames));
    let mut result = describe_stop(reason);
    result["status"] = status(&session.calc);
    Ok(Output::value(result))
}

fn trace(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let count = arguments.number("count")?.unwrap_or(DEFAULT_TRACE);
    if count == 0 || count > MAX_TRACE {
        return Err(CommandError::Invalid(
            "count",
            format!("between 1 and {MAX_TRACE}"),
        ));
    }
    let texts = arguments.strings("show")?;
    let texts = if texts.is_empty() {
        DEFAULT_SHOWN.iter().map(|text| text.to_string()).collect()
    } else {
        texts
    };
    if texts.len() > MAX_EXPRESSIONS {
        return Err(CommandError::Invalid(
            "show",
            format!("at most {MAX_EXPRESSIONS} expressions"),
        ));
    }
    let session = workspace.session(arguments)?;
    let shown = texts
        .iter()
        .map(|text| Expression::parse(text, &session.symbols))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| CommandError::Invalid("show", error.to_string()))?;
    let calc = &mut session.calc;
    let mut lines = Vec::new();
    let mut reason = StopReason::Step;
    for _ in 0..count {
        let pc = calc.cpu.pc;
        let mut read = |address: u32| calc.peek(address);
        let instruction = disassemble(&mut read, pc, calc.cpu.adl, &session.symbols);
        let values: Vec<String> = texts
            .iter()
            .zip(&shown)
            .map(|(text, expression)| format!("{text}={:X}", calc.evaluate(expression)))
            .collect();
        let label = session
            .symbols
            .name(pc)
            .map(|name| format!("{name}: "))
            .unwrap_or_default();
        lines.push(format!(
            "{pc:06X} {label}{:<24} {}",
            instruction.text,
            values.join(" ")
        ));
        reason = calc.step_instruction();
        if reason != StopReason::Step {
            break;
        }
    }
    let mut result = describe_stop(reason);
    result["trace"] = json!(lines.join("\n"));
    result["status"] = status(calc);
    Ok(Output::value(result))
}

fn log(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let keep = arguments.flag("keep")?;
    let debug = &mut workspace.session(arguments)?.calc.debug;
    let dropped = debug.dropped_log_entries();
    let entries: Vec<Value> = if keep {
        debug.log().iter().map(entry_json).collect()
    } else {
        debug.take_log().iter().map(entry_json).collect()
    };
    Ok(Output::value(
        json!({ "entries": entries, "dropped": dropped }),
    ))
}

fn entry_json(entry: &cebox_core::debug::LogEntry) -> Value {
    json!({
        "breakpoint": entry.breakpoint,
        "arm": entry.arm,
        "pc": format!("{:06X}", entry.pc),
        "cycles": entry.cycles,
        "text": entry.text,
    })
}

fn load_symbols(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let path = arguments.required_string("path")?;
    let bytes = read_file(path, MAX_SYMBOL_FILE_BYTES)?;
    let symbols = parse_include(&String::from_utf8_lossy(&bytes));
    let session = workspace.session(arguments)?;
    let count = symbols.len();
    session.symbols.extend(symbols);
    Ok(Output::value(
        json!({ "loaded": count, "total": session.symbols.len() }),
    ))
}

pub static SPECS: [Spec; 5] = [
    Spec {
        name: "evaluate",
        description: "Evaluate expressions against the machine: registers (a, hl, ix, sp, pc, af', ...), flags (f.z, f.c, f.s, f.h, f.pv, f.n), memory ([addr] byte, w[addr] 16 bit, l[addr] 24 bit), cycles, instructions, frames, the ARM coprocessor (arm_r0 to arm_r12, arm_sp, arm_lr, arm_pc, arm_psr, arm_cycles, arm[addr] byte, armw[addr] 16 bit, arml[addr] 32 bit), loaded symbols and C operators.",
        parameters: &[
            parameter(
                "expressions",
                Kind::Strings,
                true,
                "for example [\"hl\", \"l[$D0257B]\", \"a == 5 && f.z\"]",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: evaluate,
    },
    Spec {
        name: "run_until",
        description: "Run until an expression becomes true, checked after every instruction, or until a breakpoint or the frame limit. Slower than run, use it to catch a state that has no fixed address.",
        parameters: &[
            parameter(
                "condition",
                Kind::String,
                true,
                "expression, for example \"[$D00000] == 1\" or \"sp < $D1A000\"",
            ),
            parameter(
                "frames",
                Kind::Integer,
                false,
                "frame limit, default 3600 (one emulated minute)",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: run_until,
    },
    Spec {
        name: "trace",
        description: "Execute instructions one at a time and return one line each: address, label, disassembly and the values of chosen expressions before it runs. Stops early at breakpoints. The quickest way to see what a routine does.",
        parameters: &[
            parameter(
                "count",
                Kind::Integer,
                false,
                "instructions, default 32, at most 2000",
            ),
            parameter(
                "show",
                Kind::Strings,
                false,
                "expressions to print on each line, default [\"af\", \"bc\", \"de\", \"hl\"]",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: trace,
    },
    Spec {
        name: "log",
        description: "Read the messages logpoints recorded (breakpoints with a log message), oldest first. They are removed unless keep is set.",
        parameters: &[
            parameter("keep", Kind::Boolean, false, "leave the entries in place"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: log,
    },
    Spec {
        name: "load_symbols",
        description: "Load symbols from an include file of \"name equ value\" or \"name := value\" lines, such as ti84pceg.inc or a program's own equates. Addresses and expressions can then use the names, and disassembly shows them.",
        parameters: &[
            parameter("path", Kind::String, true, "include file"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: load_symbols,
    },
];
