use gpui::{Context, Div, SharedString, div, prelude::*, px, rgb};

use crate::{
    debugger::{DebuggerView, Target, edit::editable, snapshot::Snapshot},
    theme::{
        COLOR_ACCENT, COLOR_ACCENT_SOFT, COLOR_BAD, COLOR_BUTTON, COLOR_FAINT, COLOR_GOOD,
        COLOR_MUTED, COLOR_TEXT, COLOR_WARN, ghost_button, heading, row,
    },
};

const REGISTER_WIDTH: f32 = 150.0;
const NAME_WIDTH: f32 = 34.0;
const FLAG_NAMES: [(&str, u8); 8] = [
    ("S", 7),
    ("Z", 6),
    ("5", 5),
    ("H", 4),
    ("3", 3),
    ("P/V", 2),
    ("N", 1),
    ("C", 0),
];
const ADDRESS_MASK: i64 = 0xFF_FFFF;
const LINE_ADDRESS_MASK: u32 = 0xFF_FFF0;
const CALL_STACK_SHOWN: usize = 10;

impl DebuggerView {
    pub(super) fn registers_panel(
        &self,
        snapshot: &Snapshot,
        cx: &mut Context<DebuggerView>,
    ) -> Div {
        let paused = !snapshot.running;
        let mut grid = div().flex().flex_row().flex_wrap().gap_y(px(2.0));
        for (index, register) in snapshot.registers.iter().enumerate() {
            let changed = paused && self.changes.register_changed(index);
            grid = grid.child(
                row()
                    .w(px(REGISTER_WIDTH))
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex_none()
                            .w(px(NAME_WIDTH))
                            .text_color(rgb(COLOR_MUTED))
                            .child(register.name),
                    )
                    .child(
                        editable(
                            self,
                            format!("register-{}", register.name),
                            Target::Register(register.name),
                            format!("{:0width$X}", register.value, width = register.digits),
                            cx,
                        )
                        .when(changed, |field| {
                            field.text_color(rgb(COLOR_WARN)).bg(rgb(COLOR_ACCENT_SOFT))
                        }),
                    ),
            );
        }
        let mut flags = row().gap(px(3.0));
        for (name, bit) in FLAG_NAMES {
            let set = snapshot.flags & (1 << bit) != 0;
            flags = flags.child(
                div()
                    .id(SharedString::from(format!("flag-{name}")))
                    .px(px(5.0))
                    .rounded(px(2.0))
                    .cursor_pointer()
                    .bg(rgb(if set { COLOR_GOOD } else { COLOR_BUTTON }))
                    .text_color(rgb(if set { 0x0D0F12 } else { COLOR_FAINT }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.act(|machine| machine.calc.cpu.f ^= 1 << bit);
                        cx.notify();
                    }))
                    .child(name),
            );
        }
        let mut modes = row().gap(px(10.0)).flex_wrap();
        for (name, value) in &snapshot.modes {
            modes = modes.child(
                row()
                    .gap(px(3.0))
                    .child(div().text_color(rgb(COLOR_MUTED)).child(*name))
                    .child(value.clone()),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(grid)
            .child(heading("Flags"))
            .child(flags)
            .child(heading("Modes"))
            .child(modes)
    }

    pub(super) fn watch_panel(&self, snapshot: &Snapshot, cx: &mut Context<DebuggerView>) -> Div {
        let mut list = div().flex().flex_col().gap(px(2.0));
        for (index, (text, value)) in self.watches.iter().zip(&snapshot.watches).enumerate() {
            let shown = match value {
                Ok(value) => format!("{} ${:X}", value, value & ADDRESS_MASK),
                Err(error) => error.clone(),
            };
            list = list.child(
                row()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_color(rgb(COLOR_MUTED))
                            .child(text.clone()),
                    )
                    .child(
                        div()
                            .text_color(rgb(if value.is_ok() { COLOR_TEXT } else { COLOR_BAD }))
                            .child(shown),
                    )
                    .child(
                        ghost_button(SharedString::from(format!("unwatch-{index}")), "\u{2715}")
                            .h(px(18.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if index < this.watches.len() {
                                    this.watches.remove(index);
                                }
                                cx.notify();
                            })),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(list)
            .child(editable(
                self,
                "watch-new",
                Target::NewWatch,
                "+ add an expression, for example l[sp] or [ix+3]",
                cx,
            ))
    }

    pub(super) fn call_stack_panel(
        &self,
        snapshot: &Snapshot,
        cx: &mut Context<DebuggerView>,
    ) -> Div {
        let mut list = div().flex().flex_col();
        if snapshot.frames.is_empty() {
            list = list.child(div().text_color(rgb(COLOR_FAINT)).child("No active calls"));
        }
        for (index, frame) in snapshot
            .frames
            .iter()
            .rev()
            .take(CALL_STACK_SHOWN)
            .enumerate()
        {
            let target = frame.target;
            let name = self
                .symbols()
                .name(target)
                .map_or_else(|| format!("${target:06X}"), str::to_string);
            list = list.child(
                row()
                    .id(SharedString::from(format!("frame-{index}")))
                    .gap(px(6.0))
                    .cursor_pointer()
                    .rounded(px(2.0))
                    .hover(|style| style.bg(rgb(COLOR_BUTTON)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate(target);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w(px(70.0))
                            .text_color(rgb(COLOR_MUTED))
                            .child(format!("{:?}", frame.kind)),
                    )
                    .child(div().flex_1().text_color(rgb(COLOR_ACCENT)).child(name))
                    .child(
                        div()
                            .text_color(rgb(COLOR_FAINT))
                            .child(format!("\u{2190} {:06X}", frame.return_address)),
                    ),
            );
        }
        list
    }

    pub(super) fn stack_panel(&self, snapshot: &Snapshot, cx: &mut Context<DebuggerView>) -> Div {
        let mut list = div().flex().flex_col();
        for (index, (address, value)) in snapshot.stack.iter().enumerate() {
            let address = *address;
            let value = *value;
            let symbol = self.symbols().name(value).map(str::to_string);
            list = list.child(
                row()
                    .id(SharedString::from(format!("stack-{index}")))
                    .gap(px(8.0))
                    .cursor_pointer()
                    .rounded(px(2.0))
                    .hover(|style| style.bg(rgb(COLOR_BUTTON)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.memory_address = address & LINE_ADDRESS_MASK;
                        this.reveal = Some(crate::layout::Panel::Memory);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w(px(56.0))
                            .text_color(rgb(if address == snapshot.stack_pointer {
                                COLOR_GOOD
                            } else {
                                COLOR_MUTED
                            }))
                            .child(format!("{address:06X}")),
                    )
                    .child(format!("{value:06X}"))
                    .children(symbol.map(|name| div().text_color(rgb(COLOR_ACCENT)).child(name))),
            );
        }
        list
    }
}
