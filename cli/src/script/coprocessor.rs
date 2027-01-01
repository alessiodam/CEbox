use cebox_core::{
    Calc,
    coprocessor::{Coprocessor, ImageError},
    debug::{AccessMask, Template},
};
use mlua::{Lua, Table, UserDataMethods, Value};

use crate::{
    commands::coprocessor::{MAX_FIRMWARE_BYTES, set_register, step, write_bytes},
    script::{
        calculator::{Calculator, failure},
        debugging,
        environment::{environment, read_limited},
        running::stop_table,
    },
};

const MAX_LENGTH: u32 = 0x4_0000;
const LOW_REGISTERS: usize = 13;
const NAMED_REGISTERS: [(&str, usize); 3] = [("sp", 13), ("lr", 14), ("pc", 15)];

fn absent() -> mlua::Error {
    failure(ImageError::NoCoprocessor)
}

fn chip(calc: &Calc) -> mlua::Result<&Coprocessor> {
    calc.coprocessor.as_deref().ok_or_else(absent)
}

fn chip_mut(calc: &mut Calc) -> mlua::Result<&mut Coprocessor> {
    calc.coprocessor.as_deref_mut().ok_or_else(absent)
}

fn status(lua: &Lua, chip: &Coprocessor) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("mode", chip.mode().name())?;
    table.set("firmware", chip.has_firmware())?;
    table.set("cycles", chip.cycles)?;
    table.set("instructions", chip.instructions)?;
    table.set("last_reset", chip.reset_cause.name())?;
    table.set("resets", chip.monitor.resets)?;
    table.set("watchdog_resets", chip.monitor.watchdog_resets)?;
    table.set("faults", chip.monitor.faults)?;
    table.set(
        "last_fault",
        chip.monitor
            .last_fault
            .map(|fault| format!("{} at {:08X}", fault.kind, fault.address)),
    )?;
    table.set("flash_writes", chip.monitor.flash_writes)?;
    table.set("spi_frames", chip.monitor.spi_frames)?;
    table.set("unmodelled_accesses", chip.monitor.unmodelled_accesses)?;
    Ok(table)
}

fn registers(lua: &Lua, chip: &Coprocessor) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for index in 0..LOW_REGISTERS {
        table.set(format!("r{index}"), chip.cpu.register(index))?;
    }
    for (name, index) in NAMED_REGISTERS {
        table.set(name, chip.cpu.register(index))?;
    }
    table.set("psr", chip.cpu.status())?;
    table.set("exception", chip.cpu.exception)?;
    Ok(table)
}

fn add_breakpoint(this: &mut Calculator, options: &Table) -> mlua::Result<u32> {
    let start: u32 = options.get("address")?;
    let end = options.get::<Option<u32>>("end_address")?.unwrap_or(start);
    let flag = |name: &str| -> mlua::Result<bool> {
        Ok(options.get::<Option<bool>>(name)?.unwrap_or(false))
    };
    let mut mask = AccessMask {
        read: flag("read")?,
        write: flag("write")?,
        execute: flag("execute")?,
    };
    if mask == AccessMask::default() {
        mask.execute = true;
    }
    let condition = options
        .get::<Option<String>>("condition")?
        .map(|text| debugging::parse(&text, &this.symbols))
        .transpose()?;
    let log = options
        .get::<Option<String>>("log")?
        .map(|text| {
            Template::parse(&text, &this.symbols)
                .map_err(|error| failure(format!("{text:?}: {error}")))
        })
        .transpose()?;
    let hit_target = options.get::<Option<u64>>("hit_target")?.unwrap_or(0);
    let debug = &mut chip_mut(&mut this.calc)?.debug;
    let start = if mask.execute { start & !1 } else { start };
    let id = debug.add_breakpoint(start, end, mask);
    if let Some(point) = debug.breakpoint_mut(id) {
        point.condition = condition;
        point.log = log;
        point.hit_target = hit_target;
    }
    Ok(id)
}

pub fn add_methods<M: UserDataMethods<Calculator>>(methods: &mut M) {
    methods.add_method("has_arm", |_, this, ()| Ok(this.calc.coprocessor.is_some()));
    methods.add_method("arm_status", |lua, this, ()| status(lua, chip(&this.calc)?));
    methods.add_method("arm_registers", |lua, this, ()| {
        registers(lua, chip(&this.calc)?)
    });
    methods.add_method_mut(
        "arm_set_register",
        |_, this, (name, value): (String, u32)| {
            if set_register(chip_mut(&mut this.calc)?, &name, value) {
                Ok(())
            } else {
                Err(failure(format!("{name} is not an arm register")))
            }
        },
    );
    methods.add_method("arm_memory", |lua, this, (start, length): (u32, u32)| {
        if length > MAX_LENGTH {
            return Err(failure(format!(
                "{length} is not a length up to {MAX_LENGTH}"
            )));
        }
        let chip = chip(&this.calc)?;
        let bytes: Vec<u8> = (0..length)
            .map(|offset| {
                let address = start.wrapping_add(offset);
                chip.peek(address)
                    .ok_or_else(|| failure(format!("the arm has no memory at {address:08X}")))
            })
            .collect::<mlua::Result<_>>()?;
        lua.create_string(bytes)
    });
    methods.add_method_mut(
        "arm_poke",
        |_, this, (start, bytes): (u32, mlua::LuaString)| {
            write_bytes(chip_mut(&mut this.calc)?, start, &bytes.as_bytes()).map_err(failure)
        },
    );
    methods.add_method_mut("arm_load_firmware", |lua, this, path: String| {
        let resolved = environment(lua)?.resolve(&path)?;
        let image = read_limited(&resolved, MAX_FIRMWARE_BYTES)?;
        this.calc
            .load_arm_firmware(&image)
            .map_err(|error| failure(format!("{path}: {error}")))
    });
    methods.add_method_mut("arm_reset", |_, this, ()| {
        if this.calc.reset_arm() {
            Ok(())
        } else {
            Err(absent())
        }
    });
    methods.add_method_mut("arm_breakpoint", |_, this, options: Table| {
        add_breakpoint(this, &options)
    });
    methods.add_method_mut("arm_remove_breakpoint", |_, this, id: u32| {
        Ok(chip_mut(&mut this.calc)?.debug.remove_breakpoint(id))
    });
    methods.add_method_mut("arm_stop_on", |_, this, options: Table| {
        let debug = &mut chip_mut(&mut this.calc)?.debug;
        for (name, slot) in [
            ("fault", &mut debug.stop_on_fault),
            ("reset", &mut debug.stop_on_reset),
        ] {
            if let Value::Boolean(wanted) = options.get(name)? {
                *slot = wanted;
            }
        }
        Ok(())
    });
    methods.add_method_mut(
        "arm_step",
        |lua, this, (mode, count): (Option<String>, Option<u64>)| {
            chip(&this.calc)?;
            let mode = mode.as_deref().unwrap_or("into");
            let reason = step(&mut this.calc, mode, count.unwrap_or(1))
                .ok_or_else(|| failure(format!("{mode} is not into, over or out")))?;
            stop_table(lua, &this.calc, reason)
        },
    );
}
