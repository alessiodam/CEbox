# Testing calculator software

For running tests in CI, see [ci.md](ci.md).

`cebox test` runs tests for TI-84 Plus CE programs written in Lua. It is built for CE C and assembly developers, TI-BASIC developers, AI agents and the CEagle scanner: tests are plain files, every run is deterministic, results come out as text, JSON or JUnit XML, and every failure leaves behind the files needed to replay it exactly.

```sh
cebox test                                  # every *.test.lua below the current folder
cebox test examples/tests --rom os.rom      # one folder, an explicit ROM
cebox test --filter "home screen" --json report.json --junit junit.xml
cebox script tools/explore.lua --rom os.rom # run any Lua script against the emulator
```

## A first test

```lua
describe("home screen", function()
  before_each(function(calc)
    calc:press("clear")
  end)

  test("adds two numbers", function(calc)
    calc:type("2+2\n")
    expect_variable(calc, "Ans"):to_be(4)
  end)

  test("draws the expected screen", function(calc)
    calc:type("2+2\n")
    calc:run{until_stable = true}
    expect_screen(calc):to_match("home_screen_2_plus_2.png")
  end)
end)
```

Each test receives its own calculator, already booted to the home screen. When a reference PNG does not exist yet, the test fails and saves the current screen as `actual.png` in the artifacts folder; copy it next to the test to accept it.

## Command line

| Option | Meaning |
| --- | --- |
| `PATHS...` | Test files or folders. Folders are searched recursively for `*.test.lua`, skipping hidden folders, `target` and `node_modules`. Default: the current folder |
| `--rom ROM` | The ROM image to boot |
| `--filter TEXT` | Run only tests whose full name or file contains `TEXT`, ignoring case |
| `--jobs N` | Test files run in parallel on `N` threads. Default: the number of CPU threads |
| `--json FILE` | Write a JSON report |
| `--junit FILE` | Write a JUnit XML report |
| `--artifacts DIR` | Where failures save their files. Default: `cebox-artifacts` |
| `--timeout SECONDS` | Wall time limit for each test, for `setup` and for loading a file. Default: 60 |
| `--shard INDEX/COUNT` | Run only every `COUNT`th test file, starting with file `INDEX` (1 based) of the sorted list, to split a suite across CI jobs. `--shard 1/3`, `--shard 2/3` and `--shard 3/3` together run every file exactly once. A shard that ends up with no tests passes |

The exit code is 0 when every test passes, 1 when any test fails or errors, and 2 for usage and configuration problems (unknown option, no test files, no ROM, a ROM that does not boot, no test matched the filter outside `--shard`). `cebox --version` prints the version, for example `cebox 0.1.0`.

The ROM is found in this order: `--rom`, the `CEBOX_ROM` environment variable, then a `rom = "path"` line in the first `cebox.toml` found walking up from the test file. A relative path in `cebox.toml` is relative to that file.

```toml
rom = "../ROM/rom_5.4.0034.rom"
```

`CEBOX_ALIASES` sets NAT aliases for every `usb_attach("ethernet")` and `usb_attach("wifi")` in the run, as `GUEST=HOST` pairs separated by commas or spaces (`CEBOX_ALIASES="192.168.84.1=127.0.0.1"`). Aliases passed to `usb_attach` are applied after them and win for the same guest address. `cebox serve` and `cebox mcp` read it too.

## Test files

| Function | Meaning |
| --- | --- |
| `test(name, function(calc) ... end)` | A test. `calc` is a fresh calculator |
| `skip(name, function(calc) ... end)` | A test that is reported as skipped and not run |
| `describe(name, function() ... end)` | A group. Its name prefixes the test names, joined with `>` |
| `before_each(function(calc) ... end)` | Runs on the test's calculator before every test in the same group and in nested groups |
| `setup(function(calc) ... end)` | Runs once per file at the top level. The state it leaves becomes the starting point of every test in the file, so expensive preparation such as sending programs happens once |

The ROM is booted once per run. Every test starts from a copy of the booted machine, or of the machine `setup` left behind, so tests never see each other's changes and run in milliseconds.

## Assertions

Failed assertions report the expected and the actual value and the line in the test file.

| Assertion | Passes when |
| --- | --- |
| `expect(x):to_be(y)` | `x == y` (same value, or the same table) |
| `expect(t):to_equal(u)` | Tables have the same keys and values, deeply. The message names the first different key, such as `at items[2]: expected 3 but got 2` |
| `expect(s):to_contain(part)` | `s` is a string containing `part`, or a list containing the value |
| `expect(x):to_be_truthy()` | `x` is neither `nil` nor `false` |
| `expect(x):to_be_near(y, epsilon)` | `abs(x - y) <= epsilon`, epsilon defaults to `1e-9` |
| `expect_screen(calc):to_match(png, tolerance)` | At most `tolerance` (a fraction, default 0) of the pixels differ from the reference PNG. On a mismatch `actual.png` and `diff.png` (differences in red) are saved |
| `expect_variable(calc, name):to_be(value)` | The real variable has this value. A number compares numerically, a string compares with the calculator's text (`"0.25"`) |
| `expect_variable(calc, name):to_be_near(value, epsilon)` | The real variable is within `epsilon` of `value` |
| `expect_console(calc):to_contain(text)` | The debug console output (`dbg_printf` and friends) contains `text` |

## The calculator

| Method | What it does |
| --- | --- |
| `calc:press(key, ...)` | Presses keys one after the other. Before each key it waits until the OS is idle, and after the last key it waits again, so the result is ready |
| `calc:type(text)` | Presses the keys that type `text`: digits, uppercase letters (through alpha), space, `+ - * / ^ ( ) . , : "`, `~` for the negative sign, `→` for store and newline for enter |
| `calc:key(name, down)` | Holds (`true`) or releases (`false`) a key without running the emulator |
| `calc:run{frames=, ms=, cycles=, stop_when=}` | Runs for that long, or with `stop_when` until an expression becomes true (reason `condition`). Stops early at a breakpoint and returns a table: `reason` (`limit`, `breakpoint`, `watchpoint`, `condition`, `basic_breakpoint`, `port`, `reset`, `nmi`, `software`), `pc`, `frames`, `cycles`, for breakpoints `id`, `address`, `access`, `value` and for TI-BASIC breakpoints `line` |
| `calc:run{until_stable=true, frames=, stable_frames=}` | Runs until the screen has not changed for `stable_frames` frames (default 12), at most `frames` (default 3600). The table has `stable` |
| `calc:screenshot(path)` | Saves the screen as a PNG |
| `calc:screen_hash()` | A 16 digit hex hash of the screen pixels |
| `calc:screen_text()` | The text on the screen as a list of lines, read from the OS fonts |
| `calc:screen_matches(png, tolerance)` | Returns whether the screen matches and the fraction of differing pixels |
| `calc:send(path)` | Sends every variable in a `.8x*` file, or a `.8ek` app, over the emulated USB link |
| `calc:send_program(name, source)` | Tokenizes TI-BASIC source and sends it as a program |
| `calc:launch(name)` | Starts a program from the home screen through the `prgm` menu |
| `calc:usb_attach(device, path or options)` | Plugs a device into the USB port. The second argument is a path, or a table `{path = ..., aliases = {["192.168.84.1"] = "127.0.0.1"}}`: for `"ethernet"` and `"wifi"`, each alias sends what the calculator sends to the first address to the second address on this computer, so a test server can run on localhost while a program talks to a fixed address. `"ethernet"` is a CDC-ECM adapter (the calculator is USB host, as with lwIP-CE and usbdrvce) and `"wifi"` is the lwIP-CE ESP32 Wi-Fi bridge (the calculator is the USB device); both reach the network through a built-in NAT where DHCP gives 10.0.2.15, 10.0.2.2 is this computer and 10.0.2.3 answers DNS. With `bridge = "host:port"` they skip the NAT and exchange raw Ethernet frames as UDP datagrams with that address instead (an empty datagram announces the bridge's own port), so a test harness can connect the calculator to a TAP interface or inject and capture frames itself; `address = "192.168.84.2/24"`, `gateway` and `dns` make CEbox answer the calculator's DHCP requests with that lease. `"disk"` takes a raw disk image with an MBR partition, `"folder"` shows a folder as a FAT32 stick (saved back when the program closes the drive or on unplug), `"passthrough"` takes `"vid:pid"` or `"bus-port"` of a real device. Paths are inside the test folder. While something is plugged in, `send` is refused, as on hardware |
| `calc:usb_detach()` | Unplugs it |
| `calc:variables()` | The VAT as a list of tables: `name`, `type`, `archived`, `address`, `size`, and for reals `value` (a number) and `text` |
| `calc:memory(address, length)` | Reads memory as a Lua string of bytes |
| `calc:poke(address, bytes)` | Writes a string of bytes into memory |
| `calc:registers()` | `a f af bc de hl ix iy sp spl sps pc i r mbase`, the alternate set (`hl_alternate`...), `adl madl halted ief1` and `flags` (`s z h pv n c`) |
| `calc:set_register(name, value)` | Changes `a f af bc de hl ix iy sp spl sps mbase pc` |
| `calc:breakpoint{address=, end_address=, read=, write=, execute=, condition=, log=, hit_target=}` | Adds a breakpoint or watchpoint over a range and returns its id. Execute is the default. Addresses are numbers, `"$D00000"` strings or loaded symbols. `condition` is an expression that must hold, `log` turns it into a logpoint that records a message instead of stopping, `hit_target` stops from that hit on. Expressions are described in [agents.md](agents.md#expressions) |
| `calc:evaluate(expression)` | The value of an expression, for example `calc:evaluate("l[sp]")` |
| `calc:log(keep)` | Logpoint messages as a list of `{breakpoint, pc, cycles, text}`, cleared unless `keep` is true. Failure traces include them too |
| `calc:load_symbols(path)` | Loads `name equ value` symbols from an include file, returns how many |
| `calc:remove_breakpoint(id)` | Removes it, returns whether it existed |
| `calc:basic_breakpoint(program, line, enabled)` | Sets (or with `enabled` false removes) a TI-BASIC source breakpoint; lines start at 1 |
| `calc:step(mode)` | Steps `"into"` (default), `"over"` or `"out"` and returns the stop table |
| `calc:console()` | Returns the console output and error text |
| `calc:snapshot()` / `calc:restore(snapshot)` | Saves and restores the whole machine in memory |
| `calc:clone()` | A second, independent calculator in the same state |
| `calc:save_state(path)` | Writes a state file that `cebox serve` can open with `state` |
| `calc:cycles()`, `calc:frames()` | CPU cycles and frames since power on |
| `calc:reset()` | Resets the calculator |

Key names: `graph trace zoom window yequ 2nd mode del on sto ln log square recip math alpha 0 1 2 3 4 5 6 7 8 9 comma sin apps xton dot lparen cos prgm stat neg rparen tan vars enter add sub mul div power clear down left right up`. They are also in `cebox.keys`.

## Scripts and the `cebox` module

`cebox script FILE.lua` runs a script with the same API. `cebox.open{rom=, state=, boot=true, revision=}` returns a calculator: from a state file, from a ROM, or from the ROM given with `--rom`, `CEBOX_ROM` or `cebox.toml`. `revision` (`"pre-a"` or `"i"`) overrides the hardware revision the boot code suggests. `boot=false` returns the machine at power on. Inside tests `cebox.open{}` returns a fresh copy of the booted machine. `cebox.keys`, `cebox.version`, `cebox.frames_per_second` and `cebox.artifacts` (the artifacts folder, when there is one) are also available. `print` and `io.write` go to standard output in scripts and into the test report in tests.

## Failures and artifacts

A failing or erroring test saves into `ARTIFACTS/<file>/<test>/`:

| File | Contents |
| --- | --- |
| `screenshot.png` | The screen at the moment of the failure |
| `state.cebox` | The whole machine. Open it with `{"command":"open","arguments":{"state":"..."}}` in `cebox serve` or `cebox.open{state=...}` to continue exactly where the test stopped |
| `trace.txt` | The failure, registers, frame and cycle counts, call stack, stack words, the last 256 executed instructions, the instruction at PC, console output, logpoint messages and the test's printed output |
| `actual.png`, `diff.png` | Written by `expect_screen` on a mismatch |

Runs are deterministic: the same ROM, test and CEbox version always produce the same cycles, memory and screens, so a failure reproduces by running the test again.

## Reports

The JSON report has a `summary` (`total`, `passed`, `failed`, `errors`, `skipped`, `duration_ms`) and a `tests` list. Each test has `file`, `name`, `status` (`pass`, `fail`, `error`, `skipped`), `duration_ms`, `message`, `location` (`file:line`), `artifacts`, `frames`, `cycles` (emulated time the test used) and `output`. A failed assertion is `fail`; a Lua error, an emulator error or a timeout is `error`.

The JUnit report has one `testsuite` per file and one `testcase` per test, with `failure`, `error`, `skipped` and `system-out` elements.

## Sandbox

Test files and scripts are untrusted. They run in a Lua 5.4 sandbox:

- No `os.execute`, `os.exit`, `os.remove`, `os.rename`, `os.getenv`, `io.popen`, `package`, `debug` or `string.dump`. `os` keeps `clock`, `time`, `date` and `difftime`.
- `io.open`, `dofile`, `loadfile`, `require` and every path given to the calculator only reach the script's folder and the artifacts folder. Symbolic links are resolved before the check.
- `load` only accepts text chunks, never precompiled bytecode.
- Lua memory is limited to 512 MiB, and at most 64 calculators and snapshots exist at once.
- Each test, `setup` and file load has a wall time limit (`--timeout`). The limit is checked inside Lua code, inside long emulator runs, and again after `pcall`, so a script cannot catch the timeout and keep going.

## Example: lwHTTP's HTTPTEST

lwHTTP's device suite expects httpbin at `192.168.84.1:8080` and `:8081` and the internet for its TLS probes. With httpbin on this computer (`gunicorn -k gthread --threads 8 -b 127.0.0.1:8080 -b 127.0.0.1:8081 httpbin:app`), the whole extended suite passes in CEbox (`DONE pass 155 fail 0`). HTTPTEST archives its `HTTPLOG` appvar when it finishes:

```lua
test("HTTPTEST", function(calc)
  for _, name in ipairs({"clibs.8xg", "lwIPINST.8xp", "lwip.8xv", "lwIPCERT.8xv", "LWHTTP.8xv", "HTTPCI.8xv", "HTTPTEST.8xp"}) do
    calc:send(name)
  end
  for i = 0, 9 do calc:send("LWIP." .. i .. ".8xv") end
  calc:launch("INSTALL")
  calc:run{until_stable = true, frames = 6000, stable_frames = 120}
  calc:press("left", "enter")
  calc:usb_attach("ethernet", {aliases = {["192.168.84.1"] = "127.0.0.1"}})
  calc:launch("HTTPTEST")
  for _ = 1, 1500 do
    calc:run{frames = 60}
    for _, v in ipairs(calc:variables()) do
      if v.name == "HTTPLOG" and v.archived then return end
    end
  end
  error("HTTPTEST did not finish")
end)
```

Build LWHTTP and HTTPTEST with the toolchain, ce-libify and lwIP-CE versions that lwHTTP's CI pins, and use the `truststore-latest` lwIPCERT.
