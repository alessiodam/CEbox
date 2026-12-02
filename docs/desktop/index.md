# Desktop app

`cebox-gui` is the desktop app. It runs on Linux under Wayland or X11. It is one window with a toolbar at the top, a docking area in the middle and a status bar at the bottom. Every tool is a tab that you can move, split, close and maximize.

## Toolbar

| Control | What it does |
| --- | --- |
| **Open** | A menu with **Open file...** (a ROM, a `.cebox` state or calculator files), **Start fresh from ROM...** and the last 8 ROMs and states you opened |
| **Save state** | Saves the whole calculator to a `.cebox` file you choose |
| **Run** / **Pause** | Starts or pauses the emulator |
| **Reset** | Resets the calculator |
| **Step over**, **Step into**, **Step out** | Debugger steps, see [Debugger](debugger.md) |
| **-** and **+** with a percentage | Lowers or raises the target speed |
| **Turbo** | Raises the target speed to 2000% until you turn it off |
| **Screenshot** | Saves the screen as a PNG |
| **Record** and **GIF** / **MP4** | Records the screen, see [Scripts and recording](scripts-and-recording.md) |
| **Play** / **Debug** | Switches between the two built-in layouts |
| **View** | Shows or hides each tab and picks a built-in layout |

When the window is narrower than 1440 pixels, the toolbar shortens its labels and hides the GIF and MP4 choice.

**Open file...** and dropping files on the window do the same thing: a `.rom` file replaces the calculator with a fresh boot of that ROM, a `.cebox` file loads that state, and calculator files (`.8x*`, `.8e*`) go to the [Files](files.md) tab and are sent.

## Status bar

The status bar shows, from left to right: whether the emulator is running, paused or stopped (and why), the actual speed against the target, emulated time, the program counter, the cycle count, the cycles and instructions of the last debugger step, transfer progress, the last message, and the shortcuts for the active tab.

## Dock areas

The window has four dock areas: **left**, **center**, **right** and **bottom**. Each area holds one or more panes stacked on top of each other (side by side in the bottom area), and each pane holds tabs. An area can hold up to 8 panes.

| Tab | Default area when reopened |
| --- | --- |
| Calculator, Disassembly, TI-BASIC, Visualizer | Center |
| Memory, Breakpoints, History, Profiler, Console, Hardware, TI-OS | Bottom |
| Files, Variables, Projects, Keys, Scripts, USB, Settings, Registers, Watch, Call stack, Stack | Right |

## Working with tabs

| Action | How |
| --- | --- |
| Switch tab | Click it |
| Move a tab into another pane | Drag it onto that pane's tab bar, or onto the middle of the pane |
| Split a pane | Drag a tab onto the top or bottom quarter of a pane. In the bottom area, use the left or right quarter |
| Dock to an empty area | Drag a tab onto the empty edge of the window where that area would be |
| Resize | Drag the line between two areas or two panes |
| Maximize a pane | Double-click its tab. Double-click again or click **Restore** to go back |
| Close a tab | Middle-click it or click its cross |
| Reopen a closed tab | Pick it in the **View** menu. It opens in its default area |

An empty side or bottom area shrinks to a thin strip along the window edge that accepts dropped tabs. An empty center area shows "Drag a tab here or open one from View".

Keyboard shortcuts follow the tab you clicked last. On the calculator and the other emulator tabs, the calculator shortcuts apply. On a debugger tab, the debugger shortcuts apply. See [Settings](settings.md#keyboard-shortcuts) for the full table.

## Layouts

Two layouts are built in. Pick one with **Play** or **Debug** in the toolbar, or in the **View** menu.

| Layout | Contents |
| --- | --- |
| Play | Calculator in the center. Files, Variables, Projects, Keys, Scripts, USB and Settings on the right |
| Debug | Calculator and the emulator tabs on the left. Disassembly, TI-BASIC and Visualizer in the center. Registers, Watch with Call stack, and Stack on the right. Memory, Breakpoints, Console, History, Profiler, Hardware and TI-OS at the bottom |

Every change to the layout is saved to `~/.config/cebox/layout` (`$XDG_CONFIG_HOME/cebox/layout` when that variable is set) and restored on the next start. Delete the file to go back to the Play layout.

## Command line

```sh
cebox-gui [FILE] [--fresh] [--debugger] [--panel=NAME]
```

| Argument | Meaning |
| --- | --- |
| `FILE` | A ROM (`.rom`) or a state (`.cebox`) to open. It always wins over the saved calculator. If it cannot be loaded, `cebox-gui` exits with status 1 |
| `--fresh` | Do not restore the saved calculator this time. Start from the startup ROM instead |
| `--debugger` | Start with the Debug layout instead of the saved one |
| `--panel=NAME` | Open and show one tab at start |

Tab names for `--panel=`, case insensitive:

`calculator`, `files`, `variables`, `keys`, `scripts`, `settings`, `usb`, `projects`, `disassembly`, `registers`, `watch`, `call-stack`, `stack`, `memory`, `breakpoints`, `history`, `profiler`, `console`, `hardware`, `ti-os`, `ti-basic`, `visualizer`.

```sh
cebox-gui ce.rom --panel=variables
cebox-gui --debugger
```

## Files CEbox keeps

Everything lives in `~/.config/cebox` (or `$XDG_CONFIG_HOME/cebox`):

| Path | Contents |
| --- | --- |
| `settings` | Your [settings](settings.md) |
| `layout` | The dock layout |
| `rom-path` | The last ROM you opened |
| `recent` | The last 8 ROMs and states for the Open menu |
| `transfer-list` | The [Files](files.md) tab's list |
| `scripts` | The [Scripts](scripts-and-recording.md) tab's list |
| `example.lua` | The example script, once you create it |
| `projects/` | [Projects](projects.md), their autosaves and their save slots |

## Pages in this section

- [Calculator](calculator.md): the keypad, keyboard mapping, speed and screenshots.
- [Projects](projects.md): autosave, save slots and separate calculators.
- [Files and variables](files.md): sending files and looking at what is on the calculator.
- [USB](usb.md): network adapters, disks, folders and real USB devices.
- [Scripts and recording](scripts-and-recording.md): Lua scripts, key recording and screen recording.
- [Debugger](debugger.md): every debugger panel.
- [Settings](settings.md): every setting and every keyboard shortcut.
