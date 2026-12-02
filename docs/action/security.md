# Security

How the action protects your ROM, what it verifies, which inputs it trusts, and how to lock it down further.

## ROM handling

A TI-84 Plus CE ROM is copyrighted. The action is built so it never ends up in a log, an artifact or the repository.

- **Never printed.** Downloads, base64 decoding, gzip unpacking and checks run inside Node, not in a shell. The log shows only `ROM ready (N bytes)`.
- **URL masked.** `rom-url` is registered with `::add-mask::` before it is used, so it shows as `***` in every later log line.
- **Passphrase off the command line.** `rom-passphrase` is written to `gpg` on standard input (`--passphrase-fd 0`). It never appears in a process list.
- **Private files.** The decrypted ROM goes to a new folder `RUNNER_TEMP/cebox-rom-<random UUID>` with mode 700, in a file created exclusively with mode 600. Encrypted bytes that `gpg` has to read from disk go to their own mode 600 file, which is deleted as soon as `gpg` finishes.
- **Memory cleared.** The action's in-memory copy of the ROM is filled with zeros after it is written.
- **Wiped.** When the action ends, even after a failure, the temporary ROM is overwritten with random bytes and its folder is deleted. `keep-rom: true` turns this off; then the file stays until the job ends.
- **Not uploaded.** The ROM lives under `RUNNER_TEMP`, outside the report and artifact folders. Note that failure artifacts contain `state.cebox` files, which hold the calculator's whole flash. Treat artifacts of a private ROM as private, and lower `artifact-retention-days` if needed.

`rom-path` is the exception to the cleanup: the action reads your file in place and never deletes it.

See [Supplying the ROM](rom.md) for the details.

## Checksum verification

### CEbox releases

Before unpacking a release archive, the action downloads the release's `SHA256SUMS` file, looks up the archive's name in it and compares the SHA-256 of the downloaded bytes. A missing entry or a mismatch fails the step before anything is unpacked. The log shows `Verified <archive> (sha256 <hash>)`.

CEbox releases also carry build provenance attestations. The action does not check them, but you can:

```sh
gh attestation verify cebox-x86_64-unknown-linux-gnu.tar.gz --repo alessiodam/CEbox
```

### The ROM

Set `rom-sha256` to the SHA-256 of your plain ROM. The action compares it after decryption and unpacking, so a replaced or corrupted file on the server fails the job instead of running tests on the wrong ROM.

## Input validation

Inputs that reach URLs, file names or command lines are checked before use. A bad value fails the step with a message that names the input.

| Input | Rule |
| --- | --- |
| `repository` | `owner/name`, letters, digits, `_`, `.` and `-` only |
| `version`, `source-ref` | Letters, digits, `_`, `.`, `/` and `-`, not starting with `-`, no `..` |
| `install` | `auto`, `release` or `source` |
| Flags | `true`, `false` and their usual spellings |
| `rom-url` | A valid `https` URL (`http` only to the local machine), at most 8 MiB of data |
| `rom-base64` | Valid base64 |
| `rom-sha256` | 64 hexadecimal digits |
| The ROM | Not empty, at most 4 MiB, also after gzip unpacking |
| `shard` | `INDEX/COUNT`, both positive whole numbers, `INDEX <= COUNT` |
| `jobs` | A positive whole number |
| `timeout`, `wait-timeout` | A positive number |
| `aliases` | `GUEST=HOST` with two dotted IPv4 addresses |
| `wait-for` | `host:port` with a port of at most 65535 |
| `session-script` | Each line a JSON object with a string `command` |

Programs run with argument lists, not shell strings: `gpg`, `tar`, `git`, `cargo`, `rustup` and `cebox` all get their arguments as separate items. Refs and tags are URL encoded before they go into GitHub API paths.

Values that end up in the job summary or annotations are escaped. Table cells escape `|` and line breaks, code blocks get a fence longer than any backtick run in the text, and workflow command properties escape `%`, `:`, `,` and line breaks. Step outputs and environment variables are written with a random delimiter, so a value cannot inject another output.

## service is a shell command

`service` is the one input that runs through a shell, on purpose: it is a command line you write, like a `run:` step. The action runs it with `bash -c` in `working-directory`, with the job's environment.

Never build `service` from untrusted text such as pull request titles, branch names or issue bodies:

```yaml
# Do not do this
service: ./serve.sh ${{ github.event.pull_request.title }}
```

If you need such a value, pass it through an environment variable on the step and quote it in your script.

## Pinning

For the strongest guarantee, pin the action to a full commit SHA:

```yaml
- uses: alessiodam/CEbox-action@<full commit sha> # v0
```

The action pins its own dependencies, `actions/cache` and `actions/upload-artifact`, to commit SHAs.

Pin CEbox too. `version: latest` follows the newest release; `version: v0.2.0` with `install: release` always installs the same verified archive.

## The token

`token` defaults to `${{ github.token }}`. The action uses it for:

| Use | How it is sent |
| --- | --- |
| GitHub API requests (find the release, resolve a ref to a commit) | `Authorization: Bearer` header to `api.github.com` |
| Release asset downloads (`SHA256SUMS` and the archive) | `Authorization: Bearer` header |
| Source checkouts | A `git -c http.extraheader=...` option on the `git clone` command line, never stored in a git config file |

The token is never sent with the ROM download. `rom-url` gets only a `user-agent` header.

The token only needs read access to the CEbox repository, which is public. Give the job the least permissions it needs:

```yaml
permissions:
  contents: read
```

To install CEbox from a private fork, pass a token that can read that repository:

```yaml
with:
  repository: you/CEbox-private
  token: ${{ secrets.CEBOX_READ_TOKEN }}
```

## Forks and pull requests

Secrets such as `CE_ROM_KEY` are not available to workflows triggered by pull requests from forks. Skip the ROM job there instead of failing, the way CEbox's own CI does:

```yaml
jobs:
  test:
    if: github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository
```

Do not use `pull_request_target` to give fork code access to the ROM passphrase.
