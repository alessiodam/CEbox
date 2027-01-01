# cebox boot

`cebox boot` boots a ROM headless, optionally presses some keys, prints a summary and saves a screenshot. It is the quickest way to check that a ROM works and that CEbox runs on a machine.

```sh
cebox boot --rom rom.rom --keys 2,add,2,enter --screenshot out.png
```

## Options

```text
cebox boot --rom ROM [--seconds N] [--keys a,b,c] [--screenshot FILE] [--arm-firmware FILE]
```

| Option | Default | Meaning |
| --- | --- | --- |
| `--rom ROM` | required | The ROM image to boot. `CEBOX_ROM` and `cebox.toml` are not read by this command |
| `--seconds N` | `10` | Emulated seconds to run before pressing keys. A whole number |
| `--keys a,b,c` | none | [Key names](../reference/keys.md) separated by commas, pressed in order after the boot time |
| `--screenshot FILE` | none | Save the final screen as a 320 by 240 PNG |
| `--arm-firmware FILE` | none | [Firmware](../reference/coprocessor.md#firmware) for the coprocessor of a Python edition |

Options also accept the `--name=value` form, for example `--seconds=4`. An unknown option or a key name that does not exist stops the command with an error and exit code 1.

## What it does

1. Loads the ROM. The hardware revision is guessed from the boot code.
2. Runs `--seconds` emulated seconds (60 frames each).
3. Presses each key in `--keys`: held for 6 frames, then released for 6 frames. It does not wait for the OS between keys, so give the boot enough `--seconds` before the first key.
4. Runs one more emulated second, so the screen shows the result of the last key.
5. Prints the summary and the variables, and saves the screenshot.

Breakpoints and other debugger stops do not apply here; for anything more involved use [`cebox script`](script.md) or [`cebox serve`](../protocol/json-lines.md).

## Output

For example:

```text
ran 10 emulated seconds in 0.52 s (19.2x), pc=..., cycles=..., instructions=..., halted=true, ief1=true
vat| type 00 "A" at ... 5
vat| type 05 "HELLO" at ... 42 bytes
vat| type 15 "SAVE" at ... archived 128 bytes
saved out.png
```

The first line:

| Part | Meaning |
| --- | --- |
| `ran N emulated seconds` | The `--seconds` value. Key presses and the final second are not counted |
| `in X s (Yx)` | Host time for the whole run, and `N` divided by it |
| `pc` | Program counter at the end, 6 hex digits |
| `cycles` | CPU cycles since power on |
| `instructions` | Instructions executed since power on |
| `halted` | Whether the CPU is halted. On an idle home screen it is usually `true` |
| `ief1` | Whether interrupts are enabled |

For a Python edition, a second line shows the state of its [coprocessor](../reference/coprocessor.md): mode, `pc`, instructions and whether it has firmware.

Then one `vat|` line per entry in the variable table:

| Part | Meaning |
| --- | --- |
| `type TT` | Type byte in hex: `00` real, `05` program, `06` protected program, `15` appvar and so on |
| `"NAME"` | The raw name, quoted |
| `at XXXXXX` | Address of the data, 6 hex digits |
| `archived` | Present when the variable is in the archive |
| last part | For reals, the value; otherwise the size, as `N bytes` |

The last line, `saved FILE`, appears when `--screenshot` was given.

## Exit code

0 when it ran, 1 on any error: a missing `--rom`, a ROM that cannot be read or loaded, an unknown key, or a screenshot that cannot be written. Errors are printed to standard error.

## Examples

Check that a ROM boots to the home screen:

```sh
cebox boot --rom rom.rom --seconds 4 --screenshot home.png
```

Compute something and look at it:

```sh
cebox boot --rom rom.rom --keys 6,mul,7,enter --screenshot answer.png
```
