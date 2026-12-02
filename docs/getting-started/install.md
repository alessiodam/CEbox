# Install

You can download a release archive or build CEbox from source. Either way you get two programs:

| Binary | What it is | Platforms |
| --- | --- | --- |
| `cebox` | Command line: `boot`, `script`, `test`, `serve`, `mcp` | Linux, macOS, Windows |
| `cebox-gui` | Desktop app | Linux (Wayland and X11) |

## Release archives

Every release on the [releases page](https://github.com/alessiodam/CEbox/releases) has one archive per platform:

| Platform | Archive | Contains `cebox-gui` |
| --- | --- | --- |
| Linux x86_64 | `cebox-x86_64-unknown-linux-gnu.tar.gz` | Yes |
| Linux arm64 | `cebox-aarch64-unknown-linux-gnu.tar.gz` | Yes |
| macOS arm64 (Apple silicon) | `cebox-aarch64-apple-darwin.tar.gz` | No |
| macOS x86_64 (Intel) | `cebox-x86_64-apple-darwin.tar.gz` | No |
| Windows x86_64 | `cebox-x86_64-pc-windows-msvc.zip` | No |

Each archive holds one folder named after the archive with the binaries, `README.md`, `LICENSE` and a copy of the `docs` folder. Tags with a `-` in them, such as `v0.2.0-rc1`, are published as prereleases.

### Check the download

Each release also has a `SHA256SUMS` file. Download it next to the archive and check it:

=== "Linux"

    ```sh
    sha256sum --check --ignore-missing SHA256SUMS
    ```

=== "macOS"

    ```sh
    shasum -a 256 --check --ignore-missing SHA256SUMS
    ```

=== "Windows (PowerShell)"

    ```powershell
    Get-FileHash cebox-x86_64-pc-windows-msvc.zip -Algorithm SHA256
    ```

    Compare the hash with the matching line in `SHA256SUMS`.

The archives also carry a GitHub build provenance attestation, which you can check with the GitHub CLI:

```sh
gh attestation verify cebox-x86_64-unknown-linux-gnu.tar.gz --repo alessiodam/CEbox
```

### Unpack

=== "Linux and macOS"

    ```sh
    tar -xzf cebox-x86_64-unknown-linux-gnu.tar.gz
    cd cebox-x86_64-unknown-linux-gnu
    ./cebox --version
    ```

=== "Windows"

    Extract the zip, open a terminal in the extracted folder and run:

    ```powershell
    .\cebox.exe --version
    ```

Put the folder on your `PATH` if you want to run `cebox` from anywhere.

## Build from source

You need the latest stable Rust toolchain (CEbox uses edition 2024) and a C compiler, because Lua is built from source as part of the `mlua` crate.

```sh
git clone https://github.com/alessiodam/CEbox
cd CEbox
cargo build --release
```

This builds every crate in the workspace. The binaries land in `target/release/cebox` and `target/release/cebox-gui`.

The desktop app only builds on Linux. On macOS and Windows, build the command line alone:

```sh
cargo build --release -p cebox
```

### Linux packages for the desktop app

`cebox-gui` uses GPUI, which links against a few system libraries. On Debian and Ubuntu, CI installs these:

```sh
sudo apt-get install pkg-config cmake libfontconfig-dev libfreetype-dev libwayland-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libx11-xcb-dev libxcb1-dev
```

Other distributions have packages with similar names.

### Optional tools at run time

The desktop app calls these programs when they are installed. Nothing else depends on them.

| Tool | Used for |
| --- | --- |
| `wl-copy` (Wayland) or `xclip` (X11) | Copying screenshots and recordings to the clipboard |
| `ffmpeg` | Recording the screen as MP4. GIF recording needs nothing extra |

## Next steps

- [Get a ROM](rom.md). CEbox does not include one.
- [Boot it for the first time](first-run.md).
