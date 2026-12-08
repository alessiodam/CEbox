# Testing calculator software

`cebox test` runs tests for TI-84 Plus CE programs. Tests are Lua files. It is built for CE C and assembly developers, TI-BASIC developers, AI agents and the CEagle scanner:

- Tests are plain files next to your code.
- Cycle accounting is deterministic. Set `CEBOX_SRAM_SEED=<248 hex digits>` to give all newly opened calculators a fixed bus-noise seed; omit it to get a 124-byte OS-CSPRNG seed.
- Results come out as text, JSON or JUnit XML.
- Every failure leaves behind the files needed to inspect and resume the machine state, including its SRAM seed and generator state.
- No display is needed, so it runs anywhere, including CI.

This page is the guide. The [Test API](testing/api.md) lists every function, [Running tests and reports](testing/reports.md) covers every option and output, and [CI](ci.md) shows how to run it in a pipeline.

## Before you start

You need the `cebox` binary (see [Install](getting-started/install.md)) and a ROM dumped from your own calculator (see [Getting a ROM](getting-started/rom.md)). CEbox does not ship one.

Tell CEbox where the ROM is in one of three ways, checked in this order:

1. `--rom path/to/rom.rom` on the command line
2. the `CEBOX_ROM` environment variable
3. a `cebox.toml` file in the test folder or any folder above it:

```toml
rom = "../ROM/rom_5.4.0034.rom"
```

A relative path in `cebox.toml` is relative to that file. A `cebox.toml` at the root of your project is the easiest: every test below it finds the ROM.

## A first test

Save this as `tests/home_screen.test.lua`:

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

Run it:

```sh
cebox test tests
```

Each test receives its own calculator, `calc`, already booted to the home screen. The first run of the second test fails, because `home_screen_2_plus_2.png` does not exist yet: the test saves the current screen as `actual.png` in its artifacts folder and says where. Look at it, and if it is right, copy it next to the test as `home_screen_2_plus_2.png`. From then on the test compares against it.

## File layout

```text
my-program/
├── cebox.toml                  rom = "..."
├── bin/
│   └── MYPROG.8xp              your built program
└── tests/
    ├── menu.test.lua
    ├── gameplay.test.lua
    ├── title_screen.png        reference screens
    └── helpers.lua             shared Lua code, loaded with require("helpers")
```

- Test files end in `.test.lua`. Folders are searched recursively; hidden folders, `target` and `node_modules` are skipped.
- Paths in a test (`calc:send`, `expect_screen`, `require`, `io.open`) are relative to the test file's folder, and must stay inside it or the artifacts folder. Put the files a test needs at or below its folder, or copy them there as a build step.
- Each file runs on its own, in parallel with the others. When there are more threads than files, the tests inside a file also run in parallel, each on its own copy of the machine `setup` left behind; results are still reported in file order.
- `cebox-artifacts/` appears when a test fails. Add it to `.gitignore`.

## How a test runs

1. CEbox boots the ROM once per run.
2. For each file, `setup` (if there is one) runs once on a copy of the booted machine. The machine it leaves becomes the starting point for every test in the file. Use it for expensive preparation, such as sending your program:

    ```lua
    setup(function(calc)
      calc:send("MYPROG.8xp")
    end)
    ```

3. Each test gets a fresh copy of that starting point. `before_each` hooks run on it first, then the test.

Tests never see each other's changes, and copies are instant, so a test costs only the emulated time it actually runs.

## Test files

| Function | Meaning |
| --- | --- |
| `test(name, function(calc) ... end)` | A test. `calc` is a fresh calculator |
| `skip(name, function(calc) ... end)` | A test that is reported as skipped and not run |
| `describe(name, function() ... end)` | A group. Its name prefixes the test names, joined with ` > ` |
| `before_each(function(calc) ... end)` | Runs on the test's calculator before every test in the same group and in nested groups |
| `setup(function(calc) ... end)` | Runs once per file at the top level. The state it leaves becomes the starting point of every test in the file |

## Driving the calculator

The most used methods. Every method is in the [Test API](testing/api.md#calculator-methods).

| Method | What it does |
| --- | --- |
| `calc:press(key, ...)` | Presses [keys](reference/keys.md) one after the other, waiting for the OS before each key and after the last, so the result is ready |
| `calc:type(text)` | Types text: digits, uppercase letters, `+ - * / ^ ( ) . , : "`, `~` for the negative sign, `→` for store, newline for enter |
| `calc:send(path)` | Sends a `.8x*` file or a `.8ek` app over the emulated USB link |
| `calc:send_program(name, source)` | Tokenizes TI-BASIC source and sends it as a program |
| `calc:launch(name)` | Starts a program from the home screen |
| `calc:run{...}` | Runs for a time (`frames`, `ms`, `cycles`), until an expression holds (`stop_when`), or until the screen settles (`until_stable`) |
| `calc:screen_text()` | The screen as lines of text |
| `calc:variables()` | The variables on the calculator |

```lua
test("the program stores its result", function(calc)
  calc:send_program("HELLO", 'Disp "HELLO"\n6*7→B')
  calc:launch("HELLO")
  calc:run{until_stable = true}
  expect_variable(calc, "B"):to_be(42)
end)
```

## Assertions

A failed assertion reports the expected value, the actual value and the line in the test file, and marks the test `fail`. Any other error marks it `error`.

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

Plain Lua works too: `error("the level did not load")` fails the test with that message (status `error`).

## Making tests reliable

- **Wait for state, not time.** `calc:run{until_stable = true}` returns as soon as the screen stops changing, and `calc:run{stop_when = "[flag] == 1"}` as soon as an [expression](reference/expressions.md) holds. Both report when it never happens instead of hanging.
- **Bound everything.** `--timeout` limits each test's wall time (default 60 seconds) and `run` takes frame and cycle limits. A hung program fails one test instead of the whole run.
- **Prefer text and variables to pixels.** `screen_text` and `expect_variable` survive cosmetic changes; reference screens catch everything, including what you did not mean to test. Use `tolerance` for screens with noise.
- **Load symbols.** `calc:load_symbols("ti84pceg.inc")` or your program's own equates let breakpoints and expressions use names, which keeps tests working when code moves.
- **Record values with logpoints.** `calc:breakpoint{address = "drawSprite", log = "x={a} y={l}"}` records values without stopping or changing timing. Read them with `calc:log()`; they are also in `trace.txt` when a test fails.
- **Stop exactly where it goes wrong.** `calc:breakpoint{address = "drawSprite", condition = "a > 7"}` stops at the bad call, and `hit_target = 100` at the 100th.

## Networking in tests

`calc:usb_attach("ethernet")` or `calc:usb_attach("wifi")` connects the calculator to the network through a built-in NAT that needs no root. 10.0.2.2 is your computer. To make a fixed address that your program uses reach a server on your computer, add an alias:

```lua
calc:usb_attach("ethernet", {aliases = {["192.168.84.1"] = "127.0.0.1"}})
```

`CEBOX_ALIASES` sets aliases for every `usb_attach("ethernet")` and `usb_attach("wifi")` in the run, as `GUEST=HOST` pairs separated by commas or spaces (`CEBOX_ALIASES="192.168.84.1=127.0.0.1"`). Aliases passed to `usb_attach` are applied after them and win for the same guest address. `cebox serve` and `cebox mcp` read it too. Everything else, including the UDP frame bridge, is in [Networking](reference/networking.md).

## When a test fails

A failing or erroring test saves `screenshot.png`, `state.cebox` and `trace.txt` (registers, call stack, the last 256 instructions, console output, logpoint messages and the test's printed output) into `cebox-artifacts/<file>/<test>/`. Open `state.cebox` in the desktop app, a script or `cebox serve` to continue exactly where the test stopped. Details in [Running tests and reports](testing/reports.md#artifacts).

## Scripts

`cebox script FILE.lua` runs any Lua file against the emulator with the same calculator API, outside the test runner. Use it to explore a program before writing tests, or for one-off automation. See [Scripts](cli/script.md).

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
