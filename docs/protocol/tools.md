# Tools

Every tool that `cebox serve` and `cebox mcp` offer, taken from the command registry in `cli/src/commands`. The two servers share this list. [JSON lines and MCP](json-lines.md) explains the envelope; this page explains each tool.

Each entry has the same parts: a signature line, a parameter table, the result, and one example request in JSON lines form. In MCP, send the same `arguments` to `tools/call` with the tool's name.

How to read the signatures:

- `name?: type` is optional, `name: type` is required.
- `integer` accepts a JSON number of at least 0, or a string: `123`, `$7B`, `0x7B` or `7Bh`. Address parameters (`address`, `end`, `to`) also accept a loaded symbol or an [expression](../reference/expressions.md) such as `"l[sp]"`.
- `boolean` parameters default to `false` when left out.
- `string[]` accepts a JSON array of strings, or one string split on commas.
- Every tool marked with `session?` works on that session, default `"main"`.
- A tool given an argument it does not know fails with `NAME does not take ARGUMENT`.

## At a glance

| Tool | Purpose |
| --- | --- |
| [`open`](#open) | Start a session from a ROM or a state file |
| [`close`](#close) | Close a session |
| [`sessions`](#sessions) | List sessions |
| [`reset`](#reset) | Press the reset button |
| [`save_state`](#save_state) | Write the whole calculator to a state file |
| [`snapshot`](#snapshot) | Keep an in-memory copy under a name |
| [`restore`](#restore) | Go back to a snapshot |
| [`fork`](#fork) | Copy a session into a new session |
| [`run`](#run) | Run for a time or until the screen settles |
| [`press`](#press) | Press keys in order and wait for the screen |
| [`key`](#key) | Hold or release one key without running |
| [`keys`](#keys) | List key names |
| [`launch`](#launch) | Run a program from the home screen |
| [`screen_text`](#screen_text) | Read the screen as text |
| [`wait_for_text`](#wait_for_text) | Run until text appears |
| [`screenshot`](#screenshot) | PNG of the screen and its hash |
| [`send_program`](#send_program) | Tokenize TI-BASIC, send it, optionally run it |
| [`make_program`](#make_program) | Tokenize TI-BASIC into a `.8xp` file |
| [`read_file`](#read_file) | List the variables in a `.8x*` file |
| [`send_file`](#send_file) | Send `.8x*`, `.8ek` and `.8eu` files |
| [`link_list`](#link_list) | List variables over the USB link |
| [`receive`](#receive) | Get a variable over the link |
| [`variables`](#variables) | List variables from the VAT |
| [`usb_attach`](#usb_attach) | Plug a device into the USB port |
| [`usb_detach`](#usb_detach) | Unplug it |
| [`usb_devices`](#usb_devices) | List host USB devices for passthrough |
| [`registers`](#registers) | Every CPU register and flag |
| [`set_register`](#set_register) | Change a register |
| [`read_memory`](#read_memory) | Read bytes as hex |
| [`write_memory`](#write_memory) | Write hex bytes |
| [`disassemble`](#disassemble) | eZ80 disassembly |
| [`history`](#history) | The last executed instructions |
| [`add_breakpoint`](#add_breakpoint) | Breakpoint, watchpoint or logpoint |
| [`remove_breakpoint`](#remove_breakpoint) | Remove a breakpoint |
| [`breakpoints`](#breakpoints) | List breakpoints |
| [`step`](#step) | Step into, over, out, or run to an address |
| [`call_stack`](#call_stack) | Active calls, restarts and interrupts |
| [`console`](#console) | Take `dbg_printf` output |
| [`evaluate`](#evaluate) | Evaluate expressions |
| [`run_until`](#run_until) | Run until an expression holds |
| [`trace`](#trace) | Execute and print instructions one by one |
| [`log`](#log) | Read logpoint messages |
| [`load_symbols`](#load_symbols) | Load symbols from an include file |
| [`basic`](#basic) | Show or step the running TI-BASIC program |
| [`basic_breakpoint`](#basic_breakpoint) | Set or remove a TI-BASIC source breakpoint |
| [`memory_diff`](#memory_diff) | Compare RAM and registers with a snapshot or session |
| [`arm_status`](#arm_status) | ARM coprocessor: state of the coprocessor |
| [`arm_registers`](#arm_registers) | ARM coprocessor: registers, flags and interrupts |
| [`arm_set_register`](#arm_set_register) | ARM coprocessor: change a register |
| [`arm_read_memory`](#arm_read_memory) | ARM coprocessor: read its memory |
| [`arm_write_memory`](#arm_write_memory) | ARM coprocessor: write its memory |
| [`arm_disassemble`](#arm_disassemble) | ARM coprocessor: Thumb disassembly |
| [`arm_add_breakpoint`](#arm_add_breakpoint) | ARM coprocessor: breakpoint, watchpoint or logpoint |
| [`arm_remove_breakpoint`](#arm_remove_breakpoint) | ARM coprocessor: remove a breakpoint |
| [`arm_breakpoints`](#arm_breakpoints) | ARM coprocessor: list breakpoints |
| [`arm_step`](#arm_step) | ARM coprocessor: step it |
| [`arm_history`](#arm_history) | ARM coprocessor: last instructions and calls |
| [`arm_load_firmware`](#arm_load_firmware) | ARM coprocessor: load firmware from a file |
| [`arm_save_flash`](#arm_save_flash) | ARM coprocessor: save its flash to a file |
| [`arm_reset`](#arm_reset) | ARM coprocessor: pulse its reset line |
| [`run_tests`](#run_tests) | Run `*.test.lua` files and return the report |
| [`sandbox`](#sandbox) | Run a program and report what it did |

The `help` command lists the same tools with their parameters. It is not part of `tools/list`.

## Shared result shapes

### Status

Many tools return a status object:

| Field | Type | Meaning |
| --- | --- | --- |
| `pc` | string | Program counter, 6 hex digits |
| `frames` | integer | 60 Hz frames since power on |
| `cycles` | integer | CPU cycles since power on |
| `seconds` | number | `frames / 60` |
| `screen_hash` | string | 16 hex digit FNV-1a hash of the screen pixels |

### Stop

Tools that run emulation say why they stopped with a `stopped` field and extra fields per reason:

| `stopped` | Extra fields | Meaning |
| --- | --- | --- |
| `limit` | | The time or count ran out |
| `step` | | One instruction was stepped |
| `breakpoint` | `id`, `address` | An execute breakpoint hit |
| `watchpoint` | `id`, `address`, `access` (`read`, `write`, `execute`), `value` (2 hex digits) | A read or write watchpoint hit |
| `port` | `port` (4 hex digits), `access`, `value` | A port watch hit |
| `condition` | | A `run_until` condition became true |
| `basic_breakpoint` | `line` (from 1) | A TI-BASIC program entered a source breakpoint line |
| `reset` | | The calculator reset |
| `nmi` | | A non-maskable interrupt |
| `software` | `command` | A program asked for a stop through the debug ports |
| `interrupted` | | The run was interrupted |
| `arm_step` | | The ARM coprocessor was stepped |
| `arm_breakpoint` | `id`, `address` (8 hex digits) | An ARM execute breakpoint hit |
| `arm_watchpoint` | `id`, `address`, `access`, `value` | An ARM read or write watchpoint hit |
| `arm_fault` | | The ARM took a HardFault and `stop_on_fault` is set |
| `arm_reset` | `cause` | The ARM reset itself and `stop_on_reset` is set |

Addresses in results are 6 hex digit strings without a prefix.

## Sessions and state

### open

`open {rom?: string, state?: string, no_boot?: boolean, revision?: string, arm_firmware?: string, session?: string} -> {session, status, coprocessor?}`

Start a calculator session from a ROM image or from a CEbox state file. From a ROM it boots for 4 emulated seconds and lands on the home screen. Opening a name that is already in use replaces that session.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `rom` | string | | Path to a TI-84 Plus CE ROM, at most 4 MiB |
| `state` | string | | Path to a CEbox state file, at most 8 MiB |
| `no_boot` | boolean | `false` | With `rom`: do not run the 4 boot seconds |
| `revision` | string | from the boot code | With `rom`: hardware revision, `pre-a`, `i` or `m` |
| `arm_firmware` | string | | Firmware for the [ARM coprocessor](../reference/coprocessor.md) of a Python edition |
| `session` | string | `"main"` | Name of the new session |

Give exactly one of `rom` and `state`.

Result: `session` (the name) and [`status`](#status).

```json
{"id": 1, "command": "open", "arguments": {"rom": "rom.rom"}}
```

### close

`close {session?: string} -> {closed}`

Close a session and free it.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session to close |

Result: `closed`, the name.

```json
{"id": 2, "command": "close", "arguments": {"session": "b"}}
```

### sessions

`sessions {} -> {sessions: [{session, status, snapshots}]}`

List open sessions with their status and snapshot names. Takes no parameters.

Result: `sessions`, a list of objects with `session` (name), [`status`](#status) and `snapshots` (list of names).

```json
{"id": 3, "command": "sessions"}
```

### reset

`reset {session?: string} -> status`

Reset the calculator like pressing the reset button.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

Result: [status](#status).

```json
{"id": 4, "command": "reset"}
```

### save_state

`save_state {path: string, session?: string} -> {saved}`

Save the whole calculator (CPU, RAM, flash, hardware) to a CEbox state file. `open` with `state`, `cebox.open{state=...}` in Lua and the desktop app load it.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | required | File to write |
| `session` | string | `"main"` | Session |

Result: `saved`, the path.

```json
{"id": 5, "command": "save_state", "arguments": {"path": "before.cebox"}}
```

### snapshot

`snapshot {name: string, session?: string} -> {snapshot}`

Keep an in-memory copy of the calculator under a name, to [`restore`](#restore) later or compare with [`memory_diff`](#memory_diff). Saving under an existing name replaces it. A session keeps at most 64 snapshots.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Snapshot name |
| `session` | string | `"main"` | Session |

Result: `snapshot`, the name.

```json
{"id": 6, "command": "snapshot", "arguments": {"name": "before"}}
```

### restore

`restore {name: string, session?: string} -> status`

Go back to a named snapshot. The snapshot stays and can be restored again.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Snapshot name |
| `session` | string | `"main"` | Session |

Result: [status](#status) after restoring.

```json
{"id": 7, "command": "restore", "arguments": {"name": "before"}}
```

### fork

`fork {name: string, session?: string} -> {session}`

Copy a session into a new session, to try something without losing the original. Snapshots and symbols are not copied.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Name of the new session |
| `session` | string | `"main"` | Session to copy |

Result: `session`, the new name.

```json
{"id": 8, "command": "fork", "arguments": {"name": "experiment"}}
```

## Running and input

### run

`run {frames?: integer, milliseconds?: integer, cycles?: integer, instructions?: integer, until_stable?: boolean, session?: string} -> stop + status`

Run emulation for a time, or until the screen stops changing. Stops early at breakpoints and says why.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `frames` | integer | | Number of 60 Hz frames, at most 108000 (30 minutes) per call |
| `milliseconds` | integer | | Emulated time, rounded up to frames. Ignored when `frames` is given |
| `cycles` | integer | | CPU cycles |
| `instructions` | integer | | Instructions |
| `until_stable` | boolean | `false` | Run until the screen has settled, at most `frames` (default 3600) |
| `session` | string | `"main"` | Session |

Give at least one limit or `until_stable`. When several limits are given, the first one reached stops the run. With `until_stable`, the screen counts as settled when the last 45 frames show at most two different images (a blinking cursor still counts).

Result without `until_stable`: the [stop](#stop) fields plus `status`. With `until_stable`: the [status](#status) fields plus `stable` (`true` if it settled before the limit).

```json
{"id": 9, "command": "run", "arguments": {"frames": 120}}
```

### press

`press {keys: string[], hold_frames?: integer, gap_frames?: integer, no_wait?: boolean, session?: string} -> status`

Press calculator keys in order, each held and released. Before each key it waits until the OS is idle. Then, unless `no_wait`, it waits up to 10 seconds for the screen to settle, so the next read sees the result. Key names are in [Key names](../reference/keys.md).

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `keys` | string[] | required | Key names, for example `["2nd", "mode"]` |
| `hold_frames` | integer | `4` | Frames each key is held |
| `gap_frames` | integer | `4` | Frames between keys |
| `no_wait` | boolean | `false` | Return right away instead of waiting for the screen to settle |
| `session` | string | `"main"` | Session |

Every name is checked before any key is pressed. Result: [status](#status), plus `stable` unless `no_wait`.

```json
{"id": 10, "command": "press", "arguments": {"keys": ["2", "add", "2", "enter"]}}
```

### key

`key {key: string, down?: boolean, session?: string} -> {key, down}`

Hold or release one key without running emulation. Use it with [`run`](#run) for full control over timing.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `key` | string | required | Key name |
| `down` | boolean | `false` | `true` to hold, `false` to release |
| `session` | string | `"main"` | Session |

Result: `key` (the canonical name) and `down`.

```json
{"id": 11, "command": "key", "arguments": {"key": "enter", "down": true}}
```

### keys

`keys {} -> {keys}`

List every calculator key name. Takes no parameters.

Result: `keys`, a list of the 50 names in [Key names](../reference/keys.md).

```json
{"id": 12, "command": "keys"}
```

### launch

`launch {program: string, session?: string} -> status`

Run a program that is already on the calculator, from the home screen. It presses `clear`, `clear`, `prgm`, moves down to the program, presses `enter` twice, then waits up to 30 frames for the program to start. The name is case insensitive.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `program` | string | required | Program name, for example `HELLO` |
| `session` | string | `"main"` | Session |

Result: [status](#status). Fails with `there is no program named NAME on the calculator` when it is missing.

```json
{"id": 13, "command": "launch", "arguments": {"program": "HELLO"}}
```

## Screen

### screen_text

`screen_text {positions?: boolean, session?: string} -> {lines}`

Read the text on the screen as lines, from the TI-OS large and small fonts, in any colors. Cheaper than a screenshot. How it works and what it cannot read: [Reading the screen as text](screen-text.md).

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `positions` | boolean | `false` | Return objects with position and font instead of plain strings |
| `session` | string | `"main"` | Session |

Result: `lines`, a list of strings. With `positions`, a list of `{text, x, y, font}` where `font` is `large` or `small`.

```json
{"id": 14, "command": "screen_text", "arguments": {"positions": true}}
```

### wait_for_text

`wait_for_text {text: string, frames?: integer, session?: string} -> {found, frames, seconds, lines, status, stop?}`

Run emulation frame by frame until the text appears inside one screen line, or the frame budget runs out. Stops early at breakpoints.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `text` | string | required | Text to find inside one line, case sensitive, at least one character |
| `frames` | integer | `600` | Most frames to run, at most 36000 |
| `session` | string | `"main"` | Session |

Result:

| Field | Meaning |
| --- | --- |
| `found` | Whether the text is on the screen |
| `frames` | Frames run |
| `seconds` | The same in emulated seconds |
| `lines` | The screen text at the end |
| `status` | [Status](#status) |
| `stop` | [Stop](#stop) fields, only when a breakpoint or other event ended the wait |

```json
{"id": 15, "command": "wait_for_text", "arguments": {"text": "Done", "frames": 1200}}
```

### screenshot

`screenshot {path?: string, text?: boolean, session?: string} -> {screen_hash, lines?, path?} + PNG`

Return the screen as a 320 by 240 PNG image and its hash, optionally saving the file.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | | File to save the PNG to |
| `text` | boolean | `false` | Also return the screen text lines |
| `session` | string | `"main"` | Session |

Result: `screen_hash`, `lines` when `text` is set, `path` when saved. The image comes as `png_base64` in JSON lines and as an `image` content item in MCP.

```json
{"id": 16, "command": "screenshot", "arguments": {"text": true}}
```

## Programs, variables and files

### send_program

`send_program {name: string, source: string, run?: boolean, archive?: boolean, protected?: boolean, session?: string} -> {sent, bytes, running}`

Tokenize TI-BASIC source, send it as a program over the emulated USB link, and optionally run it. Usually faster than typing the program with keys.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Program name, 1 to 8 letters and digits, starting with a letter. Converted to upper case |
| `source` | string | required | TI-BASIC source, one command per line, `->` or `→` for store |
| `run` | boolean | `false` | Run it from the home screen after sending |
| `archive` | boolean | `false` | Store it in the archive |
| `protected` | boolean | `false` | Make it a protected program |
| `session` | string | `"main"` | Session |

The tokenized program may be at most 65533 bytes. Result: `sent` (the name), `bytes` (variable size) and `running`.

```json
{"id": 17, "command": "send_program", "arguments": {"name": "HELLO", "source": "Disp \"HELLO\"\n6*7->B", "run": true}}
```

### make_program

`make_program {name: string, source: string, path: string, protected?: boolean} -> {path, bytes}`

Tokenize TI-BASIC source into a `.8xp` file without a session.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Program name, 1 to 8 letters and digits, starting with a letter |
| `source` | string | required | TI-BASIC source, one command per line |
| `path` | string | required | Where to write the `.8xp` file |
| `protected` | boolean | `false` | Make it a protected program |

Result: `path` and `bytes` (variable size).

```json
{"id": 18, "command": "make_program", "arguments": {"name": "HELLO", "source": "Disp \"HELLO\"", "path": "HELLO.8xp"}}
```

### read_file

`read_file {path: string} -> {variables}`

Read a `.8x*` file (at most 4 MiB) and list its variables. TI-BASIC programs come back as source text. No session needed.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | required | The `.8x*` file |

Result: `variables`, a list of `{name, type, archived, bytes}`. Programs also have `source`, or `compiled: true` for C, ICE and assembly programs.

```json
{"id": 19, "command": "read_file", "arguments": {"path": "HELLO.8xp"}}
```

### send_file

`send_file {paths: string[], archive?: boolean, session?: string} -> {sent}`

Send `.8x*` variables, `.8ek` apps and `.8eu` OS files over the emulated USB link, like TI Connect CE. Flash files go first, then variables.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `paths` | string[] | required | Files to send |
| `archive` | boolean | `false` | Store variables in the archive instead of RAM |
| `session` | string | `"main"` | Session |

Result: `sent`, the names sent. Refused while a USB device is plugged in.

```json
{"id": 20, "command": "send_file", "arguments": {"paths": ["GAME.8xp", "GAMEDATA.8xv"]}}
```

### link_list

`link_list {session?: string} -> {variables}`

List variables through the USB link, the way a computer sees them.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

Result: `variables`, a list of `{name, type, size, archived}`.

```json
{"id": 21, "command": "link_list"}
```

### receive

`receive {name: string, path?: string, session?: string} -> {name, type, bytes, source?, compiled?, path?}`

Get a variable from the calculator over the link.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Variable name as `link_list` shows it, case insensitive |
| `path` | string | | Save it as a `.8x*` file |
| `session` | string | `"main"` | Session |

Result: `name`, `type`, `bytes`; for programs `source` or `compiled: true`; `path` when saved.

```json
{"id": 22, "command": "receive", "arguments": {"name": "HELLO", "path": "out/HELLO.8xp"}}
```

### variables

`variables {session?: string} -> {variables}`

List variables on the calculator from the VAT: programs, appvars, reals with values, lists and so on.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

Result: `variables`, a list of `{name, type, archived, address}` plus `value` (the number as text) for reals, or `size` for everything else.

```json
{"id": 23, "command": "variables"}
```

## USB devices

### usb_attach

`usb_attach {device: string, path?: string, aliases?: string[], bridge?: string, address?: string, gateway?: string, dns?: string, session?: string} -> {attached, skipped}`

Plug a device into the calculator's USB port. See [Networking](../reference/networking.md) for the network devices.

| `device` | What it is | `path` |
| --- | --- | --- |
| `ethernet` | CDC-ECM Ethernet adapter, the calculator is USB host | not used |
| `wifi` | lwIP-CE ESP32 Wi-Fi bridge, the calculator is the USB device | not used |
| `disk` | Mass storage from a raw disk image with an MBR partition | the image file |
| `folder` | A host folder shown as a FAT32 stick | the folder |
| `passthrough` | A real USB device on this computer | `vid:pid` or `bus-port`, as `usb_devices` lists them |

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `device` | string | required | `ethernet`, `wifi`, `disk`, `folder` or `passthrough` |
| `path` | string | | Image file, folder, or `vid:pid` / `bus-port` |
| `aliases` | string[] | | `guest=host` IPv4 pairs for the NAT, applied after `CEBOX_ALIASES` |
| `bridge` | string | | `host:port` that receives and sends raw Ethernet frames as UDP datagrams instead of the NAT. An empty datagram announces the bridge |
| `address` | string | | With `bridge`: `address/prefix` that CEbox leases over DHCP itself |
| `gateway` | string | | With `address`: the router and DHCP server address |
| `dns` | string | | With `address`: the DNS server |
| `session` | string | `"main"` | Session |

The NAT gives the calculator 10.0.2.15 over DHCP; 10.0.2.2 is this computer and 10.0.2.3 answers DNS. A shared folder is a snapshot taken when it is plugged in, and the calculator's changes reach the folder when a program closes the drive, on unplug, or when CEbox closes. Long names show as 8.3 names on the calculator. Passthrough on Linux needs a udev rule that gives you access to the device.

Result: `attached` (the device) and `skipped` (for `folder`, messages about entries that could not be shown).

```json
{"id": 24, "command": "usb_attach", "arguments": {"device": "ethernet", "aliases": ["192.168.84.1=127.0.0.1"]}}
```

### usb_detach

`usb_detach {session?: string} -> {detached}`

Unplug whatever is in the USB port. A shared folder is saved to the host first.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

Result: `detached`, `true` if something was plugged in.

```json
{"id": 25, "command": "usb_detach"}
```

### usb_devices

`usb_devices {} -> {devices}`

List USB devices on this computer that `passthrough` can use. Hubs are left out. Takes no parameters.

Result: `devices`, a list of strings: `vid:pid`, `bus-ports` and the product name, in the form `1234:5678  1-2  Product name`.

```json
{"id": 26, "command": "usb_devices"}
```

## Debugging

### registers

`registers {session?: string} -> registers`

Read every CPU register and the flags.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

Result:

| Field | Type | Meaning |
| --- | --- | --- |
| `af`, `sps` | string | 4 hex digits |
| `bc`, `de`, `hl`, `ix`, `iy`, `spl`, `pc` | string | 6 hex digits |
| `af'` | string | 4 hex digits |
| `bc'`, `de'`, `hl'` | string | 6 hex digits |
| `i` | string | 4 hex digits |
| `r`, `mbase` | string | 2 hex digits |
| `adl`, `madl`, `ief1`, `halted` | boolean | Mode and interrupt state |
| `flags` | string | `SZHPNC`, upper case when set, lower case when clear, for example `sZhpnC` |

```json
{"id": 27, "command": "registers"}
```

### set_register

`set_register {name: string, value: integer, session?: string} -> registers`

Change a CPU register.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | `a`, `f`, `af`, `bc`, `de`, `hl`, `ix`, `iy`, `sp` (same as `spl`), `spl`, `sps`, `mbase` or `pc`, case insensitive |
| `value` | integer | required | New value, a number or a hex string like `$D00000`. 24 bit registers keep the low 24 bits |
| `session` | string | `"main"` | Session |

Setting `pc` jumps there in the current mode. Result: the [registers](#registers) object.

```json
{"id": 28, "command": "set_register", "arguments": {"name": "hl", "value": "$D1A881"}}
```

### read_memory

`read_memory {address: integer, length?: integer, session?: string} -> {address, hex}`

Read bytes from flash or RAM as hex, without disturbing the machine.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer | required | Start address, for example `$D1A881`, a symbol or an expression |
| `length` | integer | `16` | Bytes to read, 1 to 4096 |
| `session` | string | `"main"` | Session |

Result: `address` (6 hex digits) and `hex` (two upper case hex digits per byte).

```json
{"id": 29, "command": "read_memory", "arguments": {"address": "userMem", "length": 32}}
```

### write_memory

`write_memory {address: integer, hex: string, session?: string} -> {written}`

Write bytes into RAM or flash directly, without the CPU.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer | required | Start address |
| `hex` | string | required | Bytes as hex, for example `"3E05C9"`. Whitespace is ignored. At most 4096 bytes |
| `session` | string | `"main"` | Session |

Result: `written`, the number of bytes.

```json
{"id": 30, "command": "write_memory", "arguments": {"address": "$D00000", "hex": "3E 05 C9"}}
```

### disassemble

`disassemble {address?: integer, count?: integer, session?: string} -> {listing}`

Disassemble eZ80 instructions in the current mode, from the PC by default. Loaded symbols label addresses.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer | the PC | Start address |
| `count` | integer | `20` | Instructions, at most 200 (larger values are capped) |
| `session` | string | `"main"` | Session |

Result: `listing`, one line per instruction: a `>` on the current instruction, the address, the bytes, and the instruction text.

```json
{"id": 31, "command": "disassemble", "arguments": {"count": 10}}
```

### history

`history {count?: integer, session?: string} -> {history}`

List the last executed instructions, oldest first, with their cycle counts.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `count` | integer | `32` | Instructions, at most 256 (larger values are capped) |
| `session` | string | `"main"` | Session |

Result: `history`, one line per instruction: address, cycles taken, disassembly.

```json
{"id": 32, "command": "history", "arguments": {"count": 64}}
```

### add_breakpoint

`add_breakpoint {address: integer, end?: integer, execute?: boolean, read?: boolean, write?: boolean, condition?: string, log?: string, hit_target?: integer, session?: string} -> {id, breakpoint}`

Stop emulation when an address range is executed, read or written. Execute is the default when none of the three is set. Add a condition to stop only when it holds, a log message to record values without stopping (a logpoint, read with [`log`](#log)), or a hit target to stop from the Nth hit on.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer | required | Start address: `123`, `$D00000`, `0xD00000`, a symbol or an expression such as `"l[sp]"` (evaluated once, now) |
| `end` | integer | the start | Last address of the range, inclusive |
| `execute` | boolean | `false` | Stop before executing |
| `read` | boolean | `false` | Stop on reads (a watchpoint) |
| `write` | boolean | `false` | Stop on writes (a watchpoint) |
| `condition` | string | | [Expression](../reference/expressions.md) that must be true, for example `"a == 5 && [hl] != 0"` or `"value > $7F"` for watchpoints |
| `log` | string | | Record this message instead of stopping. `{expression}` and `{expression:x}` fill in values, for example `"hl={hl:x} a={a}"` |
| `hit_target` | integer | `0` | Stop only from this hit on. Only hits where the condition held are counted |
| `session` | string | `"main"` | Session |

Result: `id` and `breakpoint`, the same object [`breakpoints`](#breakpoints) lists.

```json
{"id": 33, "command": "add_breakpoint", "arguments": {"address": "$D1A881", "end": "$D1A889", "write": true, "condition": "value == 0"}}
```

### remove_breakpoint

`remove_breakpoint {id: integer, session?: string} -> {removed}`

Remove a breakpoint by id.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `id` | integer | required | Breakpoint id |
| `session` | string | `"main"` | Session |

Result: `removed`, the id. Fails with `there is no breakpoint ID` when it does not exist.

```json
{"id": 34, "command": "remove_breakpoint", "arguments": {"id": 1}}
```

### breakpoints

`breakpoints {session?: string} -> {breakpoints}`

List breakpoints and watchpoints with their hit counts.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

Result: `breakpoints`, a list of objects:

| Field | Meaning |
| --- | --- |
| `id` | Breakpoint id |
| `start`, `end` | Range, 6 hex digits |
| `read`, `write`, `execute` | Which accesses trigger it |
| `enabled` | Whether it is active |
| `hits` | Hits so far (where the condition held) |
| `condition` | Condition text or `null` |
| `log` | Log message text or `null` |
| `hit_target` | Hit target, `0` for none |

```json
{"id": 35, "command": "breakpoints"}
```

### step

`step {mode?: string, to?: integer, session?: string} -> stop + registers + status`

Step one instruction (`into`), over a call (`over`), out of the current call (`out`), or run to an address (`to`). Stepping over, out or to an address runs at most 2,880,000,000 cycles (one emulated minute at 48 MHz) and stops early at breakpoints.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `mode` | string | `into` | `into`, `over` or `out` |
| `to` | integer | | Run until this address is reached. Wins over `mode` |
| `session` | string | `"main"` | Session |

Result: the [stop](#stop) fields, `registers` (the [registers](#registers) object) and `status`.

```json
{"id": 36, "command": "step", "arguments": {"mode": "over"}}
```

### call_stack

`call_stack {session?: string} -> {frames}`

Show active calls, restarts and interrupts, innermost first.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

Result: `frames`, a list of `{kind, target, return, stack}`. `kind` is `Call`, `Restart`, `Interrupt` or `NonMaskable`; the addresses are 6 hex digits.

```json
{"id": 37, "command": "call_stack"}
```

### console

`console {session?: string} -> {output, errors}`

Take the text programs printed with `dbg_printf` (debug output and errors) since the last call. The text is removed once read.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

Result: `output` and `errors`, both strings.

```json
{"id": 38, "command": "console"}
```

### evaluate

`evaluate {expressions: string[], session?: string} -> {results}`

Evaluate [expressions](../reference/expressions.md) against the machine: registers, flags, memory, `cycles`, `instructions`, `frames`, loaded symbols and C operators.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `expressions` | string[] | required | 1 to 64 expressions, for example `["hl", "l[$D0257B]", "a == 5 && f.z"]` |
| `session` | string | `"main"` | Session |

Result: `results`, one object per expression: `expression`, `value` (a number), `hex` (the value masked to 24 bits, in hex) and `symbol` (the symbol at that address or `null`). An expression that does not parse gives `{expression, error}` instead, and the others still run.

```json
{"id": 39, "command": "evaluate", "arguments": {"expressions": ["hl", "l[sp]"]}}
```

### run_until

`run_until {condition: string, frames?: integer, session?: string} -> stop + status`

Run until an expression becomes true, checked after every instruction, or until a breakpoint or the frame limit. Slower than `run`; use it to catch a state that has no fixed address.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `condition` | string | required | Expression, for example `"[$D00000] == 1"` or `"sp < $D1A000"` |
| `frames` | integer | `3600` | Frame limit (one emulated minute), at most 216000 |
| `session` | string | `"main"` | Session |

Result: the [stop](#stop) fields (`condition` when it became true, `limit` when it never did) plus `status`.

```json
{"id": 40, "command": "run_until", "arguments": {"condition": "sp < $D1A000"}}
```

### trace

`trace {count?: integer, show?: string[], session?: string} -> stop + {trace} + status`

Execute instructions one at a time and return one line each: address, label, disassembly and the values of chosen expressions before the instruction runs. Stops early at breakpoints. The quickest way to see what a routine does.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `count` | integer | `32` | Instructions, 1 to 2000 |
| `show` | string[] | `["af", "bc", "de", "hl"]` | Expressions to print on each line, at most 64 |
| `session` | string | `"main"` | Session |

Result: the [stop](#stop) fields (`step` when all instructions ran), `trace` (the lines joined with newlines) and `status`. Values print in hex as `name=VALUE`.

```json
{"id": 41, "command": "trace", "arguments": {"count": 50, "show": ["a", "hl", "[hl]"]}}
```

### log

`log {keep?: boolean, session?: string} -> {entries, dropped}`

Read the messages logpoints recorded, oldest first. They are removed unless `keep` is set.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `keep` | boolean | `false` | Leave the entries in place |
| `session` | string | `"main"` | Session |

Result: `entries`, a list of `{breakpoint, pc, cycles, text}`, and `dropped`, how many older entries were dropped because the log keeps at most 10,000.

```json
{"id": 42, "command": "log"}
```

### load_symbols

`load_symbols {path: string, session?: string} -> {loaded, total}`

Load symbols from an include file of `name equ value` or `name := value` lines, such as `ti84pceg.inc` or a program's own equates (at most 16 MiB). Addresses and expressions can then use the names, and disassembly shows them. The forms understood are listed in [Expressions](../reference/expressions.md#symbols).

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | required | Include file |
| `session` | string | `"main"` | Session |

Result: `loaded` (symbols in this file) and `total` (symbols in the session).

```json
{"id": 43, "command": "load_symbols", "arguments": {"path": "ti84pceg.inc"}}
```

### basic

`basic {step?: boolean, reformat?: boolean, session?: string} -> {running, program?, line?, offset?, listing?, stop?}`

Show the running TI-BASIC program with the current line marked, and optionally step to the next line.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `step` | boolean | `false` | Run until the program reaches another line (at most one emulated minute) |
| `reformat` | boolean | `false` | Split statements on colons and indent blocks, keeping source line numbers |
| `session` | string | `"main"` | Session |

Result when no program runs: `running: false`, plus `stop` after a step. Otherwise:

| Field | Meaning |
| --- | --- |
| `running` | `true` |
| `program` | Program name |
| `line` | Current line, from 1 |
| `offset` | Byte offset in the program |
| `listing` | The program, one line each: `>` marks the current line, `*` a source breakpoint, then the line number and text |
| `stop` | [Stop](#stop) fields, after a step |

```json
{"id": 44, "command": "basic", "arguments": {"step": true}}
```

### basic_breakpoint

`basic_breakpoint {line: integer, program?: string, remove?: boolean, session?: string} -> {breakpoints}`

Set or remove a TI-BASIC source breakpoint. Running then stops with `basic_breakpoint` and the line when the program enters that line.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `line` | integer | required | Source line, from 1 |
| `program` | string | the running program | Program name, case insensitive |
| `remove` | boolean | `false` | Remove instead of set |
| `session` | string | `"main"` | Session |

Result: `breakpoints`, every TI-BASIC breakpoint as `{program, line}`.

```json
{"id": 45, "command": "basic_breakpoint", "arguments": {"program": "HELLO", "line": 2}}
```

### memory_diff

`memory_diff {against?: string, other_session?: string, include_vram?: boolean, session?: string} -> {changed_bytes, ranges, shown, registers, cycles, compared_bytes}`

Compare RAM and registers with a snapshot of this session, or with another session. Take a snapshot, act (press keys, run), then diff to see exactly what changed.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `against` | string | | Snapshot name to compare with |
| `other_session` | string | | Session to compare with instead of a snapshot |
| `include_vram` | boolean | `false` | Also compare VRAM at $D40000 |
| `session` | string | `"main"` | Session |

Give exactly one of `against` and `other_session`. The snapshot or other session is "before", this session is "after".

Result:

| Field | Meaning |
| --- | --- |
| `changed_bytes` | Bytes that differ |
| `ranges` | Number of changed ranges. Changes within 4 bytes of each other merge into one range |
| `shown` | Up to 200 ranges as `{address, length, symbol, before, after}`; `before` and `after` show at most 32 bytes in hex |
| `registers` | Changed registers among `af bc de hl ix iy spl pc`, as `"OLD -> NEW"` |
| `cycles` | Cycles between the two |
| `compared_bytes` | Bytes of RAM compared |

```json
{"id": 46, "command": "memory_diff", "arguments": {"against": "before"}}
```

## ARM coprocessor

For ROMs of the [Python editions](../reference/coprocessor.md). On other calculators these tools fail. Addresses are 32 bits wide, and results show them as 8 hex digits.

### arm_status

`arm_status {stop_on_fault?: boolean, stop_on_reset?: boolean, session?: string}`

What the chip is doing. The two arguments change whether emulation stops when the ARM takes a HardFault or resets itself; left out, they stay as they are.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `stop_on_fault` | boolean | unchanged | Stop when the ARM takes a HardFault |
| `stop_on_reset` | boolean | unchanged | Stop when the ARM resets itself |
| `session` | string | `"main"` | Session |

Result: `mode` (`off`, `bootloader`, `running`, `sleeping` or `locked up`), `pc`, `cycles`, `instructions`, `firmware` (whether there is any), `bootloader` (`built in` or `flash`), `last_reset`, `resets` and `watchdog_resets` (only those the chip caused itself), `faults`, `last_fault` (`{pc, reason}`), `flash_erases`, `flash_writes`, `spi_frames`, `unmodelled_accesses` with `last_unmodelled`, and the two stop settings.

```json
{"id": 49, "command": "arm_status", "arguments": {"stop_on_fault": true}}
```

### arm_registers

`arm_registers {session?: string}`

Read every register.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

Result: `r0` to `r12`, `sp`, `lr`, `pc`, `psr`, `msp`, `psp`, `vtor`, `interrupts_enabled` and `interrupts_pending` as 8 hex digits, `flags` (upper case when set, such as `nZCv`), `primask`, `control` and `exception` (0 outside a handler).

```json
{"id": 50, "command": "arm_registers", "arguments": {}}
```

### arm_set_register

`arm_set_register {name: string, value: integer, session?: string}`

Change one register.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | `r0` to `r12`, `sp`, `lr`, `pc`, `msp`, `psp`, `psr` (flags) or `primask` |
| `value` | integer | required | 32 bit value |
| `session` | string | `"main"` | Session |

```json
{"id": 51, "command": "arm_set_register", "arguments": {"name": "r0", "value": "$1234"}}
```

### arm_read_memory

`arm_read_memory {address: integer, length?: integer, session?: string}`

Read memory without side effects. Flash starts at 0, RAM at `$20000000`, peripherals at `$40000000`, system registers at `$E000E000`.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer | required | First address, or an expression such as `"arm_sp"` |
| `length` | integer | `16` | Bytes, at most 4096 |
| `session` | string | `"main"` | Session |

```json
{"id": 52, "command": "arm_read_memory", "arguments": {"address": "$20000000", "length": 64}}
```

### arm_write_memory

`arm_write_memory {address: integer, hex: string, session?: string}`

Write flash or RAM directly, or one peripheral register of 1, 2 or 4 bytes with its normal side effects.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer | required | First address, or an expression |
| `hex` | string | required | Bytes, lowest address first |
| `session` | string | `"main"` | Session |

```json
{"id": 53, "command": "arm_write_memory", "arguments": {"address": "$20000100", "hex": "01000000"}}
```

### arm_disassemble

`arm_disassemble {address?: integer, count?: integer, session?: string}`

Disassemble Thumb code.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer | the ARM `pc` | First instruction |
| `count` | integer | `20` | Instructions, at most 200 |
| `session` | string | `"main"` | Session |

```json
{"id": 54, "command": "arm_disassemble", "arguments": {"count": 10}}
```

### arm_add_breakpoint

`arm_add_breakpoint {address: integer, end?: integer, read?: boolean, write?: boolean, execute?: boolean, condition?: string, log?: string, hit_target?: integer, session?: string}`

Like [`add_breakpoint`](#add_breakpoint), for the ARM. Without `read`, `write` or `execute` it stops before the instruction at `address` runs. Watchpoints see the whole value, up to 32 bits.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer | required | First address, or an expression |
| `end` | integer | `address` | Last address |
| `read` | boolean | `false` | Stop on reads |
| `write` | boolean | `false` | Stop on writes |
| `execute` | boolean | `true` when nothing else is set | Stop before execution |
| `condition` | string |  | Only stop when this [expression](../reference/expressions.md) is true |
| `log` | string |  | Record this message instead of stopping. It appears in [`log`](#log) with `arm` set to `true` |
| `hit_target` | integer | `0` | Only stop from this hit on |
| `session` | string | `"main"` | Session |

```json
{"id": 55, "command": "arm_add_breakpoint", "arguments": {"address": "$2100", "condition": "arm_r0 == 5"}}
```

### arm_remove_breakpoint

`arm_remove_breakpoint {id: integer, session?: string}`

Remove an ARM breakpoint or watchpoint.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `id` | integer | required | From `arm_add_breakpoint` |
| `session` | string | `"main"` | Session |

```json
{"id": 56, "command": "arm_remove_breakpoint", "arguments": {"id": 1}}
```

### arm_breakpoints

`arm_breakpoints {session?: string}`

List ARM breakpoints and watchpoints with their hits.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

```json
{"id": 57, "command": "arm_breakpoints", "arguments": {}}
```

### arm_step

`arm_step {mode?: string, count?: integer, to?: integer, session?: string}`

Step the ARM. The eZ80 keeps running beside it. Stops with `limit` when the chip is off or in the built-in bootloader.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `mode` | string | `into` | `into`, `over` or `out` |
| `count` | integer | `1` | Instructions, for `into` |
| `to` | integer |  | Run until this address instead |
| `session` | string | `"main"` | Session |

```json
{"id": 58, "command": "arm_step", "arguments": {"mode": "over"}}
```

### arm_history

`arm_history {count?: integer, session?: string}`

The last instructions with their cycles, and the call stack with exceptions.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `count` | integer | `32` | Instructions, at most 256 |
| `session` | string | `"main"` | Session |

```json
{"id": 59, "command": "arm_history", "arguments": {"count": 50}}
```

### arm_load_firmware

`arm_load_firmware {path: string, session?: string}`

Put [firmware](../reference/coprocessor.md#firmware) on the chip and restart it.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | required | UF2 file, raw image for `$2000`, or full 256 KB image |
| `session` | string | `"main"` | Session |

```json
{"id": 60, "command": "arm_load_firmware", "arguments": {"path": "firmware.uf2"}}
```

### arm_save_flash

`arm_save_flash {path: string, session?: string}`

Write the whole 256 KB flash to a file.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | required | File to write |
| `session` | string | `"main"` | Session |

```json
{"id": 61, "command": "arm_save_flash", "arguments": {"path": "coprocessor.bin"}}
```

### arm_reset

`arm_reset {session?: string}`

Reset the chip. Its flash stays as it is.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `session` | string | `"main"` | Session |

```json
{"id": 62, "command": "arm_reset", "arguments": {}}
```

## Tests and safety

### run_tests

`run_tests {paths: string[], rom?: string, filter?: string, artifacts?: string} -> report + {exit_code, artifacts}`

Run Lua test files (`*.test.lua`) with `cebox test` in a separate process and return its JSON report. Takes no `session`.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `paths` | string[] | required | 1 to 64 test files or folders, relative to the server's folder |
| `rom` | string | `CEBOX_ROM` or `cebox.toml` | ROM |
| `filter` | string | | Run only tests whose name or file contains this, ignoring case |
| `artifacts` | string | a temporary folder | Folder for failure files |

Result: the [JSON report](../testing/reports.md#json-report) (`summary` and `tests`), plus `exit_code` (see [exit codes](../testing/reports.md#exit-codes)) and `artifacts` (the folder used). Fails with `the tests did not run: ...` when no report was written, for example with no ROM.

```json
{"id": 47, "command": "run_tests", "arguments": {"paths": ["tests"], "filter": "home screen"}}
```

### sandbox

`sandbox {files?: string[], run?: string, keys?: string[], seconds?: integer, wall_seconds?: integer, session?: string} -> report + PNG`

Send files, run a program and report what it did: resets, NMIs, traps, flash unlocks and writes by region, protected ports, boot calls from RAM, use of the ARM coprocessor, created, modified and deleted variables, whether it returned, plus a final screenshot. The report is described in [Sandbox](../cli/sandbox.md).

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `files` | string[] | | `.8x*` files to send first |
| `run` | string | the only program sent | Program to run |
| `keys` | string[] | | Keys to press after launching |
| `seconds` | integer | `20` | Emulated time budget, at most 600 |
| `wall_seconds` | integer | `60` | Host time budget |
| `session` | string | `"main"` | Session |

```json
{"id": 48, "command": "sandbox", "arguments": {"files": ["SUSPECT.8xp"], "seconds": 30}}
```
