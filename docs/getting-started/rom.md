# Getting a ROM

CEbox emulates the hardware. The operating system and boot code come from a ROM image, and CEbox does not include one. You need to dump the ROM from a TI-84 Plus CE that you own.

!!! warning
    ROM images are copyrighted by Texas Instruments. Do not share them and do not commit them to public repositories. CEbox does not link to ROM downloads.

## Which calculators work

| Calculator | Supported |
| --- | --- |
| TI-84 Plus CE, hardware revisions before M (parallel flash, boot code 5.0.0 to 5.3.5) | Yes |
| TI-84 Plus CE, revision M and later (serial flash) | Not yet. CEbox refuses these ROMs at load |
| TI-84 Plus CE Python Edition, TI-83 Premium CE, TI-82 Advanced Edition Python | Not yet |

The hardware revision letter is printed on the back of the calculator, at the end of the code next to the serial number.

## Dump your own ROM

A ROM dump is made by a small program that runs on the calculator and copies its flash into variables that you then transfer to your computer.

1. Get a ROM dumper program for the TI-84 Plus CE. CE emulator projects provide one.
2. Send it to the calculator with TI Connect CE or another link program.
3. Run it on the calculator. It writes the flash contents into one or more variables.
4. Transfer those variables back to your computer and join them into a single `.rom` file with the tool that came with the dumper.

Name the result something like `ce.rom`. CEbox reads files up to 4 MB, the size of the calculator's flash.

## Where CEbox looks for the ROM

Each front end has its own rules.

| Front end | Where the ROM comes from, in order |
| --- | --- |
| `cebox-gui` | A file given on the command line, the restored last session, the **Startup ROM** chosen in Settings, the last ROM you opened, and finally a file picker |
| `cebox boot` | `--rom ROM` (required) |
| `cebox test` and `cebox script` | `--rom ROM`, then the `CEBOX_ROM` environment variable, then a `rom = "path"` line in the first `cebox.toml` found walking up from the test or script folder |
| `cebox serve` and `cebox mcp` | The `rom` argument of the `open` tool |

A relative path in `cebox.toml` is relative to the folder that holds `cebox.toml`:

```toml
rom = "../ROM/ce.rom"
```

The desktop app remembers the last ROM you opened in `~/.config/cebox/rom-path` (or under `$XDG_CONFIG_HOME/cebox` when it is set).

## Keep it out of git

Keep the ROM outside your repository, or ignore it. CEbox's own `.gitignore` ignores every `*.rom` file. For your project:

```gitignore
*.rom
```

Point `cebox.toml` or `CEBOX_ROM` at a path outside the repository so nobody needs to copy the ROM into it.

## Encrypt it for CI

A CI job needs the ROM, but the ROM must not be public. Encrypt it with a passphrase, store the encrypted file where the job can download it, and keep the passphrase as a secret.

```sh
gpg --symmetric --cipher-algo AES256 ce.rom
```

This writes `ce.rom.gpg`. In the job, decrypt it into a temporary folder:

```sh
umask 077
gpg --batch --pinentry-mode loopback --passphrase-fd 3 --decrypt ce.rom.gpg 3<<< "$CE_ROM_KEY" > "$RUNNER_TEMP/ce.rom"
export CEBOX_ROM="$RUNNER_TEMP/ce.rom"
```

The [GitHub Action](../action/rom.md) does this for you and wipes the ROM when the job ends. [Running CEbox in CI](../ci.md) shows the same steps by hand.
