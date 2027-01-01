# Debugger

The debugger is a set of tabs in the same window as the calculator. Click **Debug** in the toolbar, or start with `cebox-gui --debugger`, to open all of them in the Debug layout. You can also open any single panel from the **View** menu and dock it wherever you like.

Everything here works on compiled programs (C, ICE, assembly) and on TI-OS itself. TI-BASIC programs have their own panel and step key.

## Keys

The debugger keys apply while a debugger tab is the tab you clicked last. They follow VS Code.

| Key | Action |
| --- | --- |
| ++f5++ | Continue or pause |
| ++f10++ | Step over |
| ++f11++ | Step into |
| ++shift+f11++ | Step out |
| ++f4++ | Run to the selected line in the disassembly (one instruction when nothing is selected) |
| ++f9++ | Toggle a breakpoint on the selected line, or on the program counter when nothing is selected |
| ++f7++ | Run to the next TI-BASIC line |
| ++g++ | Go to an address in the disassembly |
| ++alt+left++ | Go back to where you were before following a jump |
| ++escape++ | Follow the program counter again |

The toolbar has **Step over**, **Step into** and **Step out** buttons too. Step over, step out, run to cursor and the TI-BASIC step stop after 1.44 billion cycles (30 seconds at 48 MHz) if they have not reached their target.

Fields that you can edit (registers, memory bytes, breakpoint conditions, the Go to boxes) open when you click them. Type, then press ++enter++ to apply or ++escape++ to cancel.

After every stop the status bar shows why the emulator stopped, for example `Breakpoint 2 at $D1A881` or `Watchpoint 1: Write $05 at $D40000`, and how many cycles and instructions the last step took.

## Symbols

CEbox labels addresses with the names from the CE toolchain's `ti84pceg.inc`. It reads the first of these files that exists when the app starts:

1. The file named by the `CEBOX_SYMBOLS` environment variable
2. `~/CEdev/include/ti84pceg.inc`
3. `~/CEdev/meta/libify/ti84pceg.inc`
4. `~/CEdev/meta/ti84pceg.inc`

With symbols loaded, the disassembly shows labels, and every field that takes an address also takes a symbol name.

## Expressions

Breakpoint conditions, logpoint messages, watches and the Go to fields all use one expression language: registers (`hl`, `a`, `sp`), flags (`f.z`), memory reads (`[hl]` for a byte, `w[ix+3]` for 16 bits, `l[sp]` for 24 bits), symbols, numbers such as `$D00000` and C operators. In a breakpoint, `hits` is the hit count and `value` and `address` describe the byte a watchpoint saw. See [Expressions](../reference/expressions.md) for the full syntax.

## Panels

### Disassembly

The code around the program counter, or around an address you navigate to.

| Action | How |
| --- | --- |
| Select a line | Click it. ++f4++ and ++f9++ act on the selected line |
| Toggle a breakpoint | Click the gutter left of the address, or press ++f9++ |
| Follow a jump or call | Click its target operand |
| Scroll | Mouse wheel |
| Go to an address | Click the **Go to** box or press ++g++, type an address, symbol or expression, ++enter++ |
| Return | **Back** or ++alt+left++ |
| Follow the program counter | **Follow PC** or ++escape++. It reads **Following PC** while it does |
| Count cycles | **Mark** sets a mark. The header shows the cycles spent since the mark |

Jumps, calls, returns and halts are colored differently. The line at the program counter is highlighted.

### Registers

All CPU registers, including the alternate set. Values that changed since the last stop are highlighted. Click a value to edit it. Click a flag to toggle it. **Modes** shows ADL, MADL, IEF1, IEF2, the interrupt mode (IM) and whether the CPU is halted.

### Watch

A list of expressions evaluated live, such as `l[sp]` or `[ix+3]`. Click **+ add an expression** to add one, and the cross to remove it.

### Call stack

The active calls, with the kind of each frame, its target and the return address. Click a frame to show its target in the disassembly.

### Stack

The top 16 entries of the stack with their addresses, values and symbol names. Click an entry to show its slot in the Memory panel.

### Memory

A hex and text view of 16 rows of 16 bytes.

| Action | How |
| --- | --- |
| Go to an address | The **Go to** box takes an address, symbol or expression |
| Jump to a common place | **PC**, **SP**, **HL**, **DE**, **BC**, **IX**, **IY**, **RAM** (`$D00000`) or **VRAM** (`$D40000`) |
| Scroll | The arrow buttons or the mouse wheel |
| Change a byte | Click it, type the new value, ++enter++ |

Bytes that changed since the last stop are highlighted, and zero bytes are dimmed.

### Breakpoints

Add breakpoints here, or from the disassembly. Pick a kind, then type an address, symbol or expression in the box and press ++enter++:

| Kind | Stops when |
| --- | --- |
| Execute | The CPU runs the instruction at the address |
| Read | The address is read |
| Write | The address is written |
| Read/write | The address is read or written |
| Port | The I/O port is read or written |

Each breakpoint row has a checkbox to enable or disable it, its address (click to show it in the disassembly), its symbol and a cross to remove it. Below that are three fields:

| Field | Default | Set it to |
| --- | --- | --- |
| **when** | `always` | A condition such as `a == 5 && [hl] != 0`. The breakpoint only stops when it holds |
| **hits** | `every hit` | A number N. The breakpoint stops from the Nth hit on |
| **then** | `stop` | A message such as `hl={hl:x}`. The breakpoint becomes a logpoint: it records the message in the Console and keeps running |

Execute breakpoints with a message show as `LOG`. The list also shows port watches (`PORT`) and TI-BASIC breakpoints (`BASIC`).

**Break on reset** and **Break on NMI** stop the emulator when the calculator resets or takes a non-maskable interrupt.

### History

The last 256 instructions the CPU ran, newest first, with their cycle counts. Click one to show it in the disassembly.

### Profiler

Click **Start profiling** to count the cycles spent in every 16-byte block of code. The list shows the hottest blocks first with their share of the total and their symbol. Click a block to show it in the disassembly.

### Console

Two lists side by side:

- **dbg_printf output**: what programs print with the CE toolchain's `dbg_printf`.
- **Logpoints, newest first**: the messages of every logpoint, with the breakpoint number, the program counter and the cycle count. When the log fills up, the oldest entries are dropped and the panel says how many.

Each list has a **Clear** button.

### Hardware

Peripheral registers.

| Section | Contents |
| --- | --- |
| Timers | Counter, reload, match 1 and match 2 of timers 1 to 3, and the timer control register. Click a value to edit it |
| LCD controller | Timing 0 to 3, upbase, lpbase and control. Click a value to edit it |
| Other | CPU clock, interrupt status and enabled masks, keypad control and status, backlight, flash wait states and mapping, memory protection, watchdog |

### TI-OS

The calculator's OS state: the OP1 to OPn registers in hex with their values, the floating point stack and the operator stack (newest first, up to 10 entries each), and the first 40 variables with their type, address and a summary. Archived variables are shown in a different color.

### TI-BASIC

The source of the TI-BASIC program that is running, with the current line highlighted. Start a program, pause, then:

| Action | How |
| --- | --- |
| Run to the next line | **Step line F7** or ++f7++ |
| Toggle a breakpoint on a line | Click its line number. A dot marks it |
| Switch between the stored and a reformatted listing | **Reformat** |

When a TI-BASIC breakpoint is hit, the status bar shows `TI-BASIC breakpoint at line N`. When no TI-BASIC program is running, the panel says so.

### Visualizer

Shows any part of memory as an image, the way the LCD controller would draw it. Use it to look at sprites, buffers or the second half of VRAM.

| Control | Meaning |
| --- | --- |
| **Address** | Where the image starts. Default: `$D40000` (VRAM) |
| **Width**, **Height** | Size in pixels, up to 1024 each. Default: 320 by 240 |
| Mode | `1 bpp`, `2 bpp`, `4 bpp`, `8 bpp` (paletted, using the LCD palette), `565`, `555`, `444` or `888` |
| **Scale** | 1 to 4 |
| **Use LCD** | Copies the LCD controller's current address and mode |

### Coprocessor

The [ARM coprocessor](../reference/coprocessor.md) of a Python edition. Its state is shown at the top left.

| Control | What it does |
| --- | --- |
| **Step**, **Over**, **Out** | Step the ARM. The eZ80 keeps running beside it |
| **Stop on fault**, **Stop on reset** | Pause when the ARM takes a HardFault or resets itself |
| **Reset chip** | Pulses its reset line |
| **Load firmware** | Puts a `.uf2` or `.bin` file on the chip. Dropping the file on the window does the same |

Below are its disassembly, registers, counters, calls, breakpoints and memory. They work like the panels for the eZ80: click the gutter for a breakpoint, click a register or byte to change it, and scroll with the mouse wheel. Bytes without memory behind them show as `--`.

## The same features without the window

Every debugger feature is also available headless: from Lua tests and scripts (`calc:breakpoint`, `calc:step`, `calc:evaluate`), and as tools over [JSON lines and MCP](../agents.md).
