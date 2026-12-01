use cebox_core::{
    Calc, ScreenText,
    debug::{HISTORY_SIZE, RunLimit, StopReason},
    disassembler::{Symbols, disassemble},
};
use serde_json::{Value, json};

use crate::commands::{
    Arguments, CommandError, CommandResult, Kind, Output, Spec, Workspace,
    machine::{describe_stop, status},
    parameter,
};

const DEFAULT_WAIT_FRAMES: u64 = 600;
const MAX_WAIT_FRAMES: u64 = 60 * 60 * 10;
const DEFAULT_HISTORY: u64 = 32;
const FRAMES_PER_SECOND: f64 = 60.0;

pub fn text_json(text: &ScreenText, positions: bool) -> Value {
    if !positions {
        return json!(text.strings());
    }
    let lines: Vec<Value> = text
        .lines
        .iter()
        .map(|line| {
            json!({
                "text": line.text,
                "x": line.x,
                "y": line.y,
                "font": if line.large { "large" } else { "small" },
            })
        })
        .collect();
    json!(lines)
}

pub fn history_lines(calc: &Calc, count: usize) -> Vec<String> {
    let history = calc.debug.history();
    let skip = history.len().saturating_sub(count);
    let symbols = Symbols::new();
    history[skip..]
        .iter()
        .map(|(address, cycles)| {
            let mut read = |at: u32| calc.peek(at);
            let instruction = disassemble(&mut read, *address, calc.cpu.adl, &symbols);
            format!("{address:06X}  {cycles:>3}  {}", instruction.text)
        })
        .collect()
}

fn screen_text(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let positions = arguments.flag("positions")?;
    let calc = &workspace.session(arguments)?.calc;
    Ok(Output::value(
        json!({ "lines": text_json(&calc.screen_text(), positions) }),
    ))
}

fn wait_for_text(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let wanted = arguments.required_string("text")?;
    if wanted.is_empty() {
        return Err(CommandError::Invalid(
            "text",
            "give at least one character".to_string(),
        ));
    }
    let frames = arguments.number("frames")?.unwrap_or(DEFAULT_WAIT_FRAMES);
    if frames > MAX_WAIT_FRAMES {
        return Err(CommandError::Invalid(
            "frames",
            format!("at most {MAX_WAIT_FRAMES} frames per call"),
        ));
    }
    let calc = &mut workspace.session(arguments)?.calc;
    let start = calc.frames;
    let mut text = calc.screen_text();
    let mut hash = calc.screen_hash();
    let mut stop = None;
    while !text.contains(wanted) && calc.frames - start < frames {
        let reason = calc.run(RunLimit::frames(1));
        if reason != StopReason::Limit {
            stop = Some(reason);
            break;
        }
        let current = calc.screen_hash();
        if current != hash {
            hash = current;
            text = calc.screen_text();
        }
    }
    let elapsed = calc.frames - start;
    let mut result = json!({
        "found": text.contains(wanted),
        "frames": elapsed,
        "seconds": elapsed as f64 / FRAMES_PER_SECOND,
        "lines": text_json(&text, false),
        "status": status(calc),
    });
    if let Some(reason) = stop {
        result["stop"] = describe_stop(reason);
    }
    Ok(Output::value(result))
}

fn history(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let count = arguments
        .number("count")?
        .unwrap_or(DEFAULT_HISTORY)
        .min(HISTORY_SIZE as u64) as usize;
    let calc = &workspace.session(arguments)?.calc;
    Ok(Output::value(
        json!({ "history": history_lines(calc, count).join("\n") }),
    ))
}

const SESSION: &str = "session name, default \"main\"";

pub static SPECS: [Spec; 3] = [
    Spec {
        name: "screen_text",
        description: "Read the text on the screen as lines (TI-OS large and small fonts, any colors). Cheaper than a screenshot.",
        parameters: &[
            parameter(
                "positions",
                Kind::Boolean,
                false,
                "also return x, y and font for each line",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: screen_text,
    },
    Spec {
        name: "wait_for_text",
        description: "Run emulation until the text appears on the screen or the frame budget runs out. Stops early at breakpoints.",
        parameters: &[
            parameter(
                "text",
                Kind::String,
                true,
                "text to find inside one screen line, case sensitive",
            ),
            parameter(
                "frames",
                Kind::Integer,
                false,
                "most 60 Hz frames to run, default 600",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: wait_for_text,
    },
    Spec {
        name: "history",
        description: "List the last executed instructions, oldest first, with their cycle counts.",
        parameters: &[
            parameter(
                "count",
                Kind::Integer,
                false,
                "number of instructions, default 32, at most 256",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: history,
    },
];
