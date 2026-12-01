use cebox_core::basic::reformat;
use gpui::{Context, Div, SharedString, div, prelude::*, px, rgb};

use crate::{
    debugger::{DebuggerView, Step, snapshot::Snapshot},
    theme::{
        COLOR_ACCENT, COLOR_BAD, COLOR_HIGHLIGHT, COLOR_MUTED, COLOR_TEXT, COLOR_WARN, button, row,
        toggle_button,
    },
};

impl DebuggerView {
    pub(super) fn basic_panel(&self, snapshot: &Snapshot, cx: &mut Context<DebuggerView>) -> Div {
        let header = row()
            .child(
                button("basic-step", "Step line  F7").on_click(cx.listener(|this, _, _, cx| {
                    this.step(Step::BasicLine);
                    cx.notify();
                })),
            )
            .child(
                toggle_button("basic-reformat", "Reformat", self.basic_reformat).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.basic_reformat = !this.basic_reformat;
                        cx.notify();
                    }),
                ),
            );
        let Some(program) = &snapshot.dock.basic else {
            return div().flex().flex_col().gap(px(8.0)).child(header).child(
                div().text_color(rgb(COLOR_MUTED)).child(
                    "No TI-BASIC program is running. Start one, pause, then step line by line.",
                ),
            );
        };
        let lines: Vec<(usize, String)> = if self.basic_reformat {
            reformat(&program.source)
        } else {
            program
                .source
                .lines()
                .map(str::to_string)
                .enumerate()
                .collect()
        };
        let mut listing = div().flex().flex_col();
        for (position, (index, line)) in lines.into_iter().enumerate() {
            let active = index == program.line;
            let marked = program.breakpoints.contains(&index);
            let name = program.name.clone();
            listing = listing.child(
                row()
                    .px(px(4.0))
                    .rounded(px(2.0))
                    .when(active, |line| line.bg(rgb(COLOR_HIGHLIGHT)))
                    .child(
                        div()
                            .id(SharedString::from(format!("basic-line-{position}")))
                            .w(px(40.0))
                            .cursor_pointer()
                            .text_color(rgb(if marked { COLOR_BAD } else { COLOR_MUTED }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.act(|machine| {
                                    machine
                                        .calc
                                        .debug
                                        .set_basic_breakpoint(&name, index, !marked)
                                });
                                cx.notify();
                            }))
                            .child(format!(
                                "{}{:>3}",
                                if marked { "\u{25cf}" } else { " " },
                                index + 1
                            )),
                    )
                    .child(
                        div()
                            .text_color(rgb(if active { COLOR_WARN } else { COLOR_TEXT }))
                            .child(line),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                header.child(div().text_color(rgb(COLOR_ACCENT)).child(format!(
                    "prgm{}, line {}",
                    program.name,
                    program.line + 1
                ))),
            )
            .child(listing)
    }
}
