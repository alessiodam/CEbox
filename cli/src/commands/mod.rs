mod compare;
pub mod coprocessor;
mod debugging;
mod expressions;
mod machine;
mod sandbox;
pub mod screen;
pub mod system;
mod usb;

use std::{collections::BTreeMap, fmt, fs, path::Path};

use cebox_core::{Calc, disassembler::Symbols};
use serde_json::{Map, Value, json};

pub const DEFAULT_SESSION: &str = "main";
const MAX_SNAPSHOTS: usize = 64;
const MAX_SESSIONS: usize = 32;

#[derive(Debug)]
pub enum CommandError {
    UnknownCommand(String),
    Missing(&'static str),
    Invalid(&'static str, String),
    NoSession(String),
    Failed(String),
}

impl fmt::Display for CommandError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            CommandError::UnknownCommand(name) => {
                write!(
                    formatter,
                    "{name} is not a command, call \"help\" for the list"
                )
            }
            CommandError::Missing(name) => write!(formatter, "the argument {name} is required"),
            CommandError::Invalid(name, reason) => {
                write!(formatter, "the argument {name} is invalid: {reason}")
            }
            CommandError::NoSession(name) => {
                write!(
                    formatter,
                    "there is no session named {name}, open one with \"open\" first"
                )
            }
            CommandError::Failed(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for CommandError {}

pub struct Output {
    pub value: Value,
    pub image: Option<Vec<u8>>,
}

impl Output {
    pub fn value(value: Value) -> Output {
        Output { value, image: None }
    }
}

pub type CommandResult = Result<Output, CommandError>;

#[derive(Clone, Copy)]
pub enum Kind {
    String,
    Integer,
    Boolean,
    Strings,
}

pub struct Parameter {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub description: &'static str,
}

pub struct Spec {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: &'static [Parameter],
    pub handler: fn(&mut Workspace, &Arguments) -> CommandResult,
}

pub const fn parameter(
    name: &'static str,
    kind: Kind,
    required: bool,
    description: &'static str,
) -> Parameter {
    Parameter {
        name,
        kind,
        required,
        description,
    }
}

pub struct Session {
    pub calc: Calc,
    pub snapshots: BTreeMap<String, Calc>,
    pub symbols: Symbols,
    pub network: Option<crate::network::Network>,
}

#[derive(Default)]
pub struct Workspace {
    pub sessions: BTreeMap<String, Session>,
}

pub struct Arguments<'a> {
    map: &'a Map<String, Value>,
}

fn parse_number(text: &str) -> Option<u64> {
    let text = text.trim();
    let hex = text
        .strip_prefix('$')
        .or_else(|| text.strip_prefix("0x"))
        .or_else(|| text.strip_prefix("0X"))
        .or_else(|| text.strip_suffix('h'));
    match hex {
        Some(digits) => u64::from_str_radix(digits, 16).ok(),
        None => text.parse().ok(),
    }
}

impl<'a> Arguments<'a> {
    pub fn new(map: &'a Map<String, Value>) -> Arguments<'a> {
        Arguments { map }
    }

    pub fn string(&self, name: &'static str) -> Result<Option<&'a str>, CommandError> {
        match self.map.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(CommandError::Invalid(name, "expected a string".to_string())),
        }
    }

    pub fn required_string(&self, name: &'static str) -> Result<&'a str, CommandError> {
        self.string(name)?.ok_or(CommandError::Missing(name))
    }

    pub fn number(&self, name: &'static str) -> Result<Option<u64>, CommandError> {
        match self.map.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(number)) => number.as_u64().map(Some).ok_or_else(|| {
                CommandError::Invalid(name, "expected a whole number of at least 0".to_string())
            }),
            Some(Value::String(text)) => parse_number(text).map(Some).ok_or_else(|| {
                CommandError::Invalid(
                    name,
                    format!("{text} is not a number, use 123, $7B or 0x7B"),
                )
            }),
            Some(_) => Err(CommandError::Invalid(name, "expected a number".to_string())),
        }
    }

    pub fn required_number(&self, name: &'static str) -> Result<u64, CommandError> {
        self.number(name)?.ok_or(CommandError::Missing(name))
    }

    pub fn flag(&self, name: &'static str) -> Result<bool, CommandError> {
        match self.map.get(name) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(value)) => Ok(*value),
            Some(_) => Err(CommandError::Invalid(
                name,
                "expected true or false".to_string(),
            )),
        }
    }

    pub fn strings(&self, name: &'static str) -> Result<Vec<String>, CommandError> {
        match self.map.get(name) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::String(text)) => Ok(text
                .split(',')
                .map(|part| part.trim().to_string())
                .collect()),
            Some(Value::Array(items)) => items
                .iter()
                .map(|item| {
                    item.as_str().map(str::to_string).ok_or_else(|| {
                        CommandError::Invalid(name, "expected a list of strings".to_string())
                    })
                })
                .collect(),
            Some(_) => Err(CommandError::Invalid(
                name,
                "expected a list of strings".to_string(),
            )),
        }
    }

    pub fn session_name(&self) -> Result<String, CommandError> {
        Ok(self
            .string("session")?
            .unwrap_or(DEFAULT_SESSION)
            .to_string())
    }
}

impl Workspace {
    pub fn session(&mut self, arguments: &Arguments) -> Result<&mut Session, CommandError> {
        let name = arguments.session_name()?;
        self.sessions
            .get_mut(&name)
            .ok_or(CommandError::NoSession(name))
    }

    pub fn insert(&mut self, name: String, calc: Calc) -> Result<(), CommandError> {
        if !self.sessions.contains_key(&name) && self.sessions.len() >= MAX_SESSIONS {
            return Err(CommandError::Failed(format!(
                "at most {MAX_SESSIONS} sessions can be open, close one first"
            )));
        }
        self.sessions.insert(
            name,
            Session {
                calc,
                snapshots: BTreeMap::new(),
                symbols: Symbols::new(),
                network: None,
            },
        );
        Ok(())
    }
}

impl Session {
    pub fn snapshot(&mut self, name: String) -> Result<(), CommandError> {
        if !self.snapshots.contains_key(&name) && self.snapshots.len() >= MAX_SNAPSHOTS {
            return Err(CommandError::Failed(format!(
                "a session keeps at most {MAX_SNAPSHOTS} snapshots, delete one first"
            )));
        }
        self.snapshots.insert(name, self.calc.clone());
        Ok(())
    }
}

pub fn read_file(path: &str, limit: u64) -> Result<Vec<u8>, CommandError> {
    let metadata = fs::metadata(path)
        .map_err(|error| CommandError::Failed(format!("failed to read {path}: {error}")))?;
    if metadata.len() > limit {
        return Err(CommandError::Failed(format!(
            "{path} is {} bytes, the limit is {limit} bytes",
            metadata.len()
        )));
    }
    fs::read(Path::new(path))
        .map_err(|error| CommandError::Failed(format!("failed to read {path}: {error}")))
}

pub fn specs() -> Vec<&'static Spec> {
    machine::SPECS
        .iter()
        .chain(screen::SPECS.iter())
        .chain(debugging::SPECS.iter())
        .chain(expressions::SPECS.iter())
        .chain(compare::SPECS.iter())
        .chain(system::SPECS.iter())
        .chain(sandbox::SPECS.iter())
        .chain(usb::SPECS.iter())
        .chain(coprocessor::SPECS.iter())
        .collect()
}

pub fn execute(
    workspace: &mut Workspace,
    name: &str,
    arguments: &Map<String, Value>,
) -> CommandResult {
    if name == "help" {
        let commands: Vec<Value> = specs()
            .iter()
            .map(|spec| {
                let parameters: Vec<Value> = spec
                    .parameters
                    .iter()
                    .map(|parameter| {
                        json!({
                            "name": parameter.name,
                            "required": parameter.required,
                            "description": parameter.description,
                        })
                    })
                    .collect();
                json!({ "name": spec.name, "description": spec.description, "parameters": parameters })
            })
            .collect();
        return Ok(Output::value(json!({ "commands": commands })));
    }
    let spec = specs()
        .into_iter()
        .find(|spec| spec.name == name)
        .ok_or_else(|| CommandError::UnknownCommand(name.to_string()))?;
    for key in arguments.keys() {
        if key != "session"
            && !spec
                .parameters
                .iter()
                .any(|parameter| parameter.name == key)
        {
            return Err(CommandError::Invalid(
                "arguments",
                format!("{name} does not take {key}"),
            ));
        }
    }
    (spec.handler)(workspace, &Arguments::new(arguments))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_accept_hex_and_decimal() {
        assert_eq!(parse_number("$D00000"), Some(0xD0_0000));
        assert_eq!(parse_number("0x10"), Some(16));
        assert_eq!(parse_number("20h"), Some(32));
        assert_eq!(parse_number("42"), Some(42));
        assert_eq!(parse_number("zz"), None);
    }

    #[test]
    fn unknown_commands_and_arguments_are_rejected() {
        let mut workspace = Workspace::default();
        let empty = Map::new();
        assert!(matches!(
            execute(&mut workspace, "fly", &empty),
            Err(CommandError::UnknownCommand(_))
        ));
        let mut extra = Map::new();
        extra.insert("bogus".to_string(), Value::Bool(true));
        assert!(matches!(
            execute(&mut workspace, "reset", &extra),
            Err(CommandError::Invalid("arguments", _))
        ));
        assert!(matches!(
            execute(&mut workspace, "reset", &empty),
            Err(CommandError::NoSession(_))
        ));
    }
}
