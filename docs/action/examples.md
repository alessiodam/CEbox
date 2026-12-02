# Examples

Ready-to-copy workflows for common setups. Every example uses the encrypted ROM described in [Supplying the ROM](rom.md). Replace the URL with your own.

## Quick start

```yaml
name: calculator tests
on: [push, pull_request]

permissions:
  contents: read

jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7

      - name: Build the program
        run: make

      - uses: alessiodam/CEbox-action@v0
        with:
          rom-url: https://example.com/ce.rom.gpg
          rom-passphrase: ${{ secrets.CE_ROM_KEY }}
          paths: tests
```

## Shard a large suite

`shard` splits the test files between the jobs of a matrix. Each file runs in exactly one shard.

```yaml
jobs:
  test:
    runs-on: ubuntu-latest
    strategy:
      fail-fast: false
      matrix:
        shard: [1/4, 2/4, 3/4, 4/4]
    steps:
      - uses: actions/checkout@v7

      - uses: alessiodam/CEbox-action@v0
        with:
          rom-url: https://example.com/ce.rom.gpg
          rom-passphrase: ${{ secrets.CE_ROM_KEY }}
          paths: tests
          shard: ${{ matrix.shard }}
```

- Each shard writes its own summary, titled `CEbox tests, shard 2/4`.
- Each shard uploads its own artifact, such as `cebox-results-2-of-4`, so they do not collide.
- A shard that gets no test files passes.
- `fail-fast: false` keeps the other shards running when one fails, so you see every failure at once.

## Network programs against a local server

lwIP-CE programs reach the runner through CEbox's built-in NAT, which needs no root and no setup. Start your server with `service`, wait for it with `wait-for`, and use `aliases` to send a fixed address your program uses to the runner.

```yaml
- uses: actions/checkout@v7

- name: Install the test server
  run: pip install gunicorn httpbin

- uses: alessiodam/CEbox-action@v0
  with:
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
    paths: tests/network
    service: gunicorn -k gthread --threads 8 -b 127.0.0.1:8080 -b 127.0.0.1:8081 httpbin:app
    wait-for: 127.0.0.1:8080, 127.0.0.1:8081
    wait-timeout: 120
    aliases: 192.168.84.1=127.0.0.1
    timeout: 600
```

- `service` runs with `bash -c` in the background. Its output is in `service.log` in the report folder, which is uploaded with the artifact when something fails.
- The tests start only after both ports accept connections, or the step fails after 120 seconds.
- `aliases` apply to every `calc:usb_attach("ethernet")` or `calc:usb_attach("wifi")` in the run. `10.0.2.2` always reaches the runner.
- The service is stopped when the action ends.

Service containers work too on Linux runners, since their ports are published on localhost. Use `wait-for` without `service`:

```yaml
jobs:
  test:
    runs-on: ubuntu-latest
    services:
      web:
        image: nginx
        ports: ["8080:80"]
    steps:
      - uses: actions/checkout@v7
      - uses: alessiodam/CEbox-action@v0
        with:
          rom-url: https://example.com/ce.rom.gpg
          rom-passphrase: ${{ secrets.CE_ROM_KEY }}
          wait-for: 127.0.0.1:8080
          aliases: 192.168.84.1=127.0.0.1
```

See [Networking](../reference/networking.md) for what the NAT supports.

## A JSON lines session script

A session script drives `cebox serve` with one request per line, without writing Lua. Use it for smoke tests and screenshots.

```text title="ci/smoke.jsonl"
# The action opens the ROM first, then:
{"id": "keys", "command": "press", "arguments": {"keys": ["2", "add", "3", "enter"]}}
{"id": "text", "command": "wait_for_text", "arguments": {"text": "5"}}
{"id": "shot", "command": "screenshot"}
```

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
    run-tests: false
    session-script: ci/smoke.jsonl
    upload-artifacts: always
```

- The action adds an `open` request with the ROM in front, because the script has none.
- Answers are saved as `session.jsonl` in the report folder, and the screenshot as `session-shot.png`.
- Any answer with `"ok": false` fails the step. Set `session-fail-on-error: false` to only report it.

The commands and their arguments are listed in [Tools](../protocol/tools.md).

## Only install CEbox

Install CEbox and prepare the ROM, then run your own commands.

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
    keep-rom: true
    run-tests: false

- run: cebox script tools/explore.lua
```

`cebox` is on `PATH` for the rest of the job. `keep-rom: true` keeps the ROM and exports `CEBOX_ROM`, which `cebox script` and `cebox test` read.

To install CEbox without any ROM:

```yaml
- uses: alessiodam/CEbox-action@v0
  id: cebox
  with:
    run-tests: false

- run: cebox --version
```

## Publish the JUnit report

Let the step pass, hand `junit.xml` to a test report action, then fail the job yourself.

```yaml
- uses: alessiodam/CEbox-action@v0
  id: cebox
  with:
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
    fail-on-failure: false

- uses: mikepenz/action-junit-report@v6
  if: always()
  with:
    report_paths: ${{ steps.cebox.outputs.report-junit }}

- if: steps.cebox.outputs.outcome != 'passed'
  run: exit 1
```

`fail-on-failure: false` only covers failed tests. A configuration error (exit code 2) still fails the action step.

## Filters

Run only the tests whose name or file contains some text:

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
    paths: tests
    filter: home screen
```

A filter that matches nothing is a configuration error on purpose, so a renamed test cannot silently stop running.

Combine a filter with a matrix to split a suite by topic:

```yaml
strategy:
  matrix:
    topic: [graphics, network, files]
steps:
  - uses: actions/checkout@v7
  - uses: alessiodam/CEbox-action@v0
    with:
      rom-url: https://example.com/ce.rom.gpg
      rom-passphrase: ${{ secrets.CE_ROM_KEY }}
      filter: ${{ matrix.topic }}
      artifact-name: cebox-${{ matrix.topic }}
```

Give each job its own `artifact-name`, or the uploads overwrite each other.

## Build CEbox from a specific version

Pin a release:

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    version: v0.2.0
    install: release
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
```

Build a branch or commit from source, for example to test against unreleased changes:

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    version: main
    install: source
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
```

Build from a fork:

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    repository: you/CEbox
    version: my-feature-branch
    install: source
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
```

A source build is cached under its commit SHA, so the next run of the same commit skips the build.

## Use a prebuilt binary

When an earlier step already built or downloaded `cebox`, point `cebox-path` at it. Nothing is installed or cached.

```yaml
- uses: actions/checkout@v7

- name: Build CEbox
  run: cargo build --release --locked -p cebox

- uses: alessiodam/CEbox-action@v0
  with:
    cebox-path: target/release/cebox
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
    paths: examples/tests
```

`cebox-path` is relative to the workspace, not to `working-directory`.

## Test on every operating system

```yaml
jobs:
  test:
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v7
      - uses: alessiodam/CEbox-action@v0
        with:
          rom-url: https://example.com/ce.rom.gpg
          rom-passphrase: ${{ secrets.CE_ROM_KEY }}
          paths: tests
          artifact-name: cebox-${{ matrix.os }}
```
