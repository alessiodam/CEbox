# Supplying the ROM

CEbox does not include a ROM, and you must not commit one to a public repository. This page shows every way to hand the action your own dump, and what the action does with it.

For how to dump a ROM from your calculator, see [Getting a ROM](../getting-started/rom.md).

## Choose a source

Give at most one of these inputs. Two or more fail the step with `give only one of rom-base64, rom-path, rom-url and rom-encrypted`.

| Input | Use it for | Decrypted | gzip unpacked | Wiped afterwards |
| --- | --- | --- | --- | --- |
| `rom-url` | A file the job downloads over HTTP or HTTPS | When `rom-passphrase` is set | Yes | Yes |
| `rom-encrypted` | A `gpg --symmetric` file an earlier step put on the runner | Always, needs `rom-passphrase` | Yes | The decrypted copy, yes |
| `rom-base64` | Base64 text from an earlier step | When `rom-passphrase` is set | Yes | Yes |
| `rom-path` | A plain ROM file already on the runner | No | No | No, it is used in place |
| none | The tests find the ROM themselves | | | |

## Encrypt the ROM

Encrypt the dump with a symmetric passphrase:

```sh
gpg --symmetric --cipher-algo AES256 -o ce.rom.gpg rom.rom
```

Upload `ce.rom.gpg` anywhere the job can reach, for example object storage or a release asset of a private repository. Store the passphrase as a repository secret, for example `CE_ROM_KEY`.

To make the download smaller, gzip the ROM before you encrypt it. The action detects gzip after decryption by its magic bytes:

```sh
gzip -9 -c rom.rom | gpg --symmetric --cipher-algo AES256 -o ce.rom.gz.gpg
```

The action decrypts with:

```sh
gpg --batch --quiet --no-tty --pinentry-mode loopback --passphrase-fd 0 --decrypt FILE
```

The passphrase goes to `gpg` on standard input, never on a command line. Every GitHub hosted runner has `gpg`.

## rom-url

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
```

- The URL must be `http` or `https`. Use `https`.
- The URL is masked in the logs. If it carries a token, also keep it in a secret.
- The request sends no authorization header, so the URL must work on its own.
- The download may be at most 8 MiB (twice the largest ROM), to leave room for encryption overhead. Larger downloads fail before or after reading, depending on whether the server sends a length.
- Without `rom-passphrase`, the download is used as is, after gzip unpacking.

## rom-encrypted

Use this when an earlier step fetched the encrypted file, for example from a private repository or with a cloud CLI.

```yaml
- name: Fetch the encrypted ROM
  run: gh release download rom --repo me/private-roms --pattern ce.rom.gpg
  env:
    GH_TOKEN: ${{ secrets.ROM_REPO_TOKEN }}

- uses: alessiodam/CEbox-action@v0
  with:
    rom-encrypted: ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
```

The path is relative to `working-directory`. `rom-passphrase` is required; without it the step fails with `an encrypted ROM needs rom-passphrase`. A wrong passphrase fails with `gpg could not decrypt rom-encrypted, check rom-passphrase`.

## rom-base64

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    rom-base64: ${{ steps.fetch.outputs.rom }}
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
```

- White space and line breaks are ignored.
- Both the standard alphabet (`+`, `/`) and the URL-safe one (`-`, `_`) are accepted, with or without `=` padding.
- The decoded bytes may be gzip compressed, gpg encrypted (with `rom-passphrase`) or both.

This input is meant for the output of an earlier step. A ROM is up to 4 MiB, far more than a repository secret holds.

## rom-path

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    rom-path: roms/ce.rom
```

- The path is relative to `working-directory` and must be a regular file.
- The file is checked (size and `rom-sha256`) but not decrypted and not unpacked. Give a plain ROM.
- The action never deletes or overwrites it. Cleaning it up is your job.

## No ROM input

When you give none of the four inputs, the action prints `No ROM given: tests find it through CEBOX_ROM or cebox.toml` and runs `cebox test` without `--rom`. `cebox test` then looks for the `CEBOX_ROM` environment variable, then for `rom = "..."` in a `cebox.toml` next to the tests. See [Testing](../testing.md).

A session script cannot be opened with the ROM automatically in this case. Put your own `open` request in the script.

## Checks

Every ROM, from any source, is checked before use:

| Check | Error |
| --- | --- |
| Not empty | `the ROM is empty` |
| At most 4194304 bytes (4 MiB) | `the ROM is N bytes, a TI-84 Plus CE ROM is at most 4194304 bytes` |
| gzip data unpacks to at most 4 MiB | `the gzip compressed ROM is damaged or larger than 4194304 bytes` |
| `rom-sha256` is 64 hexadecimal digits | `rom-sha256 must be 64 hexadecimal digits` |
| The ROM matches `rom-sha256` | `the ROM does not match rom-sha256` |

`rom-sha256` is the SHA-256 of the final ROM, after decryption and gzip unpacking. Compute it from the plain dump:

```sh
sha256sum rom.rom
```

Upper and lower case hex digits both work. Setting `rom-sha256` makes sure a swapped or corrupted file on the server fails the job instead of running tests on the wrong ROM.

CEbox runs its own checks when it loads the ROM. For example, it refuses boot code 5.3.6 and newer, which needs revision M serial flash. See [File formats](../reference/file-formats.md#rom-images).

## Where the ROM goes

For `rom-url`, `rom-encrypted` and `rom-base64`, the action:

1. Decrypts in memory. When the encrypted bytes came from a URL or base64, they are written to a mode 600 file in a fresh folder under `RUNNER_TEMP` for `gpg` to read, and that folder is deleted right after.
2. Creates a new folder `RUNNER_TEMP/cebox-rom-<random UUID>` with mode 700.
3. Writes the ROM to `ce.rom` in that folder with mode 600. The file is created exclusively, so an existing file is never reused.
4. Fills its in-memory copy of the ROM with zeros.
5. Prints only `ROM ready (N bytes)`.

The ROM's path is passed to `cebox test --rom` and to the session script's `open` request.

## How it is wiped

The step "Stop the service and wipe the ROM" runs even when an earlier step failed or the job was cancelled after the ROM step. When the ROM is temporary and `keep-rom` is not `true`, it:

1. Overwrites the whole file with random bytes, in 64 KiB chunks.
2. Deletes the folder that held it.

A ROM given with `rom-path` is never wiped.

## keep-rom

```yaml
- uses: alessiodam/CEbox-action@v0
  with:
    rom-url: https://example.com/ce.rom.gpg
    rom-passphrase: ${{ secrets.CE_ROM_KEY }}
    keep-rom: true
    run-tests: false

- run: cebox script tools/explore.lua
```

With `keep-rom: true` the action skips the wipe and exports `CEBOX_ROM` with the ROM's path for every later step. `cebox test` and `cebox script` find it on their own. The temporary ROM then stays on the runner until the job ends and is not overwritten by the action.

!!! warning
    The cleanup step compares `keep-rom` with the exact text `true`. Write `keep-rom: true`, not `yes` or `1`. Other spellings export `CEBOX_ROM` but the ROM is still wiped.

With `rom-path`, `keep-rom: true` exports `CEBOX_ROM` pointing at your file.
