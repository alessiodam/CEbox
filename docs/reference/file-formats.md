# File formats

The files CEbox reads and writes, what it checks, and the limits it enforces. CEbox treats every one of these files as untrusted input: a damaged or hostile file is refused with an error and never crashes the emulator.

| File | Extension | Read | Written |
| --- | --- | --- | --- |
| ROM image | `.rom` (any name) | Yes | ROM export in the desktop app |
| CEbox state | `.cebox` | Yes | Yes |
| TI variable file | `.8xp`, `.8xv`, `.8xg` and others | Yes | Yes |
| Flash application or OS | `.8ek`, `.8eu` | Yes | No |
| RAM image | `.ram` (any name) | Desktop app | Desktop app |
| Screenshot | `.png` | As a reference image in tests | Yes |
| Recording | `.gif`, `.mp4` | No | Desktop app |
| Failure trace | `trace.txt` | No | `cebox test` |

## ROM images

A ROM image is a raw dump of the calculator's flash chip. CEbox does not include one; see [Getting a ROM](../getting-started/rom.md).

- The file must not be empty and may be at most 4194304 bytes (4 MiB), the size of the flash. A shorter file is padded with `0xFF`, like erased flash.
- CEbox reads the boot code version from the image. Boot code 5.3.6 and newer runs on revision M, which has serial flash.
- The certificate tells whether the ROM is from a Python edition, which adds the [ARM coprocessor](coprocessor.md).
- The hardware revision comes from the boot code: revision M from 5.3.6 on, revision I for older boot code, and pre-A when no version can be read. You can choose the revision yourself, for example with the `revision` argument of `open` (`pre-a`, `i` or `m`) or in the desktop app's settings.

Errors name the problem: `the rom file is empty`, `the rom is N bytes, but a TI-84 Plus CE rom is at most 4194304 bytes`.

**ROM export** in the desktop app writes the current 4 MiB flash contents, including any changes the calculator made to its flash (installed apps, archived variables, OS updates).

## CEbox state files

A `.cebox` file is a complete snapshot of a running calculator. It is CEbox's own format; CEmu `.ce` states are not supported.

A state holds everything needed to continue exactly where it was saved: the CPU, the scheduler and every peripheral, all of RAM and the whole flash. Because the flash is inside, **a state file contains the ROM and needs no ROM to open**. Treat state files of a ROM you may not share as private.

### Layout

All numbers are little endian.

| Offset | Size | Content |
| --- | --- | --- |
| 0 | 8 | Magic `CEBOXST` followed by the byte `0x01` |
| 8 | 4 | Format version, currently `7` |
| 12 | | The machine: revision, run phase, counters (resets, frames, instructions), bus noise state, fetch buffer, port pages, RAM, then the CPU, scheduler, flash chip, flash controller, control ports, timers, RTC, keypad, LCD, SHA-256, watchdog, backlight, SPI, panel, UART, USB, the serial flash of revision M and the ARM coprocessor in that order |

Byte blocks such as RAM and the flash image are stored as a 64 bit length followed by the bytes. The internal layout after the header changes between format versions and is not a stable interface.

### Versioning

This CEbox reads versions 6 and 7. A state from another format version is refused with:

```text
the state uses format version 5, but this CEbox reads version 7
```

Keep the CEbox version that wrote a state if you need to open it later. A failing test's `state.cebox` replays with the same CEbox version that ran the test.

### Validation

Loading a state checks:

| Check | Error |
| --- | --- |
| The magic is present | `the file is not a CEbox state` |
| The format version is known | `the state uses format version N, but this CEbox reads version 7` |
| Every field is present | `the state file ends too early` |
| Each block has exactly its expected length (RAM, flash, ports) | `the state has an invalid <block>` |
| Flags are 0 or 1, choices such as the revision are in range | `the state has an invalid <field>` |
| Nothing follows the last field | `the state has extra data after its end` |

State files larger than 8 MiB are refused before they are read.

### Where states come from

- **Save state** in the desktop app, and the projects' save slots and autosave.
- The `save_state` command over JSON lines and MCP.
- `cebox test` saves `state.cebox` for every failing test.
- Key recordings saved from the desktop app as tests start from a state.

Open a state with `cebox-gui state.cebox`, with `{"command": "open", "arguments": {"state": "state.cebox"}}`, or with `cebox.open{state = "..."}` in Lua.

## TI variable files

Variable files are the files TI Connect CE and the CE toolchain use for programs, AppVars and other variables. CEbox sends them to the calculator over its emulated USB link and receives variables back into them.

### Layout

| Offset | Size | Content |
| --- | --- | --- |
| 0 | 11 | Signature `**TI83F*` followed by `0x1A 0x0A 0x00` |
| 11 | 42 | Comment, padded with zero bytes |
| 53 | 2 | Length of the data section |
| 55 | | Data section: one or more variable entries |
| end | 2 | Checksum: the 16 bit sum of the bytes of the data section |

Each variable entry:

| Size | Content |
| --- | --- |
| 2 | Header length, 11 or 13 |
| 2 | Data length |
| 1 | Type |
| 8 | Name, padded with zero bytes |
| 1 | Version (13 byte headers only) |
| 1 | Flag, `0x80` means archived (13 byte headers only) |
| 2 | Data length again |
| | Data |

### Validation

CEbox refuses a file that:

- is shorter than its header, or does not start with the `**TI83F*` signature,
- has a data section length that points past the end of the file, or bytes after the checksum,
- has a wrong checksum (the error shows the stored and the computed value),
- has an entry header length other than 11 or 13, or an entry that is truncated or runs past the data section,
- has two data length fields that disagree,
- holds no variables, or more than 1024.

A file may hold several variables, as group files (`.8xg`) do. All of them are sent.

### Types and extensions

When CEbox saves a variable, it picks the extension from its type:

| Type | Extension |
| --- | --- |
| Real (including fraction, radical and pi forms) | `.8xn` |
| List, complex list | `.8xl` |
| Matrix | `.8xm` |
| Equation | `.8xy` |
| String | `.8xs` |
| Program, protected program, temporary program | `.8xp` |
| Picture | `.8ci` |
| Image | `.8ca` |
| Graph database | `.8xd` |
| Complex (including fraction, radical and pi forms) | `.8xc` |
| Window settings | `.8xw` |
| Zoom settings | `.8xz` |
| Table settings | `.8xt` |
| Backup | `.8xb` |
| AppVar | `.8xv` |
| Group and any other type | `.8xg` |

When reading, CEbox goes by the content, not the extension.

### Files CEbox writes

CEbox writes one variable per file, with 13 byte entry headers, so the version and archived flag are kept. The comment says where the file came from: `Made with CEbox` for programs built from TI-BASIC source, `Received with CEbox` for variables received over the link, `Exported with CEbox` for variables saved from the desktop app.

Variable files larger than 4 MiB are refused before they are read.

## Flash applications and OS images

Flash files hold a calculator application (`.8ek`) or an operating system (`.8eu`). CEbox reads them and sends them to the calculator; it does not write them.

| Offset | Size | Content |
| --- | --- | --- |
| 0 | 8 | Signature `**TIFL**` |
| 8 | 1 | Major revision |
| 9 | 1 | Minor revision |
| 16 | 1 | Name length, 1 to 8 |
| 17 | up to 8 | Name |
| 48 | 1 | Device, `0x73` for the TI-84 Plus CE |
| 49 | 1 | Data type: `0x24` application, `0x23` operating system |
| 74 | 4 | Data size, little endian |
| 78 | | Data |

CEbox refuses a flash file that:

- does not start with `**TIFL**` or is shorter than 78 bytes,
- has a name length of 0 or more than 8,
- targets another device than the TI-84 Plus CE,
- holds anything other than an application or an OS,
- has a data size that points past the end, or bytes after the data,
- has no data (an application) or less than 256 bytes of data (an OS).

Send flash files one at a time. TI-OS refuses unsigned applications, like on real hardware.

## RAM images

**RAM export** and **RAM import** in the desktop app's settings use a raw dump of the calculator's RAM, exactly 415744 bytes (`0x65800`). An import of any other size is refused.

## PNG screenshots

CEbox writes screenshots as PNG files of the 320 by 240 screen:

- 8 bits per channel RGB, no alpha, not interlaced.
- Stored without compression (zlib stored blocks), so writing is fast and the output is the same bytes for the same screen.

Screenshots come from `cebox boot --screenshot`, the `screenshot` command (as base64 in the answer), the desktop app, and failing tests (`screenshot.png`).

### Reference images in tests

`expect_screen(calc):to_match("file.png")` reads a reference PNG. CEbox reads:

- 8 bit RGB and 8 bit RGBA, not interlaced. Alpha is ignored.
- Every PNG row filter (none, sub, up, average, Paeth).
- Images of at most 4096 by 4096 pixels.

Other bit depths, palettes, grayscale and interlaced images are refused with an error that says what is unsupported. The reference must be the same size as the screen. On a mismatch, the test writes `actual.png` and `diff.png` next to its artifacts. See [Testing](../testing.md).

## Recordings

The desktop app records the screen as:

| Format | Frame rate | Details |
| --- | --- | --- |
| GIF | 30 fps | Every second frame, loops forever |
| MP4 | 60 fps | H.264 (`libx264`, `yuv420p`, CRF 18), scaled to twice the size with nearest neighbour. Needs `ffmpeg` on `PATH` |

Recordings go to the folder in `XDG_PICTURES_DIR`, or `~/Pictures` when it is not set. See [Scripts and recording](../desktop/scripts-and-recording.md).

### Key recordings

The **Keys** tab saves recorded key presses as Lua. Saved as a test, it writes:

- `NAME.test.lua`: a test that opens the state, replays each key press and release at its exact cycle with `calc:run{cycles = ...}` and `calc:key(...)`, and compares the screen at the end,
- `NAME.cebox`: the state when the recording started,
- `NAME.png`: the screen at the end, the reference for `to_match`.

## Failure traces

`cebox test` writes `trace.txt` for each failing test, next to `screenshot.png` and `state.cebox`. It is plain text for people and agents, with these sections in order:

1. The failure message.
2. Registers and mode flags, then the frame, cycle and instruction counters.
3. The call stack, innermost first.
4. The stack words at `spl`.
5. The last executed instructions (up to 256), oldest first, with their cycle counts.
6. The next instruction.
7. Console output and console errors.
8. Logpoint messages, oldest first (the last 200).
9. The Lua output of the test.

It is meant to be read, not parsed; its layout may change between versions.
