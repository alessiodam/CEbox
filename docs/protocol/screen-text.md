# Reading the screen as text

CEbox can read the calculator's screen as lines of text. This is cheaper than a screenshot, exact for the OS fonts, and easy to compare in a test or an agent's context window.

| Where | How |
| --- | --- |
| JSON lines and MCP | [`screen_text`](tools.md#screen_text), [`wait_for_text`](tools.md#wait_for_text), and [`screenshot`](tools.md#screenshot) with `text: true` |
| Lua | [`calc:screen_text()`](../testing/api.md#calcscreen_text) |

```text
> {"id": 2, "command": "screen_text"}
< {"id": 2, "ok": true, "result": {"lines": ["NORMAL FLOAT AUTO REAL RADIAN MP", "RAM Cleared"]}}
```

## How it works

1. **The OS draws its own fonts.** The first time a ROM is read, CEbox takes a scratch copy of the calculator and calls the OS routine that draws characters, once for every character of the large font and once for every character of the small font. The pixels it draws become the templates. The glyphs therefore always match the OS version in use. Fonts are cached per OS (up to 8 different OS images per process), so later reads are fast.
2. **The frame the program drew is read.** Text is matched against the frame the program drew in LCD memory.
3. **Glyphs are matched exactly.** A template matches where the glyph's ink pixels all share one color and the pixels around them share another. Text is found in any color on any background, including inverted menu selections.
4. **Hits become lines.** Characters on the same pixel row in the same font form one line. A line made only of thin characters (`.`, `,`, `'`, `` ` ``, `|`, `_`) is dropped, because those match stray pixels too easily.
5. **Gaps become spaces.** The gap between two characters is turned into spaces. This is exact for the fixed width large font and approximate for the small font, where two spaces usually separate menu options.

If the flash holds no TI-OS, or the fonts cannot be read, the result is an empty list.

## What you get

- One line per text row and font, top to bottom. On a row with both fonts, the large font comes first. The status bar is its own small font line.
- Leading and trailing spaces are dropped. `positions: true` on `screen_text` gives each line's pixel position (`x`, `y`) and its font (`large` or `small`) instead.
- TI symbols map to Unicode: `→` (store), `⁻` (negation), `θ`, `≤`, `≠`, `≥`, `▶`, `ᴇ`, `√`, `²`, `⁻¹`, arrows and so on. Cursor glyphs are left out.
- `wait_for_text` looks for text inside one line. A search never spans two lines.

## What is covered

The home screen, program output from `Disp`, `Output(` and `Text(`, error screens, menus, the mode screen and the status bar.

## What is not read

- MathPrint layouts. Fractions and raised exponents come out as separate lines.
- Graphs and icons.
- Text drawn by programs with their own fonts: C and assembly programs that do not call the OS font routines, and custom fonts.

Use a screenshot for those. In tests, `expect_screen(calc):to_match("ref.png")` compares the whole screen with a reference image; see [Test API](../testing/api.md#expect_screento_match).

## Blinking cursors

A blinking cursor or selection replaces what is under it every other half second. A single `screen_text` call can land on either phase. `wait_for_text` runs frame by frame and handles this. `press` and `run` with `until_stable` treat a screen that only toggles between two images as settled.

## Tips

- Read text with `screen_text` after `press`: `press` already waits for the screen to settle.
- Use `wait_for_text` when something takes a while, such as a program that computes. It returns `found`, how many frames it ran and the lines.
- Searches are case sensitive. Look for a distinctive part of a line, such as `"Done"` or `"ERR:"`.
