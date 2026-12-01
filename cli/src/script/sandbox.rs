use std::path::Path;

use mlua::{
    Function, HookTriggers, Lua, LuaOptions, MultiValue, StdLib, Table, Value, Variadic, VmState,
    chunk::ChunkMode,
};

use crate::script::environment::{Environment, environment, read_limited};

const MEMORY_LIMIT: usize = 512 * 1024 * 1024;
const HOOK_INSTRUCTIONS: u32 = 10_000;
const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
const KEPT_OS_FUNCTIONS: [&str; 4] = ["clock", "time", "date", "difftime"];

pub fn load_file(lua: &Lua, path: &Path, name: &str) -> mlua::Result<Function> {
    let source = read_limited(path, MAX_SOURCE_BYTES)?;
    lua.load(source)
        .set_name(format!("@{name}"))
        .set_mode(ChunkMode::Text)
        .into_function()
}

pub fn create(settings: Environment) -> mlua::Result<Lua> {
    let libraries = StdLib::COROUTINE
        | StdLib::TABLE
        | StdLib::STRING
        | StdLib::MATH
        | StdLib::UTF8
        | StdLib::OS
        | StdLib::IO;
    let lua = Lua::new_with(libraries, LuaOptions::default())?;
    lua.set_memory_limit(MEMORY_LIMIT)?;
    lua.set_app_data(settings);
    restrict(&lua)?;
    lua.set_global_hook(
        HookTriggers::new().every_nth_instruction(HOOK_INSTRUCTIONS),
        |lua, _debug| {
            environment(lua)?.check_deadline()?;
            Ok(VmState::Continue)
        },
    )?;
    Ok(lua)
}

fn restrict(lua: &Lua) -> mlua::Result<()> {
    let globals = lua.globals();
    let original_os: Table = globals.get("os")?;
    let os = lua.create_table()?;
    for name in KEPT_OS_FUNCTIONS {
        os.set(name, original_os.get::<Value>(name)?)?;
    }
    globals.set("os", os)?;

    let original_io: Table = globals.get("io")?;
    let original_open: Function = original_io.get("open")?;
    let io = lua.create_table()?;
    io.set(
        "open",
        lua.create_function(move |lua, (path, mode): (String, Option<String>)| {
            let resolved = environment(lua)?.resolve(&path)?;
            original_open.call::<MultiValue>((resolved.to_string_lossy().into_owned(), mode))
        })?,
    )?;
    io.set("write", lua.create_function(write_values)?)?;
    globals.set("io", io)?;

    let string: Table = globals.get("string")?;
    string.set("dump", Value::Nil)?;

    globals.set("print", lua.create_function(print)?)?;
    let original_load: Function = globals.get("load")?;
    globals.set(
        "load",
        lua.create_function(
            move |_, (chunk, name, _mode, env): (Value, Value, Value, Value)| {
                original_load.call::<MultiValue>((chunk, name, "t", env))
            },
        )?,
    )?;
    globals.set(
        "loadfile",
        lua.create_function(|lua, path: String| {
            let resolved = environment(lua)?.resolve(&path)?;
            load_file(lua, &resolved, &path)
        })?,
    )?;
    globals.set(
        "dofile",
        lua.create_function(|lua, path: String| {
            let resolved = environment(lua)?.resolve(&path)?;
            load_file(lua, &resolved, &path)?.call::<MultiValue>(())
        })?,
    )?;
    globals.set("require", lua.create_function(require)?)?;
    wrap_protected_call(lua, "pcall")?;
    wrap_protected_call(lua, "xpcall")?;
    Ok(())
}

fn wrap_protected_call(lua: &Lua, name: &str) -> mlua::Result<()> {
    let original: Function = lua.globals().get(name)?;
    let wrapped = lua.create_function(move |lua, arguments: MultiValue| {
        let results = original.call::<MultiValue>(arguments)?;
        environment(lua)?.check_deadline()?;
        Ok(results)
    })?;
    lua.globals().set(name, wrapped)
}

fn require(lua: &Lua, name: String) -> mlua::Result<Value> {
    let loaded: Table = match lua.named_registry_value::<Value>("cebox_loaded")? {
        Value::Table(table) => table,
        _ => {
            let table = lua.create_table()?;
            lua.set_named_registry_value("cebox_loaded", &table)?;
            table
        }
    };
    if let Value::Table(module) = loaded.get::<Value>(name.as_str())? {
        return Ok(Value::Table(module));
    }
    let valid = !name.is_empty()
        && name.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '.'
        });
    if !valid {
        return Err(mlua::Error::runtime(format!(
            "{name} is not a module name, use letters, digits, _ and ."
        )));
    }
    let relative = format!("{}.lua", name.replace('.', "/"));
    let resolved = environment(lua)?.resolve(&relative)?;
    let value: Value = load_file(lua, &resolved, &relative)?.call(())?;
    let module = match value {
        Value::Nil => Value::Boolean(true),
        other => other,
    };
    loaded.set(name.as_str(), &module)?;
    Ok(module)
}

fn print(lua: &Lua, values: Variadic<Value>) -> mlua::Result<()> {
    let mut line = Vec::with_capacity(values.len());
    for value in values.iter() {
        line.push(value.to_string()?);
    }
    environment(lua)?.write_output(&(line.join("\t") + "\n"));
    Ok(())
}

fn write_values(lua: &Lua, values: Variadic<Value>) -> mlua::Result<()> {
    let mut text = String::new();
    for value in values.iter() {
        match value {
            Value::String(string) => text.push_str(&string.to_string_lossy()),
            Value::Integer(_) | Value::Number(_) => text.push_str(&value.to_string()?),
            other => {
                return Err(mlua::Error::runtime(format!(
                    "io.write takes strings and numbers, not {}",
                    other.type_name()
                )));
            }
        }
    }
    environment(lua)?.write_output(&text);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf, time::Duration};

    use super::*;

    fn sandbox(folder: &Path) -> Lua {
        let environment = Environment::new(folder, &[], Duration::from_millis(300), None);
        environment.capture_output();
        create(environment).unwrap()
    }

    fn scratch(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("cebox-sandbox-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn dangerous_functions_are_gone() {
        let lua = sandbox(&scratch("gone"));
        let missing: bool = lua
            .load("return os.execute == nil and io.popen == nil and os.remove == nil and package == nil and debug == nil and string.dump == nil")
            .eval()
            .unwrap();
        assert!(missing);
    }

    #[test]
    fn files_outside_the_roots_are_refused() {
        let folder = scratch("roots");
        let lua = sandbox(&folder);
        let error = lua
            .load("return io.open('../../etc/passwd')")
            .exec()
            .unwrap_err();
        assert!(error.to_string().contains("outside the script folder"));
        let error = lua.load("return dofile('/etc/passwd')").exec().unwrap_err();
        assert!(error.to_string().contains("outside the script folder"));
        lua.load("local f = io.open('inside.txt', 'w') f:write('ok') f:close()")
            .exec()
            .unwrap();
        assert_eq!(fs::read_to_string(folder.join("inside.txt")).unwrap(), "ok");
    }

    #[test]
    fn binary_chunks_are_refused() {
        let lua = sandbox(&scratch("binary"));
        let loaded: Value = lua.load("return load('\\27Lua')").eval().unwrap();
        assert_eq!(loaded, Value::Nil);
    }

    #[test]
    fn runaway_loops_stop_even_inside_pcall_and_coroutines() {
        let lua = sandbox(&scratch("runaway"));
        let error = lua
            .load("while true do pcall(function() while true do end end) end")
            .exec()
            .unwrap_err();
        assert!(error.to_string().contains("timed out"));
        environment(&lua).unwrap().restart_clock();
        let error = lua
            .load("coroutine.wrap(function() while true do end end)()")
            .exec()
            .unwrap_err();
        assert!(error.to_string().contains("timed out"));
    }

    #[test]
    fn print_is_captured() {
        let lua = sandbox(&scratch("print"));
        lua.load("print('a', 1, nil) io.write('b')").exec().unwrap();
        assert_eq!(environment(&lua).unwrap().take_output(), "a\t1\tnil\nb");
    }
}
