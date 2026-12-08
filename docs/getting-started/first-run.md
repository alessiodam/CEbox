# First run

This page boots your ROM twice: once in the desktop app and once headless.

## In the desktop app

Start `cebox-gui` with the ROM:

```sh
cebox-gui path/to/ce.rom
```

CEbox creates a fresh SRAM noise seed from the OS CSPRNG by default. The Settings panel shows the selected seed. To repeat a run, pass that seed when opening the ROM:

```sh
cebox-gui --sram-seed=<248 hex digits> path/to/ce.rom
```

Without an argument, CEbox opens the ROM you used last. On the very first start it has none, so it shows a file picker. Cancel the picker and the app quits.

The window opens in the **Play** layout: the calculator in the middle, and the Files, Variables, Projects, Keys, Scripts, USB and Settings tabs on the right. The calculator boots by itself and reaches the home screen after a few seconds.

Click the keys on the keypad, or type on your keyboard. With the default CEmu layout, digits and operators type themselves, Enter is enter, Escape is clear and F12 is on. See [Calculator](../desktop/calculator.md) for the full mapping.

### Send a program

Drag a `.8xp` file (or any `.8x*` file) onto the window. CEbox opens the **Files** tab, adds the file to the transfer list and sends it. Transfers run in turbo, so they finish quickly. Then press the prgm key on the calculator, or open the **Variables** tab, select the program and press **Run**.

### Take a screenshot

Press ++f9++ or click **Screenshot** in the toolbar. The PNG goes to `~/Pictures` as `cebox-<time>.png` and is copied to the clipboard when `wl-copy` or `xclip` is installed.

### Close and come back

Close the window. CEbox saves the calculator and restores it, programs and all, the next time you start `cebox-gui` without a file argument. Run `cebox-gui --fresh` to skip the saved calculator once. See [Projects](../desktop/projects.md).

## Headless

`cebox boot` runs the ROM without a window. It boots for 10 emulated seconds, presses the keys you list, runs one more second, prints a summary and the variables on the calculator, and saves the screen if you ask:

```sh
cebox boot --rom path/to/ce.rom --keys 2,add,2,enter --screenshot out.png
```

| Option | Meaning |
| --- | --- |
| `--rom ROM` | The ROM to boot. Required |
| `--seconds N` | Emulated seconds to run before pressing keys. Default: 10 |
| `--keys a,b,c` | Key names to press in order, separated by commas. See [Keys](../reference/keys.md) |
| `--screenshot FILE` | Save the final screen as a PNG |

See [cebox boot](../cli/boot.md) for the details.

### Send a program headless

`cebox boot` does not send files. Use a short Lua script with `cebox script` instead:

```lua title="hello.lua"
local calc = cebox.open{}
calc:send("HELLO.8xp")
calc:launch("HELLO")
calc:run{until_stable = true}
calc:screenshot("hello.png")
for _, line in ipairs(calc:screen_text()) do print(line) end
```

```sh
cebox script hello.lua --rom path/to/ce.rom
```

`cebox.open{}` boots the ROM from `--rom`, `CEBOX_ROM` or `cebox.toml`. The script prints the screen as text and saves `hello.png`.

## Next steps

- [Desktop app](../desktop/index.md): the window, tabs and layouts.
- [Testing](../testing.md): turn the script above into a test that runs in CI.
- [AI agents](../agents.md): let an MCP client drive the calculator.
- [Debugger](../desktop/debugger.md): step through your program.
