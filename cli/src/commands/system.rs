use cebox_core::{
    basic::{detokenize, is_compiled, tokenize},
    flashfile::{self, FlashFile},
    os::format_float,
    tifile::{self, Variable, display_name, type_name},
};
use serde_json::{Value, json};

use crate::commands::{
    Arguments, CommandError, CommandResult, Kind, Output, Spec, Workspace, parameter, read_file,
};

const MAX_SOURCE_BYTES: usize = 0xFFFF;
const MAX_FILE_BYTES: u64 = 0x40_0000;
const MAX_FLASH_FILE_BYTES: u64 = 0x41_0000;
const FLASH_LINK_FRAMES: u64 = 60 * 600;
const PROGRAM_TYPE: u8 = 0x05;
const PROTECTED_PROGRAM_TYPE: u8 = 0x06;
const REAL_TYPE: u8 = 0x00;
const NAME_LENGTH: usize = 8;
const LINK_FRAMES: u64 = 60 * 120;

fn variables(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let calc = &workspace.session(arguments)?.calc;
    let list: Vec<Value> = calc
        .vat()
        .iter()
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
            let address = calc.variable_data_address(entry);
            let mut item = json!({
                "name": display_name(&variable),
                "type": type_name(entry.type_id),
                "archived": entry.archived,
                "address": format!("{address:06X}"),
            });
            if entry.type_id == REAL_TYPE {
                item["value"] = json!(format_float(&calc.peek_range(address, 9)));
            } else {
                let size = u32::from(calc.peek(address)) | u32::from(calc.peek(address + 1)) << 8;
                item["size"] = json!(size);
            }
            item
        })
        .collect();
    Ok(Output::value(json!({ "variables": list })))
}

pub fn program_variable(
    name: &str,
    source: &str,
    protected: bool,
) -> Result<Variable, CommandError> {
    let upper = name.trim().to_ascii_uppercase();
    let valid = !upper.is_empty()
        && upper.len() <= NAME_LENGTH
        && upper
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_uppercase())
        && upper
            .chars()
            .all(|character| character.is_ascii_uppercase() || character.is_ascii_digit());
    if !valid {
        return Err(CommandError::Invalid(
            "name",
            "1 to 8 letters and digits, starting with a letter".to_string(),
        ));
    }
    let tokens =
        tokenize(source).map_err(|error| CommandError::Invalid("source", error.to_string()))?;
    if tokens.len() > MAX_SOURCE_BYTES - 2 {
        return Err(CommandError::Invalid(
            "source",
            "the program is larger than 65533 bytes".to_string(),
        ));
    }
    let mut name_bytes = [0u8; NAME_LENGTH];
    name_bytes[..upper.len()].copy_from_slice(upper.as_bytes());
    let mut data = (tokens.len() as u16).to_le_bytes().to_vec();
    data.extend_from_slice(&tokens);
    Ok(Variable {
        type_id: if protected {
            PROTECTED_PROGRAM_TYPE
        } else {
            PROGRAM_TYPE
        },
        name: name_bytes,
        version: 0,
        archived: false,
        data,
    })
}

fn make_program(_workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let name = arguments.required_string("name")?;
    let source = arguments.required_string("source")?;
    let path = arguments.required_string("path")?;
    let variable = program_variable(name, source, arguments.flag("protected")?)?;
    let size = variable.data.len();
    std::fs::write(path, tifile::write(&[variable], "Made with CEbox"))
        .map_err(|error| CommandError::Failed(format!("failed to write {path}: {error}")))?;
    Ok(Output::value(json!({ "path": path, "bytes": size })))
}

fn read_program(_workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let path = arguments.required_string("path")?;
    let bytes = read_file(path, MAX_FILE_BYTES)?;
    let variables =
        tifile::parse(&bytes).map_err(|error| CommandError::Failed(format!("{path}: {error}")))?;
    let list: Vec<Value> = variables
        .iter()
        .map(|variable| {
            let mut item = json!({
                "name": display_name(variable),
                "type": type_name(variable.type_id),
                "archived": variable.archived,
                "bytes": variable.data.len(),
            });
            if matches!(variable.type_id, PROGRAM_TYPE | PROTECTED_PROGRAM_TYPE) {
                let body = variable.data.get(2..).unwrap_or(&[]);
                if is_compiled(body) {
                    item["compiled"] = json!(true);
                } else {
                    item["source"] = json!(detokenize(body));
                }
            }
            item
        })
        .collect();
    Ok(Output::value(json!({ "variables": list })))
}

fn send_file(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let paths = arguments.strings("paths")?;
    if paths.is_empty() {
        return Err(CommandError::Missing("paths"));
    }
    let archive = arguments.flag("archive")?;
    let mut variables = Vec::new();
    let mut flash_files: Vec<FlashFile> = Vec::new();
    for path in &paths {
        let bytes = read_file(path, MAX_FLASH_FILE_BYTES)?;
        if flashfile::is_flash_file(&bytes) {
            let flash = flashfile::parse(&bytes)
                .map_err(|error| CommandError::Failed(format!("{path}: {error}")))?;
            flash_files.push(flash);
            continue;
        }
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(CommandError::Failed(format!(
                "{path}: the file is larger than {MAX_FILE_BYTES} bytes"
            )));
        }
        let parsed = tifile::parse(&bytes)
            .map_err(|error| CommandError::Failed(format!("{path}: {error}")))?;
        variables.extend(parsed);
    }
    if archive {
        for variable in &mut variables {
            variable.archived = true;
        }
    }
    let mut names: Vec<String> = flash_files
        .iter()
        .map(|flash| String::from_utf8_lossy(&flash.name).into_owned())
        .collect();
    names.extend(variables.iter().map(display_name));
    let calc = &mut workspace.session(arguments)?.calc;
    for flash in &flash_files {
        calc.send_flash_file_blocking(flash, FLASH_LINK_FRAMES)
            .map_err(|error| CommandError::Failed(format!("sending failed: {error}")))?;
    }
    if !variables.is_empty() {
        calc.send_variables_blocking(&variables, LINK_FRAMES)
            .map_err(|error| CommandError::Failed(format!("sending failed: {error}")))?;
    }
    Ok(Output::value(json!({ "sent": names })))
}

fn send_program(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let name = arguments.required_string("name")?;
    let source = arguments.required_string("source")?;
    let mut variable = program_variable(name, source, arguments.flag("protected")?)?;
    variable.archived = arguments.flag("archive")?;
    let run = arguments.flag("run")?;
    let calc = &mut workspace.session(arguments)?.calc;
    calc.send_variables_blocking(std::slice::from_ref(&variable), LINK_FRAMES)
        .map_err(|error| CommandError::Failed(format!("sending failed: {error}")))?;
    let display = display_name(&variable);
    if run {
        calc.launch_program(&display)
            .map_err(|error| CommandError::Failed(error.to_string()))?;
    }
    Ok(Output::value(
        json!({ "sent": display, "bytes": variable.data.len(), "running": run }),
    ))
}

fn link_list(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let calc = &mut workspace.session(arguments)?.calc;
    let listed = calc
        .list_variables(LINK_FRAMES)
        .map_err(|error| CommandError::Failed(format!("listing failed: {error}")))?;
    let list: Vec<Value> = listed
        .iter()
        .map(|item| {
            json!({
                "name": item.display_name,
                "type": type_name(item.type_id),
                "size": item.size,
                "archived": item.archived,
            })
        })
        .collect();
    Ok(Output::value(json!({ "variables": list })))
}

fn receive(workspace: &mut Workspace, arguments: &Arguments) -> CommandResult {
    let wanted = arguments.required_string("name")?;
    let path = arguments.string("path")?;
    let calc = &mut workspace.session(arguments)?.calc;
    let listed = calc
        .list_variables(LINK_FRAMES)
        .map_err(|error| CommandError::Failed(format!("listing failed: {error}")))?;
    let item = listed
        .iter()
        .find(|item| item.display_name.eq_ignore_ascii_case(wanted))
        .ok_or_else(|| {
            CommandError::Failed(format!("the calculator has no variable named {wanted}"))
        })?;
    let variable = calc
        .receive_variable(item.type_id, &item.name, LINK_FRAMES)
        .map_err(|error| CommandError::Failed(format!("receiving failed: {error}")))?;
    let mut result = json!({
        "name": display_name(&variable),
        "type": type_name(variable.type_id),
        "bytes": variable.data.len(),
    });
    if matches!(variable.type_id, PROGRAM_TYPE | PROTECTED_PROGRAM_TYPE) {
        let body = variable.data.get(2..).unwrap_or(&[]);
        if is_compiled(body) {
            result["compiled"] = json!(true);
        } else {
            result["source"] = json!(detokenize(body));
        }
    }
    if let Some(path) = path {
        std::fs::write(
            path,
            tifile::write(std::slice::from_ref(&variable), "Received with CEbox"),
        )
        .map_err(|error| CommandError::Failed(format!("failed to write {path}: {error}")))?;
        result["path"] = json!(path);
    }
    Ok(Output::value(result))
}

const SESSION: &str = "session name, default \"main\"";

pub static SPECS: [Spec; 7] = [
    Spec {
        name: "send_file",
        description: "Send .8x* variables, .8ek apps and .8eu OS files over the emulated USB link, like TI Connect CE.",
        parameters: &[
            parameter("paths", Kind::Strings, true, "files to send"),
            parameter(
                "archive",
                Kind::Boolean,
                false,
                "store them in the archive instead of RAM",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: send_file,
    },
    Spec {
        name: "send_program",
        description: "Tokenize TI-BASIC source, send it as a program and optionally run it.",
        parameters: &[
            parameter(
                "name",
                Kind::String,
                true,
                "program name, 1 to 8 letters and digits",
            ),
            parameter(
                "source",
                Kind::String,
                true,
                "TI-BASIC source, one command per line, -> or \u{2192} for store",
            ),
            parameter(
                "run",
                Kind::Boolean,
                false,
                "run it from the home screen after sending",
            ),
            parameter("archive", Kind::Boolean, false, "store it in the archive"),
            parameter(
                "protected",
                Kind::Boolean,
                false,
                "make it a protected program",
            ),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: send_program,
    },
    Spec {
        name: "link_list",
        description: "List variables through the USB link (names, types, sizes, archived), the way a computer sees them.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: link_list,
    },
    Spec {
        name: "receive",
        description: "Get a variable from the calculator over the link; programs come back as source text, and can be saved as a .8x* file.",
        parameters: &[
            parameter(
                "name",
                Kind::String,
                true,
                "variable name as link_list shows it",
            ),
            parameter("path", Kind::String, false, "file to save it to"),
            parameter("session", Kind::String, false, SESSION),
        ],
        handler: receive,
    },
    Spec {
        name: "variables",
        description: "List variables on the calculator (programs, appvars, reals with values, lists...) from the VAT.",
        parameters: &[parameter("session", Kind::String, false, SESSION)],
        handler: variables,
    },
    Spec {
        name: "make_program",
        description: "Tokenize TI-BASIC source text into a .8xp file.",
        parameters: &[
            parameter(
                "name",
                Kind::String,
                true,
                "program name, 1 to 8 letters and digits",
            ),
            parameter(
                "source",
                Kind::String,
                true,
                "TI-BASIC source, one command per line",
            ),
            parameter("path", Kind::String, true, "where to write the .8xp file"),
            parameter(
                "protected",
                Kind::Boolean,
                false,
                "make it a protected program",
            ),
        ],
        handler: make_program,
    },
    Spec {
        name: "read_file",
        description: "Read a .8x* file: list its variables and show TI-BASIC programs as text.",
        parameters: &[parameter("path", Kind::String, true, "the .8x* file")],
        handler: read_program,
    },
];
