# Key names

Every place that takes a calculator key uses the same 50 names:

- `cebox boot --keys` (comma separated, for example `--keys 2,add,2,enter`)
- the `press` and `key` tools in `cebox serve` and `cebox mcp`
- `calc:press(...)` and `calc:key(...)` in Lua tests and scripts
- `cebox.keys` in Lua, and the `keys` tool, which list them

Names are case insensitive: `ENTER`, `Enter` and `enter` are the same key. There are no other spellings. A name that is not in the table below is refused with an error such as `foo is not a key, call "keys" for the names`.

## Every key

The table follows the keypad from top to bottom. The label is what is printed on the key.

| Name | Label on the key |
| --- | --- |
| `yequ` | y= |
| `window` | window |
| `zoom` | zoom |
| `trace` | trace |
| `graph` | graph |
| `2nd` | 2nd |
| `mode` | mode |
| `del` | del |
| `up` | up arrow |
| `down` | down arrow |
| `left` | left arrow |
| `right` | right arrow |
| `alpha` | alpha |
| `xton` | X,T,θ,n |
| `stat` | stat |
| `math` | math |
| `apps` | apps |
| `prgm` | prgm |
| `vars` | vars |
| `clear` | clear |
| `recip` | x⁻¹ |
| `sin` | sin |
| `cos` | cos |
| `tan` | tan |
| `power` | ^ |
| `square` | x² |
| `comma` | , |
| `lparen` | ( |
| `rparen` | ) |
| `div` | ÷ |
| `log` | log |
| `7` | 7 |
| `8` | 8 |
| `9` | 9 |
| `mul` | × |
| `ln` | ln |
| `4` | 4 |
| `5` | 5 |
| `6` | 6 |
| `sub` | − |
| `sto` | sto→ |
| `1` | 1 |
| `2` | 2 |
| `3` | 3 |
| `add` | + |
| `on` | on |
| `0` | 0 |
| `dot` | . |
| `neg` | (−) |
| `enter` | enter |

Second functions and letters are reached the way you would on the calculator: press `2nd` or `alpha` first. For example `2nd`, `mode` is quit, and `alpha`, `math` types `A`. Press `2nd`, `alpha` to lock alpha.

## Typing text with `calc:type`

In Lua, `calc:type(text)` turns text into key presses so you do not have to spell out every key. Each character maps to keys like this:

| Character | Keys pressed |
| --- | --- |
| `0` to `9` | the digit key |
| `+` | `add` |
| `-` | `sub` |
| `*` | `mul` |
| `/` | `div` |
| `^` | `power` |
| `(` | `lparen` |
| `)` | `rparen` |
| `.` | `dot` |
| `,` | `comma` |
| newline (`\n`) | `enter` |
| `→` | `sto` |
| `~` | `neg` (the negative sign) |
| `A` | `alpha`, `math` |
| `B` | `alpha`, `apps` |
| `C` | `alpha`, `prgm` |
| `D` | `alpha`, `recip` |
| `E` | `alpha`, `sin` |
| `F` | `alpha`, `cos` |
| `G` | `alpha`, `tan` |
| `H` | `alpha`, `power` |
| `I` | `alpha`, `square` |
| `J` | `alpha`, `comma` |
| `K` | `alpha`, `lparen` |
| `L` | `alpha`, `rparen` |
| `M` | `alpha`, `div` |
| `N` | `alpha`, `log` |
| `O` | `alpha`, `7` |
| `P` | `alpha`, `8` |
| `Q` | `alpha`, `9` |
| `R` | `alpha`, `mul` |
| `S` | `alpha`, `ln` |
| `T` | `alpha`, `4` |
| `U` | `alpha`, `5` |
| `V` | `alpha`, `6` |
| `W` | `alpha`, `sub` |
| `X` | `alpha`, `sto` |
| `Y` | `alpha`, `1` |
| `Z` | `alpha`, `2` |
| `θ` | `alpha`, `3` |
| space | `alpha`, `0` |
| `:` | `alpha`, `dot` |
| `"` | `alpha`, `add` |

Lowercase letters and any other character are refused with an error that lists what can be typed. For example `calc:type("5→A\n")` presses `5`, `sto`, `alpha`, `math`, `enter`.

## How keys are paced

TI-OS scans the keypad from a timer interrupt and debounces it. A key held for less than one scan, or pressed again before the OS saw it released, is lost. CEbox paces keys so that does not happen:

- Before each key it waits until the OS is idle: the CPU is halted in the key loop with the ON interrupt enabled for two frames in a row (at most 600 frames).
- It holds the key for 4 frames, releases it, then waits 4 frames.

The `press` tool takes `hold_frames` and `gap_frames` to change the 4 and 4. `cebox boot --keys` uses a fixed 6 frames held and 6 frames released and does not wait for the OS. For full manual control use `key` (tool) or `calc:key(name, down)` (Lua), which hold or release one key without running the emulator.
