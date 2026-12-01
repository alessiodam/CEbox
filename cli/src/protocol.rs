use std::io::{self, BufRead, Read, Write};

use serde_json::{Map, Value, json};

use crate::commands::{self, Kind, Output, Workspace};

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const MAX_LINE_BYTES: usize = 16 << 20;
const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INSTRUCTIONS: &str = "CEbox emulates a TI-84 Plus CE. Start with open (rom path) to boot a calculator, then press keys, run, and look at the screen with screenshot. Use snapshot/restore or fork to branch. Debugging: registers, read_memory, disassemble, add_breakpoint, step, call_stack, console (dbg_printf output). Key names come from keys.";

pub fn base64(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let value = chunk.iter().enumerate().fold(0u32, |value, (index, byte)| {
            value | u32::from(*byte) << (16 - 8 * index)
        });
        for index in 0..4 {
            if index <= chunk.len() {
                output.push(char::from(
                    BASE64_ALPHABET[(value >> (18 - 6 * index) & 0x3F) as usize],
                ));
            } else {
                output.push('=');
            }
        }
    }
    output
}

fn read_lines(mut handle: impl FnMut(&str) -> Option<String>) -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    let mut line = String::new();
    let mut reader = stdin.lock();
    loop {
        line.clear();
        let read = reader
            .by_ref()
            .take(MAX_LINE_BYTES as u64)
            .read_line(&mut line)?;
        if read == 0 {
            return Ok(());
        }
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        if let Some(response) = handle(text) {
            writeln!(stdout, "{response}")?;
            stdout.flush()?;
        }
    }
}

fn run_command(
    workspace: &mut Workspace,
    name: &str,
    arguments: Option<&Value>,
) -> Result<Output, String> {
    let empty = Map::new();
    let arguments = match arguments {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(map)) => map,
        Some(_) => return Err("arguments must be an object".to_string()),
    };
    commands::execute(workspace, name, arguments).map_err(|error| error.to_string())
}

pub fn serve() -> io::Result<()> {
    let mut workspace = Workspace::default();
    read_lines(|text| {
        let request: Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(error) => {
                return Some(
                    json!({ "ok": false, "error": format!("the line is not JSON: {error}") })
                        .to_string(),
                );
            }
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let Some(command) = request.get("command").and_then(Value::as_str) else {
            return Some(
                json!({ "id": id, "ok": false, "error": "the request needs a \"command\" string" })
                    .to_string(),
            );
        };
        let response = match run_command(&mut workspace, command, request.get("arguments")) {
            Ok(output) => {
                let mut response = json!({ "id": id, "ok": true, "result": output.value });
                if let Some(image) = output.image {
                    response["png_base64"] = json!(base64(&image));
                }
                response
            }
            Err(error) => json!({ "id": id, "ok": false, "error": error }),
        };
        Some(response.to_string())
    })
}

fn schema_type(kind: Kind) -> Value {
    match kind {
        Kind::String => json!({ "type": "string" }),
        Kind::Integer => json!({ "type": ["integer", "string"] }),
        Kind::Boolean => json!({ "type": "boolean" }),
        Kind::Strings => json!({ "type": "array", "items": { "type": "string" } }),
    }
}

fn tools() -> Value {
    let list: Vec<Value> = commands::specs()
        .iter()
        .map(|spec| {
            let mut properties = Map::new();
            let mut required = Vec::new();
            for parameter in spec.parameters {
                let mut schema = schema_type(parameter.kind);
                schema["description"] = json!(parameter.description);
                properties.insert(parameter.name.to_string(), schema);
                if parameter.required {
                    required.push(parameter.name);
                }
            }
            json!({
                "name": spec.name,
                "description": spec.description,
                "inputSchema": { "type": "object", "properties": properties, "required": required },
            })
        })
        .collect();
    json!({ "tools": list })
}

fn rpc_error(id: Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

fn rpc_result(id: Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

fn call_tool(workspace: &mut Workspace, params: &Value) -> Result<Value, String> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or("tools/call needs a tool name")?;
    let result = match run_command(workspace, name, params.get("arguments")) {
        Ok(output) => {
            let mut content = vec![json!({ "type": "text", "text": output.value.to_string() })];
            if let Some(image) = output.image {
                content.push(
                    json!({ "type": "image", "data": base64(&image), "mimeType": "image/png" }),
                );
            }
            json!({ "content": content, "isError": false })
        }
        Err(error) => json!({ "content": [{ "type": "text", "text": error }], "isError": true }),
    };
    Ok(result)
}

pub fn mcp() -> io::Result<()> {
    let mut workspace = Workspace::default();
    read_lines(|text| {
        let request: Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(_) => {
                return Some(rpc_error(
                    Value::Null,
                    PARSE_ERROR,
                    "the message is not JSON",
                ));
            }
        };
        let id = request.get("id").cloned();
        let Some(method) = request.get("method").and_then(Value::as_str) else {
            return id.map(|id| rpc_error(id, INVALID_REQUEST, "the request has no method"));
        };
        let id = id?;
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        Some(match method {
            "initialize" => {
                let requested = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let version = PROTOCOL_VERSIONS
                    .iter()
                    .find(|supported| **supported == requested)
                    .unwrap_or(&PROTOCOL_VERSIONS[0]);
                rpc_result(
                    id,
                    json!({
                        "protocolVersion": version,
                        "capabilities": { "tools": {} },
                        "serverInfo": { "name": "cebox", "version": env!("CARGO_PKG_VERSION") },
                        "instructions": INSTRUCTIONS,
                    }),
                )
            }
            "ping" => rpc_result(id, json!({})),
            "tools/list" => rpc_result(id, tools()),
            "tools/call" => match call_tool(&mut workspace, &params) {
                Ok(result) => rpc_result(id, result),
                Err(message) => rpc_error(id, INVALID_PARAMS, &message),
            },
            _ => rpc_error(id, METHOD_NOT_FOUND, &format!("{method} is not supported")),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_reference_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn every_tool_has_an_object_schema() {
        let tools = tools();
        let list = tools["tools"].as_array().unwrap();
        assert!(list.len() > 20);
        assert!(
            list.iter()
                .all(|tool| tool["inputSchema"]["type"] == "object")
        );
    }
}
