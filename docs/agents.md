# CEbox for AI agents
CEbox runs a TI-84 Plus CE headless and exposes it as tools. This guide is for AI agents and the people who connect them. Every tool below is served two ways from the same registry:

| Command | Protocol |
| --- | --- |
| `cebox mcp` | MCP over stdio (JSON-RPC 2.0, tools with JSON schemas, screenshots as image content) |
| `cebox serve` | JSON lines: one request per line on stdin, one response per line on stdout |

You need a TI-84 Plus CE ROM dump. CEbox does not ship one.

## Registering the MCP server
Build once with `cargo build --release`; the binary is `target/release/cebox`.

Claude Code:
```sh
claude mcp add cebox -- /path/to/CEbox/target/release/cebox mcp
```

Other MCP clients (Claude Desktop, Cursor, and anything that reads an `mcpServers` block):
```json
{
  "mcpServers": {
    "cebox": {
      "command": "/path/to/CEbox/target/release/cebox",
      "args": ["mcp"]
    }
  }
}
```

The server keeps all sessions in memory for as long as the process lives. Paths given to tools are resolved against the server's working directory.

## JSON lines protocol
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
5. Run TI-BASIC from source with `send_program` (`run: true` launches it). `make_program` writes a `.8xp` file instead, and `send_file` sends existing `.8xp`, `.8xv`, `.8ek` and `.8eu` files.
6. For untrusted programs, `sandbox` sends files, runs a program within a time budget and reports resets, crashes, flash writes, protected port access and variable changes as JSON.
7. Debug with breakpoints (`add_breakpoint`, `run`, `step`), `registers`, `read_memory`, `disassemble`, `history` (the last 256 instructions), `call_stack`, `console` (`dbg_printf` output) `basic` (TI-BASIC line stepping) and `basic_breakpoint` (stop when a TI-BASIC program enters a source line).

Every tool takes an optional `session` (default `"main"`), so one server can drive up to 32 calculators.

## Tools

### Sessions and state

| Tool | Arguments | What it does |
| --- | --- | --- |
| `open` | `rom` or `state`, `no_boot`, `revision` | Start a session from a ROM (boots 4 s unless `no_boot`; `revision` pre-a or i overrides the boot code guess) or from a CEbox state file |
| `close` | | Close a session |
| `sessions` | | List sessions with status and snapshot names |
| `reset` | | Press the reset button |
| `save_state` | `path` | Write the whole calculator to a CEbox state file |
| `snapshot` | `name` | Keep an in-memory copy under a name (64 per session) |
| `restore` | `name` | Go back to a snapshot |
| `fork` | `name` | Copy the session into a new session called `name` |

### Running and input

| Tool | Arguments | What it does |
| --- | --- | --- |
| `run` | `frames`, `milliseconds`, `cycles`, `instructions` or `until_stable` | Run emulation; stops early at breakpoints and says why |
| `press` | `keys`, `hold_frames` (4), `gap_frames` (4), `no_wait` | Press keys in order, then wait for the screen to settle |
| `key` | `key`, `down` | Hold or release one key without running |
| `keys` | | List every key name |
| `launch` | `program` | Run a program that is already on the calculator, from the home screen |

### Screen

| Tool | Arguments | What it does |
| --- | --- | --- |
| `screen_text` | `positions` | Text on the screen as lines; `positions` adds `x`, `y` and font per line |
| `wait_for_text` | `text`, `frames` (600) | Run until `text` appears inside a screen line; returns `found`, elapsed `frames` and `seconds`, and the lines |
| `screenshot` | `path`, `text` | PNG image and screen hash; `path` also saves the file, `text` adds the lines |

### Programs, variables and files

| Tool | Arguments | What it does |
| --- | --- | --- |
| `send_program` | `name`, `source`, `run`, `archive`, `protected` | Tokenize TI-BASIC source, send it over the link, optionally run it |
| `make_program` | `name`, `source`, `path`, `protected` | Tokenize TI-BASIC source into a `.8xp` file |
| `read_file` | `path` | List the variables in a `.8x*` file, TI-BASIC programs as text; compiled (C, ICE, assembly) programs are marked `compiled` instead |
| `send_file` | `paths`, `archive` | Send `.8x*` variables, `.8ek` apps and `.8eu` OS files over the USB link |
| `link_list` | | List variables the way a computer sees them over the link |
| `receive` | `name`, `path` | Get a variable over the link; TI-BASIC programs come back as source, compiled ones as `compiled: true`; `path` saves a `.8x*` file |
| `variables` | | List variables from the VAT, with values for reals |

### USB devices

| Tool | Arguments | What it does |
| --- | --- | --- |
| `usb_attach` | `device`, `path`, `aliases`, `bridge`, `address`, `gateway`, `dns` | Plug a device into the USB port: `ethernet` (CDC-ECM adapter) or `wifi` (the lwIP-CE ESP32 Wi-Fi bridge) reach the network through a built-in NAT (DHCP gives 10.0.2.15, 10.0.2.2 is this computer, 10.0.2.3 answers DNS); `disk` takes a raw image with an MBR partition; `folder` shows a host folder as a FAT32 stick; `passthrough` takes `vid:pid` or `bus-port` of a real device. `aliases` (`guest=host` pairs such as `192.168.84.1=127.0.0.1`) lets the calculator reach a server on this computer at a fixed address. Pairs in the `CEBOX_ALIASES` environment variable apply first. `bridge` (`host:port`) replaces the NAT with raw Ethernet frames sent as UDP datagrams to that address, for a TAP interface or a packet tool on the other end; with `address` (`192.168.84.2/24`), `gateway` and `dns` CEbox answers DHCP with that lease itself |
| `usb_detach` | | Unplug it; a shared folder is saved to the host first |
| `usb_devices` | | List devices on this computer that passthrough can use |

### Debugging

| Tool | Arguments | What it does |
| --- | --- | --- |
| `registers` | | Every CPU register and flag |
| `set_register` | `name`, `value` | Change a register (a, f, af, bc, de, hl, ix, iy, sp, spl, sps, mbase, pc) |
| `read_memory` | `address`, `length` (16, at most 4096) | Bytes from flash or RAM as hex |
| `write_memory` | `address`, `hex` | Write bytes directly, without the CPU |
| `disassemble` | `address` (PC), `count` (20, at most 200) | eZ80 disassembly, the current instruction marked with `>` |
| `history` | `count` (32, at most 256) | The last executed instructions, oldest first: address, cycles, disassembly |
| `add_breakpoint` | `address`, `end`, `execute`, `read`, `write`, `condition`, `log`, `hit_target` | Stop when a range is executed (default), read or written. `condition` stops only when an expression holds; `log` records a message instead of stopping (a logpoint); `hit_target` stops from the Nth hit on |
| `remove_breakpoint` | `id` | Remove a breakpoint |
| `evaluate` | `expressions` | Evaluate expressions against the machine, each with value, hex and the symbol at that address |
| `run_until` | `condition`, `frames` (3600) | Run until an expression becomes true, checked after every instruction |
| `trace` | `count` (32, at most 2000), `show` | Execute instructions one by one; one line each with address, label, disassembly and the values of `show` expressions (default af, bc, de, hl) |
| `memory_diff` | `against` or `other_session`, `include_vram` | RAM (without VRAM unless asked) and registers compared with a snapshot or another session: changed ranges with before and after bytes and symbols |
| `run_tests` | `paths`, `rom`, `filter`, `artifacts` | Run `*.test.lua` files in a separate process and return the JSON report |
| `log` | `keep` | Messages recorded by logpoints, oldest first, then cleared |
| `load_symbols` | `path` | Load `name equ value` symbols (for example `ti84pceg.inc`) for addresses, expressions and disassembly |
| `breakpoints` | | List breakpoints and watchpoints with hit counts |
| `step` | `mode` (into, over, out) or `to` | Step one instruction, over a call, out of a call, or run to an address |
| `call_stack` | | Active calls, restarts and interrupts, innermost first |
| `console` | | Text printed with `dbg_printf` since the last call |
| `basic` | `step`, `reformat` | The running TI-BASIC program with the current line marked by `>` and source breakpoints by `*`; `step` runs to the next line, `reformat` splits statements on colons and indents blocks |
| `basic_breakpoint` | `line`, `program`, `remove` | Set or remove a source breakpoint (lines start at 1, the program defaults to the running one); `run` then stops with `basic_breakpoint` and the line |

### Expressions

Every `address`, `end` and `to` argument, breakpoint conditions, log messages, `evaluate` and `run_until` take the same expression language:

| Part | Examples |
| --- | --- |
| Numbers | `123`, `$D00000`, `0xD00000`, `%1010` |
| Registers | `a f b c d e h l i r af bc de hl ix iy ixh ixl iyh iyl sp spl sps pc mb af' bc' de' hl'` |
| Flags | `f.s f.z f.h f.pv f.n f.c` (0 or 1) |
| Memory | `[hl]` byte, `w[ix+3]` 16 bit, `l[sp]` 24 bit (return address on an ADL stack) |
| Machine | `cycles`, `instructions`, `frames`, `adl`, `halted` |
| In breakpoints | `hits` (this hit, counting from 1), `value` and `address` (the byte read or written by a watchpoint) |
| Symbols | Names loaded with `load_symbols`, for example `userMem + 5` |
| Operators | C precedence: `! ~ -`, `* / %`, `+ -`, `<< >>`, `< <= > >=`, `== !=`, `&`, `^`, `|`, `&&`, `||` |

Log messages put expressions in braces: `"hl={hl:x} a={a} hit {hits}"` (`:x` for hex). Mistakes come back with the column, for example `unknown name "foo" at column 6`.

Patterns that work well:

- Catch the 100th call of a routine: `add_breakpoint` with `address` the routine and `hit_target` 100.
- Trace a loop without stopping: a logpoint with `log` `"i={b} sum={hl:x}"`, `run`, then `log`.
- Find who corrupts a byte: a write watchpoint with `condition` `"value == 0"`, then `history` and `call_stack` when it stops.
- See what an action changed: `snapshot` named `before`, `press` keys, then `memory_diff` with `against` `before`.
- Wait for a state with no fixed address: `run_until` `"sp < $D1A000"` or `"[flags+9] & 4"`.

### Safety

| Tool | Arguments | What it does |
| --- | --- | --- |
| `sandbox` | `files`, `run`, `keys`, `seconds` (20, at most 600), `wall_seconds` (60) | Send files, run a program and report what it did, with a final screenshot |

Numbers accept decimal, `$7B`, `0x7B` or `7Bh`.

## Reading the screen as text

`screen_text` recognizes the TI-OS fonts on the rendered screen. At first use per ROM it asks the OS itself to draw every character of the large and small fonts on a scratch copy of the calculator, so the glyphs always match the OS version in use. Text is matched in any color on any background, including inverted menu selections. It covers the home screen, program output (`Disp`, `Output(`, `Text(` and error screens), menus, the mode screen and the status bar.

What to expect:

- One line per text row and font. The status bar is its own small-font line. Leading spaces are dropped; `positions: true` gives the pixel position instead.
- Gaps become spaces: exact for the fixed-width large font, approximate for the small font (two spaces usually mean separate menu options).
- TI symbols map to Unicode: `→` (store), `⁻` (negation), `θ`, `≤`, `≠`, `▶`, `ᴇ`, subscripts and so on. Cursors are left out.
- A blinking cursor or selection replaces what is under it on every other half second. `wait_for_text` handles that; a single `screen_text` call may land on either phase.
- Not read: MathPrint layouts (fractions, raised exponents come out as separate lines), graphs, icons and text drawn by programs with their own fonts (C and assembly programs that do not use the OS font routines). Use `screenshot` for those.

## Tips

- Key names: digits `0` to `9`, `add`, `sub`, `mul`, `div`, `power`, `neg`, `dot`, `comma`, `lparen`, `rparen`, `enter`, `clear`, `del`, `2nd`, `alpha`, `mode`, `math`, `apps`, `prgm`, `vars`, `stat`, `graph`, `trace`, `zoom`, `window`, `yequ`, `sto`, `ln`, `log`, `square`, `recip`, `sin`, `cos`, `tan`, `xton`, `on`, and the arrows `up`, `down`, `left`, `right`. Call `keys` for the list. Names are case insensitive.
- Letters need `alpha` first (or `2nd`, `alpha` to lock). `send_program` is usually faster than typing source.
- Keys are paced on purpose. TI-OS scans the keypad from a timer interrupt and debounces, so a key held for less than a scan, or pressed again before the OS released it, is lost. `press` waits until the OS is idle (the CPU halted in its key loop for two frames), holds each key 4 frames and leaves 4 frames between keys. Raise `hold_frames` and `gap_frames` for slow screens; use `key` with `down` for full manual control.
- The settle wait after `press` treats a screen that only toggles between two images (a blinking cursor) as settled.
- Everything is deterministic: the same ROM, state and inputs give the same cycles and screens. Snapshots are the cheapest way to retry from a known point.
- When a run stops early, the result names the reason (`breakpoint`, `watchpoint`, `condition`, `basic_breakpoint`, `reset`, `nmi`, ...). `history` then shows how the CPU got there.
- For repeatable checks of calculator software, write Lua tests and run them with `cebox test`; see [testing.md](testing.md).
