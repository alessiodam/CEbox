# JSON lines and MCP

`cebox serve` and `cebox mcp` drive calculators over standard input and output. Both serve the same command registry, so every tool in [Tools](tools.md) works the same way in both. Only the envelope differs.

| Command | Protocol |
| --- | --- |
| `cebox serve` | JSON lines: one request object per line on stdin, one response object per line on stdout |
| `cebox mcp` | MCP over stdio: JSON-RPC 2.0, one message per line, tools with JSON schemas, screenshots as image content |

Both keep every session in memory for as long as the process runs. Paths in arguments are resolved against the process's working directory. Neither needs a display.

## JSON lines (`cebox serve`)

### Requests

Each request is one line of JSON:

```json
{"id": 1, "command": "open", "arguments": {"rom": "rom.rom"}}
```

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | any JSON value | Optional. Copied into the response so you can match them. `null` when left out |
| `command` | string | Required. A tool name from [Tools](tools.md), or `help` |
| `arguments` | object | Optional. The tool's arguments. Left out or `null` means none |

Blank lines are skipped. A line may be at most 16 MiB. Requests are handled one at a time, in order, and each gets exactly one response line.

### Responses

A success:

```text
{"id": 1, "ok": true, "result": {"session": "main", "status": {"pc": "...", "frames": 240, "cycles": ..., "seconds": 4.0, "screen_hash": "..."}}}
```

A failure:

```json
{"id": 2, "ok": false, "error": "there is no session named main, open one with \"open\" first"}
```

| Field | Present | Meaning |
| --- | --- | --- |
| `id` | always | The request's `id` |
| `ok` | always | `true` on success, `false` on failure |
| `result` | on success | The tool's result object. Each tool's shape is in [Tools](tools.md) |
| `png_base64` | on success, for tools that make an image | The PNG image, base64 encoded. `screenshot` and `sandbox` add it |
| `error` | on failure | A lowercase message that says what went wrong and, where it can, what to do next |

A line that is not JSON gets `{"ok": false, "error": "the line is not JSON: ..."}` without an `id`. A request without a `command` string gets `the request needs a "command" string`.

### Errors

Errors are plain sentences, meant to be read by a person or an agent. The common ones:

| Situation | Message |
| --- | --- |
| Unknown command | `fly is not a command, call "help" for the list` |
| Unknown argument | `the argument arguments is invalid: reset does not take bogus` |
| Missing argument | `the argument keys is required` |
| Wrong type or value | `the argument revision is invalid: x is not pre-a, i or m` |
| Number that does not parse | `the argument address is invalid: zz is not a number, use 123, $7B or 0x7B` |
| No such session | `there is no session named NAME, open one with "open" first` |
| `arguments` is not an object | `arguments must be an object` |

Every tool rejects arguments it does not know, so a typo fails loudly instead of being ignored.

### Argument types

| Type in [Tools](tools.md) | Accepts |
| --- | --- |
| string | a JSON string |
| integer | a JSON number of at least 0, or a string: decimal `123`, `$7B`, `0x7B` or `7Bh`. Address arguments also take an [expression](../reference/expressions.md) or a loaded symbol |
| boolean | `true` or `false`. Left out means `false` |
| list of strings | a JSON array of strings, or one string split on commas (`"2nd,mode"`) |

### Sessions

Every tool that works on a calculator takes an optional `session` argument, a name that defaults to `"main"`. One server holds up to 32 sessions, and each session keeps up to 64 named snapshots.

```json
{"id": 1, "command": "open", "arguments": {"rom": "rom.rom", "session": "a"}}
{"id": 2, "command": "fork", "arguments": {"session": "a", "name": "b"}}
{"id": 3, "command": "press", "arguments": {"session": "b", "keys": ["2", "add", "2", "enter"]}}
```

`sessions` lists them, `close` removes one. A session also holds the symbols loaded with `load_symbols` and the network device plugged in with `usb_attach`.

### `help`

`{"command": "help"}` lists every command with its description and parameters:

```text
{"id": null, "ok": true, "result": {"commands": [
  {"name": "open", "description": "Start a calculator session from a ROM ...", "parameters": [
    {"name": "rom", "required": false, "description": "path to a TI-84 Plus CE ROM"}, ...]}, ...]}}
```

`help` is not listed by `tools/list`; MCP clients use `tools/list` for the same information.

### A short session

```text
> {"id": 1, "command": "open", "arguments": {"rom": "rom.rom"}}
< {"id": 1, "ok": true, "result": {"session": "main", "status": {...}}}
> {"id": 2, "command": "press", "arguments": {"keys": ["2", "add", "2", "enter"]}}
< {"id": 2, "ok": true, "result": {"pc": "...", "frames": ..., "stable": true, ...}}
> {"id": 3, "command": "screen_text"}
< {"id": 3, "ok": true, "result": {"lines": ["NORMAL FLOAT AUTO REAL RADIAN MP", "2+2", "4"]}}
```

From a shell:

```sh
printf '%s\n' \
  '{"id":1,"command":"open","arguments":{"rom":"rom.rom"}}' \
  '{"id":2,"command":"screen_text"}' | cebox serve
```

## MCP (`cebox mcp`)

`cebox mcp` is an MCP server over stdio. Each message is one line of JSON-RPC 2.0. See [AI agents](../agents.md) to register it with a client.

| Method | Answer |
| --- | --- |
| `initialize` | `protocolVersion`, `capabilities: {"tools": {}}`, `serverInfo: {"name": "cebox", "version": ...}` and short `instructions` for the model |
| `ping` | `{}` |
| `tools/list` | Every tool with `name`, `description` and an `inputSchema` |
| `tools/call` | Runs a tool: `params.name` is the tool, `params.arguments` its arguments |
| anything else | Error `-32601`, `METHOD is not supported` |

Notifications (messages without an `id`, such as `notifications/initialized`) get no answer.

### Protocol versions

The server answers with the version the client asked for when it is one of `2025-11-25`, `2025-06-18`, `2025-03-26` or `2024-11-05`, and with `2025-11-25` otherwise.

### Tool schemas

`tools/list` builds each `inputSchema` from the registry: an object whose properties are the tool's parameters, each with a `description`, and a `required` list.

| Parameter type | JSON schema |
| --- | --- |
| string | `{"type": "string"}` |
| integer | `{"type": ["integer", "string"]}`, so `"$D00000"` is accepted |
| boolean | `{"type": "boolean"}` |
| list of strings | `{"type": "array", "items": {"type": "string"}}` |

### Tool results

A successful call returns the tool's result as JSON text, plus the image when there is one:

```json
{"jsonrpc": "2.0", "id": 7, "result": {"content": [
  {"type": "text", "text": "{\"screen_hash\":\"41E9F217C7D2EAAC\"}"},
  {"type": "image", "data": "iVBORw0KGgo...", "mimeType": "image/png"}
], "isError": false}}
```

A tool that fails returns its error message as text with `isError: true`, so the model can read it and try again:

```json
{"jsonrpc": "2.0", "id": 8, "result": {"content": [{"type": "text", "text": "the argument keys is required"}], "isError": true}}
```

### JSON-RPC errors

| Code | When |
| --- | --- |
| `-32700` | The message is not JSON (sent with `id: null`) |
| `-32600` | A request with an `id` but no `method` |
| `-32601` | Unknown method |
| `-32602` | `tools/call` without a tool name |

### Mapping between the two

| JSON lines | MCP |
| --- | --- |
| `{"command": NAME, "arguments": ARGS}` | `tools/call` with `{"name": NAME, "arguments": ARGS}` |
| `result` | the first `content` item, as JSON text |
| `png_base64` | a second `content` item of type `image` |
| `{"ok": false, "error": E}` | `isError: true` with `E` as text |
| `help` | `tools/list` |

## Limits

| Limit | Value |
| --- | --- |
| Line length | 16 MiB |
| Sessions per server | 32 |
| Snapshots per session | 64 |
| ROM file | 4 MiB |
| State file | 8 MiB |
| Variable files (`.8x*`) | 4 MiB, flash files (`.8ek`, `.8eu`) slightly more |
