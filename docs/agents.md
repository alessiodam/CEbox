# AI agents

CEbox runs a TI-84 Plus CE headless and exposes it as tools. This guide is for AI agents and the people who connect them. Every tool is served two ways from the same registry:

| Command | Protocol |
| --- | --- |
| `cebox mcp` | MCP over stdio (JSON-RPC 2.0, tools with JSON schemas, screenshots as image content) |
| `cebox serve` | JSON lines: one request per line on stdin, one response per line on stdout |

You need a TI-84 Plus CE ROM dump. CEbox does not ship one; see [Getting a ROM](getting-started/rom.md).

The full list of tools with every parameter and result is in [Tools](protocol/tools.md). The wire format is in [JSON lines and MCP](protocol/json-lines.md).

!!! tip "Reading these docs as an AI agent"
    [llms.txt](https://cebox.alessiodam.dev/llms.txt) lists every page with a one line summary and a link to its Markdown source. [llms-full.txt](https://cebox.alessiodam.dev/llms-full.txt) is the whole documentation in one file. To write tests, [Lua test API](https://cebox.alessiodam.dev/testing/api.md) alone is enough. Every page is also served as Markdown: add `.md` to its path, for example `/testing/api.md`.

## Registering the MCP server

Install `cebox` (see [Install](getting-started/install.md)) or build it with `cargo build --release`; the binary is then `target/release/cebox`.

Claude Code:

```sh
claude mcp add cebox -- /path/to/cebox mcp
```

Other MCP clients (Claude Desktop, Cursor, and anything that reads an `mcpServers` block):

```json
{
  "mcpServers": {
    "cebox": {
      "command": "/path/to/cebox",
      "args": ["mcp"]
    }
  }
}
```

The server keeps all sessions in memory for as long as the process lives. Paths given to tools are resolved against the server's working directory, so start it in your project folder or give absolute paths. To reach a test server on your computer from a networked calculator, set `CEBOX_ALIASES` in the server's environment (see [Networking](reference/networking.md#aliases)).

On start the server tells the model: open a ROM with `open`, then press keys, run, and look at the screen with `screenshot`; use `snapshot` and `restore` or `fork` to branch; debug with `registers`, `read_memory`, `disassemble`, `add_breakpoint`, `step`, `call_stack` and `console`; key names come from `keys`.

## JSON lines in one minute

```text
> {"id": 1, "command": "open", "arguments": {"rom": "rom.rom"}}
< {"id": 1, "ok": true, "result": {"session": "main", "status": {...}}}
> {"id": 2, "command": "screen_text"}
< {"id": 2, "ok": true, "result": {"lines": ["NORMAL FLOAT AUTO REAL RADIAN MP", "RAM Cleared"]}}
```

Failures come back as `{"id": ..., "ok": false, "error": "..."}`, and the message says what to change. Tools that make an image add `png_base64` next to `result`. `{"command": "help"}` lists every command with its parameters.

## Workflow

1. `open` a ROM. It boots for 4 emulated seconds and lands on the home screen.
2. `press` keys. By default `press` waits until the screen settles (up to 10 s), so the next read sees the result.
3. Read the screen with `screen_text` (cheap, exact text) or `screenshot` (PNG, and `text: true` adds the lines). Use `wait_for_text` when something takes a while, such as a program that computes.
4. Branch with `snapshot` and `restore`, or `fork` a whole new session to try something without losing the current one. Both are instant in-memory copies.
5. Run TI-BASIC from source with `send_program` (`run: true` launches it). `make_program` writes a `.8xp` file instead, and `send_file` sends existing `.8xp`, `.8xv`, `.8ek` and `.8eu` files. `launch` runs a program that is already on the calculator.
6. For untrusted programs, `sandbox` sends files, runs a program within a time budget and reports resets, crashes, flash writes, protected port access and variable changes as JSON. See [Sandbox](cli/sandbox.md).
7. Debug with breakpoints (`add_breakpoint`, `run`, `step`), `registers`, `read_memory`, `disassemble`, `history` (the last 256 instructions), `call_stack`, `console` (`dbg_printf` output), `basic` (TI-BASIC line stepping) and `basic_breakpoint` (stop when a TI-BASIC program enters a source line).
8. For repeatable checks, write Lua tests and run them with `run_tests` or `cebox test`; see [Testing](testing.md).

Every tool that works on a calculator takes an optional `session` (default `"main"`), so one server can drive up to 32 calculators.

## Tools by task

| Task | Tools |
| --- | --- |
| Sessions and state | `open`, `close`, `sessions`, `reset`, `save_state`, `snapshot`, `restore`, `fork` |
| Running and input | `run`, `press`, `key`, `keys`, `launch` |
| Screen | `screen_text`, `wait_for_text`, `screenshot` |
| Programs, variables and files | `send_program`, `make_program`, `read_file`, `send_file`, `link_list`, `receive`, `variables` |
| USB devices | `usb_attach`, `usb_detach`, `usb_devices` |
| Debugging | `registers`, `set_register`, `read_memory`, `write_memory`, `disassemble`, `history`, `add_breakpoint`, `remove_breakpoint`, `breakpoints`, `step`, `call_stack`, `console`, `evaluate`, `run_until`, `trace`, `log`, `load_symbols`, `basic`, `basic_breakpoint`, `memory_diff` |
| Tests and safety | `run_tests`, `sandbox` |

Each one is documented in [Tools](protocol/tools.md).

## Expressions

Every `address`, `end` and `to` argument, breakpoint conditions, log messages, `evaluate`, `run_until` and `trace` take the same [expression language](reference/expressions.md):

| Part | Examples |
| --- | --- |
| Numbers | `123`, `$D00000`, `0xD00000`, `%1010` |
| Registers | `a f b c d e h l i r af bc de hl ix iy ixh ixl iyh iyl sp spl sps pc mb af' bc' de' hl'` |
| Flags | `f.s f.z f.h f.pv f.n f.c` (0 or 1) |
| Memory | `[hl]` byte, `w[ix+3]` 16 bit, `l[sp]` 24 bit (return address on an ADL stack) |
| Machine | `cycles`, `instructions`, `frames`, `adl`, `halted` |
| In breakpoints | `hits` (this hit, counting from 1), `value` and `address` (the byte read or written by a watchpoint) |
| Symbols | Names loaded with `load_symbols`, for example `userMem + 5` |

Operators follow C precedence: `! ~ -`, `* / %`, `+ -`, `<< >>`, `< <= > >=`, `== !=`, `&`, `^`, `|`, `&&`, `||`.

Log messages put expressions in braces: `"hl={hl:x} a={a} hit {hits}"` (`:x` for hex). Mistakes come back with the column, for example `unknown name "foo" at column 6`. Plain number arguments accept decimal, `$7B`, `0x7B` or `7Bh`.

## Patterns that work well

- **Catch the 100th call of a routine:** `add_breakpoint` with `address` the routine and `hit_target` 100.
- **Trace a loop without stopping:** a logpoint with `log` `"i={b} sum={hl:x}"`, `run`, then `log`.
- **Find who corrupts a byte:** a write watchpoint with `condition` `"value == 0"`, then `history` and `call_stack` when it stops.
- **See what an action changed:** `snapshot` named `before`, `press` keys, then `memory_diff` with `against` `before`.
- **Wait for a state with no fixed address:** `run_until` `"sp < $D1A000"` or `"[flags+9] & 4"`.
- **See what a routine does:** `trace` with `show` set to the registers you care about.
- **Try something risky:** `fork` the session, experiment in the fork, `close` it when done.

## Tips

- Key names: digits `0` to `9`, `add`, `sub`, `mul`, `div`, `power`, `neg`, `dot`, `comma`, `lparen`, `rparen`, `enter`, `clear`, `del`, `2nd`, `alpha`, `mode`, `math`, `apps`, `prgm`, `vars`, `stat`, `graph`, `trace`, `zoom`, `window`, `yequ`, `sto`, `ln`, `log`, `square`, `recip`, `sin`, `cos`, `tan`, `xton`, `on`, and the arrows `up`, `down`, `left`, `right`. Call `keys` for the list. Names are case insensitive. See [Key names](reference/keys.md).
- Letters need `alpha` first (or `2nd`, `alpha` to lock). `send_program` is usually faster than typing source.
- Keys are paced on purpose. TI-OS scans the keypad from a timer interrupt and debounces, so a key held for less than a scan, or pressed again before the OS released it, is lost. `press` waits until the OS is idle (the CPU halted in its key loop for two frames), holds each key 4 frames and leaves 4 frames between keys. Raise `hold_frames` and `gap_frames` for slow screens; use `key` with `down` for full manual control.
- The settle wait after `press` treats a screen that only toggles between two images (a blinking cursor) as settled.
- `screen_text` reads the OS fonts only. MathPrint layouts, graphs and custom fonts need `screenshot`. See [Reading the screen as text](protocol/screen-text.md).
- Cycle accounting is deterministic. Bus-noise reads use the host operating system CSPRNG, so screens or results that depend on unmapped reads may differ between runs. Snapshots are the cheapest way to retry from a known point; future noise comes from the host CSPRNG.
- When a run stops early, the result names the reason (`breakpoint`, `watchpoint`, `condition`, `basic_breakpoint`, `reset`, `nmi`, ...). `history` then shows how the CPU got there.
- A failing test's `state.cebox` opens with `open` and `state`, so you can debug the exact moment a test failed.

## Agents in CI

`cebox mcp` and `cebox serve` work headless, so an agent step in CI can investigate a failure on its own: open the `state.cebox` a failing test saved, `evaluate` expressions, set conditional breakpoints and logpoints, `run_until` a condition and read `history`. See [CI](ci.md).
