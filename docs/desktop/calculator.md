# Calculator

The **Calculator** tab shows the TI-84 Plus CE: the screen and a clickable keypad. It is open in both built-in layouts.

## Keypad and screen

Click a key to press it. The key stays down while you hold the mouse button, so you can hold keys such as the arrows. Each key shows its 2nd function in blue and its alpha letter in green above it, as on the real calculator.

When the Calculator tab is active, its pane has a **Keypad** toggle in the tab bar:

| Keypad | Screen size |
| --- | --- |
| On | The whole calculator scales to fit the pane, between 30% and 220% of its natural size |
| Off | The keypad is hidden and the screen alone fills the pane, keeping its 4:3 shape |

Hide the keypad when you use the keyboard and want a large screen. [Maximize the pane](index.md#working-with-tabs) or press ++f11++ for full screen to make it larger still.

## Keyboard

Keys you type go to the calculator when the calculator has keyboard focus: click the calculator or its tab first. On a debugger tab the keyboard drives the debugger instead. Pick the layout in [Settings](settings.md), under **Keyboard layout**. There are three, named after the emulators they copy:

| Layout | Summary |
| --- | --- |
| CEmu (default) | Letters type their alpha key, symbols their key, Tab is 2nd, F12 is on |
| TilEm | Letters are menus, Shift and a letter types it, F6 to F11 are math to mode |
| Wabbitemu | Shift is 2nd, Ctrl is alpha, Backspace is clear. Left and right Shift are not told apart |

In the tables, "alone" means the key without Shift or Ctrl. A symbol such as `>` means the character, however your keyboard layout types it.

=== "CEmu"

    | Calculator key | Keyboard |
    | --- | --- |
    | enter | `Enter` |
    | 2nd | `Tab`, `;` |
    | alpha | `'` |
    | sto→ | `>`, `X` |
    | clear | `Escape` |
    | del | `Delete`, `Insert` |
    | math | `=`, `A` |
    | apps | `Page Up`, `B` |
    | prgm | `Page Down`, `C` |
    | vars | `<`, <code>&#124;</code> |
    | stat | `End` |
    | mode | `Home`, `Backspace` |
    | X,T,θ,n | `_` |
    | (−) | `~`, `?` |
    | + | `+`, `"`, `keypad +` |
    | − | `-`, `]`, `W`, `keypad -` |
    | × | `*`, `[`, `R`, `keypad *` |
    | ÷ | `/`, `M`, `keypad /` |
    | ^ | `^`, `H` |
    | x² | `@`, `I` |
    | x⁻¹ | `\`, `D` |
    | ln | `` ` ``, `S` |
    | log | `!`, `N` |
    | sin | `$`, `E` |
    | cos | `%`, `F` |
    | tan | `&`, `G` |
    | down arrow | `Down` |
    | left arrow | `Left` |
    | right arrow | `Right` |
    | up arrow | `Up` |
    | 0 | `0`, `Space` |
    | 1 | `1`, `Y` |
    | 2 | `2`, `Z` |
    | 3 | `3`, `#` |
    | 4 | `4`, `T` |
    | 5 | `5`, `U` |
    | 6 | `6`, `V` |
    | 7 | `7`, `O` |
    | 8 | `8`, `P` |
    | 9 | `9`, `Q` |
    | . | `.`, `:`, `keypad .` |
    | , | `,`, `J` |
    | ( | `(`, `{`, `K` |
    | ) | `)`, `}`, `L` |
    | y= | `F1` |
    | window | `F2` |
    | zoom | `F3` |
    | trace | `F4` |
    | graph | `F5` |
    | on | `F12` |

=== "TilEm"

    | Calculator key | Keyboard |
    | --- | --- |
    | enter | `Enter` |
    | 2nd | `Tab` |
    | alpha | `'` |
    | sto→ | `>`, `<`, `Shift+X` |
    | clear | `Escape` |
    | del | `Delete`, `Backspace`, `Insert` |
    | math | `F6`, `M` alone, `Shift+A` |
    | apps | `F7`, `A` alone, `Shift+B` |
    | prgm | `F8`, `P` alone, `Shift+C` |
    | vars | `F9`, `R` alone, <code>&#124;</code> |
    | stat | `F10`, `Q` alone |
    | mode | `F11`, `D` alone |
    | X,T,θ,n | `X` alone |
    | (−) | `~`, `$`, `?` |
    | + | `+`, `"`, `keypad +` |
    | − | `-`, `]`, `Shift+W`, `keypad -` |
    | × | `*`, `[`, `Shift+R`, `keypad *` |
    | ÷ | `/`, `E` alone, `Shift+M`, `keypad /` |
    | ^ | `^`, `#`, `Shift+H` |
    | x² | `Ctrl+2`, `Shift+I` |
    | x⁻¹ | `Ctrl+1`, `\`, `Shift+D` |
    | ln | `L` alone, `Shift+S` |
    | log | `O` alone, `Shift+N` |
    | sin | `S` alone, `Shift+E` |
    | cos | `C` alone, `Shift+F` |
    | tan | `T` alone, `Shift+G` |
    | down arrow | `Down`, `Page Down` |
    | left arrow | `Left`, `Home` |
    | right arrow | `Right`, `End` |
    | up arrow | `Up`, `Page Up` |
    | 0 | `0` alone, `Space` |
    | 1 | `1` alone, `Shift+Y` |
    | 2 | `2` alone, `Shift+Z` |
    | 3 | `3` alone, `@` |
    | 4 | `4` alone, `Shift+T` |
    | 5 | `5` alone, `Shift+U` |
    | 6 | `6` alone, `Shift+V` |
    | 7 | `7` alone, `U` alone, `Shift+O` |
    | 8 | `8` alone, `V` alone, `Shift+P` |
    | 9 | `9` alone, `W` alone, `Shift+Q` |
    | . | `.`, `I` alone, `:`, `keypad .` |
    | , | `,`, `&`, `Shift+J` |
    | ( | `(`, `{`, `Shift+K` |
    | ) | `)`, `}`, `Shift+L` |
    | y= | `F1`, `Y` alone |
    | window | `F2`, `N` alone |
    | zoom | `F3`, `Z` alone |
    | trace | `F4`, `H` alone |
    | graph | `F5`, `G` alone |
    | on | `F12`, `F` alone |

=== "Wabbitemu"

    | Calculator key | Keyboard |
    | --- | --- |
    | enter | `Enter` |
    | sto→ | `X` |
    | clear | `Backspace` |
    | del | `Delete` |
    | math | `Home`, `A` |
    | apps | `Page Up`, `B` |
    | prgm | `Page Down`, `C` |
    | vars | `Insert` |
    | stat | `End` |
    | mode | `Escape` |
    | X,T,θ,n | `=` |
    | (−) | `-`, `/` |
    | + | `keypad +` |
    | − | `keypad -`, `W` |
    | × | `keypad *`, `R` |
    | ÷ | `keypad /`, `M` |
    | ^ | `H` |
    | x² | `I` |
    | x⁻¹ | `D` |
    | ln | `S` |
    | log | `N` |
    | sin | `E` |
    | cos | `F` |
    | tan | `G` |
    | down arrow | `Down` |
    | left arrow | `Left` |
    | right arrow | `Right` |
    | up arrow | `Up` |
    | 0 | `0`, `Space` |
    | 1 | `1`, `Y` |
    | 2 | `2`, `Z` |
    | 3 | `3` |
    | 4 | `4`, `T` |
    | 5 | `5`, `U` |
    | 6 | `6`, `V` |
    | 7 | `7`, `O` |
    | 8 | `8`, `P` |
    | 9 | `9`, `Q` |
    | . | `.`, `keypad .` |
    | , | `,`, `J` |
    | ( | `[`, `K` |
    | ) | `]`, `L` |
    | y= | `F1` |
    | window | `F2` |
    | zoom | `F3` |
    | trace | `F4` |
    | graph | `F5` |
    | on | `F12` |

With the Wabbitemu layout, holding Shift holds 2nd and holding Ctrl holds alpha on the calculator. Shifted digits and symbols are read as the key under them, so Shift+1 is 2nd and 1.

!!! note
    A key that the layout gives to the calculator is never a shortcut. With the TilEm layout, F6 to F11 press math to mode, so turbo, pause, faster, screenshot, reset and full screen are only on the toolbar. The calculator shortcuts work on the keys the layout leaves free. Alt+S and Alt+L are checked before the layout, so they always reach [Projects](projects.md).

## Speed

The emulator runs at a target speed that you choose. 100% is the speed of a real calculator.

| Control | What it does |
| --- | --- |
| **-** and **+** in the toolbar | Step the target down or up through 25, 50, 75, 100, 150, 200, 300, 500 and 1000% |
| ++f8++ | One step faster |
| **Turbo** or ++f6++ | Run at a target of 2000% until you turn it off |
| **Run** / **Pause** or ++f7++ | Pause and resume |
| **Reset** or ++f10++ | Reset the calculator |

The target speed is saved and also appears in [Settings](settings.md) under **Emulation speed**. File transfers always run at 2000% while they last. The status bar shows the speed reached, for example `100% of 100%`, or `1840% turbo`.

## Screenshots

Press ++f9++ or click **Screenshot**. CEbox saves the screen at its native 320 by 240 pixels as `cebox-<time>.png`, where `<time>` is seconds since 1970. The folder is `$XDG_PICTURES_DIR` when that variable is set, otherwise `~/Pictures`. CEbox creates it when needed.

## Clipboard

Every screenshot and finished recording is also copied to the clipboard: PNG and GIF as images, MP4 as a file. CEbox uses `wl-copy` on Wayland and `xclip` on X11. When neither is installed the file is still saved and the status bar says why it was not copied.

## The calculator is saved for you

When you close the window, CEbox saves the calculator as it is, with its programs, variables and screen. The next start without a file argument restores it. This is the autosave of the active [project](projects.md).

| You want to | Do this |
| --- | --- |
| Skip the saved calculator once | Start with `cebox-gui --fresh` |
| Erase it and boot the ROM again | **Open**, then **Start fresh from ROM...**, and confirm. Save a state first if you want to keep it |
| Save it now, without closing | **Save now** in Settings, under **Session** |
| Neither save on close nor restore | Turn off **Restore the last session on start** in Settings |
| Keep a copy you can go back to | Alt+S saves a slot in the [project](projects.md). **Save state** writes a `.cebox` file anywhere |

A file given on the command line always wins over the saved calculator.
