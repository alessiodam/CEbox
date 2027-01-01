<p align="center"><img src="docs/assets/logo.svg" width="160" alt="CEbox logo"></p>

# CEbox

[![CI](https://github.com/alessiodam/CEbox/actions/workflows/ci.yml/badge.svg)](https://github.com/alessiodam/CEbox/actions/workflows/ci.yml)
[![Docs](https://github.com/alessiodam/CEbox/actions/workflows/docs.yml/badge.svg)](https://cebox.alessiodam.dev)
[![License: GPL-3.0-only](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](LICENSE)

The TI-84 Plus CE emulator focused on CI, debugging and AI (MCP).

- **Desktop app** with a full debugger: breakpoints, logpoints, memory, TI-OS and TI-BASIC views
- **Python edition** with its ARM coprocessor, including a debugger for it
- **Lua tests** for calculator programs, with JUnit reports and failures you can replay
- **GitHub Action**: [CEbox-action](https://github.com/alessiodam/CEbox-action)
- **MCP server and JSON lines protocol** for AI agents
- **USB networking** through a built-in NAT, with no root needed

You need a ROM dumped from your own calculator. CEbox does not include one.

## Quick start

```sh
cargo build --release
cebox-gui rom.rom                                  # desktop app
cebox test tests/ --rom rom.rom                    # run Lua tests
claude mcp add cebox -- /path/to/cebox mcp         # give an AI agent a calculator
```

Prebuilt binaries are on the [releases page](https://github.com/alessiodam/CEbox/releases).

## Documentation

**[cebox.alessiodam.dev](https://cebox.alessiodam.dev)**, also available to AI agents as [llms.txt](https://cebox.alessiodam.dev/llms.txt).

## License

GPL-3.0-only.
