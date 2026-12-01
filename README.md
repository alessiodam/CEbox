# CEbox

[![CI](https://github.com/alessiodam/CEbox/actions/workflows/ci.yml/badge.svg)](https://github.com/alessiodam/CEbox/actions/workflows/ci.yml)
[![Fuzz](https://github.com/alessiodam/CEbox/actions/workflows/fuzz.yml/badge.svg)](https://github.com/alessiodam/CEbox/actions/workflows/fuzz.yml)
[![License: GPL-3.0-only](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](LICENSE)

CEbox is a TI-84 Plus CE emulator written in Rust. It runs TI-OS and calculator programs with cycle accounting checked against CEmu, and it is built for automated work as much as for people: a desktop app, a headless command line, a JSON-lines protocol, an MCP server for AI agents, a Lua test runner and a sandbox that reports what a program did.

You need a ROM dumped from your own calculator. CEbox does not include one.

## Build

Requires the latest stable Rust toolchain. The desktop app targets Linux (Wayland and X11).

```sh
cargo build --release
```

This builds `target/release/cebox` (command line) and `target/release/cebox-gui` (desktop app).

## Run

```sh
cebox-gui path/to/rom.rom                          # desktop app, also opens .cebox states
cebox boot --rom rom.rom --keys 2,add,2,enter --screenshot out.png
cebox serve                                        # JSON lines on stdin and stdout
cebox mcp                                          # MCP server on stdin and stdout
cebox script explore.lua --rom rom.rom             # run a Lua script against the emulator
cebox test tests/ --rom rom.rom                    # run Lua tests for calculator software
```

## Desktop app

One window with four dock areas (left, center, right, bottom). Every tool is a tab: Calculator, Files, Variables, Keys, Scripts, Settings and each debugger panel (Disassembly, Registers, Watch, Call stack, Stack, Memory, Breakpoints, History, Profiler, Console, Hardware, TI-OS, TI-BASIC, Visualizer).

- Drag a tab onto another tab bar to move it, onto the top or bottom quarter of a pane (left or right quarter in the bottom area) to split, or onto an empty edge to dock it there. Drag the lines between areas and panes to resize.
- Double-click a tab to maximize its pane, middle-click or the cross to close it. **View** reopens closed tabs.
- **Play** and **Debug** in the toolbar switch between the two built-in layouts. The layout is saved in `~/.config/cebox/layout`.
- **Keypad** on the calculator tab hides the keypad and scales the screen to the pane.
- The calculator is saved when the window closes and comes back as it was on the next start, programs and all. **Open, Start fresh from ROM** erases it after asking, `--fresh` skips it once, and Settings can turn it off. A file given on the command line always wins.
- **Projects** keeps separate calculators side by side. Each project has its own autosave, so switching projects saves this calculator and opens the other one as you left it. Each project has save slots with a picture of the screen: Alt+S saves the calculator as it is, Alt+L loads the newest save, and every save can be loaded, saved over, renamed, exported as a `.cebox` file or deleted. **Import** turns `.cebox` files into saves after checking that they are valid states. Everything lives in `~/.config/cebox/projects`.
- **Files** is the transfer list. Drop calculator files on the window or add them, tick the ones you want and press Send. The list is kept between runs so files are one click away from being sent again. Transfers run in turbo (2000%).
- **Variables** lists what is on the calculator, previews programs (with optional reformatting), runs them and saves them to files.
- **Keys** shows key history and records sessions as `*.test.lua` tests or scripts.
- **USB** plugs a device into the calculator's port. The choice is saved.
  - **Ethernet adapter** (CDC-ECM) and **Wi-Fi bridge** (the lwIP-CE ESP32 bridge, joined to a network called CEbox, with the firmware's crypto offload so TLS is fast) let lwIP-CE programs reach the network through a built-in NAT with no root or setup: DHCP, DNS, NTP, TCP and UDP. 10.0.2.2 is this computer.
  - **Disk image** is a raw image with an MBR partition, as msddrvce and fatdrvce expect (`mkfs.vfat` and `sfdisk` make one).
  - **Folder** shows a folder on this computer as a FAT32 stick. The calculator's changes reach the folder when a program closes the drive, when it is unplugged, or when CEbox closes; long names show as 8.3 names on the calculator.
  - **Physical device** hands a real USB device to the calculator. On Linux this needs a udev rule that gives you access to it, for example `SUBSYSTEM=="usb", ATTR{idVendor}=="1307", ATTR{idProduct}=="0163", TAG+="uaccess"`.
- **Scripts** keeps a list of Lua scripts and runs them on the live calculator (as `calc`, with the `cebox test` API); the emulator pauses while one runs and its `print` output is shown.
- **Record** saves the screen as a GIF (30 fps) or an MP4 (60 fps, twice the size, needs `ffmpeg`), picked next to the button, into `~/Pictures`.
- **Debugger** panels (the Debug layout opens them all):
  - Keys like VS Code: F5 continue or pause, F10 over, F11 into, Shift+F11 out, F4 run to the selected line, F9 toggle a breakpoint, F7 next TI-BASIC line, G go to, Alt+Left back.
  - Disassembly with symbol labels from `ti84pceg.inc`. Click a jump or call target to follow it, scroll with the wheel, click the gutter for a breakpoint.
  - Registers and memory highlight what changed since the last stop, and flags toggle with a click. A watch list evaluates expressions such as `l[sp]` or `[ix+3]` live.
  - Breakpoints take conditions (`a == 5 && [hl] != 0`), hit counts and log messages (`hl={hl:x}`) that record instead of stopping.
  - Tabs for memory, breakpoints, the last 256 instructions, a profiler, console and logpoint output, hardware registers, TI-OS state, TI-BASIC and a memory visualizer.

Settings also hold key ghosting, LCD DMA timing (memory cycles taken from the CPU and exact tearing, on by default), an LCD response time (pixels fade toward each frame, for flickering greyscale), the battery level and the hardware revision.

Shortcuts follow the tab you last clicked. On the calculator: Alt+S save, Alt+L load the newest save, F6 turbo (2000%), F7 pause, F8 faster, F9 screenshot, F10 reset, F11 full screen, and keys that the keymap gives to the calculator win. Screenshots and finished recordings are also copied to the clipboard (PNG and GIF as images, MP4 as a file) with `wl-copy` on Wayland or `xclip` on X11. On a debugger tab the debugger keys above apply. `cebox-gui ROM --panel=variables` opens a tab, `--debugger` starts with the Debug layout.

## Documentation

| Document | Contents |
| --- | --- |
| [docs/agents.md](docs/agents.md) | Connecting AI agents over MCP or JSON lines, every tool, reading the screen as text |
| [docs/testing.md](docs/testing.md) | Writing and running Lua tests with `cebox test` |
| [docs/ci.md](docs/ci.md) | Running tests in CI: the GitHub Action, exit codes, sharding, artifacts, replaying failures |

## Layout

| Path | What it is |
| --- | --- |
| `core` | Emulation library with no dependencies: CPU, bus, flash, peripherals, debugger, state files, variable files, screen text |
| `cli` | `cebox`: headless runner, protocol and MCP server, test runner, sandbox |
| `gui` | `cebox-gui`: the desktop app |
| `tools/lockstep` | Development only: compares CEbox with CEmu instruction by instruction |

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo +nightly fuzz run state                      # fuzz one parser, see fuzz/fuzz_targets
```

CI runs formatting, Clippy, the unit tests on Linux (x86_64 and arm64) and Windows (macOS every night, because hosted macOS runners often queue for a long time), coverage, `cargo deny` (advisories, licenses, sources), actionlint, a build of every fuzz target, and the example Lua tests on a real ROM that the job downloads encrypted and decrypts with the `CE_ROM_KEY` secret. The fuzzers run every night on the parsers of untrusted input: state files, ROMs, `.8x*` and flash files, TI-BASIC, debugger expressions, PNG references, the NAT packet parsers, USB devices and the FAT folder disk. Pushing a `v*` tag builds release archives for Linux (x86_64, arm64), macOS (arm64, x86_64) and Windows with a `SHA256SUMS` file. The desktop app is in the Linux archives only.

## License

GPL-3.0-only.
