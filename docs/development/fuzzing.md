# Fuzzing

Every parser of untrusted input in CEbox has a fuzz target. CI runs each one briefly on its seeds, and you can run them longer locally with `cargo fuzz`. The rule they enforce: hostile input never panics, hangs or escapes its sandbox.

## Targets

The targets live in `fuzz/fuzz_targets`. `fuzz` is its own Cargo workspace (`cebox-fuzz`), so its nightly build does not touch the main workspace.

| Target | What it feeds the input to |
| --- | --- |
| `state` | `Calc::load_state`, with the input applied as patches to a real saved state of a Python edition, so the fuzzer reaches deep fields instead of stopping at the header |
| `rom` | `Calc::new` with the input as a ROM, then runs 200000 cycles, presses a key, reads the screen text and the VAT |
| `tifile` | The TI variable file parser. Every file that parses is written again and must parse to the same variables |
| `flashfile` | The flash app and OS parser. Every file that parses must survive a write and parse round trip |
| `basic` | The TI-BASIC detokenizer and tokenizer, in both directions |
| `expression` | The debugger's expression language and logpoint templates, with symbols from an include file in the input. A parsed expression's text must parse again |
| `disassembler` | The eZ80 disassembler over the input as code, in Z80 and ADL modes |
| `coprocessor` | The ARM coprocessor: its bootloader, Thumb disassembler, firmware files, and the input run as code. A saved state must continue exactly like the original |
| `png` | The PNG reader used for reference images, and the screen comparison on what it decodes |
| `network` | The NAT's Ethernet, ARP, IPv4, TCP and UDP parsers, checksums, DHCP and NTP replies, and the crypto offload |
| `usb_peripheral` | USB mass storage and the CDC-ECM Ethernet adapter, driven by a sequence of setup, IN and OUT packets, resets, power changes and frames |
| `usb_bridge` | The Wi-Fi bridge's control replies and its link from both the calculator and the network side |
| `fat_folder` | A host folder shown as a FAT32 disk, with the input written as raw sectors into the FAT and data regions. Afterwards no file may exist outside the shared folder |

## Running a target

You need a nightly toolchain and `cargo-fuzz`. CI pins both in `.github/ci-versions.env` (`RUST_NIGHTLY` and `CARGO_FUZZ_VERSION`).

```sh
cargo install cargo-fuzz
cargo +nightly fuzz run state
```

List the targets:

```sh
cargo +nightly fuzz list
```

Run with the seeds and a time limit, the way CI does:

```sh
mkdir -p fuzz/corpus/tifile
cargo +nightly fuzz run -O tifile fuzz/corpus/tifile fuzz/seeds/tifile -- \
  -max_total_time=600 -timeout=20 -rss_limit_mb=4096
```

`fuzz/corpus` and `fuzz/artifacts` are ignored by git. A crash is saved in `fuzz/artifacts/<target>/`. Reproduce it with:

```sh
cargo +nightly fuzz run state fuzz/artifacts/state/crash-<hash>
```

## Seeds

`fuzz/seeds/<target>` holds small valid inputs that give the fuzzer a head start. They are committed.

| Folder | Seeds |
| --- | --- |
| `seeds/basic` | A tokenized program and its source text |
| `seeds/flashfile` | A flash application (`app.8ek`) |
| `seeds/png` | RGB and RGBA images with fixed and dynamic compression, a small image and a grayscale one |
| `seeds/tifile` | A program (`program.8xp`) and a group (`group.8xg`) |

Targets without a seeds folder start from an empty corpus.

## In CI

### On every pull request

The **Fuzz targets build** job in the [CI workflow](ci-and-releases.md#ci) builds every target with AddressSanitizer and runs each one on its seeds for 2000 runs. A target that no longer builds or crashes on a seed fails the pull request.

### Longer runs

The [Fuzz workflow](ci-and-releases.md#fuzz) (`.github/workflows/fuzz.yml`) is started by hand and runs one job per target:

1. Restores the target's corpus from the cache.
2. Runs `cargo fuzz run -O` with the corpus and seeds for `FUZZ_SECONDS` (600 seconds), with a 20 second limit per input and 4096 MB of memory.
3. Minimizes the corpus with `cargo fuzz cmin` and caches it for the next run.
4. Writes the corpus size and the number of crash inputs to the job summary.
5. On a crash, uploads the inputs as an artifact called `fuzz-crash-<target>`.

The workflow also runs on pull requests that change `fuzz/**` or the workflow, for `FUZZ_SMOKE_SECONDS` (60 seconds) per target. Started by hand, it takes the number of seconds per target as an input.

## Adding a target

1. Add `fuzz/fuzz_targets/<name>.rs` with `#![no_main]` and a `fuzz_target!`.
2. Add a `[[bin]]` entry for it in `fuzz/Cargo.toml`, with `test = false`, `doc = false` and `bench = false` like the others.
3. Add the name to the matrix in `.github/workflows/fuzz.yml`.
4. Add a few valid inputs to `fuzz/seeds/<name>` if the format has structure.
5. Check formatting and lints of the fuzz workspace:

    ```sh
    cargo fmt --manifest-path fuzz/Cargo.toml --check
    cargo clippy --manifest-path fuzz/Cargo.toml --all-targets -- -D warnings
    ```
