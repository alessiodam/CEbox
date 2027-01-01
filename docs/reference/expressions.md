# Debugger expressions

CEbox has one small expression language for everything that looks at the machine:

- breakpoint and watchpoint conditions (`condition`)
- logpoint messages (`log`), inside `{...}`
- the `evaluate`, `run_until` and `trace` tools, and the `address`, `end` and `to` arguments of the protocol tools
- `calc:evaluate(...)`, `calc:run{stop_when = ...}` and the `condition` and `log` options of `calc:breakpoint{...}` in Lua
- watch expressions and breakpoint conditions in the desktop debugger (see [Debugger](../desktop/debugger.md))

An expression evaluates to a signed 64 bit integer. Comparisons and logical operators give `1` for true and `0` for false. A condition holds when its value is not `0`.

## Numbers

| Form | Example | Value |
| --- | --- | --- |
| Decimal | `123` | 123 |
| Hex with `$` | `$D00000` | 0xD00000 |
| Hex with `0x` | `0xD00000` | 0xD00000 |
| Binary with `%` | `%1010` | 10 |

Hex digits may be upper or lower case. Negative literals are written with the minus operator, for example `-1`.

## Registers

Register names are case insensitive.

| Name | Value |
| --- | --- |
| `a f b c d e h l` | 8 bit registers |
| `i` | the I register |
| `r` | the R register |
| `af bc de hl` | register pairs (`bc`, `de`, `hl` are 24 bit) |
| `ix iy` | index registers, 24 bit |
| `ixh ixl iyh iyl` | high and low bytes of the index registers |
| `sp` | the active stack pointer: `spl` in ADL mode, `sps` otherwise |
| `spl` | the 24 bit stack pointer |
| `sps` | the 16 bit stack pointer |
| `pc` | program counter |
| `mb` | MBASE |
| `af' bc' de' hl'` | the alternate register set |

## Flags

Each flag reads as `0` or `1`.

| Name | Flag |
| --- | --- |
| `f.s` | sign |
| `f.z` | zero |
| `f.h` | half carry |
| `f.pv` | parity or overflow |
| `f.n` | subtract |
| `f.c` | carry |

## Memory

Square brackets read memory at the address inside them. The address can be any expression and is masked to 24 bits. Multi-byte reads are little endian.

| Form | Reads |
| --- | --- |
| `[address]` | 1 byte |
| `w[address]` | 2 bytes (16 bit word) |
| `l[address]` | 3 bytes (24 bit long) |

Examples: `[hl]` is the byte HL points at, `w[ix+3]` is a 16 bit word, `l[sp]` is the return address on top of an ADL stack, `[$D00000] == 1` compares a byte.

Reads do not disturb the machine: they do not count cycles or trigger watchpoints. They see flash and RAM; addresses from $E00000 up (memory-mapped ports) read as `0`.

## Machine values

| Name | Value |
| --- | --- |
| `cycles` | CPU cycles since power on |
| `instructions` | instructions executed since power on |
| `frames` | 60 Hz frames since power on |
| `adl` | `1` in ADL mode, `0` in Z80 mode |
| `halted` | `1` while the CPU is halted |

## ARM coprocessor

On the [Python editions](coprocessor.md), in any expression. On other calculators they are `0`.

| Form | Value |
| --- | --- |
| `arm_r0` to `arm_r12`, `arm_sp`, `arm_lr`, `arm_pc` | 32 bit registers |
| `arm_psr` | the program status register with the flags |
| `arm_cycles` | cycles the ARM has run |
| `arm[address]`, `armw[address]`, `arml[address]` | 1, 2 or 4 bytes of its memory, at a 32 bit address |

## Values that only mean something in a breakpoint

| Name | Value |
| --- | --- |
| `hits` | this hit of the breakpoint, counting from 1 |
| `value` | the byte read or written, for a watchpoint (up to 32 bits on the ARM) |
| `address` | the address read or written, for a watchpoint |

Outside a breakpoint (in `evaluate`, `run_until` or `stop_when`) they are `0`.

## Symbols

Names loaded with `load_symbols` (tool) or `calc:load_symbols(path)` (Lua) can be used as numbers, for example `userMem + 5`. Symbol names are case sensitive. A register, flag or machine value with the same name wins over a symbol.

The include file is read line by line, with `;` starting a comment. These forms are understood:

| Form | Example |
| --- | --- |
| `name equ value` or `name .equ value` | `userMem equ $D1A881` |
| `name := value` | `userMem := 0D1A881h` |
| `name = value` | `userMem = 0xD1A881` |
| `#define name value` | `#define userMem $D1A881` |

Values are decimal, `$hex`, `0xhex` or `hexh` (the `h` form must start with a digit, as in `0D1A881h`). A leading `?` and a trailing `:` on the name are dropped. `ti84pceg.inc` from the CE toolchain loads this way.

## Operators

Operators follow C precedence. From the tightest to the loosest:

1. Unary: `-x` (negate), `!x` (logical not, `1` if `x` is `0`), `~x` (bitwise not)
2. `*` multiply, `/` divide, `%` remainder
3. `+` add, `-` subtract
4. `<<` shift left, `>>` shift right
5. `<`, `<=`, `>`, `>=` comparisons
6. `==` equal, `!=` not equal
7. `&` bitwise and
8. `^` bitwise xor
9. `|` bitwise or
10. `&&` logical and
11. `||` logical or

Parentheses group as usual. Arithmetic wraps on overflow. Division or remainder by zero gives `0` instead of an error. Shift counts are clamped to 0 to 63.

Examples:

```text
a == 5 && [hl] != 0
f.z && !f.c
sp < $D1A000
[flags+9] & 4
l[sp] == userMem
hits % 100 == 0
value > $7F
```

## Log messages

A logpoint message is plain text with expressions in braces. `{expression}` inserts the value in decimal, `{expression:x}` in upper case hex without a prefix.

```text
hl={hl:x} a={a} hit {hits}
```

With `a` = 42 and `hl` = $D01234 on the third hit this records `hl=D01234 a=42 hit 3`. Put a `$` before the brace if you want one in the output: `hl=${hl:x}` gives `hl=$D01234`.

A message holds at most 32 parts (text runs and expressions together). Each breakpoint's messages go into a log that keeps the newest 10,000 entries; older ones are dropped and counted.

## Limits and errors

- An expression is at most 512 characters, 256 terms and 32 levels of nesting.
- Mistakes come back with the column, counting from 1, for example `unknown name "foo" at column 6` or `expected ']' at column 4`.
- A log message with an unclosed brace reports `'{' is never closed`.
