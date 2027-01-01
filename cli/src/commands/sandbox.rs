use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use cebox_core::{
    Calc, LCD_HEIGHT, LCD_WIDTH,
    coprocessor::ArmMonitor,
    debug::{Monitor, RunLimit, StopReason},
    png,
    tifile::{self, Variable, display_name},
};
use serde_json::{Value, json};

use crate::commands::{
    Arguments, CommandError, CommandResult, Kind, Output, Spec, Workspace, machine::describe_stop,
    parameter, read_file,
};

const MAX_FILE_BYTES: u64 = 0x40_0000;
const LINK_FRAMES: u64 = 60 * 120;
const FRAMES_PER_SECOND: u64 = 60;
const DEFAULT_SECONDS: u64 = 20;
const MAX_SECONDS: u64 = 600;
const DEFAULT_WALL_SECONDS: u64 = 60;
const SETTLE_FRAMES: u64 = 60;
const PROGRAM_TYPES: [u8; 2] = [0x05, 0x06];
const FLASH_SIZE: usize = 0x40_0000;
const REGIONS: [(&str, usize, usize); 5] = [
    ("boot code", 0x00_0000, 0x02_0000),
    ("operating system", 0x02_0000, 0x0C_0000),
    ("archive", 0x0C_0000, 0x3B_0000),
    ("certificate", 0x3B_0000, 0x3C_0000),
    ("reserved", 0x3C_0000, 0x40_0000),
];
const NAME_LENGTH: usize = 8;
const FIRST_LETTER: u8 = b'A';
const ANSWER_NAME: u8 = 0x72;

fn variables_of(calc: &Calc) -> BTreeMap<String, (bool, Vec<u8>)> {
    calc.vat()
        .iter()
        .filter(|entry| {
            let first = entry.name.first().copied().unwrap_or(0);
            let system_program = PROGRAM_TYPES.contains(&entry.type_id) && first < FIRST_LETTER;
            !(system_program || first == ANSWER_NAME)
        })
        .map(|entry| {
            let mut name = [0u8; NAME_LENGTH];
            for (slot, byte) in name.iter_mut().zip(&entry.name) {
                *slot = *byte;
            }
            let variable = Variable {
                type_id: entry.type_id,
                name,
                version: entry.version,
                archived: entry.archived,
                data: Vec::new(),
            };
            let key = format!(
                "{} ({})",
                display_name(&variable),
                tifile::type_name(entry.type_id)
            );
            (key, (entry.archived, calc.variable_bytes(entry)))
        })
        .collect()
}

fn flash_changes(before: &[u8], after: &[u8]) -> Vec<Value> {
    REGIONS
        .iter()
        .filter_map(|(name, start, end)| {
            let end = (*end).min(FLASH_SIZE).min(before.len()).min(after.len());
            let changed = (*start..end)
                .filter(|index| before[*index] != after[*index])
                .count();
            (changed > 0).then(|| json!({ "region": name, "bytes_changed": changed }))
        })
        .collect()
}

fn monitor_json(before: Monitor, after: Monitor) -> Value {
    json!({
        "resets": after.resets - before.resets,
        "non_maskable_interrupts": after.non_maskable_interrupts - before.non_maskable_interrupts,
        "opcode_traps": after.traps - before.traps,
        "flash_unlocks": after.flash_unlocks - before.flash_unlocks,
        "flash_writes": after.flash_writes - before.flash_writes,
        "protected_port_writes": after.protected_port_writes - before.protected_port_writes,
        "boot_calls_from_ram": after.boot_calls_from_ram - before.boot_calls_from_ram,
        "privilege_violations": after.privilege_violations - before.privilege_violations,
    })
}

fn arm_json(before: Option<ArmMonitor>, calc: &Calc) -> Value {
    let (Some(before), Some(chip)) = (before, &calc.coprocessor) else {
        return Value::Null;
    };
    let after = chip.monitor;
    json!({
        "mode": chip.mode().name(),
        "spi_frames": after.spi_frames - before.spi_frames,
        "resets": after.resets - before.resets,
        "watchdog_resets": after.watchdog_resets - before.watchdog_resets,
        "faults": after.faults - before.faults,
        "flash_writes": after.flash_writes - before.flash_writes,
    })
}

fn sandbox(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let paths = arguments.strings("files")?;
    let seconds = arguments
        .number("seconds")?
        .unwrap_or(DEFAULT_SECONDS)
        .min(MAX_SECONDS);
    let wall = Duration::from_secs(
        arguments
            .number("wall_seconds")?
            .unwrap_or(DEFAULT_WALL_SECONDS),
    );
    let keys = arguments.strings("keys")?;
    let mut sent = Vec::new();
    for path in &paths {
        let bytes = read_file(path, MAX_FILE_BYTES)?;
        let parsed = tifile::parse(&bytes)
            .map_err(|error| CommandError::Failed(format!("{path}: {error}")))?;
        sent.extend(parsed);
    }
    let run = match arguments.string("run")? {
        Some(name) => Some(name.to_string()),
        None => {
            let programs: Vec<&Variable> = sent
                .iter()
                .filter(|variable| PROGRAM_TYPES.contains(&variable.type_id))
                .collect();
            (programs.len() == 1).then(|| display_name(programs[0]))
        }
    };
    let calc = &mut workspace.session(arguments)?.calc;
    let started = Instant::now();
    let flash_before = calc.flash.data.clone();
    let monitor_before = calc.debug.monitor;
    let arm_before = calc.coprocessor.as_ref().map(|chip| chip.monitor);
    let variables_before = variables_of(calc);
    let mut errors = Vec::new();
    if !sent.is_empty()
        && let Err(error) = calc.send_variables_blocking(&sent, LINK_FRAMES)
    {
        errors.push(format!("sending failed: {error}"));
    }
    let variables_sent = variables_of(calc);
    if let Some(program) = &run
        && let Err(error) = calc.launch_program(program)
    {
        errors.push(format!("launching failed: {error}"));
    }
    for key in &keys {
        if let Err(error) = calc.press_key(key, 4, 4) {
            errors.push(format!("pressing {key} failed: {error}"));
            break;
        }
    }
    let budget = seconds * FRAMES_PER_SECOND;
    let mut stop = StopReason::Limit;
    let mut frames = 0;
    let mut returned = false;
    let mut timed_out = false;
    while frames < budget {
        if started.elapsed() > wall {
            timed_out = true;
            break;
        }
        stop = calc.run(RunLimit::frames(SETTLE_FRAMES));
        frames += SETTLE_FRAMES;
        if stop != StopReason::Limit {
            break;
        }
        if calc.cpu.halted && calc.program_running().is_none() {
            returned = true;
            break;
        }
    }
    let state = if returned {
        "returned"
    } else if calc.cpu.halted {
        "waiting"
    } else {
        "busy"
    };
    let variables_after = variables_of(calc);
    let mut deleted = Vec::new();
    let mut modified = Vec::new();
    for (name, (archived, bytes)) in &variables_sent {
        match variables_after.get(name) {
            None => deleted.push(name.clone()),
            Some((now_archived, now)) if now != bytes || now_archived != archived => {
                modified.push(name.clone())
            }
            Some(_) => {}
        }
    }
    let created: Vec<&String> = variables_after
        .keys()
        .filter(|name| !variables_sent.contains_key(*name))
        .collect();
    let preexisting_deleted: Vec<&String> = variables_before
        .keys()
        .filter(|name| !variables_after.contains_key(*name))
        .collect();
    let screen = calc.screen();
    let report = json!({
        "program": run,
        "state": state,
        "emulated_seconds": frames as f64 / FRAMES_PER_SECOND as f64,
        "wall_seconds": started.elapsed().as_secs_f64(),
        "timed_out": timed_out,
        "stop": describe_stop(stop),
        "errors": errors,
        "monitor": monitor_json(monitor_before, calc.debug.monitor),
        "coprocessor": arm_json(arm_before, calc),
        "flash_changes": flash_changes(&flash_before, &calc.flash.data),
        "variables": {
            "created": created,
            "modified": modified,
            "deleted": deleted,
            "deleted_existing": preexisting_deleted,
        },
        "console": String::from_utf8_lossy(&calc.debug.take_console().output),
    });
    Ok(Output {
        value: report,
        image: Some(png::encode(&screen, LCD_WIDTH, LCD_HEIGHT)),
    })
}

pub static SPECS: [Spec; 1] = [Spec {
    name: "sandbox",
    description: "Send files, run a program and report what it did: resets, NMIs, traps, flash unlocks and writes by region, protected ports, boot calls, use of the ARM coprocessor, created, modified and deleted variables, whether it returned, plus a final screenshot.",
    parameters: &[
        parameter("files", Kind::Strings, false, ".8x* files to send first"),
        parameter(
            "run",
            Kind::String,
            false,
            "program to run, default the only program sent",
        ),
        parameter(
            "keys",
            Kind::Strings,
            false,
            "keys to press after launching",
        ),
        parameter(
            "seconds",
            Kind::Integer,
            false,
            "emulated time budget, default 20, at most 600",
        ),
        parameter(
            "wall_seconds",
            Kind::Integer,
            false,
            "host time budget, default 60",
        ),
        parameter(
            "session",
            Kind::String,
            false,
            "session name, default \"main\"",
        ),
    ],
    handler: sandbox,
}];
