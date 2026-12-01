# Running CEbox in CI

`cebox test` is made for CI: it needs no display, every run is deterministic, results come out as JUnit XML and JSON, and every failure leaves files that replay it exactly.

## What a CI job needs

- The `cebox` binary. Download it from a release (each release has archives for Linux, macOS and Windows and a `SHA256SUMS` file), or build it with `cargo build --release -p cebox` and cache `target/release/cebox`.
- A ROM. CEbox ships none, and ROMs must not be committed to public repositories. Keep your own dump encrypted where the job can download it, decrypt it at the start of the job and point `CEBOX_ROM` at it.
- Your built program (`.8xp`, `.8xv`) and the `*.test.lua` files.

No GPU, X server or Wayland session is needed. Linux, macOS and Windows runners are supported.

## GitHub Actions

[alessiodam/CEbox-action](https://github.com/alessiodam/CEbox-action) does all of this: it installs CEbox (release download with checksum check, or a build from source), takes the ROM from a path or a URL (decrypting it when it is gpg encrypted) and wipes it afterwards, runs `cebox test`, writes a job summary and annotations on failing lines, and uploads the failure artifacts.

```yaml
name: calculator tests
on: [push, pull_request]

jobs:
  test:
    runs-on: ubuntu-latest
    strategy:
      matrix:
        shard: [1/2, 2/2]
    steps:
      - uses: actions/checkout@v7
      - name: Build the program
        run: make
      - uses: alessiodam/CEbox-action@v0
        with:
          rom-url: https://example.com/ce.rom.gpg
          rom-passphrase: ${{ secrets.CE_ROM_KEY }}
          paths: tests
          shard: ${{ matrix.shard }}
```

Keep the ROM encrypted (`gpg --symmetric --cipher-algo AES256 rom.rom`) wherever the job can download it, with the passphrase as the `CE_ROM_KEY` secret; `rom-path` takes a ROM an earlier step put on the runner instead. The action's README explains every input. Without the action, the same steps by hand:

```yaml
      - name: Get the ROM
        env:
          CE_ROM_KEY: ${{ secrets.CE_ROM_KEY }}
        run: |
          umask 077
          curl -fsSL https://example.com/ce.rom.gpg |
            gpg --batch --pinentry-mode loopback --passphrase-fd 3 --decrypt 3<<< "$CE_ROM_KEY" > "$RUNNER_TEMP/ce.rom"
      - name: Run the tests
        run: cebox test tests --junit junit.xml --json report.json --artifacts cebox-artifacts
        env:
          CEBOX_ROM: ${{ runner.temp }}/ce.rom
      - name: Keep the failure files
        if: failure()
        uses: actions/upload-artifact@v7
        with:
          name: cebox-artifacts
          path: cebox-artifacts
```

GitLab, Jenkins and other systems read the same `junit.xml`.

## Sharding and networks

`--shard INDEX/COUNT` splits the test files between jobs: `--shard 1/3`, `2/3` and `3/3` run every file exactly once, and a shard without files passes. Tests that use the built-in NAT need no root; `CEBOX_ALIASES="192.168.84.1=127.0.0.1"` sends a fixed address the program uses to a server started on the runner, for every `usb_attach` in the run.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Every test passed |
| 1 | A test failed or errored |
| 2 | Configuration problem: unknown option, no test files, no ROM, a ROM that does not boot, or a filter that matched nothing |

A filter that matches nothing is an error on purpose, so a renamed test cannot silently stop running.

## Making tests that hold up in CI

- **Wait for state, not time.** `calc:run{until_stable = true}` and `calc:run{stop_when = "[flag] == 1"}` finish as soon as the condition holds and report when it never does.
- **Bound everything.** `--timeout` limits wall time per test (default 60 seconds); `run` takes frame and cycle limits. A hung program fails one test instead of the job.
- **Use logpoints for evidence.** A breakpoint with `log = "score={hl} lives={a}"` records values without changing timing. The messages are in `calc:log()` for assertions and in `trace.txt` when a test fails.
- **Use conditions instead of manual loops.** `calc:breakpoint{address = "drawSprite", condition = "a > 7"}` stops exactly at the bad call. `hit_target` reaches the Nth call without scripting.
- **Load symbols.** `calc:load_symbols("ti84pceg.inc")` or your program's own equates make addresses and expressions readable and robust when code moves.
- **Compare screens with references.** `expect_screen(calc):to_match("done.png")` writes `actual.png` and `diff.png` on a mismatch.
- **Run in parallel.** Test files run on all CPU threads by default (`--jobs`). Each test gets a fresh booted machine, so tests never leak state into each other.

## Replaying a failure

Each failing test saves `screenshot.png`, `state.cebox` and `trace.txt` in `cebox-artifacts/<file>/<test>/`. Download them from the CI run and:

- read `trace.txt` for registers, the call stack, the last 256 instructions, console output and logpoint messages,
- open `state.cebox` in the desktop app (`cebox-gui state.cebox`) to continue in the debugger from the exact moment of the failure,
- or hand it to an agent: `{"command":"open","arguments":{"state":"state.cebox"}}` in `cebox serve` or `cebox mcp`.

Because runs are deterministic, running the same test again with the same ROM and CEbox version fails the same way.

## AI agents in CI

`cebox mcp` and `cebox serve` work headless too, so an agent step can investigate a failure on its own: open the saved state, `evaluate` expressions, set conditional breakpoints and logpoints, `run_until` a condition and read `history`. See [agents.md](agents.md).
