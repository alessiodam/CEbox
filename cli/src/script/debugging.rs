use cebox_core::{
    debug::{AccessMask, Expression, LogEntry, Template},
    disassembler::{Symbols, parse_include},
};
use mlua::{Lua, Table, UserDataMethods, Value};

use crate::script::{
    calculator::{Calculator, failure},
    environment::{environment, read_limited},
};

const ADDRESS_LIMIT: u32 = 0xFF_FFFF;
const MAX_SYMBOL_FILE_BYTES: u64 = 16 << 20;

pub fn address(value: &Value, symbols: &Symbols) -> mlua::Result<u32> {
    let found = match value {
        Value::Integer(number) => u32::try_from(*number).ok(),
        Value::Number(number) if number.fract() == 0.0 && *number >= 0.0 => Some(*number as u32),
        Value::String(text) => {
            let text = text.to_str()?;
            symbols.address(&text).or_else(|| {
                let digits = text.trim_start_matches('$').trim_start_matches("0x");
                u32::from_str_radix(digits, 16).ok()
            })
        }
        _ => None,
    };
    found
        .filter(|address| *address <= ADDRESS_LIMIT)
        .ok_or_else(|| failure(format!("{value:?} is not a 24 bit address or known symbol")))
}

pub fn parse(text: &str, symbols: &Symbols) -> mlua::Result<Expression> {
    Expression::parse(text, symbols).map_err(|error| failure(format!("{text:?}: {error}")))
}

fn log_table(lua: &Lua, entries: &[LogEntry]) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    for entry in entries {
        let item = lua.create_table()?;
        item.set("breakpoint", entry.breakpoint)?;
        item.set("arm", entry.arm)?;
        item.set("pc", entry.pc)?;
        item.set("cycles", entry.cycles)?;
        item.set("text", entry.text.as_str())?;
        list.push(item)?;
    }
    Ok(list)
}

fn add_breakpoint(this: &mut Calculator, options: &Table) -> mlua::Result<u32> {
    let start = address(&options.get("address")?, &this.symbols)?;
    let end = match options.get::<Value>("end_address")? {
        Value::Nil => start,
        value => address(&value, &this.symbols)?,
    };
    let mut mask = AccessMask {
        read: options.get::<Option<bool>>("read")?.unwrap_or(false),
        write: options.get::<Option<bool>>("write")?.unwrap_or(false),
        execute: options.get::<Option<bool>>("execute")?.unwrap_or(false),
    };
    if mask == AccessMask::default() {
        mask.execute = true;
    }
    let condition = options
        .get::<Option<String>>("condition")?
        .map(|text| parse(&text, &this.symbols))
        .transpose()?;
    let log = options
        .get::<Option<String>>("log")?
        .map(|text| {
            Template::parse(&text, &this.symbols)
                .map_err(|error| failure(format!("{text:?}: {error}")))
        })
        .transpose()?;
    let hit_target = options.get::<Option<u64>>("hit_target")?.unwrap_or(0);
    let debug = &mut this.calc.debug;
    let id = debug.add_breakpoint(start, end, mask);
    debug.set_condition(id, condition);
    debug.set_log(id, log);
    debug.set_hit_target(id, hit_target);
    Ok(id)
}

pub fn add_methods<M: UserDataMethods<Calculator>>(methods: &mut M) {
    methods.add_method_mut("breakpoint", |_, this, options: Table| {
        add_breakpoint(this, &options)
    });
    methods.add_method("screen_text", |lua, this, ()| {
        let list = lua.create_table()?;
        for line in this.calc.screen_text().lines {
            list.push(line.text)?;
        }
        Ok(list)
    });
    methods.add_method("evaluate", |_, this, text: String| {
        let expression = parse(&text, &this.symbols)?;
        Ok(this.calc.evaluate(&expression))
    });
    methods.add_method_mut("log", |lua, this, keep: Option<bool>| {
        if keep.unwrap_or(false) {
            let entries: Vec<LogEntry> = this.calc.debug.log().iter().cloned().collect();
            log_table(lua, &entries)
        } else {
            log_table(lua, &this.calc.debug.take_log())
        }
    });
    methods.add_method_mut("load_symbols", |lua, this, path: String| {
        let path = environment(lua)?.resolve(&path)?;
        let bytes = read_limited(&path, MAX_SYMBOL_FILE_BYTES).map_err(failure)?;
        let symbols = parse_include(&String::from_utf8_lossy(&bytes));
        let count = symbols.len();
        this.symbols.extend(symbols);
        Ok(count)
    });
}
