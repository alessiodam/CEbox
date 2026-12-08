# Accuracy

What CEbox emulates, how closely it matches real hardware, how that is checked, and the known gaps.

CEbox is written from scratch in Rust. [CEmu](https://github.com/CE-Programming/CEmu), the reference TI-84 Plus CE emulator, serves as a behavior reference and as an oracle in the [lockstep tool](../development/lockstep.md). No CEmu code is copied.

## Supported hardware

| Item | Support |
| --- | --- |
| Model | TI-84 Plus CE |
| Hardware revisions | Pre-A and I, with parallel flash |
| Boot code | 5.0.0 to 5.3.5 |
| Revision M (boot code 5.3.6 and newer, serial flash) | Not yet. Such ROMs are refused when loaded |
| TI-84 Plus CE Python Edition, TI-83 Premium CE, TI-82 Advanced Edition Python | Not yet |

The revision is detected from the boot code. You can override it in the desktop app's settings or with the `revision` argument of `open`.

## What is emulated

| Part | What CEbox covers |
| --- | --- |
| eZ80 CPU | Every opcode in ADL and Z80 modes, MBASE, the `.SIS`, `.LIS`, `.SIL` and `.LIL` suffixes, mixed-mode CALL, RST and RET, LEA, PEA, MLT, TST, every block and I/O instruction, opcode traps, interrupt modes, NMI, HALT and SLP, the R register |
| Bus | Flash, RAM and VRAM, memory-mapped ports, unmapped reads, privileged and protected ranges, the stack limit |
| Flash | The parallel flash chip: program, erase, CFI, sector protection, the unlock sequence, wait states and mapping |
| Scheduler | CPU, 48 MHz, 24 MHz, 12 MHz, 6 MHz, 3 MHz and 32 kHz clocks, the panel clock and the 60 Hz frame |
| Peripherals | Control ports, interrupt controller, three general purpose timers, OS timer, RTC, keypad with ghosting, LCD controller, SHA-256, watchdog, backlight with dimming, battery levels, protected ports, SPI, UART |
| LCD and panel | LCD DMA with bus contention and exact tearing, the panel's frame memory with SPI pixel writes, orientation (MADCTL), colour order, inversion, sleep and display off, vertical scrolling, partial, idle and digital gamma modes, 12 bit pixels |
| USB | The FOTG210 controller in device mode (DUSB transfers with a computer) and host mode (usbdrvce programs driving devices such as an Ethernet adapter, the lwIP-CE Wi-Fi bridge and mass storage) |

## Cycle accounting

CEbox counts cycles the way CEmu measured the hardware: flash wait states, RAM reads and writes, port access delays and internal CPU cycles. Programs that time themselves with the hardware timers see the same values as in CEmu.

## LCD DMA

The LCD controller reads the frame from memory while the CPU runs. On hardware this takes memory cycles from the CPU and causes tearing when a program draws during a scan. CEbox emulates both:

- The memory cycles the DMA takes are charged to the CPU.
- The tearing is exact: the panel shows what the DMA read at the moment it read it.

LCD DMA timing is on by default. In the desktop app you can turn it off in the settings. The command line, Lua tests, MCP and the lockstep tool keep it on.

## How it is checked

The [lockstep tool](../development/lockstep.md) runs CEmu's core and CEbox side by side and compares them after every instruction: the program counter, every register, I, R and MBASE, the mode and interrupt flags, the total cycle count, the cycles to the next scheduled event and the pending interrupts. The first difference stops the run.

With OS 5.4.0.0034, the two emulators match for 20 million instructions: the boot and about three minutes of idle on the home screen, until TI-OS powers off. This holds both with and without LCD DMA bus contention.

The parsers of untrusted input (ROMs, states, variable files and more) are [fuzzed](../development/fuzzing.md) every night.

## Determinism

The same ROM, state and inputs give the same cycle counts. Each calculator has a 124-byte SRAM noise seed. With H=0.26, 992 raw samples carry 257.92 bits of min-entropy, exceeding the 256-bit seed-input budget. CEbox accepts a supplied seed for deterministic replay or creates one with the host operating system CSPRNG, then derives a ChaCha20 key from it. GUI and headless front ends use the same behavior. A saved state preserves the seed and generator position. User-supplied seeds are reproducibility inputs; they do not demonstrate that hardware noise meets the entropy estimate.

- Reads of unmapped memory return bus noise, which some programs use as a random source (for example the RAM hole at `D65800` that CE random number generators sample).
- The desktop Settings panel displays the selected seed. `cebox-gui --sram-seed=<248 hex digits> rom.rom` and the headless `open` command's `sram_seed` parameter accept exactly 248 hexadecimal digits. Headless status returns the actual seed for reproducibility.
- Runs without a supplied seed use a new OS-CSPRNG seed, so bus-noise-dependent results vary between runs. Reuse the reported seed to repeat them.
- Host time is only used when you ask for it: real time throttling, or setting the clock.

## Status

All phases of the plan are done.

| Area | State |
| --- | --- |
| Core emulation | OS 5.4.0.0034 boots to the home screen. Lockstep equals CEmu for 20 million instructions, with and without LCD DMA |
| Desktop app | LCD, keypad with the CEmu keymap, throttle and turbo, states, drag and drop. A docking workspace with Play and Debug layouts |
| States and files | The CEbox state format. Sending, listing and receiving variables, flash apps and OS images over emulated USB. Variable list with preview, run and save |
| Debugger | Breakpoints and watchpoints with conditions, hit counts and logpoints, port monitor, stepping, call stack, profiler, expression language. In the GUI and over JSON, MCP and Lua |
| Accuracy | Keypad ghosting, battery, backlight, revision choice, the panel, SPI, LCD DMA and exact tearing |
| TI-BASIC | Tokenizer and detokenizer, highlighting and reformatting, line stepping and source breakpoints |
| Scripting | Lua 5.4 scripts, key recording to tests, GIF and MP4 recording |
| Tests | `cebox test` with Lua tests, parallel files, JSON and JUnit reports, failure artifacts |
| AI layer | `cebox serve` and `cebox mcp` with sessions, snapshots, forks and every debug feature |
| Sandbox | Reports resets, NMIs, traps, flash writes, protected port access, boot calls from RAM and variable changes |
| USB and networking | Host and device mode. lwIP-CE reaches the network through a built-in NAT over an emulated Ethernet adapter and Wi-Fi bridge, including TLS 1.3. Disk images, host folders as FAT32 and real USB devices |

## Known simplifications

These are the places where CEbox knowingly differs from real hardware. Each one stays listed until it is fixed.

| Area | What differs | Fixed when |
| --- | --- | --- |
| LCD response | The optional pixel response in the desktop app (instant, 8, 16 or 33 ms) is a simple model of liquid crystal, not a measured curve of the CE panel | A measured response of the CE panel is available |
| LCD gamma | Digital gamma, idle and partial modes are exact. The analog gamma voltages do not change brightness, because the panel's measured light response is not published | Someone measures a real panel |
| SPI panel | The panel takes commands and pixels but answers no read commands (RDDID, RDDST, RAMRD), like CEmu | The panel's read-back over the CE's SPI wiring is documented |
| USB device mode | Variables, group files, flash apps and OS images transfer as with a computer, and TI-OS refuses unsigned apps as on hardware. Two calculators linked to each other are not emulated (CEmu does not either) | Two sessions should link to each other |
| Screen text | Text is read by matching glyphs of the OS fonts. MathPrint layouts and custom fonts are not read | A test or agent needs them |
| UART | Registers, FIFOs, interrupts and loopback work, but nothing is attached to the serial lines | A host serial bridge is wanted |
| Keymap | The Wabbitemu keymap preset maps clear to Backspace, because the GUI toolkit does not tell left and right Shift apart | The toolkit reports the modifier side |
| USB host | Up to 64 transactions per async queue head and one per periodic queue head in each 1 ms frame. No split transactions, isochronous transfers or FSTN, which usbdrvce never uses | A program needs them |
| Shared folders | A folder plugged in as a USB stick is a snapshot taken when it is plugged in. Changes on the host after that are not seen, and reading a file changed on the host fails. The calculator's writes stay in memory (up to 512 MiB) until saved back. Attributes and timestamps are not copied back | Someone needs live sharing |
| Wi-Fi bridge | About 64 KB/s (one packet per endpoint per 1 ms frame). Scans see only the network called CEbox. Service mode reports a network name, password and address, but there is no access point, web page, log or capture behind them | Throughput matters or someone needs the service page |
| USB passthrough | No hubs or isochronous endpoints. High speed devices appear at full speed. The device answers in real time, so above 100% speed it looks slower to the calculator than it is | A device needs them |
| Network | Pings reach only the gateway and the DNS address. There is no inbound port forwarding, so servers on the calculator cannot be reached from the host. The NAT runs on host time while the calculator runs on emulated time, so slow on-calculator crypto can outlast a server's handshake timeout, as on hardware | Ping and forwarding are asked for |
| Flash | Only parallel flash. Revision M serial flash ROMs are refused | After parity with CEmu |
| CPU | A chain of more than 65536 suffix opcodes returns to the caller in the middle of an instruction instead of looping forever like hardware | Never. It only stops a hostile program from freezing the host |

See [Networking](networking.md) for the NAT in detail.
