# Lockstep

`tools/lockstep` runs CEmu's core and CEbox side by side on the same ROM and compares them after every instruction. It reports the first instruction where they differ. This is how CEbox's CPU, bus timing and peripherals are checked against CEmu.

!!! note
    CEmu is a behavior reference and an oracle here, never a source. The harness builds CEmu's core from your own local checkout at run time. No CEmu code is copied into CEbox or shipped with it.

## Files

| File | What it does |
| --- | --- |
| `build.sh` | Copies CEmu's `core` folder into `target/lockstep/core`, patches one line so `cpu.c` calls `lockstep_trace()` before every instruction, and compiles it with `harness.c` into `target/lockstep/harness`. Prints the harness path |
| `harness.c` | A small C program around CEmu's core. Loads the ROM, seeds CEmu bus noise with `1, 2, 3`, turns on LCD DMA unless `LOCKSTEP_NO_DMA` is set, and writes one binary record per instruction to standard output |
| `src/main.rs` | The `lockstep` binary. Starts the harness, steps a `cebox-core` `Calc` one instruction per record and compares |
| `run.sh` | Builds the harness and the binary, then runs the comparison |

## Requirements

- A local checkout of CEmu. `build.sh` reads its `core` folder from `CEMU_CORE`, by default `../../../networking/CEmu-lwIP-CE/core` relative to `tools/lockstep`.
- A C compiler as `cc`, and GNU `sed` (the script uses `sed -i`).
- A ROM dumped from your own calculator.

## Usage

```sh
tools/lockstep/run.sh ROM [COUNT]
```

`COUNT` is the number of instructions to compare, 20000000 by default.

CEbox reads bus noise directly from the host operating system CSPRNG. CEmu uses the harness's fixed seed, so a lockstep run that reads unmapped memory can diverge on the noise value; use lockstep to compare paths that do not depend on bus-noise contents.

```sh
CEMU_CORE=~/src/CEmu/core tools/lockstep/run.sh rom.rom 50000000
```

Compare without LCD DMA bus contention:

```sh
LOCKSTEP_NO_DMA=1 tools/lockstep/run.sh rom.rom
```

### Environment variables

| Variable | Effect |
| --- | --- |
| `CEMU_CORE` | Path of CEmu's `core` folder for `build.sh` |
| `LOCKSTEP_NO_DMA` | When set, both sides run without LCD DMA timing |
| `LOCKSTEP_ON_PRESS` | Press the ON key on both sides after this many instructions |
| `LOCKSTEP_ON_RELEASE` | Release the ON key on both sides after this many instructions |

### Random code

The `lockstep` binary also takes three more numbers, `SEED START INTERVAL`. From instruction `START` on, every `INTERVAL` instructions, both sides write the same 512 pseudo-random bytes to `D10000` and jump there in ADL mode, so both run the same random code. `HALT` opcodes are replaced with `NOP`. `run.sh` does not pass these, so call the binary yourself:

```sh
harness=$(tools/lockstep/build.sh | tail -n 1)
cargo build --release --manifest-path tools/lockstep/Cargo.toml
target/release/lockstep "$harness" rom.rom 20000000 42 1000000 50000
```

## What it compares

After every instruction, both sides record:

| Field | Content |
| --- | --- |
| `pc` | Program counter |
| `af`, `bc`, `de`, `hl`, `ix`, `iy` | Main registers |
| `sps`, `spl` | Both stack pointers |
| `i/r/mb` | I, R and MBASE |
| `mode` | ADL, MADL, IEF1, IEF2, interrupt mode and HALT |
| `cycles` | Total cycles since start |
| `next+` | Cycles until the next scheduled event |
| `pending` | Interrupts that are both raised and enabled |

The comparison is exact. Matching cycle counts after every instruction is what keeps traces equal even through timer reads.

## Reading the output

Progress goes to standard error every 10 million matching instructions. A full match ends with:

```text
matched 20000000 instructions
```

and exit code 0. On the first difference, the tool prints:

1. `mismatch at instruction N`.
2. The last 40 states where both sides agreed, marked `both`.
3. CEbox's scheduler state and the next event on each side (CEmu's by name, such as `Timer1` or `Lcd`).
4. The CEmu and CEbox states, then one line per field that differs.

It then exits with code 2. Setup problems (a missing ROM, a harness that does not start) exit with code 1.

## Current result

With OS 5.4.0.0034, CEbox matches CEmu for 20 million instructions, the boot plus about three minutes idle until TI-OS powers off, both with and without LCD DMA. See [Accuracy](../reference/accuracy.md).

Run lockstep after any change to the CPU, the bus, the scheduler or a peripheral.
