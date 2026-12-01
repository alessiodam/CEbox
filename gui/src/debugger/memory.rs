use gpui::{Context, Div, ScrollEvent, SharedString, div, prelude::*, px, rgb};

use crate::{
    debugger::{
        DebuggerView, Target,
        edit::editable,
        snapshot::{MEMORY_COLUMNS, MEMORY_ROWS, Snapshot},
    },
    theme::{COLOR_FAINT, COLOR_MUTED, COLOR_WARN, ghost_button, row, small_button},
};

const LINE_ADDRESS_MASK: u32 = 0xFF_FFF0;
const ADDRESS_MASK: u32 = 0xFF_FFFF;
const WHEEL_LINE: f32 = 20.0;
const PRINTABLE: std::ops::Range<u8> = 0x20..0x7F;
const JUMPS: [(&str, &str); 9] = [
    ("PC", "pc"),
    ("SP", "sp + (adl == 0) * (mb << 16)"),
    ("HL", "hl"),
    ("DE", "de"),
    ("BC", "bc"),
    ("IX", "ix"),
    ("IY", "iy"),
    ("RAM", "$D00000"),
    ("VRAM", "$D40000"),
];

impl DebuggerView {
    fn jump_memory(&mut self, expression: &str) {
        let Ok(parsed) = cebox_core::debug::Expression::parse(expression, self.symbols()) else {
            return;
        };
        if let Some(value) = self
            .emulator()
            .with(|machine| machine.calc.evaluate(&parsed))
        {
            self.memory_address = (value as u32) & LINE_ADDRESS_MASK;
        }
    }

    fn scroll_memory(&mut self, rows: i32) {
        let bytes = rows.unsigned_abs() * MEMORY_COLUMNS as u32;
        self.memory_address = if rows > 0 {
            self.memory_address.wrapping_sub(bytes)
        } else {
            self.memory_address.wrapping_add(bytes)
        } & LINE_ADDRESS_MASK
            & ADDRESS_MASK;
    }

    pub fn memory_panel(&self, snapshot: &Snapshot, cx: &mut Context<DebuggerView>) -> Div {
        let paused = !snapshot.running;
        let mut header = row()
            .gap(px(4.0))
            .child(div().text_color(rgb(COLOR_MUTED)).child("Go to"))
            .child(editable(
                self,
                "memory-goto",
                Target::MemoryGoto,
                format!("{:06X}", self.memory_address),
                cx,
            ));
        for (label, expression) in JUMPS {
            header = header.child(
                small_button(SharedString::from(format!("jump-{label}")), label).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.jump_memory(expression);
                        cx.notify();
                    }),
                ),
            );
        }
        let page = (MEMORY_ROWS) as i32;
        header = header
            .child(div().flex_1())
            .child(ghost_button("memory-up", "\u{25b2}").on_click(cx.listener(
                move |this, _, _, cx| {
                    this.scroll_memory(page);
                    cx.notify();
                },
            )))
            .child(
                ghost_button("memory-down", "\u{25bc}").on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.scroll_memory(-page);
                        cx.notify();
                    },
                )),
            );
        let mut rows = div().flex().flex_col();
        for (row_index, chunk) in snapshot.dock.memory.chunks(MEMORY_COLUMNS).enumerate() {
            let base = self
                .memory_address
                .wrapping_add((row_index * MEMORY_COLUMNS) as u32)
                & ADDRESS_MASK;
            let mut line = row().gap(px(2.0)).child(
                div()
                    .flex_none()
                    .w(px(60.0))
                    .text_color(rgb(COLOR_MUTED))
                    .child(format!("{base:06X}")),
            );
            for (column, byte) in chunk.iter().enumerate() {
                let offset = row_index * MEMORY_COLUMNS + column;
                let address = base.wrapping_add(column as u32) & ADDRESS_MASK;
                let changed = paused && self.changes.byte_changed(offset);
                line = line
                    .when(column == MEMORY_COLUMNS / 2, |line| {
                        line.child(div().flex_none().w(px(6.0)))
                    })
                    .child(
                        editable(
                            self,
                            format!("byte-{address:06X}"),
                            Target::MemoryByte(address),
                            format!("{byte:02X}"),
                            cx,
                        )
                        .when(changed, |field| field.text_color(rgb(COLOR_WARN)))
                        .when(*byte == 0 && !changed, |field| {
                            field.text_color(rgb(COLOR_FAINT))
                        }),
                    );
            }
            let text: String = chunk
                .iter()
                .map(|byte| {
                    if PRINTABLE.contains(byte) {
                        char::from(*byte)
                    } else {
                        '\u{b7}'
                    }
                })
                .collect();
            rows =
                rows.child(line.child(div().pl(px(10.0)).text_color(rgb(COLOR_MUTED)).child(text)));
        }
        div().flex().flex_col().gap(px(6.0)).child(header).child(
            div()
                .id("memory-rows")
                .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                    let delta = event.delta.pixel_delta(px(WHEEL_LINE)).y;
                    let rows = this.scroll_lines(f32::from(delta) / WHEEL_LINE);
                    if rows != 0 {
                        this.scroll_memory(rows);
                        cx.notify();
                    }
                }))
                .child(rows),
        )
    }
}
