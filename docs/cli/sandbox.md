# Sandbox

The sandbox runs a calculator program you do not trust and reports what it did, as JSON: whether it crashed or reset the calculator, wrote to flash, touched protected hardware, called into the boot code, and which variables it created, changed or deleted. It was built for the CEagle scanner, which runs CEbox as a subprocess and reads the report, and it works the same for any other tool or AI agent.

The sandbox is the `sandbox` command of `cebox serve` and `cebox mcp`. There is no separate `cebox sandbox` subcommand.

!!! note "Not the Lua sandbox"
    Lua test files and scripts also run in a sandbox that limits what the Lua code can do on your computer. That is described in [Scripts](script.md#the-lua-sandbox). This page is about watching a calculator program.

## Running it

Open a session first, then call `sandbox`. From a shell:

```sh
printf '%s\n' \
  '{"id":1,"command":"open","arguments":{"rom":"rom.rom"}}' \
  '{"id":2,"command":"sandbox","arguments":{"files":["SUSPECT.8xp"],"seconds":30}}' |
  cebox serve
```

The second response holds the report in `result` and the final screen as `png_base64`. In MCP, call the `sandbox` tool with the same arguments; the screenshot comes back as image content.

The sandbox runs on the session as it is and changes it. To keep a clean machine for the next program, take a [`snapshot`](../protocol/tools.md#snapshot) before and [`restore`](../protocol/tools.md#restore) it after, or run each program in a [`fork`](../protocol/tools.md#fork).

## Arguments

| Argument | Type | Default | Meaning |
| --- | --- | --- | --- |
| `files` | list of strings | none | `.8x*` files to send over the USB link first, at most 4 MiB each |
| `run` | string | the only program sent | Program to launch from the home screen. When it is left out and the files hold exactly one program, that one runs; otherwise nothing is launched |
| `keys` | list of strings | none | [Keys](../reference/keys.md) to press after launching, each held 4 frames with 4 frames between |
| `seconds` | integer | `20` | Emulated time budget. Values above 600 are lowered to 600 |
| `wall_seconds` | integer | `60` | Host time budget |
| `session` | string | `"main"` | Session to run in |

## What happens

1. CEbox records the flash contents, the hardware event counters and the variables on the calculator.
2. It sends `files` over the emulated USB link and records the variables again.
3. It launches `run` and presses `keys`.
4. It runs in steps of one emulated second until one of these:
    - the program returned: the CPU is halted and no program is running,
    - emulation stopped for another reason, such as a reset or a breakpoint,
    - `seconds` of emulated time passed,
    - `wall_seconds` of host time passed.
5. It compares everything with the records and returns the report and a screenshot.

Problems while sending, launching or pressing keys do not stop the run. They are listed in `errors`.

## The report

An example for a program that created one appvar and returned:

```json
{
  "program": "SUSPECT",
  "state": "returned",
  "emulated_seconds": 3.0,
  "wall_seconds": 0.41,
  "timed_out": false,
  "stop": {"stopped": "limit"},
  "errors": [],
  "monitor": {
    "resets": 0,
    "non_maskable_interrupts": 0,
    "opcode_traps": 0,
    "flash_unlocks": 0,
    "flash_writes": 0,
    "protected_port_writes": 0,
    "boot_calls_from_ram": 0,
    "privilege_violations": 0
  },
  "coprocessor": null,
  "flash_changes": [],
  "variables": {
    "created": ["SAVE (appvar)"],
    "modified": [],
    "deleted": [],
    "deleted_existing": []
  },
  "console": ""
}
```

| Field | Type | Meaning |
| --- | --- | --- |
| `program` | string or null | The program that was launched |
| `state` | string | `returned`: the program finished and the OS is idle. `waiting`: the CPU is halted with the program still running, for example in a key loop. `busy`: the CPU was still running code when the run ended |
| `emulated_seconds` | number | Emulated time the run took, in whole seconds |
| `wall_seconds` | number | Host time the whole call took |
| `timed_out` | boolean | `true` when `wall_seconds` ran out |
| `stop` | object | Why the last step of emulation stopped, in the [stop](../protocol/tools.md#stop) format. `limit` is normal; `reset` or `nmi` mean the program crashed the calculator |
| `errors` | list of strings | Failures while sending, launching or pressing keys |
| `monitor` | object | Hardware events during the call, below |
| `coprocessor` | object or null | What happened on the [ARM coprocessor](../reference/coprocessor.md) of a Python edition during the call: its `mode` at the end, `spi_frames` exchanged, `resets` and `watchdog_resets` it caused itself, `faults`, and `flash_writes`. A program that writes its flash replaces its firmware. `null` on other calculators |
| `flash_changes` | list | Flash regions whose bytes changed, below |
| `variables` | object | Variable changes, below |
| `console` | string | Text the program printed with `dbg_printf` |

### `monitor`

Each counter is the number of events between the start and the end of the call, sending included.

| Counter | Counts |
| --- | --- |
| `resets` | Calculator resets, for example from the watchdog |
| `non_maskable_interrupts` | NMIs, which the hardware raises on stack overflow and protection violations |
| `opcode_traps` | Invalid opcodes the CPU trapped on |
| `flash_unlocks` | Times the flash unlock sequence ran |
| `flash_writes` | Byte writes to flash while it was unlocked |
| `protected_port_writes` | Writes to the protected port range |
| `boot_calls_from_ram` | Calls and restarts from RAM straight into the boot code |
| `privilege_violations` | Writes to protected memory or flash, and port writes, from unprivileged code |

The counters include what the OS does during the call, not only the program's own code. A program that unlocks or writes flash, or calls the boot code from RAM, deserves a closer look.

### `flash_changes`

A list of `{"region": NAME, "bytes_changed": N}`, one entry per region with at least one changed byte:

| Region | Flash range |
| --- | --- |
| `boot code` | $000000 to $01FFFF |
| `operating system` | $020000 to $0BFFFF |
| `archive` | $0C0000 to $3AFFFF |
| `certificate` | $3B0000 to $3BFFFF |
| `reserved` | $3C0000 to $3FFFFF |

Archiving a variable legitimately changes `archive`. Changes to `boot code`, `operating system` or `certificate` are never normal for a program.

### `variables`

Variables are named `NAME (type)`, for example `SAVE (appvar)`. Hidden system programs and `Ans` are left out.

| Field | Meaning |
| --- | --- |
| `created` | Variables that exist after the run but did not exist after sending |
| `modified` | Variables that existed after sending and whose contents or archived flag changed |
| `deleted` | Variables that existed after sending and are gone |
| `deleted_existing` | Variables that were on the calculator before sending and are gone |

## Limits

- `seconds` is at most 600. `wall_seconds` is checked once per emulated second, so a run can go a little past it.
- Only `.8x*` variable files can be sent. Flash apps and OS files are not accepted here; send them first with [`send_file`](../protocol/tools.md#send_file).
- Emulation is deterministic: the same ROM, state, files and keys give the same report every time. Host time (`wall_seconds`, `timed_out`) is the only exception.
