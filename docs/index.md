# CEbox

![CEbox logo](assets/logo.svg){ width="160" align="right" }

**The TI-84 Plus CE emulator focused on CI, debugging and AI (MCP).**

CEbox is a TI-84 Plus CE emulator written in Rust. It runs TI-OS and calculator programs with cycle accounting checked against CEmu, and emulates the [ARM coprocessor](reference/coprocessor.md) of the Python edition. It is built for automated work as much as for people: every run is deterministic, every feature works headless, and the same emulator core sits behind the desktop app, the command line, the test runner and the MCP server.

!!! warning "You need your own ROM"
    CEbox does not ship a ROM and never will. Dump one from a calculator you own. See [Getting a ROM](getting-started/rom.md).

!!! tip "Reading these docs as an AI agent"
    [llms.txt](https://cebox.alessiodam.dev/llms.txt) lists every page with a one line summary and a link to its Markdown source. [llms-full.txt](https://cebox.alessiodam.dev/llms-full.txt) is the whole documentation in one file. To write tests, [Lua test API](https://cebox.alessiodam.dev/testing/api.md) alone is enough. Every page is also served as Markdown: add `.md` to its path, for example `/testing/api.md`.

## Five ways to use it

| Front end | What it is for |
| --- | --- |
| Desktop app (`cebox-gui`) | Play, develop and debug with a docking window: calculator, file transfers, variables, USB devices, a full debugger, recording |
| `cebox` command line | Boot a ROM headless, press keys and save a screenshot, or run Lua scripts against the emulator |
| JSON lines and MCP | `cebox serve` and `cebox mcp` expose the emulator as tools, so AI agents and other programs can drive it |
| Lua tests | `cebox test` runs `*.test.lua` files and reports results as text, JSON or JUnit XML |
| GitHub Action | Runs your Lua tests in CI, with the ROM kept encrypted |

## Where to go next

<div class="grid cards" markdown>

-   **Getting started**

    ---

    Install CEbox, get a ROM and boot it for the first time.

    [Install](getting-started/install.md)

-   **Desktop app**

    ---

    The window layout, the calculator, projects, transfers, USB devices and the debugger.

    [Desktop app](desktop/index.md)

-   **Command line**

    ---

    `cebox boot`, `cebox script` and the sandbox.

    [Command line](cli/index.md)

-   **Testing**

    ---

    Write Lua tests for calculator software and run them anywhere.

    [Testing](testing.md)

-   **AI agents and protocol**

    ---

    Connect an MCP client or speak JSON lines.

    [AI agents](agents.md)

-   **GitHub Action**

    ---

    Run your tests on every push.

    [GitHub Action](action/index.md)

-   **Reference**

    ---

    Key names, networking, file formats, debugger expressions and the ARM coprocessor.

    [Reference](reference/keys.md)

-   **Development**

    ---

    Build, test and contribute to CEbox itself.

    [Development](development/index.md)

</div>

## Quick start

```sh
cargo build --release
target/release/cebox-gui path/to/rom.rom
target/release/cebox boot --rom path/to/rom.rom --keys 2,add,2,enter --screenshot out.png
```

The first command builds both binaries. The second opens the desktop app (Linux only). The third boots the ROM without a window, types `2+2` and Enter, and saves the screen as `out.png`.

Prebuilt binaries are on the [releases page](https://github.com/alessiodam/CEbox/releases). See [Install](getting-started/install.md).

## License

CEbox is licensed under GPL-3.0-only. CEmu is used only as a behavior reference and as a test oracle during development; no CEmu code is part of CEbox.
