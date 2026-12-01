use cebox_core::{
    Calc,
    debug::RunLimit,
    flashfile,
    os::format_float,
    tifile::{self, TYPE_REAL, TYPE_REAL_FRACTION, Variable, display_name, type_name},
};
use mlua::{Lua, Table, UserDataMethods};

use crate::{
    commands::system::program_variable,
    script::{
        calculator::{Calculator, failure},
        environment::{environment, read_limited},
        running::stop_table,
    },
};

const ADDRESS_LIMIT: u32 = 0xFF_FFFF;
const ADDRESS_SPACE: usize = 0x100_0000;
const MAX_VARIABLE_FILE_BYTES: u64 = 0x40_0000;
const LINK_FRAMES: u64 = 1200;
const FLASH_LINK_FRAMES: u64 = 60 * 600;
const STEP_LIMIT_CYCLES: u64 = 48_000_000 * 60;
const NAME_LENGTH: usize = 8;
const FLOAT_BYTES: usize = 9;
const ANS_NAME: u8 = 0x72;
const INDEX_HL: usize = 0;
const INDEX_IX: usize = 2;
const INDEX_IY: usize = 3;
const FLAG_SIGN: u8 = 0x80;
const FLAG_ZERO: u8 = 0x40;
const FLAG_HALF_CARRY: u8 = 0x10;
const FLAG_PARITY: u8 = 0x04;
const FLAG_SUBTRACT: u8 = 0x02;
const FLAG_CARRY: u8 = 0x01;

pub struct VariableEntry {
    pub name: String,
    pub kind: &'static str,
    pub archived: bool,
    pub address: u32,
    pub value: Option<String>,
    pub size: Option<u32>,
}

pub fn variable_entries(calc: &Calc) -> Vec<VariableEntry> {
    calc.vat()
        .iter()
        .map(|entry| {
            let mut name = [0u8; NAME_LENGTH];
            for (slot, byte) in name.iter_mut().zip(&entry.name) {
                *slot = *byte;
            }
            let real = matches!(entry.type_id, TYPE_REAL | TYPE_REAL_FRACTION);
            let variable = Variable {
                type_id: entry.type_id,
                name,
                version: entry.version,
                archived: entry.archived,
                data: Vec::new(),
            };
            let display = if real && entry.name.first() == Some(&ANS_NAME) {
                "Ans".to_string()
            } else {
                display_name(&variable)
            };
            let address = calc.variable_data_address(entry);
            let (value, size) = if real {
                (format_float(&calc.peek_range(address, FLOAT_BYTES)), None)
            } else {
                (
                    None,
                    Some(
                        u32::from(calc.peek(address))
                            | u32::from(calc.peek(address.wrapping_add(1))) << 8,
                    ),
                )
            };
            VariableEntry {
                name: display,
                kind: type_name(entry.type_id),
                archived: entry.archived,
                address,
                value,
                size,
            }
        })
        .collect()
}

fn address(value: i64) -> mlua::Result<u32> {
    u32::try_from(value)
        .ok()
        .filter(|address| *address <= ADDRESS_LIMIT)
        .ok_or_else(|| failure(format!("{value} is not a 24 bit address")))
}

fn registers(lua: &Lua, calc: &Calc) -> mlua::Result<Table> {
    let cpu = &calc.cpu;
    let table = lua.create_table()?;
    let values: [(&str, i64); 19] = [
        ("a", i64::from(cpu.a)),
        ("f", i64::from(cpu.f)),
        ("af", i64::from(cpu.af())),
        ("bc", i64::from(cpu.bc)),
        ("de", i64::from(cpu.de)),
        ("hl", i64::from(cpu.hl())),
        ("ix", i64::from(cpu.ix())),
        ("iy", i64::from(cpu.iy())),
        (
            "sp",
            i64::from(if cpu.adl { cpu.spl } else { u32::from(cpu.sps) }),
        ),
        ("spl", i64::from(cpu.spl)),
        ("sps", i64::from(cpu.sps)),
        ("pc", i64::from(cpu.pc)),
        ("i", i64::from(cpu.i)),
        ("r", i64::from(cpu.r)),
        ("mbase", i64::from(cpu.mbase)),
        ("af_alternate", i64::from(cpu.alternate_af)),
        ("bc_alternate", i64::from(cpu.alternate_bc)),
        ("de_alternate", i64::from(cpu.alternate_de)),
        ("hl_alternate", i64::from(cpu.alternate_hl())),
    ];
    for (name, value) in values {
        table.set(name, value)?;
    }
    table.set("adl", cpu.adl)?;
    table.set("madl", cpu.madl)?;
    table.set("halted", cpu.halted)?;
    table.set("ief1", calc.schedule.ief1)?;
    let flags = lua.create_table()?;
    for (name, mask) in [
        ("s", FLAG_SIGN),
        ("z", FLAG_ZERO),
        ("h", FLAG_HALF_CARRY),
        ("pv", FLAG_PARITY),
        ("n", FLAG_SUBTRACT),
        ("c", FLAG_CARRY),
    ] {
        flags.set(name, cpu.f & mask != 0)?;
    }
    table.set("flags", flags)?;
    Ok(table)
}

fn set_register(calc: &mut Calc, name: &str, value: i64) -> mlua::Result<()> {
    let value =
        u32::try_from(value).map_err(|_| failure(format!("{value} is not a register value")))?;
    let long = value & ADDRESS_LIMIT;
    let cpu = &mut calc.cpu;
    match name.to_ascii_lowercase().as_str() {
        "a" => cpu.a = value as u8,
        "f" => cpu.f = value as u8,
        "af" => {
            cpu.a = (value >> 8) as u8;
            cpu.f = value as u8;
        }
        "bc" => cpu.bc = long,
        "de" => cpu.de = long,
        "hl" => cpu.index[INDEX_HL] = long,
        "ix" => cpu.index[INDEX_IX] = long,
        "iy" => cpu.index[INDEX_IY] = long,
        "spl" | "sp" => cpu.spl = long,
        "sps" => cpu.sps = value as u16,
        "mbase" => cpu.mbase = value as u8,
        "pc" => {
            let adl = cpu.adl;
            calc.jump(long, adl);
        }
        other => {
            return Err(failure(format!(
                "{other} is not a register set_register can change"
            )));
        }
    }
    Ok(())
}

fn variables(lua: &Lua, calc: &Calc) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    for entry in variable_entries(calc) {
        let item = lua.create_table()?;
        item.set("name", entry.name)?;
        item.set("type", entry.kind)?;
        item.set("archived", entry.archived)?;
        item.set("address", entry.address)?;
        if let Some(value) = &entry.value {
            item.set("text", value.as_str())?;
            item.set("value", value.parse::<f64>().ok())?;
        }
        item.set("size", entry.size)?;
        list.push(item)?;
    }
    Ok(list)
}

fn send(calc: &mut Calc, variables: &[Variable]) -> mlua::Result<()> {
    let budget = LINK_FRAMES.saturating_mul(variables.len().max(1) as u64);
    calc.send_variables_blocking(variables, budget)
        .map_err(|error| failure(format!("sending failed: {error}")))
}

pub fn add_methods<M: UserDataMethods<Calculator>>(methods: &mut M) {
    methods.add_method("memory", |lua, this, (start, length): (i64, i64)| {
        let start = address(start)?;
        let length = usize::try_from(length)
            .ok()
            .filter(|length| *length <= ADDRESS_SPACE)
            .ok_or_else(|| failure(format!("{length} is not a length up to {ADDRESS_SPACE}")))?;
        lua.create_string(this.calc.peek_range(start, length))
    });
    methods.add_method_mut("poke", |_, this, (start, bytes): (i64, mlua::LuaString)| {
        let start = address(start)?;
        for (offset, byte) in bytes.as_bytes().iter().enumerate() {
            this.calc
                .poke(start.wrapping_add(offset as u32) & ADDRESS_LIMIT, *byte);
        }
        Ok(())
    });
    methods.add_method("registers", |lua, this, ()| registers(lua, &this.calc));
    methods.add_method_mut("set_register", |_, this, (name, value): (String, i64)| {
        set_register(&mut this.calc, &name, value)
    });
    methods.add_method("variables", |lua, this, ()| variables(lua, &this.calc));
    methods.add_method_mut("remove_breakpoint", |_, this, id: u32| {
        Ok(this.calc.debug.remove_breakpoint(id))
    });
    methods.add_method_mut(
        "basic_breakpoint",
        |_, this, (program, line, enabled): (String, usize, Option<bool>)| {
            let line = line
                .checked_sub(1)
                .ok_or_else(|| failure("TI-BASIC lines start at 1".to_string()))?;
            this.calc.debug.set_basic_breakpoint(
                &program.to_ascii_uppercase(),
                line,
                enabled.unwrap_or(true),
            );
            Ok(())
        },
    );
    methods.add_method_mut("step", |lua, this, mode: Option<String>| {
        let limit = RunLimit::cycles(STEP_LIMIT_CYCLES);
        let reason = match mode.as_deref().unwrap_or("into") {
            "into" => this.calc.step_instruction(),
            "over" => this.calc.step_over(limit),
            "out" => this.calc.step_out(limit),
            other => return Err(failure(format!("{other} is not into, over or out"))),
        };
        stop_table(lua, &this.calc, reason)
    });
    methods.add_method("console", |_, this, ()| {
        let console = &this.calc.debug.console;
        Ok((
            String::from_utf8_lossy(&console.output).into_owned(),
            String::from_utf8_lossy(&console.errors).into_owned(),
        ))
    });
    methods.add_method_mut("send", |lua, this, path: String| {
        let resolved = environment(lua)?.resolve(&path)?;
        let bytes = read_limited(&resolved, MAX_VARIABLE_FILE_BYTES)?;
        if flashfile::is_flash_file(&bytes) {
            let flash =
                flashfile::parse(&bytes).map_err(|error| failure(format!("{path}: {error}")))?;
            return this
                .calc
                .send_flash_file_blocking(&flash, FLASH_LINK_FRAMES)
                .map_err(|error| failure(format!("sending {path} failed: {error}")));
        }
        let variables =
            tifile::parse(&bytes).map_err(|error| failure(format!("{path}: {error}")))?;
        send(&mut this.calc, &variables)
    });
    methods.add_method_mut(
        "send_program",
        |_, this, (name, source): (String, String)| {
            let variable = program_variable(&name, &source, false).map_err(failure)?;
            send(&mut this.calc, &[variable])
        },
    );
    methods.add_method_mut("launch", |_, this, name: String| {
        this.calc.launch_program(&name).map_err(failure)
    });
}
