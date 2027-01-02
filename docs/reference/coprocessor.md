# ARM coprocessor

The Python editions of the calculator hold a second processor: an ATSAMD21 with an ARM Cortex-M0+ at 48 MHz, 256 KB of flash and 32 KB of RAM. TI-OS only uses it to run Python. Projects such as ARMAccel put their own firmware on it. CEbox emulates this chip next to the eZ80 whenever the ROM is from a Python edition.

CEbox finds out from the calculator's certificate, which is part of the ROM dump. Other ROMs have no coprocessor, and every command on this page then fails with an error that says so.

## Firmware

A ROM dump holds the calculator's flash, not the flash of the coprocessor. In CEbox the chip therefore starts empty, with a built-in bootloader that speaks the same protocol as TI's. There are two ways to put firmware on it:

- **On the calculator**, as on hardware: a program such as the ARMAccel app sends UF2 blocks to the bootloader over SPI. TI's own firmware is part of TI's Python app, so that app has to be on the calculator.
- **From a file**, which skips the transfer:

| Where | How |
| --- | --- |
| Desktop app | Drop a `.uf2` or `.bin` file on the window, or click **Load firmware** in the [Coprocessor tab](../desktop/debugger.md#coprocessor) |
| `cebox boot` | `--arm-firmware FILE` |
| JSON lines and MCP | The `arm_firmware` argument of `open`, or [`arm_load_firmware`](../protocol/tools.md#arm_load_firmware) |
| Lua | `calc:arm_load_firmware(path)` |

These files are accepted:

| File | Content |
| --- | --- |
| UF2 | Blocks of 256 bytes for the flash above the bootloader |
| Raw image | Code for address `$2000`, where the application starts |
| Full image | All 256 KB, including a bootloader. CEbox then runs that bootloader instead of the built-in one |

State files hold the whole chip: flash, RAM, registers and peripherals.

## What is emulated

| Part | What CEbox covers |
| --- | --- |
| CPU | Every ARMv6-M instruction with its cycle count, exceptions with priorities, tail chaining and late arrival, both stacks, sleep, SysTick, faults and lockup |
| Memory | Flash with page buffer, row erase, region locks and wait states, RAM, and the single cycle I/O port |
| Peripherals | Clock, power and system controllers, watchdog, RTC, external pins, timers TC3 to TC5, the ADC with its temperature and voltage inputs, and SERCOM in SPI and UART mode |
| DMA | All 12 channels with linked descriptors, priorities, suspend and interrupts, started by software or by a SERCOM |
| Link to the eZ80 | SPI with its select line, UART, the power and reset lines, and the pins that tell when the chip is ready |

Both processors advance on the same clock, so a run repeats exactly and the time a job takes is the same on every computer.

## Debugging

Breakpoints, watchpoints, conditions, logpoints, stepping, history and the call stack work on the ARM as on the eZ80. A stop on one processor stops both.

| Front end | Where |
| --- | --- |
| Desktop app | [Coprocessor tab](../desktop/debugger.md#coprocessor) |
| JSON lines and MCP | [The `arm_` tools](../protocol/tools.md#arm-coprocessor) |
| Lua | [The `calc:arm_` methods](../testing/api.md#arm-coprocessor) |
| Conditions, logs and watches on either processor | [`arm_r0`, `arm_pc`, `arml[...]`](expressions.md#arm-coprocessor) |
| `cebox sandbox` | The `coprocessor` part of the [report](../cli/sandbox.md#the-report) |

For example, stop when a job has written a result of 0, and see what the eZ80 was doing:

```json
{"id": 1, "command": "arm_add_breakpoint", "arguments": {"address": "$20000100", "write": true, "condition": "value == 0"}}
{"id": 2, "command": "run", "arguments": {"seconds": 5}}
{"id": 3, "command": "evaluate", "arguments": {"expressions": ["arm_pc", "arml[arm_sp]", "pc"]}}
```

## Differences from hardware

| Area | What differs |
| --- | --- |
| Clock | The CPU always runs at 48 MHz, whatever the firmware sets up |
| Bootloader | The built-in one answers at once. Real flash writes take a few milliseconds per block |
| DMA | Every beat takes 10 cycles and never slows the CPU down. Triggers from timers, the ADC and the event system, and the CRC unit, do nothing |
| Peripherals | TCC, USB, I2S, the event system, the analog comparator and the DAC only store what is written to them. `arm_status` counts accesses to them as `unmodelled_accesses` |
| Peripheral bus | Accesses to peripherals have no extra wait states, so code that mostly reads registers runs slightly faster than on hardware |
| Sleep | Timers keep running in the deepest sleep mode |
| UART | Both sides always agree on the baud rate |
