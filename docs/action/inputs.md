# Inputs

Every input of `alessiodam/CEbox-action`, grouped by what it controls. All inputs are optional.

## How values are read

- Leading and trailing white space is trimmed. An empty value means the default.
- **Lists** (`paths`, `args`, `aliases`, `wait-for`) are split on any run of spaces, tabs, new lines and commas. There is no quoting, so a single item cannot contain a space or a comma.
- **Flags** read by the action's scripts (`run-tests`, `keep-rom`, `session-open-rom`, `summary`, `annotations`) accept `true`, `yes`, `1`, `on` and `false`, `no`, `0`, `off`, in any case. Anything else fails the step. `cache`, `keep-rom`, `fail-on-failure` and `session-fail-on-error` are also, or only, compared in the workflow itself, which treats only the exact text `true` as on. Write `true` and `false` to be safe.
- Relative paths are resolved against `working-directory`, which is itself relative to the workspace. `cebox-path` is the exception: it is relative to the workspace.

## Install

| Input | Default | Meaning |
| --- | --- | --- |
| `version` | `latest` | CEbox release tag such as `v0.2.0`, `latest` for the newest release, or a branch or commit to build from source. Must contain only letters, digits, `_`, `.`, `/` and `-`, must not start with `-` and must not contain `..` |
| `repository` | `alessiodam/CEbox` | The `owner/name` repository CEbox is installed from. Only letters, digits, `_`, `.` and `-` on each side of the slash. Use it for a fork |
| `token` | `${{ github.token }}` | Token for GitHub API requests, release downloads and source checkouts, so they are not rate limited. See [Security](security.md#the-token) |
| `install` | `auto` | `auto` downloads a release build and builds from source when there is none. `release` only downloads and fails without a release build. `source` always builds |
| `source-ref` | `main` | Branch or commit built when `version` is `latest` and there is no release build (or `install` is `source`). Same character rules as `version` |
| `cebox-path` | | Use this `cebox` binary instead of installing one. Relative to the workspace. Disables the cache. The action still runs `--version` on it and adds its folder to `PATH` |
| `cache` | `true` | Cache the installed binary between runs with `actions/cache`. Compared as the exact text `true` |

When `version` names something with no release build for the runner, `install: auto` builds that name as a git ref. The ref is resolved to a full commit SHA through the GitHub API first. When the API answers that it does not exist, the step fails with `<repository> is not visible with the given token, check the repository input`.

A source build clones `https://github.com/<repository>.git`, checks out the commit, and runs `cargo build --release --locked -p cebox` with `RUSTUP_TOOLCHAIN=stable`.

## ROM

See [Supplying the ROM](rom.md) for the full details. Give at most one of `rom-url`, `rom-encrypted`, `rom-path` and `rom-base64`.

| Input | Default | Meaning |
| --- | --- | --- |
| `rom-url` | | URL to download the ROM from, `http` or `https`. Masked in logs. At most 8 MiB |
| `rom-encrypted` | | Path to a `gpg --symmetric` file, optionally gzip compressed before encryption, put on the runner by an earlier step. Needs `rom-passphrase` |
| `rom-passphrase` | | Passphrase that decrypts the ROM from `rom-encrypted`, `rom-url` or `rom-base64`. With `rom-url` and `rom-base64` it also turns decryption on |
| `rom-base64` | | The ROM as base64, optionally gzip compressed and optionally encrypted. White space is ignored, the URL-safe alphabet is accepted |
| `rom-path` | | Path to a plain ROM already on the runner. Used in place and never deleted |
| `rom-sha256` | | Expected SHA-256 of the final ROM (after decryption and unpacking), 64 hex digits in any case |
| `keep-rom` | `false` | Keep the temporary ROM after the action and export `CEBOX_ROM` with its path for later steps. The wipe is skipped only for the exact text `true` |

## Tests

| Input | Default | Meaning |
| --- | --- | --- |
| `run-tests` | `true` | Run `cebox test`. Set to `false` to only install CEbox, prepare the ROM or run a session script. The `outcome` output is then `skipped` |
| `working-directory` | `.` | Folder the tests, the service and the session run in. Relative to the workspace |
| `paths` | `.` | Test files or folders, as a list. Each item becomes a positional argument of `cebox test` |
| `filter` | | Only run tests whose name or file contains this text. Passed as `--filter`. A filter that matches nothing is a configuration error (exit code 2), so a renamed test cannot silently stop running |
| `jobs` | | Test files run in parallel. A positive whole number, passed as `--jobs`. CEbox accepts 1 to 256 and defaults to the number of CPU threads |
| `timeout` | | Wall time limit in seconds for each test, a positive number. Passed as `--timeout`. CEbox's default is 60 |
| `shard` | | Run one part of the suite, `INDEX/COUNT` such as `2/4`, with `1 <= INDEX <= COUNT`. Passed as `--shard`. Also renames the artifact and the summary title. CEbox accepts a `COUNT` of at most 1024 |
| `aliases` | | NAT aliases `GUEST=HOST`, as a list. Both sides must be dotted IPv4 addresses. Exported as `CEBOX_ALIASES` (joined with commas) for this and every later step |
| `args` | | Extra arguments appended to the `cebox test` command line, as a list |
| `report-dir` | `cebox-report` | Where `report.json`, `junit.xml`, session output and `service.log` are written. Created when missing |
| `artifacts-dir` | `cebox-artifacts` | Where failing tests save screenshots, states and traces. Passed as `--artifacts` |
| `fail-on-failure` | `true` | Fail the step when a test fails or errors (exit code 1). Compared as the exact text `true`. Configuration errors always fail |

The action always passes `--json`, `--junit` and `--artifacts`, and `--rom` when it prepared a ROM. The full command is printed in the log before it runs, for example:

```text
cebox test tests --rom /home/runner/work/_temp/cebox-rom-.../ce.rom --shard 2/4 --json .../cebox-report/report.json --junit .../cebox-report/junit.xml --artifacts .../cebox-artifacts
```

`args` come last. When `args` repeats an option, the later value wins, because `cebox test` keeps the last value it reads. Items that do not start with `--` are taken as more test paths.

See [Testing](../testing.md) for `cebox test` itself and [Networking](../reference/networking.md) for the NAT and aliases.

## Service

| Input | Default | Meaning |
| --- | --- | --- |
| `service` | | Shell command started in the background before the tests, for example a test server. Runs with `bash -c` in `working-directory` |
| `wait-for` | | `host:port` pairs, as a list, that must accept TCP connections before the tests start. An IPv6 host goes in brackets, such as `[::1]:8080`. The port must be at most 65535 |
| `wait-timeout` | `60` | Seconds to wait for `wait-for`, a positive number. The limit is for all addresses together, not for each one |

The service step runs when `service` or `wait-for` is set. `wait-for` alone is useful with service containers (`services:` in the job), whose ports are published on localhost on Linux runners.

- The service's standard output and error are appended to `service.log` in `report-dir`.
- The action polls each address every half second until it connects or the time runs out. A timeout fails the step with `nothing listens on HOST:PORT`.
- When the action ends, the service is stopped. On Linux and macOS its whole process group gets `SIGTERM`. On Windows the action runs `taskkill /T /F` on its process tree.

## Session

| Input | Default | Meaning |
| --- | --- | --- |
| `session-script` | | JSON lines file run through `cebox serve` after the tests. Relative to `working-directory` |
| `session-open-rom` | `true` | Open the prepared ROM first when the script has no `open` request |
| `session-fail-on-error` | `true` | Fail the step when a session answer has `"ok": false` or is not JSON. Compared as the exact text `true` |

Script rules:

- One JSON object per line. Each object needs a string field `command`.
- Blank lines and lines that start with `#` are skipped.
- A line that is not JSON, or has no `command`, fails the step before anything runs, naming the line number.
- When `session-open-rom` is on, the action prepared a ROM and no request has `"command": "open"`, the action adds `{"id": "cebox-action-open", "command": "open", "arguments": {"rom": "<path>"}}` in front.

The session runs even when tests failed. The commands are listed in [Tools](../protocol/tools.md) and the wire format in [JSON lines](../protocol/json-lines.md).

## Reporting

| Input | Default | Meaning |
| --- | --- | --- |
| `upload-artifacts` | `on-failure` | `on-failure`, `always` or `never` |
| `artifact-name` | `cebox-results` | Name of the uploaded artifact. A shard adds `-INDEX-of-COUNT`, so `2/4` gives `cebox-results-2-of-4` |
| `artifact-retention-days` | `0` | Days to keep the artifact. `0` uses the repository default |
| `summary` | `true` | Write a job summary |
| `annotations` | `true` | Annotate failing test lines |

What these produce is on the [Outputs](outputs.md) page.
