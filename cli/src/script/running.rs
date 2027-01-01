use cebox_core::{
    Calc,
    automation::{DEFAULT_GAP_FRAMES, DEFAULT_HOLD_FRAMES},
    coprocessor::ArmStop,
    debug::{RunLimit, StopReason},
    find_key,
};
use mlua::{Lua, Table};

use crate::script::{
    calculator::{Calculator, FRAMES_PER_SECOND, failure},
    debugging,
    environment::environment,
};

const MILLISECONDS_PER_SECOND: u64 = 1000;
const MAX_RUN_FRAMES: u64 = 60 * 60 * 30;
const MAX_RUN_CYCLES: u64 = 48_000_000 * 60 * 30;
const FRAMES_PER_CHECK: u64 = 30;
const CYCLES_PER_CHECK: u64 = 24_000_000;
const STABLE_FRAMES: u64 = 12;
const DEFAULT_STABLE_LIMIT: u64 = 60 * FRAMES_PER_SECOND;

fn arm_stop(table: &Table, stop: ArmStop) -> mlua::Result<&'static str> {
    Ok(match stop {
        ArmStop::Breakpoint { id, address } => {
            table.set("id", id)?;
            table.set("address", address)?;
            "arm_breakpoint"
        }
        ArmStop::Watchpoint {
            id,
            address,
            access,
            value,
        } => {
            table.set("id", id)?;
            table.set("address", address)?;
            table.set("access", format!("{access:?}").to_lowercase())?;
            table.set("value", value)?;
            "arm_watchpoint"
        }
        ArmStop::Step => "arm_step",
        ArmStop::Fault => "arm_fault",
        ArmStop::Reset(cause) => {
            table.set("cause", cause.name())?;
            "arm_reset"
        }
    })
}

pub fn stop_table(lua: &Lua, calc: &Calc, reason: StopReason) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let name = match reason {
        StopReason::Limit => "limit",
        StopReason::Step => "step",
        StopReason::Breakpoint { id, address } => {
            table.set("id", id)?;
            table.set("address", address)?;
            "breakpoint"
        }
        StopReason::Watchpoint {
            id,
            address,
            access,
            value,
        } => {
            table.set("id", id)?;
            table.set("address", address)?;
            table.set("access", format!("{access:?}").to_lowercase())?;
            table.set("value", value)?;
            "watchpoint"
        }
        StopReason::Port {
            port,
            access,
            value,
        } => {
            table.set("port", port)?;
            table.set("access", format!("{access:?}").to_lowercase())?;
            table.set("value", value)?;
            "port"
        }
        StopReason::Condition => "condition",
        StopReason::BasicBreakpoint { line } => {
            table.set("line", line + 1)?;
            "basic_breakpoint"
        }
        StopReason::Reset => "reset",
        StopReason::NonMaskableInterrupt => "nmi",
        StopReason::Software(command) => {
            table.set("command", format!("{command:?}").to_lowercase())?;
            "software"
        }
        StopReason::Interrupted => "interrupted",
        StopReason::Arm(stop) => arm_stop(&table, stop)?,
    };
    table.set("reason", name)?;
    table.set("pc", calc.cpu.pc)?;
    table.set("frames", calc.frames)?;
    table.set("cycles", calc.schedule.total_cycles())?;
    Ok(table)
}

fn run_checked(
    lua: &Lua,
    calc: &mut Calc,
    frames: Option<u64>,
    cycles: Option<u64>,
) -> mlua::Result<StopReason> {
    let mut frames_left = frames;
    let mut cycles_left = cycles;
    loop {
        let frame_chunk = frames_left.map(|left| left.min(FRAMES_PER_CHECK));
        let cycle_chunk = cycles_left.map(|left| left.min(CYCLES_PER_CHECK));
        let start_frames = calc.frames;
        let start_cycles = calc.elapsed_cycles();
        let reason = calc.run(RunLimit {
            cycles: cycle_chunk,
            instructions: None,
            frames: frame_chunk,
        });
        frames_left = frames_left.map(|left| left.saturating_sub(calc.frames - start_frames));
        cycles_left = cycles_left
            .map(|left| left.saturating_sub(calc.elapsed_cycles().wrapping_sub(start_cycles)));
        if reason != StopReason::Limit || frames_left == Some(0) || cycles_left == Some(0) {
            return Ok(reason);
        }
        environment(lua)?.check_deadline()?;
    }
}

fn run_until_stable(
    lua: &Lua,
    calc: &mut Calc,
    stable_frames: u64,
    max_frames: u64,
) -> mlua::Result<(StopReason, bool)> {
    let mut previous = calc.screen_hash();
    let mut unchanged = 0;
    for frame in 0..max_frames {
        let reason = calc.run(RunLimit::frames(1));
        if reason != StopReason::Limit {
            return Ok((reason, false));
        }
        let hash = calc.screen_hash();
        if hash == previous {
            unchanged += 1;
            if unchanged >= stable_frames {
                return Ok((reason, true));
            }
        } else {
            unchanged = 0;
            previous = hash;
        }
        if frame % FRAMES_PER_CHECK == 0 {
            environment(lua)?.check_deadline()?;
        }
    }
    Ok((StopReason::Limit, false))
}

pub fn run(lua: &Lua, calculator: &mut Calculator, options: Option<Table>) -> mlua::Result<Table> {
    let get = |name: &str| -> mlua::Result<Option<u64>> {
        options
            .as_ref()
            .map(|table| table.get::<Option<u64>>(name))
            .transpose()
            .map(Option::flatten)
    };
    let milliseconds = get("ms")?;
    let frames = get("frames")?
        .or(milliseconds.map(|time| (time * FRAMES_PER_SECOND).div_ceil(MILLISECONDS_PER_SECOND)));
    let cycles = get("cycles")?;
    let until_stable = options
        .as_ref()
        .map(|table| table.get::<Option<bool>>("until_stable"))
        .transpose()?
        .flatten()
        .unwrap_or(false);
    if frames.is_some_and(|frames| frames > MAX_RUN_FRAMES)
        || cycles.is_some_and(|cycles| cycles > MAX_RUN_CYCLES)
    {
        return Err(failure(format!(
            "run at most {MAX_RUN_FRAMES} frames or {MAX_RUN_CYCLES} cycles per call"
        )));
    }
    let until = options
        .as_ref()
        .map(|table| table.get::<Option<String>>("stop_when"))
        .transpose()?
        .flatten()
        .map(|text| debugging::parse(&text, &calculator.symbols))
        .transpose()?;
    let calc = &mut calculator.calc;
    if let Some(condition) = until {
        calc.debug.set_stop_condition(Some(condition));
        let reason = run_checked(
            lua,
            calc,
            Some(frames.unwrap_or(DEFAULT_STABLE_LIMIT)),
            cycles,
        );
        calc.debug.set_stop_condition(None);
        return stop_table(lua, calc, reason?);
    }
    if until_stable {
        let stable_frames = get("stable_frames")?.unwrap_or(STABLE_FRAMES);
        let (reason, stable) = run_until_stable(
            lua,
            calc,
            stable_frames,
            frames.unwrap_or(DEFAULT_STABLE_LIMIT),
        )?;
        let table = stop_table(lua, calc, reason)?;
        table.set("stable", stable)?;
        return Ok(table);
    }
    if frames.is_none() && cycles.is_none() {
        return Err(failure(
            "run needs frames=, ms=, cycles=, stop_when=\"expression\" or until_stable=true",
        ));
    }
    let reason = run_checked(lua, calc, frames, cycles)?;
    stop_table(lua, calc, reason)
}

pub fn press(lua: &Lua, calc: &mut Calc, names: &[String]) -> mlua::Result<()> {
    if let Some(unknown) = names.iter().find(|name| find_key(name).is_none()) {
        return Err(failure(format!(
            "{unknown} is not a calculator key, see docs/testing.md for the names"
        )));
    }
    for name in names {
        calc.press_key(name, DEFAULT_HOLD_FRAMES, DEFAULT_GAP_FRAMES)
            .map_err(failure)?;
        environment(lua)?.check_deadline()?;
    }
    calc.wait_for_idle().map_err(failure)?;
    Ok(())
}
