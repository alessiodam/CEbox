use std::{fs, path::Path};

use cebox_core::{KEYS, LCD_HEIGHT, LCD_WIDTH, png};

pub const LOG_LIMIT: usize = 2000;
pub const RECORDING_LIMIT: usize = 100_000;
const MAX_RUN_CYCLES: u64 = 48_000_000 * 60 * 30;
const LUA_EXTENSION: &str = ".lua";
const TEST_SUFFIX: &str = ".test";
const STATE_EXTENSION: &str = "cebox";
const SCREEN_EXTENSION: &str = "png";
const END_SCREEN_SUFFIX: &str = "-end";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Input {
    Key(&'static str, bool),
    Reset,
}

#[derive(Clone, Copy, Debug)]
pub struct InputEvent {
    pub cycles: u64,
    pub frames: u64,
    pub input: Input,
}

pub struct KeyRecording {
    pub state: Vec<u8>,
    pub start_cycles: u64,
    pub start_frames: u64,
    pub events: Vec<InputEvent>,
}

pub struct KeySession {
    pub state: Vec<u8>,
    pub start_cycles: u64,
    pub end_cycles: u64,
    pub frames: u64,
    pub events: Vec<InputEvent>,
    pub screen: Vec<u32>,
}

pub fn key_name(row: usize, column: usize) -> Option<&'static str> {
    KEYS.iter()
        .find(|key| key.row == row && key.column == column)
        .map(|key| key.name)
}

fn push_run(source: &mut String, mut cycles: u64, indent: &str) {
    while cycles > 0 {
        let chunk = cycles.min(MAX_RUN_CYCLES);
        source.push_str(&format!("{indent}calc:run{{cycles = {chunk}}}\n"));
        cycles -= chunk;
    }
}

fn steps(session: &KeySession, indent: &str) -> String {
    let mut source = String::new();
    let mut now = session.start_cycles;
    for event in &session.events {
        push_run(&mut source, event.cycles.saturating_sub(now), indent);
        now = now.max(event.cycles);
        match event.input {
            Input::Key(name, pressed) => {
                source.push_str(&format!("{indent}calc:key({name:?}, {pressed})\n"))
            }
            Input::Reset => source.push_str(&format!("{indent}calc:reset()\n")),
        }
    }
    push_run(&mut source, session.end_cycles.saturating_sub(now), indent);
    source
}

pub fn test_source(session: &KeySession, name: &str) -> String {
    format!(
        "test({name:?}, function()\n  local calc = cebox.open{{state = {:?}}}\n{}  expect_screen(calc):to_match({:?})\nend)\n",
        format!("{name}.{STATE_EXTENSION}"),
        steps(session, "  "),
        format!("{name}.{SCREEN_EXTENSION}"),
    )
}

pub fn script_source(session: &KeySession, name: &str) -> String {
    format!(
        "local calc = cebox.open{{state = {:?}}}\n{}calc:screenshot({:?})\nprint(\"screen \" .. calc:screen_hash())\n",
        format!("{name}.{STATE_EXTENSION}"),
        steps(session, ""),
        format!("{name}{END_SCREEN_SUFFIX}.{SCREEN_EXTENSION}"),
    )
}

pub fn save(session: &KeySession, path: &Path, as_test: bool) -> Result<String, String> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} is not a usable file name", path.display()))?;
    let stem = file_name.strip_suffix(LUA_EXTENSION).unwrap_or(file_name);
    let stem = stem.strip_suffix(TEST_SUFFIX).unwrap_or(stem);
    if stem.is_empty() {
        return Err(format!(
            "{} needs a name before the extension",
            path.display()
        ));
    }
    let folder = path.parent().unwrap_or(Path::new("."));
    let (lua_name, source) = if as_test {
        (
            format!("{stem}{TEST_SUFFIX}{LUA_EXTENSION}"),
            test_source(session, stem),
        )
    } else {
        (
            format!("{stem}{LUA_EXTENSION}"),
            script_source(session, stem),
        )
    };
    let write = |name: String, bytes: &[u8]| {
        let target = folder.join(name);
        fs::write(&target, bytes)
            .map_err(|error| format!("could not write {}: {error}", target.display()))
    };
    write(format!("{stem}.{STATE_EXTENSION}"), &session.state)?;
    if as_test {
        write(
            format!("{stem}.{SCREEN_EXTENSION}"),
            &png::encode(&session.screen, LCD_WIDTH, LCD_HEIGHT),
        )?;
    }
    write(lua_name.clone(), source.as_bytes())?;
    Ok(format!("Saved {}", folder.join(lua_name).display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> KeySession {
        let event = |cycles, input| InputEvent {
            cycles,
            frames: 0,
            input,
        };
        KeySession {
            state: Vec::new(),
            start_cycles: 1000,
            end_cycles: 5000,
            frames: 0,
            events: vec![
                event(1500, Input::Key("2", true)),
                event(1500, Input::Key("add", true)),
                event(3000, Input::Key("2", false)),
                event(4000, Input::Reset),
            ],
            screen: Vec::new(),
        }
    }

    #[test]
    fn test_source_replays_keys_with_cycle_gaps() {
        let source = test_source(&session(), "home");
        assert_eq!(
            source,
            "test(\"home\", function()\n  local calc = cebox.open{state = \"home.cebox\"}\n  calc:run{cycles = 500}\n  calc:key(\"2\", true)\n  calc:key(\"add\", true)\n  calc:run{cycles = 1500}\n  calc:key(\"2\", false)\n  calc:run{cycles = 1000}\n  calc:reset()\n  calc:run{cycles = 1000}\n  expect_screen(calc):to_match(\"home.png\")\nend)\n"
        );
    }

    #[test]
    fn long_gaps_are_split_into_allowed_runs() {
        let mut long = session();
        long.events.clear();
        long.end_cycles = long.start_cycles + MAX_RUN_CYCLES + 7;
        let source = script_source(&long, "idle");
        assert!(source.contains(&format!(
            "calc:run{{cycles = {MAX_RUN_CYCLES}}}\ncalc:run{{cycles = 7}}\n"
        )));
        assert!(source.starts_with("local calc = cebox.open{state = \"idle.cebox\"}\n"));
        assert_eq!(key_name(1, 5), Some("2nd"));
    }
}
