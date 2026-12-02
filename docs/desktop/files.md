# Files and variables

Two tabs move data between your computer and the calculator. **Files** sends files to the calculator. **Variables** shows what is on the calculator and saves it back to files.

## Files

The **Files** tab is a transfer list: the calculator files you send often, kept between runs so they are one click away.

### Add files

- Drop calculator files (`.8x*`, `.8e*`) anywhere on the window. CEbox shows the Files tab, adds them to the list and sends them at once.
- Or click **+ Add files** and pick them. They are added and ticked, but not sent yet. Use this for `.8ci` images, which dropping does not recognize.

Adding a file that is already in the list ticks it again instead of adding a second row.

### Send

| Control | What it does |
| --- | --- |
| A row | Click it to tick or untick the file |
| **Select all** / **Select none** | Ticks or unticks every row |
| **Send N** | Sends every ticked file together |
| **Send** on a row | Sends that file alone |
| The cross on a row | Removes it from the list. The file on disk is not touched |

Each row shows the file name, its kind, its folder and its size. A file that no longer exists is shown in red as `missing`.

While a transfer runs, the footer shows its progress and a **Cancel** button. The emulator runs at 2000% for the duration of the transfer and goes back to its normal speed afterwards. The footer then shows "Transfer finished" or the reason it failed.

### File kinds

| Extension | Kind |
| --- | --- |
| `.8xp` | Program |
| `.8xv` | AppVar |
| `.8xl` | List |
| `.8xm` | Matrix |
| `.8xn` | Real |
| `.8xc` | Complex |
| `.8xs` | String |
| `.8xy` | Equation |
| `.8xg` | Group |
| `.8xi` | Picture |
| `.8ci` | Image |
| `.8xd` | GDB |
| `.8ek` | App |
| `.8eu` | OS |

Variable files can be sent together, and a file with several variables sends all of them. Apps and OS images (`.8ek`, `.8eu`) must be sent one at a time.

!!! note
    The calculator has one USB port. While a device is plugged in on the [USB](usb.md) tab, sending is refused with a message that tells you to unplug it first, as on hardware.

The list is stored in `~/.config/cebox/transfer-list` with each file's full path and whether it is ticked.

## Variables

The **Variables** tab lists the variables on the calculator, sorted by name, with a preview of the selected one.

| Control | What it does |
| --- | --- |
| **Refresh** or ++f5++ | Reads the list again. It is also read each time the tab is shown |
| **Show system** / **Hide system** | Shows or hides OS variables, such as reals whose names are not a letter from A to Z or θ, and empty lists and equations. Hidden by default |
| Click a row, or ++up++ and ++down++ | Selects a variable |
| **Run** or ++enter++ | Starts the selected program from the home screen |
| **Reformat** / **As stored** | For TI-BASIC programs, switches the preview between a reformatted listing and the source as stored |
| **Save as file** | Writes the selected variable as a calculator file, with the right extension for its type |

The preview header shows the name, the type, the size in bytes and whether the variable is archived.

| Variable | Preview |
| --- | --- |
| TI-BASIC program, string, equation | The detokenized text, with TI-BASIC keywords and strings highlighted |
| Compiled program (C, ICE or assembly) | A note that there is no source to show. **Run** starts it, and the [Debug layout](debugger.md) steps through it |
| Real | Its value |
| List | Its values, separated by commas |
| Matrix | One bracketed row per line |
| Anything else | The bytes in hex, 16 per line, up to 4096 bytes |

Files saved with **Save as file** carry the comment `Exported with CEbox` and can be sent back with the Files tab or from Lua with `calc:send`.
