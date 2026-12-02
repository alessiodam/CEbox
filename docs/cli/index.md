# Command line

`cebox` is the headless side of CEbox. It boots ROMs, runs Lua scripts and tests, and serves calculators to other programs and AI agents. It needs no display, so it runs on servers and in CI. The desktop app is the separate `cebox-gui` binary (see [Desktop app](../desktop/index.md)).

```sh
cebox boot --rom rom.rom --keys 2,add,2,enter --screenshot out.png
cebox serve                                        # JSON lines on stdin and stdout
cebox mcp                                          # MCP server on stdin and stdout
cebox script explore.lua --rom rom.rom             # run a Lua script against the emulator
cebox test tests/ --rom rom.rom                    # run Lua tests for calculator software
cebox --version
```

## Subcommands

| Command | What it does | Page |
| --- | --- | --- |
| `cebox boot --rom ROM [--seconds N] [--keys a,b,c] [--screenshot FILE]` | Boot a ROM, press keys, print a summary, save a screenshot | [cebox boot](boot.md) |
| `cebox serve` | Serve calculators over JSON lines on standard input and output | [JSON lines and MCP](../protocol/json-lines.md) |
| `cebox mcp` | Serve the same tools as an MCP server over standard input and output | [AI agents](../agents.md) |
| `cebox script FILE.lua [--rom ROM] [--artifacts DIR] [--timeout SECONDS]` | Run a Lua script against the emulator | [cebox script](script.md) |
| `cebox test [PATHS...] [--rom ROM] [--filter TEXT] [--jobs N] [--shard INDEX/COUNT] [--json FILE] [--junit FILE] [--artifacts DIR] [--timeout SECONDS]` | Run Lua tests | [Testing](../testing.md), [Running tests and reports](../testing/reports.md) |
| `cebox --version` (or `cebox version`) | Print the version, for example `cebox 0.1.0` | |

Running `cebox` with no command or an unknown one prints the usage and exits with code 1.

The [sandbox](sandbox.md), which reports what an untrusted program did, is a command inside `cebox serve` and `cebox mcp`, not a separate subcommand.

Options that take a value accept both `--name value` and `--name=value`.

## Environment variables

| Variable | Read by | Meaning |
| --- | --- | --- |
| `CEBOX_ROM` | `cebox test`, `cebox script`, the `run_tests` tool | ROM to use when `--rom` is not given. Ignored when empty |
| `CEBOX_ALIASES` | every `usb_attach` of `ethernet` or `wifi`, in tests, scripts, `cebox serve` and `cebox mcp` | NAT aliases as `GUEST=HOST` pairs separated by commas or spaces, for example `192.168.84.1=127.0.0.1`. See [Networking](../reference/networking.md#aliases) |
| `NO_COLOR` | `cebox test` | When set, the terminal output has no colors |

`cebox boot` reads none of them; it always needs `--rom`.

## cebox.toml

`cebox test` and `cebox script` look for a `cebox.toml` when there is no `--rom` and no `CEBOX_ROM`. They walk up from the folder of the test file or script and use the first `cebox.toml` with a `rom` key:

```toml
rom = "../ROM/rom_5.4.0034.rom"
```

| Rule | Detail |
| --- | --- |
| Key | Only `rom`, at the top level, before any `[section]` |
| Value | A quoted string, in double or single quotes |
| Relative paths | Relative to the folder holding that `cebox.toml` |
| Size | Files larger than 64 KiB are skipped |

Put one at the root of your project and every test and script below it finds the ROM.

## Exit codes

| Command | 0 | 1 | 2 |
| --- | --- | --- | --- |
| `cebox test` | every test passed | a test failed or errored | usage or configuration problem (see [exit codes](../testing/reports.md#exit-codes)) |
| `cebox boot` | ran | any error | |
| `cebox script` | the script finished | the script raised an error, timed out or could not start | |
| `cebox serve`, `cebox mcp` | standard input closed | standard input or output failed | |
| no command, unknown command | | usage printed | |

`cebox serve` and `cebox mcp` keep running until standard input closes. Errors in single requests are answered on standard output and do not end the process.

## Paths and limits

- Paths given to `cebox serve` and `cebox mcp` tools are relative to the process's working directory.
- Paths used inside Lua tests and scripts are relative to the Lua file's folder, and must stay inside it or the artifacts folder.
- ROM images are at most 4 MiB and state files at most 8 MiB in `cebox serve`, `cebox mcp` and Lua.
