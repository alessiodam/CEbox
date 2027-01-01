# Architecture

CEbox is a Cargo workspace with three product crates. `cebox-core` is the emulator, a library with no dependencies and no I/O. `cebox` (the `cli` folder) turns it into a command line, a protocol server, a test runner and a network stack. `cebox-gui` puts a desktop app on top of both.

```mermaid
flowchart TD
    gui["cebox-gui<br/>desktop app"] --> cli
    gui --> core
    cli["cebox<br/>commands, protocol, Lua, tests, NAT"] --> core
    lockstep["tools/lockstep<br/>development only"] --> core
    fuzz["fuzz<br/>fuzz targets"] --> cli
    fuzz --> core
    core["cebox-core<br/>CPU, bus, peripherals, USB, debugger, formats"]
    lockstep -. runs .-> cemu["CEmu core harness<br/>behavior oracle"]
```

## Principles

- **Headless first.** `core` has no dependencies, no I/O, no threads and no `unsafe`. The desktop app, the command line and the MCP server are front ends over one API.
- **Deterministic.** The same ROM, state and inputs give the same cycles, memory and screen. Anything nondeterministic (host sockets, host time, OS randomness) lives outside `core`.
- **One command registry.** `cebox serve` (JSON lines) and `cebox mcp` share the same commands, and the test runner and Lua scripts use the same calculator API.
- **Hostile input never panics.** Every parser checks its input and returns an error.

## cebox-core

The library's entry point is `Calc`, one emulated calculator. It owns every part of the machine as a plain field and is `Clone`, which is how in-memory snapshots and forks are made.

```mermaid
flowchart LR
    calc["Calc"] --> cpu["cpu<br/>eZ80"]
    calc --> bus["bus<br/>memory map, ports"]
    calc --> schedule["schedule<br/>clocks, events"]
    calc --> flash["flash<br/>chip, controller"]
    calc --> peripherals["control, interrupt, timers, rtc,<br/>keypad, watchdog, backlight,<br/>sha256, spi, uart"]
    calc --> display["lcd, lcd_dma,<br/>panel, panel_display, panel_memory"]
    calc --> usb["usb<br/>FOTG210, DUSB, devices"]
    calc --> debug["debug<br/>breakpoints, expressions, history"]
```

### Emulation

| Module | Responsibility |
| --- | --- |
| `cpu` | The eZ80 core: decoding and executing every instruction (`execute`, `extended`, `alu`, `block`) in ADL and Z80 modes, interrupts, HALT |
| `bus` | The memory map: flash, RAM, VRAM, memory-mapped ports, unmapped reads with bus noise, protected ranges and the cycle cost of each access |
| `flash` | The parallel flash chip (commands, program, erase, CFI, sector protection) and the flash controller (wait states, mapping) |
| `schedule` | Clocks (CPU, 48, 24, 12, 6 and 3 MHz, 32 kHz, the panel clock and the frame) and the events peripherals schedule on them. Converts between clock domains so every device sees the same time |
| `interrupt` | The interrupt controller |
| `serial_flash` | The serial flash of revision M: its cache, command interface and mapping |
| `coprocessor` | The SAMD21 of the Python editions: the Cortex-M0+ core (`cpu`, `execute`, `exceptions`, `systick`, `system`), its bus and peripherals, the built-in bootloader (`bootloader`, `disk`, `image`), and its own debugger and disassembler. It knows nothing about the eZ80 |
| `arm_link` | Connects both processors: power and reset lines, SPI, UART, catching the ARM up to the eZ80, and stepping the ARM |
| `control`, `timers`, `rtc`, `keypad`, `watchdog`, `backlight`, `sha256`, `spi`, `uart` | One peripheral each, with its registers and timing |
| `lcd`, `lcd_dma` | The LCD controller and its DMA, which reads the frame from memory and takes bus cycles from the CPU |
| `panel`, `panel_display`, `panel_memory` | The display panel behind SPI: commands, its own frame memory, orientation, gamma and power modes |
| `rom` | ROM checks, boot code version and revision detection |
| `calc` | `Calc` itself: building a machine from a ROM, running, reset, saving and loading states |
| `state` | The state file writer and reader, with bounds checks on every field |

### USB

The `usb` module emulates the FOTG210 controller.

| Module | Responsibility |
| --- | --- |
| `controller`, `registers`, `port`, `device` | The controller's registers, OTG role, root port, interrupts and device mode |
| `frames`, `qtd` | Host mode: walking the async and periodic schedules from RAM each 1 ms frame, with up to 64 transactions per async queue head |
| `host`, `standard`, `dusb`, `transport`, `os`, `names` | The computer on the other end of the cable in device mode: standard requests, the DUSB raw and virtual packets, sending and receiving variables, apps and OS images, variable names |
| `peripheral` | The `Peripheral` trait every device plugged into the calculator implements: control setup, IN and OUT transfers, NAK and stall |
| `ethernet` | A CDC-ECM Ethernet adapter |
| `bridge` | The lwIP-CE ESP32 Wi-Fi bridge, with its control protocol, profiles and radio |
| `mass_storage` | USB mass storage over Bulk-Only Transport and SCSI, on any `BlockStorage` |
| `wire` | The shared queue of Ethernet frames between a network device in `core` and the network stack in `cli` |
| `persist` | Which device is attached, saved in states |

`peripherals` re-exports the device types and storage traits for `cli` and `gui`. Network devices never open sockets: they put frames on a `Wire`, and the front end decides what happens to them.

### Files, text and tools

| Module | Responsibility |
| --- | --- |
| `link` | Sending variables and flash files, listing and receiving variables over the emulated link |
| `tifile` | Parsing and writing TI variable files (`.8x*`), type names and extensions |
| `flashfile` | Parsing flash application and OS files (`.8ek`, `.8eu`) |
| `os` | Reading TI-OS state: the VAT, OP registers, floating point and operator stacks |
| `automation` | Helpers built on `Calc`: pressing keys, waiting for the OS to be idle or the screen to be stable, launching programs, screen hashes |
| `keys` | Key names and their keypad rows and columns |
| `screen_text` | Reading the screen as text by matching glyphs of the TI-OS fonts |
| `basic`, `basic_debug` | TI-BASIC tokenizer, detokenizer and reformatting; line positions and source breakpoints |
| `disassembler` | eZ80 disassembly with symbol labels, include file parsing and control flow information |
| `debug` | Breakpoints and watchpoints, port monitor, the expression language for conditions, logpoint templates, run limits, call stack, instruction history, console |
| `png` | A minimal PNG encoder for screenshots |
| `visualizer` | Rendering arbitrary memory as an LCD image for the memory visualizer |

## cebox (cli)

The `cli` crate is both the `cebox` binary and a library that `gui` and `fuzz` use. Its dependencies are `serde_json` (protocol), `mlua` with vendored Lua 5.4 (scripting), `nusb` (USB passthrough), and RustCrypto crates for the Wi-Fi bridge's crypto offload.

| Module | Responsibility |
| --- | --- |
| `main.rs` | The `boot`, `serve`, `mcp`, `script`, `test` and `--version` subcommands |
| `protocol` | JSON lines and MCP over standard input and output, both on top of `commands` |
| `commands` | The command registry: sessions, machine control, screen, debugging, expressions, files, USB, comparison and the sandbox. Each command has a spec with typed parameters, used for both protocols |
| `script` | Lua scripting: a sandboxed environment, the `calc` object, typing, inspection, the PNG reader and inflater for reference images |
| `testing` | `cebox test`: discovery of `*.test.lua` files, configuration, the parallel runner, assertions, terminal, JSON and JUnit reports, failure artifacts |
| `network` | The built-in NAT (ARP, DHCP, DNS forwarding, ICMP echo, TCP and UDP through host sockets, NTP), the crypto offload of the Wi-Fi bridge, and the UDP frame bridge |
| `storage` | Mass storage backends: a disk image file, or a host folder shown as a FAT32 volume |
| `passthrough` | Handing a real USB device to the calculator through `nusb` |

The network stack runs on its own thread. It drains frames the calculator sent from the `Wire`, answers them, and puts replies back, so the emulation thread never waits on a socket and `core` stays deterministic.

## cebox-gui

The desktop app uses [GPUI](https://gpui.rs), pinned to a Zed commit. The emulator runs on its own thread; the UI reads frames and state from it.

| Module | Responsibility |
| --- | --- |
| `main.rs` | Start-up, command line arguments, restoring the autosave |
| `emulator` | The emulation thread: throttle, turbo, LCD response, the shared machine |
| `shell` | The window: toolbar, menus, the calculator view, input, status bar, dock regions |
| `layout` | The docking layout: panels, splitting, saving the layout between runs |
| `debugger` | Every debugger panel: disassembly, registers, memory, breakpoints, history, hardware, TI-OS, visualizer and more |
| `projects` | Projects and save slots |
| `transfers`, `files`, `variables` | The transfer list, loading ROMs, states and calculator files, the variable list |
| `scripts`, `recording`, `capture` | Lua scripts on the live calculator, key recording to tests, GIF and MP4 capture |
| `usb_view` | The USB tab |
| `settings`, `settings_view`, `keymap`, `theme`, `faces` | Settings, key mapping and appearance |

## tools/lockstep and fuzz

- [`tools/lockstep`](lockstep.md) builds CEmu's core with a trace hook and compares it with `cebox-core` after every instruction. It is part of the workspace but never ships.
- [`fuzz`](fuzzing.md) is a separate workspace of `cargo fuzz` targets for every parser of untrusted input.
