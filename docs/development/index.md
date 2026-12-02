# Development

How to build CEbox, how the repository is laid out, the rules every change follows, and how to build this documentation.

## Building

You need the latest stable Rust toolchain. CI pins the exact version in `.github/ci-versions.env` (`RUST_VERSION`).

```sh
cargo build --release
```

This builds `target/release/cebox` (the command line) and `target/release/cebox-gui` (the desktop app).

The desktop app targets Linux (Wayland and X11). It is built with GPUI, which links against system libraries. On Debian or Ubuntu, CI installs:

```sh
sudo apt-get install pkg-config cmake libfontconfig-dev libfreetype-dev libwayland-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libx11-xcb-dev libxcb1-dev
```

To build only the command line, for example on macOS or Windows:

```sh
cargo build --release -p cebox
```

Boot a ROM headless and save a screenshot to check a build:

```sh
cargo run --release -p cebox -- boot --rom rom.rom --screenshot out.png
```

The release profile uses LTO, one codegen unit and stripped symbols. In debug builds, `cebox-core` is compiled with full optimization and every dependency with level 2, so debug builds stay fast enough to run the OS.

## Workspace layout

| Path | Crate | What it is |
| --- | --- | --- |
| `core` | `cebox-core` | The emulator as a library: CPU, bus, flash, scheduler, peripherals, USB, debugger, state files, variable files, screen text, TI-BASIC, disassembler. No dependencies, no I/O, no threads, no `unsafe` |
| `cli` | `cebox` | The `cebox` binary and library: headless runner, JSON lines protocol, MCP server, Lua scripting, test runner, sandbox, NAT, mass storage backends, USB passthrough |
| `gui` | `cebox-gui` | The desktop app, built on the `cebox` library |
| `tools/lockstep` | `lockstep` | Development only. Compares CEbox with CEmu instruction by instruction. See [Lockstep](lockstep.md) |
| `fuzz` | `cebox-fuzz` | Fuzz targets for every parser of untrusted input. A separate workspace, built with nightly. See [Fuzzing](fuzzing.md) |
| `examples/tests` | | Example Lua tests, run on a real ROM in CI |
| `tools/docs` | | `llms.py`, which adds `llms.txt` and the Markdown sources to the built site |
| `docs` | | This documentation |

See [Architecture](architecture.md) for the modules inside each crate.

## Project rules

When a rule and a habit disagree, the rule wins.

1. **No comments in code.** No line, block or doc comments, no `TODO`, `SAFETY` or commented-out code. Names and structure carry the meaning. Tool directives such as `#[allow(...)]` and `#[cfg(test)]` are fine.
2. **Latest stable dependencies only.** Check the registry (`cargo info <crate>`) before adding or bumping anything, pin the exact version with `=`, set `default-features = false` and enable only what is used. Commit `Cargo.lock`.
3. **Do less.** Reuse what is in the repository, then the standard library, then an installed dependency. Add a dependency or abstraction only when nothing else works, and say why.
4. **No em dashes or en dashes** anywhere: code, strings, docs, commits.
5. **Small, focused files.** One responsibility per module, about 300 lines. A single large `match`, like the CPU decoder, may stay together.
6. **Never trust input.** ROMs, states, variable files, scripts and protocol messages are checked before use. Hostile input never panics. Every index into input bytes is bounds checked.
7. **No CEmu code.** CEmu is a behavior reference and the lockstep oracle, never a source to copy from.
8. **Keep the README short.** It is a landing page: one line on what CEbox is, a few feature bullets, a quick start and a link to the documentation. Details go in `docs/`, published at [cebox.alessiodam.dev](https://cebox.alessiodam.dev).
9. **Prove it works.** Run the checks below before calling a change done, and report failures as they are.

### Rust style

- Imports in three groups separated by a blank line: `std`, external crates, `crate::`. One `use` per module path, with braces.
- In `main.rs` and `lib.rs`: module declarations first, then imports, then constants.
- `PascalCase` types, `snake_case` functions and fields, `UPPER_SNAKE_CASE` constants. Full words, no invented abbreviations.
- A named constant for every magic number, at the top of the file under the imports. Hardware register offsets and bit masks count.
- Errors are plain enums with a hand-written `fmt::Display` and an empty `impl std::error::Error`. No `anyhow`, no `thiserror`. Messages are lowercase, without a trailing period, and name what failed.
- Binaries return `ExitCode` from `main`.
- `unwrap()` only in tests, `expect("reason")` only for real invariants.
- No `unsafe` in `core` and `cli`. `core` has no dependencies.
- Tests live at the bottom of the file in `#[cfg(test)] mod tests { use super::*; }`, and their names describe the behavior.

### Performance

- The emulation loop does no allocation, no logging and no string building per instruction or per memory access.
- Measure release builds only.

## Checks before a pull request

Run these from the repository root. CI runs the same and fails on any of them.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Then check every file you touched:

```sh
grep -rnP '\x{2013}|\x{2014}' <files>
grep -rnE '^\s*(//|/\*)' <rust files>
```

Both must print nothing. Markdown is exempt from the second check.

If you changed the fuzz targets, also check that workspace:

```sh
cargo fmt --manifest-path fuzz/Cargo.toml --check
cargo clippy --manifest-path fuzz/Cargo.toml --all-targets -- -D warnings
```

CI also refuses committed `.rom` and `.cebox` files, so ROMs and state files never end up in the repository.

If your change touches the CPU, the bus, the scheduler or a peripheral, run [lockstep](lockstep.md) against a real ROM.

## Commits

- [Conventional Commits](https://www.conventionalcommits.org/): `feat:`, `fix:`, `perf:`, `refactor:`, `docs:`, `chore:`, `test:`.
- The subject is lowercase imperative, under 72 characters, with no trailing period. For example `fix: refuse states with trailing data`.
- No `Co-Authored-By`, `Signed-off-by`, "Generated with" or any mention of an AI tool.

## Building this documentation

The site is built with [Zensical](https://zensical.org). The configuration and the navigation are in `zensical.toml` at the repository root, the pages in `docs/`.

Use the version CI uses, pinned as `ZENSICAL_VERSION` in `.github/ci-versions.env` (currently 0.1.4). Serve the site locally with live reload:

=== "uv"

    ```sh
    uvx zensical@0.1.4 serve
    ```

=== "pip"

    ```sh
    pip install zensical==0.1.4
    zensical serve
    ```

Before you open a pull request, build it the way CI does. `--strict` turns warnings such as broken links into errors:

```sh
zensical build --clean --strict
python3 tools/docs/llms.py site
```

The [Docs workflow](ci-and-releases.md#docs) builds the site on every pull request that touches the docs, and deploys it to GitHub Pages at [cebox.alessiodam.dev](https://cebox.alessiodam.dev) on every push to `main`.

### Writing style

- Plain, clear English, short sentences, second person.
- Every page starts with a `# Title` and a one paragraph summary. `llms.py` uses that paragraph to describe the page in `llms.txt`.
- Tables for options. Relative links between pages.
- No em dashes or en dashes, as everywhere in the project.
