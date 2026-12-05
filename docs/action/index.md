# GitHub Action

The [CEbox test action](https://github.com/alessiodam/CEbox-action) runs your calculator tests in GitHub Actions. It installs CEbox, prepares your ROM without ever printing it, runs `cebox test`, and turns the results into step outputs, a job summary, annotations on failing test lines and an artifact with everything you need to replay a failure.

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
    paths: tests
```

If you do not use GitHub, see [Running CEbox in CI](../ci.md) for the same steps by hand.

## Quick start

1. Dump the ROM of your own calculator. CEbox ships none.
2. Encrypt it and put it where the job can download it. See [Supplying the ROM](rom.md).
3. Store the passphrase as a repository secret called `CE_ROM_KEY`.
4. Write `*.test.lua` files. See [Testing](../testing.md).
5. Add a workflow:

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

Every `*.test.lua` file below `tests` runs on a freshly booted calculator. A failing test fails the step, writes an annotation on the failing line and uploads an artifact called `cebox-results`.

More setups are on the [Examples](examples.md) page.

## What the action does

The action is a composite action. Each stage is a separate step in the job log, so you can see where a run stopped.

| Step | Runs when | What it does |
| --- | --- | --- |
| Plan the CEbox install | Always | Validates `repository`, `version` and `install`. Looks up the release on GitHub and decides between a release download, a source build, or the binary in `cebox-path`. Computes the install folder and the cache key |
| Restore CEbox from the cache | `cache` is `true` and there is a cache key | Restores the install folder with `actions/cache`. There is no cache key when you use `cebox-path` |
| Install CEbox | Always | Downloads the release archive and checks it against `SHA256SUMS`, or clones the commit and runs `cargo build --release --locked -p cebox`. Skipped when the binary is already there from the cache. Runs `cebox --version` and adds the binary's folder to `PATH` |
| Prepare the ROM | Always | Takes the ROM from one of `rom-url`, `rom-encrypted`, `rom-path` or `rom-base64`, decrypts it with `gpg` when a passphrase is given, unpacks gzip, checks the size and `rom-sha256`, and writes it to a private temporary folder |
| Start the service | `service` or `wait-for` is set | Starts `service` in the background, logs its output to `service.log` in the report folder, and waits until every `wait-for` address accepts connections |
| Run the tests | Always | Validates `shard`, `jobs`, `timeout` and `aliases`, then runs `cebox test` with the ROM, your paths and the report options. Records the exit code. Does nothing but set outputs when `run-tests` is `false` |
| Run the session script | `session-script` is set | Sends the JSON lines file to `cebox serve`, saves the answers and every screenshot as a PNG file |
| Report | The test step succeeded | Reads `report.json`, sets the count outputs, writes annotations and the job summary |
| Stop the service and wipe the ROM | Always | Stops the service and its child processes. Overwrites the temporary ROM with random bytes and deletes it, unless `keep-rom` is `true` |
| Upload the results | See [Outputs](outputs.md#artifact) | Uploads the failure artifacts and the report folder with `actions/upload-artifact` |
| Check the result | The test step succeeded | Fails the step when `cebox test` exited with a configuration error, when tests failed and `fail-on-failure` is `true`, or when session requests failed and `session-fail-on-error` is `true` |

The test step only records the exit code of `cebox test`. The decision to fail comes at the end, after the report, cleanup and upload have run.

## Installing CEbox

`install` picks how CEbox gets onto the runner:

| `install` | Behavior |
| --- | --- |
| `auto` (default) | Downloads the release build for this runner. When the release has no build for this platform, or there is no such release, it builds from source |
| `release` | Only downloads. Fails when there is no matching release build |
| `source` | Always builds from source with `cargo` |

`version` is a release tag such as `v0.2.0`, `latest`, or a branch or commit. With `latest` and no release build, the source build uses `source-ref` (default `main`). With any other value that has no release build, the action builds that value as a git ref.

The installed binary is cached between runs by default. A release build is cached under its tag and target, a source build under its full commit SHA, so a new commit on a branch always builds fresh.

`cebox` is on `PATH` for every later step of the job, and the `cebox-path` output holds its full path.

## Supported runners

Release builds exist for these platforms. The action picks the right archive by itself.

| Runner | Release target |
| --- | --- |
| Linux x86_64 | `x86_64-unknown-linux-gnu` |
| Linux arm64 | `aarch64-unknown-linux-gnu` |
| macOS arm64 | `aarch64-apple-darwin` |
| macOS x86_64 | `x86_64-apple-darwin` |
| Windows x86_64 | `x86_64-pc-windows-msvc` |

On any other platform, `install: auto` builds from source and `install: release` fails.

The action's own self test runs on `ubuntu-24.04`, `macos-latest` and `windows-latest`.

## Requirements for self-hosted runners

GitHub hosted runners have everything the action needs. A self-hosted runner needs:

| Tool | Needed for |
| --- | --- |
| `bash` | Every step. The steps run with `shell: bash`, and `service` runs through `bash -c` |
| Node.js 20 or newer on `PATH` | Every step. The action's scripts run with `node` |
| `tar` | Unpacking release archives. On Windows the action uses `%SystemRoot%\System32\tar.exe` |
| `gpg` | Encrypted ROMs (`rom-encrypted`, or `rom-passphrase` with `rom-url` or `rom-base64`) |
| `git` and a Rust toolchain (`cargo`) | Source builds. When `rustup` is present, the action installs the `stable` toolchain with the `minimal` profile first |

## Versioning and pinning

The examples use `alessiodam/CEbox-action@v0`. When your policy requires a fixed version, pin the action to a full commit SHA instead:

```yaml
- uses: alessiodam/CEbox-action@<full commit sha> # v0
```

The action pins its own dependencies (`actions/cache` and `actions/upload-artifact`) to commit SHAs.

CEbox itself is versioned separately through the `version` input. `latest` follows the newest CEbox release. Pin a release tag to keep cycle accounting and emulator behavior consistent. Tests that depend on unmapped-memory bus noise can vary because those bytes come from the runner's operating-system CSPRNG.

## Next steps

- [Supplying the ROM](rom.md)
- [Examples](examples.md)
- [Inputs](inputs.md)
- [Outputs and reports](outputs.md)
- [Security](security.md)
