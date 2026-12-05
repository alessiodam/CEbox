# Running tests and reports

Everything about the `cebox test` command: its options, how it finds tests and ROMs, what it prints, the JSON and JUnit reports, the files it saves when a test fails, and how to replay a failure.

## Command line

```text
cebox test [PATHS...] [--rom ROM] [--filter TEXT] [--jobs N] [--shard INDEX/COUNT]
           [--json FILE] [--junit FILE] [--artifacts DIR] [--timeout SECONDS]
```

| Option | Meaning |
| --- | --- |
| `PATHS...` | Test files or folders. Folders are searched for `*.test.lua`. Default: the current folder |
| `--rom ROM` | The ROM image to boot. See [Finding the ROM](#finding-the-rom) |
| `--filter TEXT` | Run only tests whose full name or file path contains `TEXT`, ignoring case |
| `--jobs N` | Run test files, and the tests inside them, in parallel on `N` threads, 1 to 256. Default: the number of CPU threads |
| `--shard INDEX/COUNT` | Run only one share of the test files, to split a suite across CI jobs. See [Sharding](#sharding) |
| `--json FILE` | Write a [JSON report](#json-report) |
| `--junit FILE` | Write a [JUnit XML report](#junit-report) |
| `--artifacts DIR` | Where failures save their files. Default: `cebox-artifacts` |
| `--timeout SECONDS` | Wall time limit for each test, for `setup` and for loading each file. Fractions are allowed. More than 0 and at most 86400. Default: 60 |

Options also accept the `--name=value` form, for example `--jobs=4`. Folders for `--json` and `--junit` are created when missing. The `NO_COLOR` environment variable turns off colors in the terminal output; colors are also off when standard output is not a terminal.

```sh
cebox test                                  # every *.test.lua below the current folder
cebox test examples/tests --rom os.rom      # one folder, an explicit ROM
cebox test --filter "home screen" --json report.json --junit junit.xml
```

## Finding tests

- A folder is searched recursively, in sorted order, for files whose names end in `.test.lua`.
- Hidden files and folders (names starting with `.`), and folders named `target` or `node_modules`, are skipped. The search goes at most 32 folders deep and stops with an error past 100,000 files.
- A file named on the command line runs even if its name does not end in `.test.lua`.
- A file found twice, for example through a folder and by name, runs once.
- Test files run in parallel. When there are more threads than files, the tests inside a file share the spare threads, each starting from its own copy of the `setup` machine. Results stay in file order.

## Finding the ROM

Each test file looks for its ROM in this order:

1. `--rom`
2. the `CEBOX_ROM` environment variable, when it is set and not empty
3. a `rom = "path"` line in the first `cebox.toml` found walking up from the test file's folder

```toml
rom = "../ROM/rom_5.4.0034.rom"
```

A relative path in `cebox.toml` is relative to the folder of that `cebox.toml`. Only a top-level `rom` key is read, before any `[section]`; single or double quotes both work. Files larger than 64 KiB are ignored.

Each ROM is booted once per run. Every test then starts from a copy of that booted machine, or of the machine its file's `setup` left behind, so tests run in milliseconds and never see each other's changes.

## Terminal output

Results are printed one file at a time, as each file finishes. For example:

```text
tests/home_screen.test.lua
  PASS   home screen > adds two numbers (12 ms)
  FAIL   home screen > draws the expected screen (35 ms)
        tests/home_screen.test.lua:31
        the screen differs from home_screen_2_plus_2.png in 1.20% of pixels, the tolerance is 0.00%, see ... and ...
        saved cebox-artifacts/tests_home_screen.test.lua/home_screen___draws_the_expected_screen/actual.png
        ...
  SKIP   home screen > later

1 passed, 1 failed, 0 errors, 1 skipped (3 tests) in 0.84 s
```

Each failing test shows its location, its message and the files it saved. A test that does not pass also shows what it printed (`print` and `io.write`) under `output:`.

## Test status

| Status | Meaning |
| --- | --- |
| `pass` | The test ran to the end |
| `fail` | An assertion failed (`expect`, `expect_screen`, `expect_variable`, `expect_console`) |
| `error` | Any other problem: a Lua error, an emulator error, a timeout, or a failed `setup` (every selected test in the file then errors with `setup failed: ...`) |
| `skipped` | Declared with `skip` |

When a whole file cannot be loaded (a syntax error, or an error at its top level), it is reported as one test named `(file)` with status `error`.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Every test passed (skipped tests do not count against it) |
| 1 | At least one test failed or errored |
| 2 | Usage or configuration problem: an unknown option, a bad option value, no test files found, no ROM, a ROM that cannot be read or does not boot, no test ran outside `--shard` (for example a filter that matched nothing), or a report that could not be written |

A filter that matches nothing is an error on purpose, so a renamed test cannot silently stop running. With `--shard`, a shard that ends up with no tests passes instead.

## JSON report

`--json FILE` writes an object like this (shortened):

```json
{
  "summary": {
    "total": 3,
    "passed": 1,
    "failed": 1,
    "errors": 0,
    "skipped": 1,
    "duration_ms": 840
  },
  "tests": [
    {
      "file": "tests/home_screen.test.lua",
      "name": "home screen > draws the expected screen",
      "status": "fail",
      "duration_ms": 35,
      "message": "the screen differs from home_screen_2_plus_2.png in 1.20% of pixels, ...",
      "location": "tests/home_screen.test.lua:31",
      "artifacts": [
        "cebox-artifacts/tests_home_screen.test.lua/home_screen___draws_the_expected_screen/actual.png",
        "cebox-artifacts/tests_home_screen.test.lua/home_screen___draws_the_expected_screen/diff.png",
        "cebox-artifacts/tests_home_screen.test.lua/home_screen___draws_the_expected_screen/screenshot.png",
        "cebox-artifacts/tests_home_screen.test.lua/home_screen___draws_the_expected_screen/state.cebox",
        "cebox-artifacts/tests_home_screen.test.lua/home_screen___draws_the_expected_screen/trace.txt"
      ],
      "frames": 74,
      "cycles": 3551232,
      "output": ""
    }
  ]
}
```

`summary`:

| Field | Type | Meaning |
| --- | --- | --- |
| `total` | integer | Tests reported |
| `passed`, `failed`, `errors`, `skipped` | integer | Tests per status |
| `duration_ms` | integer | Wall time of the whole run |

Each entry of `tests`:

| Field | Type | Meaning |
| --- | --- | --- |
| `file` | string | Test file path as given or found, without a leading `./` |
| `name` | string | Full test name, groups joined with ` > `, or `(file)` |
| `status` | string | `pass`, `fail`, `error` or `skipped` |
| `duration_ms` | integer | Wall time of the test, hooks included. `0` for skipped tests |
| `message` | string or null | Why it failed or errored. `null` when it passed |
| `location` | string or null | `file:line` in the test file where it failed, when known |
| `artifacts` | list of strings | Files saved for this test. Empty when it passed |
| `frames` | integer | Emulated frames the test ran |
| `cycles` | integer | CPU cycles the test ran |
| `output` | string | What the test printed |

The [`run_tests`](../protocol/tools.md#run_tests) tool returns the same object, plus `exit_code` and `artifacts` (the folder used).

## JUnit report

`--junit FILE` writes JUnit XML that GitHub, GitLab, Jenkins and most CI systems read. For example (shortened):

```xml
<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="cebox" tests="3" failures="1" errors="0" skipped="1" time="0.840">
  <testsuite name="tests/home_screen.test.lua" tests="3" failures="1" errors="0" skipped="1" time="0.047">
    <testcase classname="tests/home_screen.test.lua" name="home screen &gt; adds two numbers" time="0.012">
    </testcase>
    <testcase classname="tests/home_screen.test.lua" name="home screen &gt; draws the expected screen" time="0.035">
      <failure message="the screen differs ...">tests/home_screen.test.lua:31: the screen differs ...
artifact: cebox-artifacts/.../actual.png
artifact: cebox-artifacts/.../diff.png</failure>
    </testcase>
    <testcase classname="tests/home_screen.test.lua" name="home screen &gt; later" time="0.000">
      <skipped/>
    </testcase>
  </testsuite>
</testsuites>
```

- One `testsuite` per test file, one `testcase` per test. `classname` is the file.
- A failed test has a `failure` element, an errored test an `error` element. The `message` attribute is the message; the element's text is `location: message` followed by one `artifact: PATH` line per saved file.
- A skipped test has `skipped`.
- A test that printed something has `system-out` with its output.
- Times are in seconds with three decimals.

## Artifacts

When a test fails or errors, CEbox saves files into a folder for that test:

```text
ARTIFACTS/<file>/<test>/
```

`ARTIFACTS` is `--artifacts` (default `cebox-artifacts`). `<file>` and `<test>` are the file path and the full test name made safe for any file system: every character other than ASCII letters, digits, `-` and `.` becomes `_`, a leading `.` becomes `_`, and names are cut to 80 characters. For example `tests/home_screen.test.lua` and `home screen > adds 2+2` give `tests_home_screen.test.lua/home_screen___adds_2_2`.

| File | Written | Contents |
| --- | --- | --- |
| `screenshot.png` | every failure or error | The screen at the moment of the failure |
| `state.cebox` | every failure or error | The whole machine. Open it to continue exactly where the test stopped |
| `trace.txt` | every failure or error | What happened, as text (below) |
| `actual.png` | by `expect_screen` | The screen that did not match, or that has no reference yet |
| `diff.png` | by `expect_screen` | Differing pixels in red over a dimmed copy of the screen |

To accept a new reference screen, copy `actual.png` next to the test under the name the test uses.

### trace.txt

`trace.txt` has these sections, in order:

1. `failure:` the message.
2. `registers:` every register, `adl`, `madl`, `halted` and `ief1`, then `frames`, `cycles` and `instructions`.
3. `call stack (innermost first):` calls, restarts and interrupts with their target, return address and stack pointer.
4. `stack words at spl:` the 8 long words on top of the stack.
5. `last executed instructions`: the last 256 instructions, oldest first, with their cycle counts.
6. `next instruction:` the instruction at PC.
7. `console output:` and `console errors:` what the program printed with `dbg_printf`.
8. `logpoints, oldest first:` up to the last 200 logpoint messages.
9. `lua output:` what the test printed.

## Sharding

`--shard INDEX/COUNT` splits the test files between jobs. The list of files, in the order they were found (sorted within each folder), is dealt round robin: shard `INDEX` runs files `INDEX`, `INDEX + COUNT`, `INDEX + 2 * COUNT` and so on (counting from 1). `--shard 1/3`, `--shard 2/3` and `--shard 3/3` together run every file exactly once. `COUNT` is at most 1024.

Sharding splits files, not tests, so spread slow tests across several files. A shard that ends up with no tests passes.

## Replaying a failure

Cycle accounting is deterministic, but unmapped-memory reads return fresh bytes from the host operating system CSPRNG. A failure's machine state can be restored for inspection; future bus-noise reads are fresh. Artifacts include:

- Read `trace.txt` for the registers, the call stack, the last 256 instructions, console output and logpoint messages.
- Open `state.cebox` in the desktop app (`cebox-gui state.cebox`) and continue in the debugger.
- Open it in a script: `local calc = cebox.open{state = "state.cebox"}` (the file must be inside the script's folder).
- Hand it to an agent: `{"command": "open", "arguments": {"state": "state.cebox"}}` in `cebox serve` or `cebox mcp`, then `registers`, `history`, `evaluate` and so on.
