use std::{
    env, fs,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use cebox_core::{Calc, RAM_SIZE};
use serde_json::{Value, json};

use crate::commands::{
    Arguments, CommandError, CommandResult, Kind, Output, Spec, Workspace, parameter,
};

const RAM_START: u32 = 0xD0_0000;
const VRAM_OFFSET: usize = 0x4_0000;
const MAX_RANGES: usize = 200;
const MAX_SHOWN_BYTES: usize = 32;
const MERGE_GAP: usize = 4;
const MAX_TEST_PATHS: usize = 64;
const SESSION: &str = "session name, default \"main\"";

static RUN_NUMBER: AtomicU64 = AtomicU64::new(0);

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take(MAX_SHOWN_BYTES)
        .map(|byte| format!("{byte:02X}"))
        .collect()
}

pub fn changed_ranges(before: &[u8], after: &[u8]) -> Vec<(usize, usize)> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (offset, (old, new)) in before.iter().zip(after).enumerate() {
        if old == new {
            continue;
        }
        match ranges.last_mut() {
            Some((start, length)) if offset <= *start + *length + MERGE_GAP => {
                *length = offset + 1 - *start;
            }
            _ => ranges.push((offset, 1)),
        }
    }
    ranges
}

fn register_changes(before: &Calc, after: &Calc) -> Value {
    let pairs = [
        ("af", u32::from(before.cpu.af()), u32::from(after.cpu.af())),
        ("bc", before.cpu.bc, after.cpu.bc),
        ("de", before.cpu.de, after.cpu.de),
        ("hl", before.cpu.hl(), after.cpu.hl()),
        ("ix", before.cpu.ix(), after.cpu.ix()),
        ("iy", before.cpu.iy(), after.cpu.iy()),
        ("spl", before.cpu.spl, after.cpu.spl),
        ("pc", before.cpu.pc, after.cpu.pc),
    ];
    let changed: serde_json::Map<String, Value> = pairs
        .iter()
        .filter(|(_, old, new)| old != new)
        .map(|(name, old, new)| {
            (
                (*name).to_string(),
                json!(format!("{old:06X} -> {new:06X}")),
            )
        })
        .collect();
    Value::Object(changed)
}

fn memory_diff(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let against = arguments.string("against")?;
    let other = arguments.string("other_session")?;
    let session = workspace.session(arguments)?;
    let before =
        match (against, other) {
            (Some(name), None) => session.snapshots.get(name).cloned().ok_or_else(|| {
                CommandError::Failed(format!("there is no snapshot named {name}"))
            })?,
            (None, Some(name)) => {
                let current = session.calc.clone();
                let other = workspace
                    .sessions
                    .get(name)
                    .ok_or_else(|| CommandError::NoSession(name.to_string()))?;
                let before = other.calc.clone();
                return Ok(Output::value(describe(
                    &before, &current, workspace, arguments,
                )?));
            }
            _ => {
                return Err(CommandError::Invalid(
                    "against",
                    "give exactly one of against (a snapshot) or other_session".to_string(),
                ));
            }
        };
    let after = session.calc.clone();
    Ok(Output::value(describe(
        &before, &after, workspace, arguments,
    )?))
}

fn describe(
    before: &Calc,
    after: &Calc,
    workspace: &mut Workspace,
    arguments: &Arguments,
) -> Result<Value, CommandError> {
    let limit = if arguments.flag("include_vram")? {
        RAM_SIZE
    } else {
        VRAM_OFFSET
    };
    let symbols = &workspace.session(arguments)?.symbols;
    let ranges = changed_ranges(&before.ram[..limit], &after.ram[..limit]);
    let changed_bytes: usize = ranges
        .iter()
        .map(|(start, length)| {
            before.ram[*start..start + length]
                .iter()
                .zip(&after.ram[*start..start + length])
                .filter(|(old, new)| old != new)
                .count()
        })
        .sum();
    let shown: Vec<Value> = ranges
        .iter()
        .take(MAX_RANGES)
        .map(|(start, length)| {
            let address = RAM_START + *start as u32;
            json!({
                "address": format!("{address:06X}"),
                "length": length,
                "symbol": symbols.name(address),
                "before": hex(&before.ram[*start..start + length]),
                "after": hex(&after.ram[*start..start + length]),
            })
        })
        .collect();
    Ok(json!({
        "changed_bytes": changed_bytes,
        "ranges": ranges.len(),
        "shown": shown,
        "registers": register_changes(before, after),
        "cycles": after.schedule.total_cycles() as i128 - before.schedule.total_cycles() as i128,
        "compared_bytes": limit,
    }))
}

fn run_tests(_workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let paths = arguments.strings("paths")?;
    if paths.is_empty() || paths.len() > MAX_TEST_PATHS {
        return Err(CommandError::Invalid(
            "paths",
            format!("give 1 to {MAX_TEST_PATHS} test files or folders"),
        ));
    }
    let run = RUN_NUMBER.fetch_add(1, Ordering::Relaxed);
    let folder = env::temp_dir().join(format!("cebox-run-tests-{}-{run}", std::process::id()));
    let report = folder.join("report.json");
    let artifacts = arguments
        .string("artifacts")?
        .map(str::to_string)
        .unwrap_or_else(|| folder.join("artifacts").to_string_lossy().into_owned());
    let program = env::current_exe()
        .map_err(|error| CommandError::Failed(format!("cannot find the cebox binary: {error}")))?;
    let mut command = Command::new(program);
    command.arg("test").args(&paths);
    command.arg("--json").arg(&report);
    command.arg("--artifacts").arg(&artifacts);
    for (name, flag) in [("rom", "--rom"), ("filter", "--filter")] {
        if let Some(value) = arguments.string(name)? {
            command.arg(flag).arg(value);
        }
    }
    let output = command
        .output()
        .map_err(|error| CommandError::Failed(format!("could not start the tests: {error}")))?;
    let text = fs::read_to_string(&report).ok();
    let _ = fs::remove_file(&report);
    let _ = fs::remove_dir(&folder);
    let Some(parsed) = text.and_then(|text| serde_json::from_str::<Value>(&text).ok()) else {
        return Err(CommandError::Failed(format!(
            "the tests did not run: {}",
            String::from_utf8_lossy(&output.stdout).trim()
        )));
    };
    let mut result = parsed;
    result["exit_code"] = json!(output.status.code());
    result["artifacts"] = json!(artifacts);
    Ok(Output::value(result))
}

pub static SPECS: [Spec; 2] = [
    Spec {
        name: "memory_diff",
        description: "Compare RAM and registers with a snapshot of this session or with another session: changed ranges with before and after bytes and symbols. Take a snapshot, act (press keys, run), then diff to see exactly what changed.",
        parameters: &[
            parameter(
                "against",
                Kind::String,
                false,
                "snapshot name to compare with",
            ),
            parameter(
                "include_vram",
                Kind::Boolean,
                false,
                "also compare VRAM at $D40000, left out by default",
            ),
            parameter(
                "other_session",
                Kind::String,
                false,
                "session to compare with instead of a snapshot",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: memory_diff,
    },
    Spec {
        name: "run_tests",
        description: "Run Lua test files (*.test.lua) with the cebox test runner in a separate process and return the JSON report: summary, each test's status, message, location and failure artifacts.",
        parameters: &[
            parameter(
                "paths",
                Kind::Strings,
                true,
                "test files or folders, relative to the server's folder",
            ),
            parameter(
                "rom",
                Kind::String,
                false,
                "ROM, default from CEBOX_ROM or cebox.toml",
            ),
            parameter(
                "filter",
                Kind::String,
                false,
                "run only tests whose name contains this",
            ),
            parameter(
                "artifacts",
                Kind::String,
                false,
                "folder for failure files, default a temporary folder",
            ),
        ],
        handler: run_tests,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearby_changes_merge_into_one_range() {
        let before = [0u8; 32];
        let mut after = before;
        after[2] = 1;
        after[5] = 1;
        after[20] = 1;
        assert_eq!(changed_ranges(&before, &after), vec![(2, 4), (20, 1)]);
        assert!(changed_ranges(&before, &before).is_empty());
    }
}
