# Scripts and recording

The desktop app can run Lua scripts on the live calculator, record your key presses as a test or a script, and record the screen as a GIF or MP4.

## Scripts

The **Scripts** tab keeps a list of Lua scripts and runs them on the calculator you are looking at.

| Control | What it does |
| --- | --- |
| **+ Add script** | Adds one or more `.lua` files to the list |
| **Example** | Writes `~/.config/cebox/example.lua` (if it does not exist yet) and adds it |
| **Run** on a row | Runs that script |
| The cross on a row | Removes it from the list. The file on disk is not touched |

A script gets the running calculator as the global `calc`, with the same methods as in [`cebox test`](../testing.md): `calc:press`, `calc:type`, `calc:run`, `calc:screen_text`, `calc:send`, breakpoints and the rest. The example:

```lua
-- calc is the running calculator. The emulator pauses while a script runs.
calc:type("2+2\n")
calc:run{until_stable = true}
for _, line in ipairs(calc:screen_text()) do print(line) end
```

While a script runs:

- the emulator is paused and the tab shows "Running NAME, the emulator is paused",
- only one script runs at a time,
- the script has 60 seconds of wall time.

When it ends, the calculator continues from where the script left it, and resumes running if it was running before. Everything the script printed, and its error if it failed, appears under **Output**.

The list is stored in `~/.config/cebox/scripts`. To run a script without the desktop app, use `cebox script`, see [Command line](../cli/index.md).

## Keys

The **Keys** tab shows every key press and release, newest first, with the emulated time and cycle count of each. Resets appear in the list too. **Clear** empties it.

### Record a session

1. Click **Record**. CEbox saves the calculator's state at this moment.
2. Use the calculator: click keys or type.
3. Click **Stop**. The tab shows how many inputs were recorded and for how long.
4. Click **Save as test** or **Save as script** and pick a file name.

A recording holds up to 100,000 inputs. Every input is stored with its exact cycle, so replaying it gives exactly the same result.

### Save as test

For `home.test.lua`, CEbox writes three files next to each other:

| File | Contents |
| --- | --- |
| `home.test.lua` | A test that opens the state, replays your keys and checks the final screen |
| `home.cebox` | The calculator's state when you clicked Record |
| `home.png` | The screen when you clicked Stop |

```lua title="home.test.lua"
test("home", function()
  local calc = cebox.open{state = "home.cebox"}
  calc:run{cycles = 500}
  calc:key("2", true)
  calc:run{cycles = 1500}
  calc:key("2", false)
  calc:run{cycles = 1000}
  expect_screen(calc):to_match("home.png")
end)
```

Run it with `cebox test`. See [Testing](../testing.md).

### Save as script

For `home.lua`, CEbox writes `home.lua` and `home.cebox`. The script replays your keys, saves the final screen as `home-end.png` and prints the screen hash. Run it with `cebox script home.lua`.

## Record the screen

Pick **GIF** or **MP4** next to **Record** in the toolbar, then click **Record**. While recording, the button shows **Stop** with the elapsed time. Click it to stop. CEbox writes the file in the background and shows the path in the status bar when it is done. A new recording cannot start until the last one is written.

| Format | Frame rate | Size | Needs |
| --- | --- | --- | --- |
| GIF | 30 fps | 320 by 240 | Nothing |
| MP4 (H.264) | 60 fps | 640 by 480, sharp pixels | `ffmpeg` with libx264 on your `PATH` |

If `ffmpeg` is missing, the status bar says so and suggests recording a GIF. The format you pick is remembered in your [settings](settings.md).

Recordings are saved as `cebox-recording-<time>.gif` or `.mp4` in `$XDG_PICTURES_DIR`, or `~/Pictures` when that variable is not set.

## Screenshots

Press ++f9++ or click **Screenshot**. CEbox saves a 320 by 240 PNG named `cebox-<time>.png` in the same folder as recordings.

## Clipboard

Screenshots and finished recordings are also copied to the clipboard:

| File | Copied as |
| --- | --- |
| PNG | Image (`image/png`) |
| GIF | Image (`image/gif`) |
| MP4 | File (`text/uri-list`), so you can paste it into a chat or a file manager |

CEbox runs `wl-copy` when `WAYLAND_DISPLAY` is set, otherwise `xclip` when `DISPLAY` is set. Install the one for your session:

=== "Wayland"

    ```sh
    sudo apt-get install wl-clipboard
    ```

=== "X11"

    ```sh
    sudo apt-get install xclip
    ```

If neither works, the file is still saved and the status bar says why it was not copied.
