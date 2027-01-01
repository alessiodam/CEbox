# cebox script

`cebox script` runs a Lua 5.4 file against the emulator. It has the same calculator API as [tests](../testing.md), without the test runner: no `test`, no assertions, no report. Use it to explore a program before writing tests, to automate a one-off task, or to produce screenshots and state files.

```sh
cebox script explore.lua --rom rom.rom
```

```lua
local calc = cebox.open{}
calc:type("2+2\n")
print(table.concat(calc:screen_text(), "\n"))
calc:screenshot("after.png")
```

## Options

```text
cebox script FILE.lua [--rom ROM] [--artifacts DIR] [--timeout SECONDS]
```

| Option | Meaning |
| --- | --- |
| `FILE.lua` | The script. Exactly one |
| `--rom ROM` | ROM for `cebox.open{}` without `rom` or `state`. Default: `CEBOX_ROM`, then the first `cebox.toml` found walking up from the script's folder |
| `--artifacts DIR` | A second folder the script may read and write, created if missing. Exposed as `cebox.artifacts` |
| `--timeout SECONDS` | Wall time limit for the whole script. Fractions are allowed, more than 0 and at most 86400. Default: 60 |

Options also accept the `--name=value` form. `cebox.toml` works as described in [Finding the ROM](../testing/reports.md#finding-the-rom). `CEBOX_ALIASES` applies to `usb_attach` as in tests (see [Networking](../reference/networking.md#aliases)).

The exit code is 0 when the script finishes and 1 when it raises an error, times out or cannot be loaded. The error is printed to standard error. `print` and `io.write` go to standard output as the script runs.

## What a script can use

| Name | What it is |
| --- | --- |
| `cebox` | The module below: `open`, `keys`, `version`, `frames_per_second`, `artifacts` |
| Calculator objects | Returned by `cebox.open`, with every [calculator method](#calculator-methods) |
| Lua standard library | `coroutine`, `table`, `string`, `math`, `utf8`, part of `os` and `io`, limited as in [The Lua sandbox](#the-lua-sandbox) |
| `print`, `io.write` | Write to standard output |
| `require`, `dofile`, `loadfile`, `load` | Load more Lua from the script's folder |

`test`, `skip`, `describe`, `before_each`, `setup`, `expect`, `expect_screen`, `expect_variable` and `expect_console` exist only in test files. In a script, check values yourself and call `error(...)` to fail with exit code 1.

Unlike tests, a script has no `calc` to start with. Create one with `cebox.open`.

## The `cebox` module

### cebox.open

`cebox.open{rom?: string, state?: string, boot?: boolean, revision?: string} -> Calculator`

Create a calculator: from a state file, from a ROM, or from the ROM given with `--rom`, `CEBOX_ROM` or `cebox.toml`.

| Option | Type | Default | Meaning |
| --- | --- | --- | --- |
| `rom` | string | `--rom`, `CEBOX_ROM` or `cebox.toml` | ROM path, relative to the script's folder, at most 4 MiB |
| `state` | string | | CEbox state file, relative to the script's folder, at most 8 MiB. Wins over `rom` |
| `boot` | boolean | `true` | Boot to the home screen: 4 emulated seconds, then wait for the OS to be idle. `false` returns the machine at power on |
| `revision` | string | from the boot code | Hardware revision, `"pre-a"`, `"i"` or `"m"` |

Returns a calculator. Booting the default ROM happens once per script; later `cebox.open{}` calls return a fresh copy of the booted machine. With no ROM anywhere it raises `no rom: pass rom= to cebox.open, use --rom, set CEBOX_ROM or add rom = "..." to cebox.toml`.

```lua
local calc = cebox.open{}
local saved = cebox.open{state = "failure/state.cebox"}
local cold = cebox.open{boot = false, revision = "i"}
```

### cebox.keys

`cebox.keys -> {string}`

A list of the 50 key names. See [Key names](../reference/keys.md).

```lua
print(table.concat(cebox.keys, " "))
```

### cebox.version

`cebox.version -> string`

The CEbox version, for example `0.1.0`.

```lua
print(cebox.version)
```

### cebox.frames_per_second

`cebox.frames_per_second -> integer`

Frames per emulated second: `60`.

```lua
calc:run{frames = 5 * cebox.frames_per_second}
```

### cebox.artifacts

`cebox.artifacts -> string or nil`

The absolute path given with `--artifacts`, or `nil` without it.

```lua
if cebox.artifacts then calc:save_state(cebox.artifacts .. "/end.cebox") end
```

## Calculator methods

A calculator from `cebox.open` has exactly the methods tests use. Each is documented with parameters, return value and an example in the [Test API](../testing/api.md#calculator-methods); this table is the summary.

| Method | Signature | Returns |
| --- | --- | --- |
| [`press`](../testing/api.md#calcpress) | `calc:press(...: string)` | nothing |
| [`type`](../testing/api.md#calctype) | `calc:type(text: string)` | nothing |
| [`key`](../testing/api.md#calckey) | `calc:key(name: string, down: boolean)` | nothing |
| [`run`](../testing/api.md#calcrun) | `calc:run{frames?, ms?, cycles?, stop_when?, until_stable?, stable_frames?}` | RunResult table |
| [`screenshot`](../testing/api.md#calcscreenshot) | `calc:screenshot(path: string)` | nothing |
| [`screen_hash`](../testing/api.md#calcscreen_hash) | `calc:screen_hash()` | string |
| [`screen_text`](../testing/api.md#calcscreen_text) | `calc:screen_text()` | list of strings |
| [`screen_matches`](../testing/api.md#calcscreen_matches) | `calc:screen_matches(png: string, tolerance?: number)` | boolean, number |
| [`send`](../testing/api.md#calcsend) | `calc:send(path: string)` | nothing |
| [`send_program`](../testing/api.md#calcsend_program) | `calc:send_program(name: string, source: string)` | nothing |
| [`launch`](../testing/api.md#calclaunch) | `calc:launch(name: string)` | nothing |
| [`variables`](../testing/api.md#calcvariables) | `calc:variables()` | list of tables |
| [`usb_attach`](../testing/api.md#calcusb_attach) | `calc:usb_attach(device: string, path_or_options?: string or table)` | nothing |
| [`usb_detach`](../testing/api.md#calcusb_detach) | `calc:usb_detach()` | nothing |
| [`memory`](../testing/api.md#calcmemory) | `calc:memory(address: integer, length: integer)` | string of bytes |
| [`poke`](../testing/api.md#calcpoke) | `calc:poke(address: integer, bytes: string)` | nothing |
| [`registers`](../testing/api.md#calcregisters) | `calc:registers()` | table |
| [`set_register`](../testing/api.md#calcset_register) | `calc:set_register(name: string, value: integer)` | nothing |
| [`breakpoint`](../testing/api.md#calcbreakpoint) | `calc:breakpoint{address, end_address?, execute?, read?, write?, condition?, log?, hit_target?}` | integer id |
| [`remove_breakpoint`](../testing/api.md#calcremove_breakpoint) | `calc:remove_breakpoint(id: integer)` | boolean |
| [`basic_breakpoint`](../testing/api.md#calcbasic_breakpoint) | `calc:basic_breakpoint(program: string, line: integer, enabled?: boolean)` | nothing |
| [`evaluate`](../testing/api.md#calcevaluate) | `calc:evaluate(expression: string)` | integer |
| [`log`](../testing/api.md#calclog) | `calc:log(keep?: boolean)` | list of tables |
| [`load_symbols`](../testing/api.md#calcload_symbols) | `calc:load_symbols(path: string)` | integer |
| [`step`](../testing/api.md#calcstep) | `calc:step(mode?: string)` | RunResult table |
| [`console`](../testing/api.md#calcconsole) | `calc:console()` | string, string |
| [`snapshot`](../testing/api.md#calcsnapshot) | `calc:snapshot()` | snapshot |
| [`restore`](../testing/api.md#calcrestore) | `calc:restore(snapshot)` | nothing |
| [`clone`](../testing/api.md#calcclone) | `calc:clone()` | calculator |
| [`save_state`](../testing/api.md#calcsave_state) | `calc:save_state(path: string)` | nothing |
| [`cycles`](../testing/api.md#calccycles) | `calc:cycles()` | integer |
| [`frames`](../testing/api.md#calcframes) | `calc:frames()` | integer |
| [`reset`](../testing/api.md#calcreset) | `calc:reset()` | nothing |

## Examples

Explore a program and save what you see:

```lua
local calc = cebox.open{}
calc:send("MYGAME.8xp")
calc:launch("MYGAME")
local result = calc:run{until_stable = true, frames = 600}
print("settled:", result.stable)
for _, line in ipairs(calc:screen_text()) do print(line) end
calc:screenshot("title.png")
calc:save_state("title.cebox")
```

Find which routine writes a byte:

```lua
local calc = cebox.open{}
calc:load_symbols("ti84pceg.inc")
calc:breakpoint{address = "$D0257B", write = true}
calc:launch("MYGAME")
local stop = calc:run{frames = 600}
if stop.reason == "watchpoint" then
  print(string.format("stopped at %06X after writing %02X", stop.pc, stop.value))
end
```

Measure how long a routine takes:

```lua
local calc = cebox.open{}
calc:send_program("BENCH", "For(I,1,1000)\nEnd")
local before = calc:cycles()
calc:launch("BENCH")
calc:run{until_stable = true}
print("cycles:", calc:cycles() - before)
```

## The Lua sandbox

Scripts and test files are untrusted code, so they run in a restricted Lua 5.4:

- No `os.execute`, `os.exit`, `os.remove`, `os.rename`, `os.getenv`, `io.popen`, `package`, `debug` or `string.dump`. `os` keeps `clock`, `time`, `date` and `difftime`. `io` keeps `open` and `write`.
- `io.open`, `dofile`, `loadfile`, `require` and every path given to the calculator only reach the script's folder and the artifacts folder. Symbolic links are resolved before the check. Anything else fails with `PATH is outside the script folder and the artifacts folder`.
- `require("a.b")` loads `a/b.lua` relative to the script's folder, once; module names may contain letters, digits, `_` and `.`.
- `load` only accepts text chunks, never precompiled bytecode. Lua source files are at most 16 MiB.
- `io.write` takes strings and numbers.
- Lua memory is limited to 512 MiB, and at most 64 calculators and snapshots exist at once.
- The wall time limit (`--timeout`) is checked inside Lua code, inside long emulator runs, and again after `pcall` and `xpcall`, so a script cannot catch the timeout and keep going. The error is `timed out after N s`.

In tests, each test, `setup` and the file load have their own time limit; in a script the limit covers the whole run.

## In the desktop app

The **Scripts** tab of the desktop app runs Lua scripts on the live calculator, which is available as the global `calc`. The emulator pauses while a script runs, and its `print` output is shown. See [Scripts and recording](../desktop/scripts-and-recording.md).
