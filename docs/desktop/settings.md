# Settings

The **Settings** tab holds every setting of the desktop app. Changes apply at once and are saved immediately.

## Keyboard layout

| Choice | Behavior |
| --- | --- |
| CEmu (default) | Letters type their alpha key, symbols their key, Tab is 2nd, F12 is on |
| TilEm | Letters are menus, Shift and a letter types it, F6 to F11 are math to mode |
| Wabbitemu | Shift is 2nd, Ctrl is alpha, Backspace is clear. Left and right Shift are not told apart |

The full mapping of each layout is in [Calculator](calculator.md#keyboard).

## Battery level

0 (empty) to 5 (full). Default: 5. TI-OS reads it when it checks the battery, so you can test how a program behaves on a low battery.

## Hardware feel

| Setting | Default | What it does |
| --- | --- | --- |
| **Key ghosting** | On | Like the real keypad matrix: when three held keys sit at three corners of a rectangle in the matrix, the key at the fourth corner reads as pressed too |
| **LCD DMA timing** | On | The LCD controller reads the screen from memory while the program draws, with real tearing, and takes memory cycles from the CPU as on hardware. Off runs about 25% faster but is less exact |
| **LCD response** | Instant | **Instant**, **8 ms**, **16 ms** or **33 ms**. Pixels move toward each new frame with this time constant, as liquid crystal does, so programs that flicker between frames to draw greyscale look right |

## Emulation speed

The target speed while Turbo is off: 25, 50, 75, 100, 150, 200, 300, 500 or 1000%. Default: 100%. The **-** and **+** toolbar buttons and ++f8++ change the same value. Turbo (++f6++) and file transfers run at 2000%.

## Startup ROM

The ROM that `cebox-gui` boots when there is no saved calculator to restore and no file on the command line. It is also the ROM that **Start fresh from ROM** and new [projects](projects.md) use.

| Button | Effect |
| --- | --- |
| **Choose** | Pick a ROM file to always start from |
| **Use last opened** | Start from the ROM you opened last (the default) |

## Session

| Control | Default | Effect |
| --- | --- | --- |
| **Restore the last session on start** | On | Saves the calculator when the window closes and restores it on the next start. See [Projects](projects.md#autosave) |
| **Save now** | | Saves the calculator to the active project's autosave immediately |

`cebox-gui --fresh` skips the restore once without changing this setting.

## Hardware revision

| Choice | Meaning |
| --- | --- |
| **From boot code** (default) | CEbox picks the revision from the ROM's boot code |
| **Pre-A** | Emulate a pre-A calculator |
| **I** | Emulate a revision I calculator |
| **M** | Emulate a revision M calculator, with serial flash |

The choice takes effect the next time a ROM is opened. It does not change a calculator that is already running or a state you load.

## Memory images

| Button | Effect |
| --- | --- |
| **Export ROM** | Writes the flash as it is now, with the OS, apps and archived variables, as a ROM file you can boot later |
| **Export RAM** | Writes the raw RAM and VRAM |
| **Import RAM** | Replaces the RAM with an image. The file must be exactly 415,744 bytes, the size of an exported RAM image |

## The settings file

Settings are stored as `key=value` lines in `~/.config/cebox/settings` (`$XDG_CONFIG_HOME/cebox/settings` when that variable is set). The Settings tab writes it for you. Two keys are set elsewhere: `recording` by the GIF and MP4 choice in the toolbar, and `usb` by the [USB](usb.md) tab.

| Key | Values | Default |
| --- | --- | --- |
| `keymap` | `CEmu`, `TilEm`, `Wabbitemu` | `CEmu` |
| `battery` | `0` to `5` | `5` |
| `speed` | `25` to `1000` (percent) | `100` |
| `rom` | A path, or empty for the last opened ROM | empty |
| `recording` | `gif` or `mp4` | `gif` |
| `ghosting` | `1` or `0` | `1` |
| `response` | `0` to `200` (milliseconds) | `0` |
| `dma` | `1` or `0` | `1` |
| `revision` | `auto`, `pre-a`, `i` or `m` | `auto` |
| `restore` | `1` or `0` | `1` |
| `usb` | `none`, `ethernet`, `wifi`, `disk:PATH`, `folder:PATH` or `passthrough:BUS-PORT` | `none` |

Unknown keys and lines are ignored. Values out of range are clamped, and values that cannot be read fall back to the default. The file accepts any speed from 25 to 1000 and any response time up to 200 ms, not only the choices in the tab.

## Keyboard shortcuts

Shortcuts follow the tab you clicked last.

### Calculator and other emulator tabs

| Key | Action |
| --- | --- |
| ++alt+s++ | Save the calculator as a new slot in the active project |
| ++alt+l++ | Load the newest slot of the active project |
| ++f6++ | Turbo on or off |
| ++f7++ | Pause or run |
| ++f8++ | One speed step faster |
| ++f9++ | Screenshot |
| ++f10++ | Reset |
| ++f11++ | Full screen |

A key that the [keyboard layout](calculator.md#keyboard) gives to the calculator goes to the calculator instead. With the TilEm layout, F6 to F11 are calculator keys, so use the toolbar for those actions.

### Debugger tabs

| Key | Action |
| --- | --- |
| ++f5++ | Continue or pause |
| ++f10++ | Step over |
| ++f11++ | Step into |
| ++shift+f11++ | Step out |
| ++f4++ | Run to the selected line |
| ++f9++ | Toggle a breakpoint on the selected line |
| ++f7++ | Next TI-BASIC line |
| ++g++ | Go to an address |
| ++alt+left++ | Back |
| ++escape++ | Follow the program counter |
| ++alt+s++, ++alt+l++ | Save and load a slot, as on the calculator |
| ++f6++, ++f8++ | Turbo and one speed step faster, as on the calculator |
| ++f2++, ++f3++ | Save a new slot and load the newest slot |

### Variables tab

| Key | Action |
| --- | --- |
| ++up++, ++down++ | Select the previous or next variable |
| ++enter++ | Run the selected program |
| ++f5++ | Refresh the list |

### Editing a field

These apply while you type in a debugger field or a project or save name.

| Key | Action |
| --- | --- |
| ++enter++ | Apply |
| ++escape++ | Cancel |
| ++backspace++ | Delete the last character |

### Mouse

| Action | Effect |
| --- | --- |
| Double-click a tab | Maximize its pane, or restore it |
| Middle-click a tab | Close it |
| Drag a tab | Move it to another pane, split a pane or dock it to an empty edge |
| Drop files on the window | Open a ROM or state, or send calculator files |
