pub mod calculator;
mod coprocessor;
mod debugging;
pub mod environment;
pub mod image;
mod inflate;
pub mod inspect;
mod running;
pub mod sandbox;
mod typing;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use cebox_core::Calc;
use mlua::Lua;

use crate::{
    script::environment::Environment,
    testing::config::{self, Options},
};

pub const DEFAULT_TIMEOUT_SECONDS: u64 = 60;

pub fn folder_of(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

pub fn prepare(
    file: &Path,
    artifacts: Option<&Path>,
    timeout: Duration,
    rom: Option<PathBuf>,
) -> mlua::Result<Lua> {
    let extra: Vec<PathBuf> = artifacts.map(Path::to_path_buf).into_iter().collect();
    let environment = Environment::new(&folder_of(file), &extra, timeout, rom);
    let lua = sandbox::create(environment)?;
    let module = calculator::module(&lua)?;
    if let Some(artifacts) = artifacts {
        module.set(
            "artifacts",
            environment::normalize(artifacts)
                .to_string_lossy()
                .into_owned(),
        )?;
    }
    lua.globals().set("cebox", module)?;
    Ok(lua)
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let options = config::parse_options(arguments, false)?;
    let [file] = options.paths.as_slice() else {
        return Err(
            "usage: cebox script FILE.lua [--rom ROM] [--artifacts DIR] [--timeout SECONDS]"
                .to_string(),
        );
    };
    run_file(file, &options)
}

pub struct ScriptRun {
    pub calc: Calc,
    pub output: String,
    pub result: Result<(), String>,
}

pub fn run_on(calc: Calc, file: &Path, timeout: Duration) -> ScriptRun {
    let fallback = calc.clone();
    let attempt = || -> mlua::Result<(Calc, String, Result<(), String>)> {
        let lua = prepare(file, None, timeout, None)?;
        environment::environment(&lua)?.capture_output();
        let userdata = lua.create_userdata(calculator::Calculator::new(&lua, calc)?)?;
        lua.globals().set("calc", userdata.clone())?;
        let name = file.to_string_lossy();
        let result = sandbox::load_file(&lua, file, &name)
            .and_then(|chunk| chunk.call::<()>(()))
            .map_err(|error| error.to_string());
        let calc = userdata.borrow::<calculator::Calculator>()?.calc.clone();
        let output = environment::environment(&lua)?.take_output();
        Ok((calc, output, result))
    };
    match attempt() {
        Ok((calc, output, result)) => ScriptRun {
            calc,
            output,
            result,
        },
        Err(error) => ScriptRun {
            calc: fallback,
            output: String::new(),
            result: Err(error.to_string()),
        },
    }
}

fn run_file(file: &Path, options: &Options) -> Result<(), String> {
    if let Some(artifacts) = &options.artifacts {
        std::fs::create_dir_all(artifacts)
            .map_err(|error| format!("failed to create {}: {error}", artifacts.display()))?;
    }
    let rom = config::resolve_rom(options.rom.as_deref(), &folder_of(file));
    let lua = prepare(file, options.artifacts.as_deref(), options.timeout, rom)
        .map_err(|error| error.to_string())?;
    let name = file.to_string_lossy();
    let chunk = sandbox::load_file(&lua, file, &name).map_err(|error| error.to_string())?;
    chunk.call::<()>(()).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_run_on_a_given_calculator_and_hand_it_back() {
        let folder = std::env::temp_dir().join(format!("cebox-run-on-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("poke.lua");
        std::fs::write(
            &file,
            "calc:poke(0xD00000, \"\\42\")\nprint(\"poked\", calc:registers().pc)\n",
        )
        .unwrap();
        let calc = Calc::new(&[0xFF; 0x100]).unwrap();
        let run = run_on(calc, &file, Duration::from_secs(5));
        assert_eq!(run.result, Ok(()));
        assert_eq!(run.calc.peek(0xD0_0000), 42);
        assert_eq!(run.output, "poked\t0\n");
        std::fs::write(&file, "error(\"boom\")").unwrap();
        let failed = run_on(run.calc, &file, Duration::from_secs(5));
        assert!(failed.result.unwrap_err().contains("boom"));
        assert_eq!(failed.calc.peek(0xD0_0000), 42);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
