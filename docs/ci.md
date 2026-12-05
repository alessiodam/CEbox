# Running CEbox in CI

`cebox test` is made for CI: it needs no display, cycle accounting is deterministic, results come out as JUnit XML and JSON, and every failure leaves files to inspect and resume it. Programs that read unmapped memory receive bus-noise bytes from the host operating system CSPRNG, so results that depend on those bytes may vary between runs.

On GitHub Actions, the [CEbox GitHub Action](action/index.md) ([alessiodam/CEbox-action](https://github.com/alessiodam/CEbox-action)) does all of this for you: it installs CEbox (a release download with a checksum check, or a build from source), takes the ROM from a path or a URL (decrypting it when it is gpg encrypted) and wipes it afterwards, runs `cebox test`, writes a job summary and annotations on failing lines, and uploads the failure artifacts. This page shows the same steps by hand, for GitHub without the action, GitLab, Jenkins and any other system.

## What a CI job needs

- **The `cebox` binary.** Download it from a release (each release has archives for Linux, macOS and Windows and a `SHA256SUMS` file to check them against), or build it with `cargo build --release -p cebox` and cache `target/release/cebox`. See [Install](getting-started/install.md).
- **A ROM.** CEbox ships none, and ROMs must not be committed to public repositories. Keep your own dump encrypted where the job can download it, decrypt it at the start of the job and point `CEBOX_ROM` at it. See [ROMs in CI](action/rom.md).
- **Your built program** (`.8xp`, `.8xv` and so on) and the `*.test.lua` files.

No GPU, X server or Wayland session is needed. Linux, macOS and Windows runners are supported.

## The steps

1. Install or build `cebox`.
2. Build your program.
3. Download and decrypt the ROM into a private temporary file.
4. Run `cebox test` with `--junit` and `--json`.
5. Keep `cebox-artifacts` when the job fails.
6. Delete the ROM.

Encrypt the ROM once on your own machine and keep the passphrase as a CI secret (here `CE_ROM_KEY`):

```sh
gpg --symmetric --cipher-algo AES256 rom.rom    # writes rom.rom.gpg
```

## GitHub Actions without the action

```yaml
name: calculator tests
on: [push, pull_request]

jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - name: Build the program
        run: make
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
      - name: Remove the ROM
        if: always()
        run: rm -f "$RUNNER_TEMP/ce.rom"
```

Install `cebox` before "Run the tests", from a release or with `cargo install --locked --git https://github.com/alessiodam/CEbox cebox`.

## GitLab CI

GitLab reads the JUnit report and shows failed tests in merge requests. `parallel` with `CI_NODE_INDEX` and `CI_NODE_TOTAL` maps straight onto `--shard`:

```yaml
calculator-tests:
  image: rust:latest
  parallel: 3
  variables:
    CEBOX_ROM: "$CI_PROJECT_DIR/.rom/ce.rom"
  script:
    - cargo install --locked --git https://github.com/alessiodam/CEbox cebox
    - make
    - mkdir -p .rom && chmod 700 .rom
    - curl -fsSL "$ROM_URL" | gpg --batch --pinentry-mode loopback --passphrase "$CE_ROM_KEY" --decrypt > "$CEBOX_ROM"
    - cebox test tests --shard "$CI_NODE_INDEX/$CI_NODE_TOTAL" --junit junit.xml --json report.json
  after_script:
    - rm -rf .rom
  artifacts:
    when: always
    paths:
      - cebox-artifacts/
    reports:
      junit: junit.xml
```

Here `ROM_URL` and `CE_ROM_KEY` are masked CI/CD variables. Building CEbox from source takes a while; cache it, or download a release binary instead.

## Other systems

Jenkins, Buildkite, Azure Pipelines and others follow the same steps. Point the system's JUnit support at the file from `--junit`, and archive the `--artifacts` folder when the job fails. Parse `--json` when you need more than JUnit holds, such as frame and cycle counts per test. Both formats are described in [Running tests and reports](testing/reports.md).

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Every test passed |
| 1 | A test failed or errored |
| 2 | Configuration problem: unknown option, no test files, no ROM, a ROM that does not boot, or a filter that matched nothing |

A filter that matches nothing is an error on purpose, so a renamed test cannot silently stop running.

## Sharding

`--shard INDEX/COUNT` splits the test files between jobs: `--shard 1/3`, `2/3` and `3/3` run every file exactly once, and a shard without files passes. Sharding works per file, so keep slow tests in separate files. Within a job, test files already run on every CPU thread (`--jobs`).

## Networks

Tests that use the built-in NAT need no root and no network setup on the runner. `CEBOX_ALIASES="192.168.84.1=127.0.0.1"` sends a fixed address the program uses to a server started on the runner, for every `usb_attach` in the run. DNS on the calculator uses the runner's `/etc/resolv.conf`. See [Networking](reference/networking.md).

## Making tests that hold up in CI

- **Wait for state, not time.** `calc:run{until_stable = true}` and `calc:run{stop_when = "[flag] == 1"}` finish as soon as the condition holds and report when it never does.
- **Bound everything.** `--timeout` limits wall time per test (default 60 seconds); `run` takes frame and cycle limits. A hung program fails one test instead of the job. Runners are slower than your machine, so leave headroom.
- **Do not depend on the host clock.** Emulated time is exact and the same everywhere; host time is not. Count frames and cycles, not seconds of wall time.
- **Use logpoints for evidence.** A breakpoint with `log = "score={hl} lives={a}"` records values without changing timing. The messages are in `calc:log()` for assertions and in `trace.txt` when a test fails.
- **Use conditions instead of manual loops.** `calc:breakpoint{address = "drawSprite", condition = "a > 7"}` stops exactly at the bad call. `hit_target` reaches the Nth call without scripting.
- **Load symbols.** `calc:load_symbols("ti84pceg.inc")` or your program's own equates make addresses and expressions readable and robust when code moves.
- **Compare screens with references.** `expect_screen(calc):to_match("done.png")` writes `actual.png` and `diff.png` on a mismatch, so you can see the difference from the CI artifacts.
- **Pin the ROM and the CEbox version.** The same ROM and CEbox version give the same cycle accounting; bus-noise bytes come from the host operating system CSPRNG.
- **Run in parallel.** Test files, and the tests inside a file when threads are left over, run on all CPU threads by default (`--jobs`). Each test gets a fresh booted machine, so tests never leak state into each other.

## Replaying a failure

Each failing test saves `screenshot.png`, `state.cebox` and `trace.txt` in `cebox-artifacts/<file>/<test>/`. Download them from the CI run and:

- read `trace.txt` for registers, the call stack, the last 256 instructions, console output and logpoint messages,
- open `state.cebox` in the desktop app (`cebox-gui state.cebox`) to continue in the debugger from the exact moment of the failure,
- or hand it to an agent: `{"command":"open","arguments":{"state":"state.cebox"}}` in `cebox serve` or `cebox mcp`.

Rerunning with the same ROM and CEbox version reproduces cycle accounting. A failure that depends on bus-noise bytes may not repeat identically.

## AI agents in CI

`cebox mcp` and `cebox serve` work headless too, so an agent step can investigate a failure on its own: open the saved state, `evaluate` expressions, set conditional breakpoints and logpoints, `run_until` a condition and read `history`. See [AI agents](agents.md).
