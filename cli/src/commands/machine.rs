use std::fs;

use cebox_core::{
    Calc, LCD_HEIGHT, LCD_WIDTH, Revision,
    automation::{DEFAULT_GAP_FRAMES, DEFAULT_HOLD_FRAMES},
    debug::{RunLimit, StopReason},
    find_key, png,
};
use serde_json::{Value, json};

use crate::commands::{
    Arguments, CommandError, CommandResult, Kind, Output, Spec, Workspace,
    coprocessor::{MAX_FIRMWARE_BYTES, describe_arm_stop, status_json},
    parameter, read_file,
};

const MAX_ROM_BYTES: u64 = 0x40_0000;
const MAX_STATE_BYTES: u64 = 0x80_0000;
const FRAMES_PER_SECOND: u64 = 60;
const MAX_RUN_FRAMES: u64 = 60 * 60 * 30;
const DEFAULT_STABLE_FRAMES: u64 = 30;
const BOOT_FRAMES: u64 = 4 * FRAMES_PER_SECOND;
const SETTLE_FRAMES: u64 = 12;
const MAX_SETTLE_FRAMES: u64 = 10 * FRAMES_PER_SECOND;

pub fn describe_stop(reason: StopReason) -> Value {
    match reason {
        StopReason::Limit => json!({ "stopped": "limit" }),
        StopReason::Step => json!({ "stopped": "step" }),
        StopReason::Breakpoint { id, address } => {
            json!({ "stopped": "breakpoint", "id": id, "address": format!("{address:06X}") })
        }
        StopReason::Watchpoint {
            id,
            address,
            access,
            value,
        } => json!({
            "stopped": "watchpoint",
            "id": id,
            "address": format!("{address:06X}"),
            "access": format!("{access:?}").to_lowercase(),
            "value": format!("{value:02X}"),
        }),
        StopReason::Port {
            port,
            access,
            value,
        } => json!({
            "stopped": "port",
            "port": format!("{port:04X}"),
            "access": format!("{access:?}").to_lowercase(),
            "value": format!("{value:02X}"),
        }),
        StopReason::Condition => json!({ "stopped": "condition" }),
        StopReason::BasicBreakpoint { line } => {
            json!({ "stopped": "basic_breakpoint", "line": line + 1 })
        }
        StopReason::Reset => json!({ "stopped": "reset" }),
        StopReason::NonMaskableInterrupt => json!({ "stopped": "nmi" }),
        StopReason::Software(command) => {
            json!({ "stopped": "software", "command": format!("{command:?}") })
        }
        StopReason::Interrupted => json!({ "stopped": "interrupted" }),
        StopReason::Arm(stop) => describe_arm_stop(stop),
    }
}

pub fn status(calc: &Calc) -> Value {
    json!({
        "pc": format!("{:06X}", calc.cpu.pc),
        "frames": calc.frames,
        "cycles": calc.schedule.total_cycles(),
        "seconds": calc.frames as f64 / FRAMES_PER_SECOND as f64,
        "screen_hash": format!("{:016X}", calc.screen_hash()),
    })
}

fn open(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let name = arguments.session_name()?;
    let mut calc = match (arguments.string("rom")?, arguments.string("state")?) {
        (Some(rom), None) => {
            let image = read_file(rom, MAX_ROM_BYTES)?;
            let revision = arguments
                .string("revision")?
                .map(|name| {
                    Revision::from_name(name).ok_or_else(|| {
                        CommandError::Invalid("revision", format!("{name} is not pre-a, i or m"))
                    })
                })
                .transpose()?;
            Calc::with_revision(&image, revision)
                .map_err(|error| CommandError::Failed(format!("failed to load {rom}: {error}")))?
        }
        (None, Some(state)) => {
            let bytes = read_file(state, MAX_STATE_BYTES)?;
            Calc::load_state(&bytes)
                .map_err(|error| CommandError::Failed(format!("failed to load {state}: {error}")))?
        }
        _ => {
            return Err(CommandError::Invalid(
                "rom",
                "give exactly one of rom or state".to_string(),
            ));
        }
    };
    if let Some(path) = arguments.string("arm_firmware")? {
        let image = read_file(path, MAX_FIRMWARE_BYTES)?;
        calc.load_arm_firmware(&image)
            .map_err(|error| CommandError::Failed(format!("{path}: {error}")))?;
    }
    if arguments.string("rom")?.is_some() && !arguments.flag("no_boot")? {
        calc.run_frames(BOOT_FRAMES)
            .map_err(|error| CommandError::Failed(format!("booting stopped early: {error}")))?;
    }
    let mut result = json!({ "session": name, "status": status(&calc) });
    if let Some(chip) = &calc.coprocessor {
        result["coprocessor"] = status_json(chip);
    }
    workspace.insert(name, calc)?;
    Ok(Output::value(result))
}

fn close(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let name = arguments.session_name()?;
    workspace
        .sessions
        .remove(&name)
        .ok_or(CommandError::NoSession(name.clone()))?;
    Ok(Output::value(json!({ "closed": name })))
}

fn sessions(workspace: &mut Workspace, _arguments: &Arguments) -> CommandResult {
    let list: Vec<Value> = workspace
        .sessions
        .iter()
        .map(|(name, session)| {
            json!({
                "session": name,
                "status": status(&session.calc),
                "snapshots": session.snapshots.keys().collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(Output::value(json!({ "sessions": list })))
}

fn reset(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let calc = &mut workspace.session(arguments)?.calc;
    calc.reset();
    Ok(Output::value(status(calc)))
}

fn run(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let frames = arguments.number("frames")?;
    let milliseconds = arguments.number("milliseconds")?;
    let cycles = arguments.number("cycles")?;
    let instructions = arguments.number("instructions")?;
    let until_stable = arguments.flag("until_stable")?;
    let calc = &mut workspace.session(arguments)?.calc;
    let frames = frames.or(milliseconds.map(|time| (time * FRAMES_PER_SECOND).div_ceil(1000)));
    if let Some(frames) = frames
        && frames > MAX_RUN_FRAMES
    {
        return Err(CommandError::Invalid(
            "frames",
            format!("at most {MAX_RUN_FRAMES} frames per call"),
        ));
    }
    if until_stable {
        let limit = frames.unwrap_or(MAX_RUN_FRAMES / 30);
        let stable = calc
            .wait_until_stable(DEFAULT_STABLE_FRAMES, limit)
            .map_err(|error| CommandError::Failed(error.to_string()))?;
        let mut result = status(calc);
        result["stable"] = json!(stable);
        return Ok(Output::value(result));
    }
    if frames.is_none() && cycles.is_none() && instructions.is_none() {
        return Err(CommandError::Missing(
            "frames, milliseconds, cycles, instructions or until_stable",
        ));
    }
    let reason = calc.run(RunLimit {
        cycles,
        instructions,
        frames,
    });
    let mut result = describe_stop(reason);
    result["status"] = status(calc);
    Ok(Output::value(result))
}

fn press(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let keys = arguments.strings("keys")?;
    let hold = arguments
        .number("hold_frames")?
        .unwrap_or(DEFAULT_HOLD_FRAMES)
        .min(MAX_RUN_FRAMES);
    let gap = arguments
        .number("gap_frames")?
        .unwrap_or(DEFAULT_GAP_FRAMES)
        .min(MAX_RUN_FRAMES);
    if keys.is_empty() {
        return Err(CommandError::Missing("keys"));
    }
    if let Some(unknown) = keys.iter().find(|key| find_key(key).is_none()) {
        return Err(CommandError::Invalid(
            "keys",
            format!("{unknown} is not a key, call \"keys\" for the names"),
        ));
    }
    let settle = !arguments.flag("no_wait")?;
    let calc = &mut workspace.session(arguments)?.calc;
    for key in &keys {
        calc.press_key(key, hold, gap)
            .map_err(|error| CommandError::Failed(error.to_string()))?;
    }
    let mut result = status(calc);
    if settle {
        let stable = calc
            .wait_until_stable(SETTLE_FRAMES, MAX_SETTLE_FRAMES)
            .map_err(|error| CommandError::Failed(error.to_string()))?;
        result = status(calc);
        result["stable"] = json!(stable);
    }
    Ok(Output::value(result))
}

fn key(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let name = arguments.required_string("key")?;
    let down = arguments.flag("down")?;
    let key = find_key(name)
        .ok_or_else(|| CommandError::Invalid("key", format!("{name} is not a key")))?;
    let calc = &mut workspace.session(arguments)?.calc;
    calc.key(key.row, key.column, down);
    Ok(Output::value(json!({ "key": key.name, "down": down })))
}

fn keys(_workspace: &mut Workspace, _arguments: &Arguments) -> CommandResult {
    let names: Vec<&str> = cebox_core::KEYS.iter().map(|key| key.name).collect();
    Ok(Output::value(json!({ "keys": names })))
}

fn screenshot(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let path = arguments.string("path")?;
    let with_text = arguments.flag("text")?;
    let calc = &workspace.session(arguments)?.calc;
    let pixels = calc.screen();
    let encoded = png::encode(&pixels, LCD_WIDTH, LCD_HEIGHT);
    let mut result =
        json!({ "screen_hash": format!("{:016X}", cebox_core::automation::fnv1a(&pixels)) });
    if with_text {
        result["lines"] = json!(calc.screen_text().strings());
    }
    if let Some(path) = path {
        fs::write(path, &encoded)
            .map_err(|error| CommandError::Failed(format!("failed to write {path}: {error}")))?;
        result["path"] = json!(path);
    }
    Ok(Output {
        value: result,
        image: Some(encoded),
    })
}

fn save_state(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let path = arguments.required_string("path")?;
    let calc = &workspace.session(arguments)?.calc;
    fs::write(path, calc.save_state())
        .map_err(|error| CommandError::Failed(format!("failed to write {path}: {error}")))?;
    Ok(Output::value(json!({ "saved": path })))
}

fn snapshot(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let name = arguments.required_string("name")?.to_string();
    workspace.session(arguments)?.snapshot(name.clone())?;
    Ok(Output::value(json!({ "snapshot": name })))
}

fn restore(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let name = arguments.required_string("name")?;
    let session = workspace.session(arguments)?;
    let saved = session
        .snapshots
        .get(name)
        .ok_or_else(|| CommandError::Failed(format!("there is no snapshot named {name}")))?;
    session.calc = saved.clone();
    Ok(Output::value(status(&session.calc)))
}

fn fork(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let target = arguments.required_string("name")?.to_string();
    let calc = workspace.session(arguments)?.calc.clone();
    workspace.insert(target.clone(), calc)?;
    Ok(Output::value(json!({ "session": target })))
}

const SESSION: &str = "session name, default \"main\"";

pub static SPECS: [Spec; 14] = [
    Spec {
        name: "open",
        description: "Start a calculator session from a ROM (boots for 4 seconds unless no_boot) or from a saved CEbox state.",
        parameters: &[
            parameter("rom", Kind::String, false, "path to a TI-84 Plus CE ROM"),
            parameter("state", Kind::String, false, "path to a CEbox state file"),
            parameter(
                "no_boot",
                Kind::Boolean,
                false,
                "do not run the boot frames",
            ),
            parameter(
                "revision",
                Kind::String,
                false,
                "hardware revision for a ROM: pre-a, i or m, default from the boot code",
            ),
            parameter(
                "arm_firmware",
                Kind::String,
                false,
                "firmware for the ARM coprocessor of a Python edition, see arm_load_firmware",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: open,
    },
    Spec {
        name: "close",
        description: "Close a session.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: close,
    },
    Spec {
        name: "sessions",
        description: "List open sessions with their status and snapshots.",
        parameters: &[],
        handler: sessions,
    },
    Spec {
        name: "reset",
        description: "Reset the calculator like pressing the reset button.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: reset,
    },
    Spec {
        name: "run",
        description: "Run emulation for a time or until the screen stops changing. Stops early at breakpoints and reports why.",
        parameters: &[
            parameter("frames", Kind::Integer, false, "number of 60 Hz frames"),
            parameter("milliseconds", Kind::Integer, false, "emulated time"),
            parameter("cycles", Kind::Integer, false, "CPU cycles"),
            parameter("instructions", Kind::Integer, false, "instructions"),
            parameter(
                "until_stable",
                Kind::Boolean,
                false,
                "run until the screen is unchanged for half a second",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: run,
    },
    Spec {
        name: "press",
        description: "Press calculator keys in order, each held and released. Key names: call \"keys\".",
        parameters: &[
            parameter(
                "keys",
                Kind::Strings,
                true,
                "key names, for example [\"2nd\", \"mode\"]",
            ),
            parameter(
                "hold_frames",
                Kind::Integer,
                false,
                "frames each key is held, default 4",
            ),
            parameter(
                "gap_frames",
                Kind::Integer,
                false,
                "frames between keys, default 4",
            ),
            parameter(
                "no_wait",
                Kind::Boolean,
                false,
                "return right away instead of waiting up to 10 s for the screen to settle",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: press,
    },
    Spec {
        name: "key",
        description: "Hold or release one key without running emulation.",
        parameters: &[
            parameter("key", Kind::String, true, "key name"),
            parameter(
                "down",
                Kind::Boolean,
                false,
                "true to hold, false to release",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: key,
    },
    Spec {
        name: "keys",
        description: "List every calculator key name.",
        parameters: &[],
        handler: keys,
    },
    Spec {
        name: "screenshot",
        description: "Return the screen as a PNG image and its hash, optionally saving it to a file.",
        parameters: &[
            parameter("path", Kind::String, false, "file to save the PNG to"),
            parameter(
                "text",
                Kind::Boolean,
                false,
                "also return the screen text lines",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: screenshot,
    },
    Spec {
        name: "save_state",
        description: "Save the whole calculator (CPU, RAM, flash, hardware) to a CEbox state file.",
        parameters: &[
            parameter("path", Kind::String, true, "file to write"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: save_state,
    },
    Spec {
        name: "snapshot",
        description: "Keep an in-memory copy of the calculator under a name, to restore later.",
        parameters: &[
            parameter("name", Kind::String, true, "snapshot name"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: snapshot,
    },
    Spec {
        name: "restore",
        description: "Go back to a named snapshot.",
        parameters: &[
            parameter("name", Kind::String, true, "snapshot name"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: restore,
    },
    Spec {
        name: "fork",
        description: "Copy a session into a new session, to try something without losing the original.",
        parameters: &[
            parameter("name", Kind::String, true, "name of the new session"),
            parameter(
                "session",
                Kind::String,
                false,
                "session to copy, default \"main\"",
            ),
        ],
        handler: fork,
    },
    Spec {
        name: "launch",
        description: "Run a program that is on the calculator from the home screen, by name.",
        parameters: &[
            parameter(
                "program",
                Kind::String,
                true,
                "program name, for example HELLO",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: launch,
    },
];

fn launch(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let program = arguments.required_string("program")?;
    let calc = &mut workspace.session(arguments)?.calc;
    calc.launch_program(program)
        .map_err(|error| CommandError::Failed(error.to_string()))?;
    Ok(Output::value(status(calc)))
}
