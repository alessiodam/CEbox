# Test API

The complete Lua API for `cebox test` files (`*.test.lua`). Tests run on Lua 5.4. Every function a test can call is on this page, one entry each, with its signature, parameters, return value and an example. [Testing](../testing.md) is the guide; this page is the reference.

How to read the signatures:

- `name?: type` is optional, `name: type` is required.
- `calc:method(...)` is a method on a calculator object. `calc:run{...}` takes one options table (Lua lets you drop the parentheses).
- `address` means a 24 bit address from `0` to `0xFFFFFF`.
- Errors are raised as Lua errors with a message that says what went wrong. Inside a test, an error makes the test `error`; a failed assertion makes it `fail`.

## At a glance

### Test structure

| Function | Purpose |
| --- | --- |
| [`test`](#test) | Declare a test |
| [`skip`](#skip) | Declare a test that is reported as skipped |
| [`describe`](#describe) | Group tests under a name |
| [`before_each`](#before_each) | Run a function before every test in the group |
| [`setup`](#setup) | Prepare the machine once per file |

### Assertions

| Function | Purpose |
| --- | --- |
| [`expect(x):to_be`](#expectxto_be) | Same value |
| [`expect(x):to_equal`](#expectxto_equal) | Deep equal tables |
| [`expect(x):to_contain`](#expectxto_contain) | Substring or list member |
| [`expect(x):to_be_truthy`](#expectxto_be_truthy) | Neither `nil` nor `false` |
| [`expect(x):to_be_near`](#expectxto_be_near) | Number within a tolerance |
| [`expect_screen(calc):to_match`](#expect_screento_match) | Screen matches a reference PNG |
| [`expect_variable(calc, name):to_be`](#expect_variableto_be) | Real variable has a value |
| [`expect_variable(calc, name):to_be_near`](#expect_variableto_be_near) | Real variable within a tolerance |
| [`expect_console(calc):to_contain`](#expect_consoleto_contain) | Debug console output contains text |

### The `cebox` module

| Name | Purpose |
| --- | --- |
| [`cebox.open`](#ceboxopen) | Create a calculator |
| [`cebox.keys`](#ceboxkeys) | List of key names |
| [`cebox.version`](#ceboxversion) | CEbox version |
| [`cebox.frames_per_second`](#ceboxframes_per_second) | Frames per emulated second (60) |
| [`cebox.artifacts`](#ceboxartifacts) | The artifacts folder |

### Calculator methods

| Method | Purpose |
| --- | --- |
| [`calc:press`](#calcpress) | Press keys and wait for the OS |
| [`calc:type`](#calctype) | Type text as key presses |
| [`calc:key`](#calckey) | Hold or release one key without running |
| [`calc:run`](#calcrun) | Run for a time, until a condition, or until the screen settles |
| [`calc:screenshot`](#calcscreenshot) | Save the screen as a PNG |
| [`calc:screen_hash`](#calcscreen_hash) | Hash of the screen pixels |
| [`calc:screen_text`](#calcscreen_text) | Screen as lines of text |
| [`calc:screen_matches`](#calcscreen_matches) | Compare the screen with a PNG without failing |
| [`calc:send`](#calcsend) | Send a `.8x*`, `.8ek` or `.8eu` file |
| [`calc:send_program`](#calcsend_program) | Tokenize and send TI-BASIC source |
| [`calc:launch`](#calclaunch) | Run a program from the home screen |
| [`calc:variables`](#calcvariables) | List variables from the VAT |
| [`calc:usb_attach`](#calcusb_attach) | Plug a USB device in |
| [`calc:usb_detach`](#calcusb_detach) | Unplug it |
| [`calc:memory`](#calcmemory) | Read memory |
| [`calc:poke`](#calcpoke) | Write memory |
| [`calc:registers`](#calcregisters) | Read CPU registers |
| [`calc:set_register`](#calcset_register) | Change a register |
| [`calc:breakpoint`](#calcbreakpoint) | Add a breakpoint, watchpoint or logpoint |
| [`calc:remove_breakpoint`](#calcremove_breakpoint) | Remove one |
| [`calc:basic_breakpoint`](#calcbasic_breakpoint) | Set or clear a TI-BASIC source breakpoint |
| [`calc:evaluate`](#calcevaluate) | Evaluate a debugger expression |
| [`calc:log`](#calclog) | Read logpoint messages |
| [`calc:load_symbols`](#calcload_symbols) | Load symbols from an include file |
| [`calc:step`](#calcstep) | Step into, over or out |
| [`calc:console`](#calcconsole) | Read `dbg_printf` output |
| [`calc:snapshot`](#calcsnapshot) | Copy the machine in memory |
| [`calc:restore`](#calcrestore) | Go back to a snapshot |
| [`calc:clone`](#calcclone) | A second, independent calculator |
| [`calc:save_state`](#calcsave_state) | Write a state file |
| [`calc:cycles`](#calccycles) | CPU cycles since power on |
| [`calc:frames`](#calcframes) | Frames since power on |
| [`calc:reset`](#calcreset) | Reset the calculator |

### ARM coprocessor methods

| Method | Purpose |
| --- | --- |
| [`calc:has_arm`](#calchas_arm) | Whether this calculator has a coprocessor |
| [`calc:arm_status`](#calcarm_status) | Its mode, resets and faults |
| [`calc:arm_registers`](#calcarm_registers) | Its registers |
| [`calc:arm_set_register`](#calcarm_set_register) | Change a register |
| [`calc:arm_memory`](#calcarm_memory) | Read its memory as a string of bytes, up to 256 KB |
| [`calc:arm_poke`](#calcarm_poke) | Write its flash or RAM, or one peripheral register |
| [`calc:arm_load_firmware`](#calcarm_load_firmware) | Load [firmware]( |
| [`calc:arm_reset`](#calcarm_reset) | Pulse its reset line |
| [`calc:arm_breakpoint`](#calcarm_breakpoint) | Add a breakpoint, watchpoint or logpoint |
| [`calc:arm_remove_breakpoint`](#calcarm_remove_breakpoint) | Remove one |
| [`calc:arm_stop_on`](#calcarm_stop_on) | Stop emulation when the ARM takes a HardFault or resets itself |
| [`calc:arm_step`](#calcarm_step) | Step the ARM `into` (default), `over` or `out` |

## Test structure

These functions only exist in test files, and only while the file loads. Calling them inside a test raises `test() can only be called while the test file loads, not inside a test`.

### test

`test(name: string, body: function(calc))`

Declare a test. `body` receives `calc`, a fresh calculator already booted to the home screen (or in the state `setup` left). Tests never see each other's changes.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Test name. Inside `describe`, the full name is the group names and this name joined with ` > ` |
| `body` | function | required | The test. Its only argument is the calculator |

Returns nothing. Two tests with the same full name in one file are an error.

```lua
test("adds two numbers", function(calc)
  calc:type("2+2\n")
  expect_variable(calc, "Ans"):to_be(4)
end)
```

### skip

`skip(name: string, body?: function(calc))`

Declare a test that is reported as `skipped` and never run. Change `test` to `skip` to switch a test off without deleting it.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Test name |
| `body` | function | none | Ignored |

Returns nothing.

```lua
skip("draws the graph", function(calc)
  calc:press("graph")
end)
```

### describe

`describe(name: string, body: function())`

Group tests. The group name prefixes every test name inside it, joined with ` > `, so `describe("home", ...)` around `test("adds", ...)` gives `home > adds`. Groups nest. `before_each` inside a group applies only to that group.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Group name |
| `body` | function | required | Declares the tests and hooks of the group. Takes no arguments and runs right away |

Returns nothing.

```lua
describe("home screen", function()
  test("adds", function(calc) end)
end)
```

### before_each

`before_each(hook: function(calc))`

Run `hook` on each test's calculator before the test body. It applies to the tests declared after it in the same group and in nested groups. Hooks run outermost first.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `hook` | function | required | Receives the test's calculator |

Returns nothing. An error in a hook fails the test like an error in the body.

```lua
describe("home screen", function()
  before_each(function(calc)
    calc:press("clear")
  end)
  test("adds", function(calc) calc:type("1+1\n") end)
end)
```

### setup

`setup(prepare: function(calc))`

Run `prepare` once per file on a booted calculator. The machine it leaves behind becomes the starting point of every test in the file, so expensive preparation such as sending programs happens once. It only runs when at least one test in the file is selected.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `prepare` | function | required | Receives a calculator to prepare |

Returns nothing. Call it at most once, at the top level of the file (not inside `describe`). If it fails, every selected test in the file errors with `setup failed: ...`. It has its own `--timeout`.

```lua
setup(function(calc)
  calc:send("MYGAME.8xp")
end)
```

## Assertions

Assertions only exist in test files. A failed assertion stops the test, marks it `fail`, and reports the expected value, the actual value and the line in the test file.

### expect(x):to_be

`expect(actual: any):to_be(expected: any)`

Passes when `actual == expected` in Lua: the same number (`4` equals `4.0`), string, boolean or `nil`, or the very same table.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `actual` | any | required | The value under test |
| `expected` | any | required | The value it must be |

Failure message: `expected 4 but got 5`. Two different tables with equal contents fail with a hint to use `to_equal`.

```lua
expect(stop.reason):to_be("breakpoint")
```

### expect(x):to_equal

`expect(actual: any):to_equal(expected: any)`

Passes when the values are deeply equal: tables have the same keys and values, recursively. Non-table values compare like `to_be`.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `actual` | any | required | The value under test |
| `expected` | any | required | The value it must equal |

The failure names the first different key: `at items[2]: expected 3 but got 2`, or `at [2]: expected nil but got 2` for an extra item.

```lua
expect(calc:screen_text()):to_equal({"NORMAL FLOAT AUTO REAL RADIAN MP", "2+2", "4"})
```

### expect(x):to_contain

`expect(actual: string | table):to_contain(part: any)`

Passes when `actual` is a string that contains the string `part`, or a list (the array part of a table) with an item equal to `part`.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `actual` | string or table | required | Text or list to search |
| `part` | any | required | Substring, or the item to find |

Failure message: `expected "abc" to contain "x"`.

```lua
expect(calc:screen_text()):to_contain("Done")
```

### expect(x):to_be_truthy

`expect(actual: any):to_be_truthy()`

Passes when `actual` is neither `nil` nor `false`. `0` and `""` are truthy in Lua.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `actual` | any | required | The value under test |

Failure message: `expected a truthy value but got nil`.

```lua
expect(calc:screen_hash() ~= before):to_be_truthy()
```

### expect(x):to_be_near

`expect(actual: number):to_be_near(expected: number, epsilon?: number)`

Passes when `abs(actual - expected) <= epsilon`.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `actual` | number | required | The value under test. Anything else fails |
| `expected` | number | required | The target value |
| `epsilon` | number | `1e-9` | Largest allowed difference |

Failure message: `expected 3.5 to be within 0.25 of 3.0 (difference 0.5)`.

```lua
expect(variable.value):to_be_near(5, 1e-12)
```

### expect_screen():to_match

`expect_screen(calc: Calculator):to_match(reference: string, tolerance?: number)`

Passes when at most `tolerance` of the screen's pixels differ from the reference PNG. The screen is captured when `expect_screen(calc)` is called. Pixels compare exactly on red, green and blue.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `calc` | calculator | required | The calculator whose screen is checked |
| `reference` | string | required | PNG path, relative to the test file's folder |
| `tolerance` | number | `0` | Fraction of pixels that may differ, from `0` to `1` (`0.01` is 1%) |

On failure it saves files into the test's [artifacts folder](reports.md#artifacts):

| Situation | Saved | Message |
| --- | --- | --- |
| The reference does not exist | `actual.png` | `reference REF does not exist, the current screen was saved to PATH, copy it there to accept it` |
| Too many pixels differ | `actual.png`, `diff.png` | `the screen differs from REF in 2.50% of pixels, the tolerance is 0.00%, see ... and ...` |
| The reference is not 320 by 240 | `actual.png` | `REF is WxH pixels but the screen is 320x240, see ...` |

In `diff.png` differing pixels are red and the rest of the screen is dimmed gray. The reference must be an 8 bit RGB or RGBA PNG without interlacing, at most 16 MiB. PNGs from `calc:screenshot`, `actual.png` and the `screenshot` tool all qualify.

```lua
calc:run{until_stable = true}
expect_screen(calc):to_match("home_screen_2_plus_2.png")
```

### expect_variable():to_be

`expect_variable(calc: Calculator, name: string):to_be(expected: number | string)`

Passes when the real variable `name` has this value. A number compares numerically. A string compares with the calculator's own text for the value, such as `"0.25"`.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `calc` | calculator | required | The calculator to read |
| `name` | string | required | Variable name as [`calc:variables`](#calcvariables) shows it: `A`, `B`, `θ`, `Ans`. Case sensitive |
| `expected` | number or string | required | The value |

Fails when the variable does not exist (the message lists the real variables that do), is not a real number, or has another value: `expected variable B to be 42 but it is 41`.

```lua
expect_variable(calc, "Ans"):to_be(4)
```

### expect_variable():to_be_near

`expect_variable(calc: Calculator, name: string):to_be_near(expected: number, epsilon?: number)`

Passes when the real variable `name` is within `epsilon` of `expected`.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `calc` | calculator | required | The calculator to read |
| `name` | string | required | Variable name |
| `expected` | number | required | Target value |
| `epsilon` | number | `1e-9` | Largest allowed difference |

```lua
expect_variable(calc, "X"):to_be_near(3.14159, 1e-5)
```

### expect_console():to_contain

`expect_console(calc: Calculator):to_contain(text: string)`

Passes when the debug console output contains `text`. The console holds what programs printed with `dbg_printf` and friends: the output stream followed by the error stream. Reading it does not clear it.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `calc` | calculator | required | The calculator to read |
| `text` | string | required | Text to find |

Failure message: `expected the console output to contain "ready" but it was "..."` (shortened to 200 characters).

```lua
calc:launch("MYGAME")
calc:run{ms = 2000}
expect_console(calc):to_contain("level 1 loaded")
```

## The `cebox` module

The global `cebox` table is available in tests and in [scripts](../cli/script.md).

### cebox.open

`cebox.open{rom?: string, state?: string, boot?: boolean, revision?: string} -> Calculator`

Create a calculator. In a test you usually use the `calc` argument instead; `cebox.open` gives you more machines.

| Option | Type | Default | Meaning |
| --- | --- | --- | --- |
| `rom` | string | the run's ROM | ROM path, relative to the test file's folder |
| `state` | string | | CEbox state file, relative to the test file's folder. Wins over `rom` |
| `boot` | boolean | `true` | Boot to the home screen (4 emulated seconds, then wait for the OS to be idle). `false` returns the machine at power on |
| `revision` | string | from the boot code | Hardware revision, `pre-a`, `i` or `m` |

Returns a calculator. With no `rom` and no `state`, the ROM comes from `--rom`, `CEBOX_ROM` or `cebox.toml`; in a test, `cebox.open{}` returns a fresh copy of the already booted machine, which is instant.

```lua
local other = cebox.open{}
local cold = cebox.open{boot = false}
```

### cebox.keys

`cebox.keys -> {string}`

A list of the 50 key names described in [Key names](../reference/keys.md).

```lua
for _, name in ipairs(cebox.keys) do print(name) end
```

### cebox.version

`cebox.version -> string`

The CEbox version, for example `0.1.0`.

```lua
print("running on CEbox " .. cebox.version)
```

### cebox.frames_per_second

`cebox.frames_per_second -> integer`

Frames per emulated second: `60`.

```lua
calc:run{frames = 2 * cebox.frames_per_second}
```

### cebox.artifacts

`cebox.artifacts -> string or nil`

Absolute path of the artifacts folder. Always set in tests; in scripts only with `--artifacts`. Files can be written there.

```lua
calc:screenshot(cebox.artifacts .. "/progress.png")
```

## Calculator methods

### calc:press

`calc:press(...: string)`

Press keys one after the other. Before each key it waits until the OS is idle (halted in its key loop for two frames), holds the key 4 frames and waits 4 frames. After the last key it waits for the OS to be idle again, so the result is ready.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `...` | strings | | [Key names](../reference/keys.md), case insensitive |

Returns nothing. Every name is checked before any key is pressed.

```lua
calc:press("5", "sto", "alpha", "math", "enter")
```

### calc:type

`calc:type(text: string)`

Press the keys that type `text`, then wait like `calc:press`. Digits, uppercase letters (through alpha), `θ`, space, `+ - * / ^ ( ) . , : "`, `~` for the negative sign, `→` for store and newline for enter. The full map is in [Key names](../reference/keys.md#typing-text-with-calctype).

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `text` | string | required | Text to type |

Returns nothing. Any other character, lowercase letters included, raises an error before anything is pressed.

```lua
calc:type("6*7→B\n")
```

### calc:key

`calc:key(name: string, down: boolean)`

Hold (`true`) or release (`false`) a key without running the emulator. Combine with `calc:run` to control timing exactly.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Key name |
| `down` | boolean | required | `true` to hold, `false` to release |

Returns nothing.

```lua
calc:key("enter", true)
local stop = calc:run{frames = 60}
calc:key("enter", false)
```

### calc:run

`calc:run{frames?: integer, ms?: integer, cycles?: integer, stop_when?: string, until_stable?: boolean, stable_frames?: integer} -> RunResult`

Run the emulator. Three modes, picked in this order:

1. With `stop_when`: run until the [expression](../reference/expressions.md) becomes true (reason `condition`), checked after every instruction. Limited by `frames` (default 3600) and `cycles`.
2. With `until_stable = true`: run until the screen has not changed for `stable_frames` frames in a row, at most `frames` (default 3600).
3. Otherwise: run for `frames` (or `ms`) and/or `cycles`, whichever ends first. At least one is required.

Every mode stops early at a breakpoint, watchpoint, reset or NMI.

| Option | Type | Default | Meaning |
| --- | --- | --- | --- |
| `frames` | integer | | 60 Hz frames, at most 108000 per call |
| `ms` | integer | | Emulated milliseconds, rounded up to frames. Ignored when `frames` is given |
| `cycles` | integer | | CPU cycles, at most 86,400,000,000 per call |
| `stop_when` | string | | Expression to wait for |
| `until_stable` | boolean | `false` | Wait for the screen to settle |
| `stable_frames` | integer | `12` | With `until_stable`: identical frames needed |

Returns a RunResult table:

| Field | Type | When | Meaning |
| --- | --- | --- | --- |
| `reason` | string | always | `limit`, `breakpoint`, `watchpoint`, `condition`, `basic_breakpoint`, `port`, `reset`, `nmi`, `software`, `step` or `interrupted`. On a Python edition also `arm_breakpoint`, `arm_watchpoint`, `arm_step`, `arm_fault` and `arm_reset`, where `id`, `address`, `access` and `value` describe the ARM |
| `pc` | integer | always | Program counter |
| `frames` | integer | always | Frames since power on |
| `cycles` | integer | always | Cycles since power on |
| `stable` | boolean | `until_stable` | Whether the screen settled |
| `id` | integer | `breakpoint`, `watchpoint` | Breakpoint id |
| `address` | integer | `breakpoint`, `watchpoint` | Address hit, read or written |
| `access` | string | `watchpoint`, `port` | `read`, `write` or `execute` |
| `value` | integer | `watchpoint`, `port` | Byte read or written |
| `port` | integer | `port` | Port number |
| `line` | integer | `basic_breakpoint` | TI-BASIC source line, from 1 |
| `command` | string | `software` | The debug command a program sent |

A wait that never settles or never meets its condition returns `limit` (and `stable = false`); it does not raise.

```lua
local result = calc:run{until_stable = true, frames = 6000, stable_frames = 120}
expect(result.stable):to_be(true)
local stop = calc:run{stop_when = "[flag] == 1", frames = 600}
expect(stop.reason):to_be("condition")
```

### calc:screenshot

`calc:screenshot(path: string)`

Save the screen as a 320 by 240 PNG.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | required | File to write, inside the test folder or the artifacts folder |

Returns nothing.

```lua
calc:screenshot(cebox.artifacts .. "/menu.png")
```

### calc:screen_hash

`calc:screen_hash() -> string`

A 16 digit upper case hex FNV-1a hash of the screen pixels. Equal screens give equal hashes, and runs are deterministic, so a hash is a compact screen check.

Returns the hash string.

```lua
expect(calc:screen_hash()):to_be("41E9F217C7D2EAAC")
```

### calc:screen_text

`calc:screen_text() -> {string}`

The text on the screen as a list of lines, read from the OS fonts. See [Reading the screen as text](../protocol/screen-text.md) for what is and is not read.

Returns a list of strings, top to bottom.

```lua
local lines = calc:screen_text()
expect(lines[#lines]):to_be("4")
```

### calc:screen_matches

`calc:screen_matches(reference: string, tolerance?: number) -> boolean, number`

Compare the screen with a reference PNG without failing the test.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `reference` | string | required | PNG path, relative to the test file's folder |
| `tolerance` | number | `0` | Fraction of pixels that may differ |

Returns two values: whether it matches, and the fraction of differing pixels. A reference of the wrong size gives `false, 1.0`. A missing or unreadable file raises an error.

```lua
local same, fraction = calc:screen_matches("title.png", 0.01)
if not same then print("differs by " .. fraction) end
```

### calc:send

`calc:send(path: string)`

Send a file over the emulated USB link: every variable in a `.8x*` file (programs, appvars, groups and so on), or a `.8ek` app or `.8eu` OS image.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | required | File inside the test folder, at most 4 MiB |

Returns nothing. Refused while a USB device is plugged in (`the usb port is busy`), as on hardware.

```lua
calc:send("MYGAME.8xp")
calc:send("clibs.8xg")
```

### calc:send_program

`calc:send_program(name: string, source: string)`

Tokenize TI-BASIC source and send it as a program, in RAM and not protected.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | 1 to 8 letters and digits, starting with a letter. Converted to upper case |
| `source` | string | required | TI-BASIC source, one command per line. `->` or `→` stores |

Returns nothing.

```lua
calc:send_program("HELLO", 'Disp "HELLO"\n6*7→B')
```

### calc:launch

`calc:launch(name: string)`

Start a program that is on the calculator from the home screen, through the `prgm` menu: it presses `clear`, `clear`, `prgm`, moves down to the program and presses `enter` twice, then waits up to 30 frames for it to start. It does not wait for the program to finish; follow it with `calc:run`.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | Program name, case insensitive |

Returns nothing. Raises `there is no program named NAME on the calculator` when it is missing.

```lua
calc:launch("HELLO")
calc:run{until_stable = true}
```

### calc:variables

`calc:variables() -> {Variable}`

The VAT as a list of tables, one per variable.

| Field | Type | Meaning |
| --- | --- | --- |
| `name` | string | Display name, such as `A`, `HELLO`, `L1`. The answer variable is `Ans` |
| `type` | string | `real`, `program`, `protected program`, `appvar`, `list`, `string` and so on |
| `archived` | boolean | Whether it is in the archive |
| `address` | integer | Address of its data |
| `text` | string | Reals only: the value as the calculator shows it |
| `value` | number | Reals only: the value as a number |
| `size` | integer | Everything but reals: the size word at the start of the data |

```lua
for _, v in ipairs(calc:variables()) do
  if v.name == "HTTPLOG" and v.archived then return end
end
```

### calc:usb_attach

`calc:usb_attach(device: string, path_or_options?: string | table)`

Plug a device into the calculator's USB port. Details in [Networking](../reference/networking.md).

| `device` | What it is | Second argument |
| --- | --- | --- |
| `"ethernet"` | CDC-ECM adapter; the calculator is USB host, as with lwIP-CE and usbdrvce | optional options table |
| `"wifi"` | lwIP-CE ESP32 Wi-Fi bridge; the calculator is the USB device | optional options table |
| `"disk"` | Mass storage from a raw disk image with an MBR partition (`mkfs.vfat` and `sfdisk` make one) | path, or `{path = ...}` |
| `"folder"` | A folder shown as a FAT32 stick | path, or `{path = ...}` |
| `"passthrough"` | A real USB device on this computer | `"vid:pid"` or `"bus-port"` |

Options table:

| Option | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | | Image, folder or device, as above |
| `aliases` | table | | `{["guest"] = "host"}` IPv4 pairs: what the calculator sends to the guest address goes to the host address on this computer. Applied after `CEBOX_ALIASES` |
| `bridge` | string | | `"host:port"`: skip the NAT and exchange raw Ethernet frames as UDP datagrams with that address. An empty datagram announces the bridge's own port |
| `address` | string | | With `bridge`: `"192.168.84.2/24"`, answer the calculator's DHCP requests with this lease |
| `gateway` | string | | Required with `address`: router and DHCP server |
| `dns` | string | | With `address`: DNS server |

With the NAT, DHCP gives the calculator 10.0.2.15, 10.0.2.2 is this computer and 10.0.2.3 answers DNS. Paths are inside the test folder. A folder's changes are saved back when the program closes the drive or on unplug. Returns nothing.

```lua
calc:usb_attach("ethernet", {aliases = {["192.168.84.1"] = "127.0.0.1"}})
calc:usb_attach("folder", "stick")
```

### calc:usb_detach

`calc:usb_detach()`

Unplug whatever is in the USB port. A shared folder is saved first. Returns nothing.

```lua
calc:usb_detach()
```

### calc:memory

`calc:memory(address: integer, length: integer) -> string`

Read memory without disturbing the machine.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer | required | Start address |
| `length` | integer | required | Bytes, at most 16 MiB |

Returns a Lua string of bytes. Use `string.byte` to read them.

```lua
local bytes = calc:memory(0xD1A881, 4)
print(string.format("%02X %02X", bytes:byte(1), bytes:byte(2)))
```

### calc:poke

`calc:poke(address: integer, bytes: string)`

Write bytes into memory directly, without the CPU.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer | required | Start address |
| `bytes` | string | required | Bytes to write |

Returns nothing.

```lua
calc:poke(0xD00000, "\x3E\x05\xC9")
```

### calc:registers

`calc:registers() -> Registers`

Read the CPU registers.

| Field | Type | Meaning |
| --- | --- | --- |
| `a`, `f`, `af`, `bc`, `de`, `hl`, `ix`, `iy` | integer | Main registers |
| `sp` | integer | The active stack pointer (`spl` in ADL mode, `sps` otherwise) |
| `spl`, `sps`, `pc`, `i`, `r`, `mbase` | integer | |
| `af_alternate`, `bc_alternate`, `de_alternate`, `hl_alternate` | integer | Alternate set |
| `adl`, `madl`, `halted`, `ief1` | boolean | Mode and interrupt state |
| `flags` | table | `s`, `z`, `h`, `pv`, `n`, `c`, each a boolean |

```lua
local r = calc:registers()
expect(r.flags.z):to_be(true)
```

### calc:set_register

`calc:set_register(name: string, value: integer)`

Change a register.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | `a`, `f`, `af`, `bc`, `de`, `hl`, `ix`, `iy`, `sp` (same as `spl`), `spl`, `sps`, `mbase` or `pc`, case insensitive |
| `value` | integer | required | New value, at least 0. 24 bit registers keep the low 24 bits |

Returns nothing. Setting `pc` jumps there in the current mode.

```lua
calc:set_register("hl", 0xD1A881)
```

### calc:breakpoint

`calc:breakpoint{address: integer | string, end_address?: integer | string, execute?: boolean, read?: boolean, write?: boolean, condition?: string, log?: string, hit_target?: integer} -> integer`

Add a breakpoint over an address range. Execute is the default when none of `execute`, `read` and `write` is set; `read` or `write` make it a watchpoint. Running then stops with reason `breakpoint` or `watchpoint`.

| Option | Type | Default | Meaning |
| --- | --- | --- | --- |
| `address` | integer or string | required | Start address: a number, a loaded symbol, or a string read as hex (`"$D00000"`, `"0xD00000"` and `"D00000"` are the same; `"100"` is $100). Expressions are not accepted here |
| `end_address` | integer or string | `address` | Last address, inclusive |
| `execute` | boolean | `false` | Stop before executing |
| `read` | boolean | `false` | Stop on reads |
| `write` | boolean | `false` | Stop on writes |
| `condition` | string | | [Expression](../reference/expressions.md) that must hold, for example `"a > 7"` or `"value == $70"` |
| `log` | string | | Record a message instead of stopping (a logpoint), for example `"score={hl} lives={a}"`. Read with `calc:log()` |
| `hit_target` | integer | `0` | Stop only from this hit on, counting hits where the condition held |

Returns the breakpoint id.

```lua
local id = calc:breakpoint{address = address, end_address = address + 8, write = true}
calc:breakpoint{address = "drawSprite", condition = "a > 7"}
```

### calc:remove_breakpoint

`calc:remove_breakpoint(id: integer) -> boolean`

Remove a breakpoint.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `id` | integer | required | Id from `calc:breakpoint` |

Returns whether it existed.

```lua
calc:remove_breakpoint(id)
```

### calc:basic_breakpoint

`calc:basic_breakpoint(program: string, line: integer, enabled?: boolean)`

Set or remove a TI-BASIC source breakpoint. Running stops with reason `basic_breakpoint` and `line` when the program enters that line, before it runs.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `program` | string | required | Program name, case insensitive |
| `line` | integer | required | Source line, from 1 |
| `enabled` | boolean | `true` | `false` removes it |

Returns nothing.

```lua
calc:basic_breakpoint("HELLO", 2)
calc:launch("HELLO")
local stop = calc:run{ms = 5000}
expect(stop.line):to_be(2)
```

### calc:evaluate

`calc:evaluate(expression: string) -> integer`

Evaluate a [debugger expression](../reference/expressions.md) against the machine now.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `expression` | string | required | For example `"l[sp]"`, `"hl"` or `"a == 5 && f.z"` |

Returns the value. Comparisons give `1` or `0`.

```lua
expect(calc:evaluate("1 + 2 * 3 == 7")):to_be(1)
```

### calc:log

`calc:log(keep?: boolean) -> {LogEntry}`

Read the messages logpoints recorded, oldest first.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `keep` | boolean | `false` | Leave them in place instead of clearing them |

Returns a list of `{breakpoint, pc, cycles, text}`. Failure traces include these messages too.

```lua
calc:breakpoint{address = idle, log = "pc={pc:x} hit {hits}"}
calc:run{frames = 30}
expect(calc:log()[1].text):to_be(string.format("pc=%X hit 1", idle))
```

### calc:load_symbols

`calc:load_symbols(path: string) -> integer`

Load `name equ value` symbols (and the other forms in [Expressions](../reference/expressions.md#symbols)) from an include file such as `ti84pceg.inc` or your program's equates. Breakpoint addresses and expressions on this calculator can then use the names.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | required | Include file inside the test folder, at most 16 MiB |

Returns how many symbols the file held. Symbols belong to this calculator object; a clone or `cebox.open` starts without them.

```lua
calc:load_symbols("ti84pceg.inc")
calc:breakpoint{address = "userMem"}
```

### calc:step

`calc:step(mode?: string) -> RunResult`

Step one instruction (`"into"`), over a call (`"over"`) or out of the current call (`"out"`). Over and out run at most one emulated minute at 48 MHz.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `mode` | string | `"into"` | `"into"`, `"over"` or `"out"` |

Returns a RunResult table, as [`calc:run`](#calcrun) does, with reason `step` after a plain step.

```lua
local stop = calc:step("over")
print(string.format("%06X", stop.pc))
```

### calc:console

`calc:console() -> string, string`

Read the debug console: what programs printed with `dbg_printf` and friends. It does not clear it.

Returns two strings: the output and the error text.

```lua
local output, errors = calc:console()
expect(errors):to_be("")
```

### calc:snapshot

`calc:snapshot() -> Snapshot`

Copy the whole machine in memory. Cheap and exact.

Returns a snapshot object for `calc:restore`.

```lua
local saved = calc:snapshot()
```

### calc:restore

`calc:restore(snapshot: Snapshot)`

Put the machine back to a snapshot. The snapshot can be restored again, and on any calculator.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `snapshot` | snapshot | required | From `calc:snapshot()` |

Returns nothing.

```lua
local saved = calc:snapshot()
calc:type("123\n")
calc:restore(saved)
```

### calc:clone

`calc:clone() -> Calculator`

A second, independent calculator in the same state. Loaded symbols are not copied.

Returns a calculator.

```lua
local other = calc:clone()
other:press("clear")
```

### calc:save_state

`calc:save_state(path: string)`

Write the machine to a CEbox state file. `cebox.open{state = ...}`, the `open` tool and the desktop app load it.

| Parameter | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | string | required | File inside the test folder or the artifacts folder |

Returns nothing.

```lua
calc:save_state(cebox.artifacts .. "/level2.cebox")
```

### calc:cycles

`calc:cycles() -> integer`

CPU cycles since power on.

```lua
local before = calc:cycles()
calc:launch("BENCH")
calc:run{until_stable = true}
print("took " .. (calc:cycles() - before) .. " cycles")
```

### calc:frames

`calc:frames() -> integer`

60 Hz frames since power on.

```lua
print(calc:frames() / cebox.frames_per_second .. " emulated seconds")
```

### calc:reset

`calc:reset()`

Reset the calculator, like the reset button. Returns nothing.

```lua
calc:reset()
calc:run{frames = 240}
```

## ARM coprocessor

For ROMs of the [Python editions](../reference/coprocessor.md). Except for `has_arm`, these methods raise an error on other calculators. Addresses are 32 bits wide.

### calc:has_arm

`calc:has_arm() -> boolean`

Whether this calculator has a coprocessor.

```lua
if calc:has_arm() then print(calc:arm_status().mode) end
```

### calc:arm_status

`calc:arm_status() -> table`

Its mode, resets and faults: `mode`, `firmware`, `cycles`, `instructions`, `last_reset`, `resets`, `watchdog_resets`, `faults`, `last_fault`, `flash_writes`, `spi_frames`, `unmodelled_accesses`.

```lua
expect(calc:arm_status().faults):to_be(0)
```

### calc:arm_registers

`calc:arm_registers() -> table`

Its registers: `r0` to `r12`, `sp`, `lr`, `pc`, `psr`, `exception`.

```lua
print(string.format("%08X", calc:arm_registers().pc))
```

### calc:arm_set_register

`calc:arm_set_register(name: string, value: integer)`

Change a register.

```lua
calc:arm_set_register("r0", 5)
```

### calc:arm_memory

`calc:arm_memory(address: integer, length: integer) -> string`

Read its memory as a string of bytes, up to 256 KB.

```lua
local counter = string.unpack("<I4", calc:arm_memory(0x20000100, 4))
```

### calc:arm_poke

`calc:arm_poke(address: integer, bytes: string)`

Write its flash or RAM, or one peripheral register.

```lua
calc:arm_poke(0x20000100, string.pack("<I4", 1))
```

### calc:arm_load_firmware

`calc:arm_load_firmware(path: string)`

Load [firmware](../reference/coprocessor.md#firmware) from a file in the test's folder and restart the chip.

```lua
calc:arm_load_firmware("firmware.uf2")
```

### calc:arm_reset

`calc:arm_reset()`

Pulse its reset line.

```lua
calc:arm_reset()
```

### calc:arm_breakpoint

`calc:arm_breakpoint{address: integer, end_address?: integer, read?: boolean, write?: boolean, execute?: boolean, condition?: string, log?: string, hit_target?: integer} -> integer`

Add a breakpoint, watchpoint or logpoint, with the options of [`calc:breakpoint`](#calcbreakpoint). Returns its id.

```lua
local id = calc:arm_breakpoint{address = 0x20000100, write = true, condition = "value == 0"}
```

### calc:arm_remove_breakpoint

`calc:arm_remove_breakpoint(id: integer) -> boolean`

Remove one. Returns whether it existed.

```lua
calc:arm_remove_breakpoint(id)
```

### calc:arm_stop_on

`calc:arm_stop_on{fault?: boolean, reset?: boolean}`

Stop emulation when the ARM takes a HardFault or resets itself. Options left out stay as they are.

```lua
calc:arm_stop_on{fault = true}
```

### calc:arm_step

`calc:arm_step(mode?: string, count?: integer) -> table`

Step the ARM `into` (default), `over` or `out`. Returns the reason it stopped, like [`calc:step`](#calcstep).

```lua
calc:arm_step("into", 100)
```

## Lua environment

Test files run in the same restricted Lua as scripts. `print` and `io.write` go into the test's `output` in the report; `require`, `dofile`, `loadfile` and `io.open` only reach the test's folder and the artifacts folder. The full list of what is kept and removed is in [Scripts](../cli/script.md#the-lua-sandbox).

| Limit | Value |
| --- | --- |
| Lua memory | 512 MiB per file |
| Calculators and snapshots alive at once | 64 per file |
| Wall time | `--timeout` per test, for `setup` and for loading the file (default 60 seconds) |
