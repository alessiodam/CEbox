use std::{cell::RefCell, fmt, fs, path::PathBuf};

use cebox_core::{LCD_HEIGHT, LCD_WIDTH, png};
use mlua::{AnyUserData, Lua, Table, UserData, UserDataMethods, Value};

use crate::{
    script::{
        calculator::{Calculator, read_png},
        environment::environment,
        image::{difference_pixels, differing_fraction},
        inspect::{VariableEntry, variable_entries},
    },
    testing::messages::{describe, difference, near_message, number, shorten},
};

const DEFAULT_EPSILON: f64 = 1e-9;
const PERCENT: f64 = 100.0;

#[derive(Debug)]
pub struct AssertionFailure(pub String);

impl fmt::Display for AssertionFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl std::error::Error for AssertionFailure {}

pub struct TestContext {
    pub folder: PathBuf,
    pub artifacts: RefCell<Vec<String>>,
}

fn fail(message: String) -> mlua::Error {
    mlua::Error::external(AssertionFailure(message))
}

struct Expectation(Value);

impl UserData for Expectation {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("to_be", |_, this, expected: Value| {
            if this.0 == expected {
                return Ok(());
            }
            let mut message = format!(
                "expected {} but got {}",
                describe(&expected),
                describe(&this.0)
            );
            if expected.is_table()
                && this.0.is_table()
                && difference(&expected, &this.0, "", 0).is_none()
            {
                message.push_str(" (different tables with equal contents, use to_equal)");
            }
            Err(fail(message))
        });
        methods.add_method("to_equal", |_, this, expected: Value| {
            match difference(&expected, &this.0, "", 0) {
                None => Ok(()),
                Some(message) => Err(fail(message)),
            }
        });
        methods.add_method("to_contain", |_, this, needle: Value| {
            let found = match (&this.0, &needle) {
                (Value::String(text), Value::String(part)) => text
                    .to_string_lossy()
                    .contains(part.to_string_lossy().as_str()),
                (Value::Table(table), _) => table
                    .clone()
                    .sequence_values::<Value>()
                    .flatten()
                    .any(|item| item == needle),
                _ => false,
            };
            if found {
                Ok(())
            } else {
                Err(fail(format!(
                    "expected {} to contain {}",
                    describe(&this.0),
                    describe(&needle)
                )))
            }
        });
        methods.add_method("to_be_truthy", |_, this, ()| match this.0 {
            Value::Nil | Value::Boolean(false) => Err(fail(format!(
                "expected a truthy value but got {}",
                describe(&this.0)
            ))),
            _ => Ok(()),
        });
        methods.add_method(
            "to_be_near",
            |_, this, (expected, epsilon): (f64, Option<f64>)| {
                let actual = number(&this.0).ok_or_else(|| {
                    fail(format!(
                        "expected a number near {expected:?} but got {}",
                        describe(&this.0)
                    ))
                })?;
                near_message(expected, actual, epsilon.unwrap_or(DEFAULT_EPSILON))
                    .map_or(Ok(()), |message| Err(fail(message)))
            },
        );
    }
}

struct ScreenExpectation(Vec<u32>);

fn record(lua: &Lua, name: &str, pixels: &[u32]) -> mlua::Result<String> {
    let context = lua
        .app_data_ref::<TestContext>()
        .ok_or_else(|| mlua::Error::runtime("expect_screen only works inside a test"))?;
    fs::create_dir_all(&context.folder).map_err(mlua::Error::external)?;
    let path = context.folder.join(name);
    fs::write(&path, png::encode(pixels, LCD_WIDTH, LCD_HEIGHT)).map_err(mlua::Error::external)?;
    let text = path.to_string_lossy().into_owned();
    context.artifacts.borrow_mut().push(text.clone());
    Ok(text)
}

impl UserData for ScreenExpectation {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("to_match", |lua, this, (reference, tolerance): (String, Option<f64>)| {
            let tolerance = tolerance.unwrap_or(0.0);
            if !environment(lua)?.resolve(&reference)?.exists() {
                let saved = record(lua, "actual.png", &this.0)?;
                return Err(fail(format!(
                    "reference {reference} does not exist, the current screen was saved to {saved}, copy it there to accept it"
                )));
            }
            let expected = read_png(lua, &reference)?;
            match differing_fraction(&expected, &this.0) {
                Some(fraction) if fraction <= tolerance => Ok(()),
                Some(fraction) => {
                    let actual = record(lua, "actual.png", &this.0)?;
                    let diff = record(lua, "diff.png", &difference_pixels(&expected, &this.0))?;
                    Err(fail(format!(
                        "the screen differs from {reference} in {:.2}% of pixels, the tolerance is {:.2}%, see {actual} and {diff}",
                        fraction * PERCENT,
                        tolerance * PERCENT
                    )))
                }
                None => {
                    let actual = record(lua, "actual.png", &this.0)?;
                    Err(fail(format!(
                        "{reference} is {}x{} pixels but the screen is {LCD_WIDTH}x{LCD_HEIGHT}, see {actual}",
                        expected.width, expected.height
                    )))
                }
            }
        });
    }
}

struct VariableExpectation {
    name: String,
    entries: Vec<VariableEntry>,
}

impl VariableExpectation {
    fn real(&self) -> mlua::Result<(f64, &str)> {
        let Some(entry) = self.entries.iter().find(|entry| entry.name == self.name) else {
            let names: Vec<&str> = self
                .entries
                .iter()
                .filter(|entry| entry.value.is_some())
                .map(|entry| entry.name.as_str())
                .collect();
            return Err(fail(format!(
                "variable {} does not exist, the real variables are: {}",
                self.name,
                names.join(", ")
            )));
        };
        let text = entry.value.as_deref().ok_or_else(|| {
            fail(format!(
                "variable {} is a {}, not a real number",
                self.name, entry.kind
            ))
        })?;
        let value = text.parse().map_err(|_| {
            fail(format!(
                "variable {} holds {text}, which is not a number",
                self.name
            ))
        })?;
        Ok((value, text))
    }
}

impl UserData for VariableExpectation {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("to_be", |_, this, expected: Value| {
            let (value, text) = this.real()?;
            let matches = match &expected {
                Value::String(wanted) => text == wanted.to_string_lossy(),
                other => number(other).is_some_and(|wanted| wanted == value),
            };
            if matches {
                Ok(())
            } else {
                Err(fail(format!(
                    "expected variable {} to be {} but it is {text}",
                    this.name,
                    describe(&expected)
                )))
            }
        });
        methods.add_method(
            "to_be_near",
            |_, this, (expected, epsilon): (f64, Option<f64>)| {
                let (value, _) = this.real()?;
                near_message(expected, value, epsilon.unwrap_or(DEFAULT_EPSILON))
                    .map_or(Ok(()), |message| {
                        Err(fail(format!("variable {}: {message}", this.name)))
                    })
            },
        );
    }
}

struct ConsoleExpectation(String);

impl UserData for ConsoleExpectation {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("to_contain", |_, this, text: String| {
            if this.0.contains(&text) {
                Ok(())
            } else {
                Err(fail(format!(
                    "expected the console output to contain {:?} but it was {:?}",
                    text,
                    shorten(&this.0)
                )))
            }
        });
    }
}

pub fn install(lua: &Lua, globals: &Table) -> mlua::Result<()> {
    globals.set(
        "expect",
        lua.create_function(|_, value: Value| Ok(Expectation(value)))?,
    )?;
    globals.set(
        "expect_screen",
        lua.create_function(|_, calc: AnyUserData| {
            Ok(ScreenExpectation(
                calc.borrow::<Calculator>()?.calc.screen(),
            ))
        })?,
    )?;
    globals.set(
        "expect_variable",
        lua.create_function(|_, (calc, name): (AnyUserData, String)| {
            let entries = variable_entries(&calc.borrow::<Calculator>()?.calc);
            Ok(VariableExpectation { name, entries })
        })?,
    )?;
    globals.set(
        "expect_console",
        lua.create_function(|_, calc: AnyUserData| {
            let calculator = calc.borrow::<Calculator>()?;
            let console = &calculator.calc.debug.console;
            let mut text = String::from_utf8_lossy(&console.output).into_owned();
            text.push_str(&String::from_utf8_lossy(&console.errors));
            Ok(ConsoleExpectation(text))
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure_of(lua: &Lua, code: &str) -> String {
        let error = lua.load(code).exec().unwrap_err();
        error
            .downcast_ref::<AssertionFailure>()
            .map(|failure| failure.0.clone())
            .unwrap_or_else(|| panic!("{error}"))
    }

    fn lua() -> Lua {
        let lua = Lua::new();
        install(&lua, &lua.globals()).unwrap();
        lua
    }

    #[test]
    fn failures_show_expected_and_actual() {
        let lua = lua();
        assert_eq!(
            failure_of(&lua, "expect(2 + 3):to_be(4)"),
            "expected 4 but got 5"
        );
        assert_eq!(
            failure_of(&lua, "expect('abc'):to_contain('x')"),
            "expected \"abc\" to contain \"x\""
        );
        assert_eq!(
            failure_of(&lua, "expect(nil):to_be_truthy()"),
            "expected a truthy value but got nil"
        );
        assert_eq!(
            failure_of(&lua, "expect({a = {1, 2}}):to_equal({a = {1, 3}})"),
            "at a[2]: expected 3 but got 2"
        );
        assert_eq!(
            failure_of(&lua, "expect({1, 2}):to_equal({1})"),
            "at [2]: expected nil but got 2"
        );
        assert!(failure_of(&lua, "expect({}):to_be({})").contains("use to_equal"));
        assert_eq!(
            failure_of(&lua, "expect(3.5):to_be_near(3, 0.25)"),
            "expected 3.5 to be within 0.25 of 3.0 (difference 0.5)"
        );
    }

    #[test]
    fn passing_assertions_return_quietly() {
        let lua = lua();
        lua.load("expect(4):to_be(4.0) expect({1, {2}}):to_equal({1, {2}}) expect({5, 6}):to_contain(6) expect(0):to_be_truthy() expect(1/3):to_be_near(0.3333, 0.001)")
            .exec()
            .unwrap();
    }
}
