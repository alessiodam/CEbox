use gpui::{Context, Div, SharedString, div, prelude::*, px, rgb};

use crate::{
    debugger::{DebuggerView, snapshot::Snapshot},
    theme::{
        COLOR_ACCENT, COLOR_BUTTON, COLOR_EDGE, COLOR_FAINT, COLOR_MUTED, COLOR_WARN, button,
        heading, progress, row, toggle_button,
    },
};

impl DebuggerView {
    pub(super) fn history_panel(&self, snapshot: &Snapshot, cx: &mut Context<DebuggerView>) -> Div {
        let mut list = div().flex().flex_col();
        list = list.child(
            div()
                .text_color(rgb(COLOR_FAINT))
                .pb(px(4.0))
                .child("The last 256 instructions, newest first. Click one to show it."),
        );
        for (index, (line, cycles)) in snapshot.dock.history.iter().enumerate() {
            let address = line.instruction.address;
            list = list.child(
                row()
                    .id(SharedString::from(format!("history-{index}")))
                    .gap(px(10.0))
                    .cursor_pointer()
                    .rounded(px(2.0))
                    .hover(|style| style.bg(rgb(COLOR_BUTTON)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate(address);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w(px(36.0))
                            .text_color(rgb(COLOR_FAINT))
                            .child(format!("-{index}")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(56.0))
                            .text_color(rgb(COLOR_MUTED))
                            .child(format!("{address:06X}")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(70.0))
                            .text_color(rgb(COLOR_FAINT))
                            .child(format!("{cycles} cc")),
                    )
                    .children(line.label.clone().map(|label| {
                        div()
                            .text_color(rgb(COLOR_ACCENT))
                            .child(format!("{label}:"))
                    }))
                    .child(line.instruction.text.clone()),
            );
        }
        list
    }

    pub(super) fn profiler_panel(
        &self,
        snapshot: &Snapshot,
        cx: &mut Context<DebuggerView>,
    ) -> Div {
        let profiling = snapshot.profiling;
        let total: u64 = snapshot
            .dock
            .profile
            .iter()
            .map(|(_, cycles, _)| cycles)
            .sum();
        let mut list = div().flex().flex_col().gap(px(2.0));
        for (index, (address, cycles, symbol)) in snapshot.dock.profile.iter().enumerate() {
            let address = *address;
            let share = *cycles as f32 / total.max(1) as f32;
            list = list.child(
                row()
                    .id(SharedString::from(format!("profile-{index}")))
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(COLOR_BUTTON)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate(address);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w(px(56.0))
                            .text_color(rgb(COLOR_MUTED))
                            .child(format!("{address:06X}")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(160.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_color(rgb(COLOR_ACCENT))
                            .child(symbol.clone().unwrap_or_default()),
                    )
                    .child(div().flex_none().w(px(120.0)).child(format!("{cycles} cc")))
                    .child(
                        div()
                            .flex_none()
                            .w(px(200.0))
                            .child(progress(share, COLOR_WARN)),
                    )
                    .child(
                        div()
                            .text_color(rgb(COLOR_MUTED))
                            .child(format!("{:.1}%", share * 100.0)),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                row()
                    .child(
                        toggle_button("profile", if profiling { "Profiling" } else { "Start profiling" }, profiling)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.act(|machine| machine.calc.debug.set_profiling(!profiling));
                                cx.notify();
                            })),
                    )
                    .child(div().text_color(rgb(COLOR_FAINT)).child(
                        "Cycles spent per 16 byte block of code since profiling started, hottest first",
                    )),
            )
            .child(list)
    }

    pub(super) fn console_panel(&self, snapshot: &Snapshot, cx: &mut Context<DebuggerView>) -> Div {
        let mut log = div().flex().flex_col();
        if snapshot.log.is_empty() {
            log = log.child(div().text_color(rgb(COLOR_FAINT)).child(
                "No logpoint messages. Give a breakpoint a message such as hl={hl:x} to log instead of stopping.",
            ));
        }
        if snapshot.dropped_log_entries > 0 {
            log = log.child(div().text_color(rgb(COLOR_WARN)).child(format!(
                "{} older entries were dropped",
                snapshot.dropped_log_entries
            )));
        }
        for entry in &snapshot.log {
            log = log.child(
                row()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_none()
                            .w(px(28.0))
                            .text_color(rgb(COLOR_FAINT))
                            .child(format!("#{}", entry.breakpoint)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(56.0))
                            .text_color(rgb(COLOR_MUTED))
                            .child(format!("{:06X}", entry.pc)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(110.0))
                            .text_color(rgb(COLOR_FAINT))
                            .child(entry.cycles.to_string()),
                    )
                    .child(entry.text.clone()),
            );
        }
        let console = snapshot.dock.console.clone();
        div()
            .flex()
            .flex_row()
            .gap(px(12.0))
            .size_full()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        row()
                            .child(heading("DBG_PRINTF OUTPUT"))
                            .child(div().flex_1())
                            .child(button("clear-console", "Clear").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.act(|machine| {
                                        machine.calc.debug.take_console();
                                    });
                                    cx.notify();
                                },
                            ))),
                    )
                    .child(div().whitespace_normal().child(if console.is_empty() {
                        "No output. Programs write here with dbg_printf.".to_string()
                    } else {
                        console
                    })),
            )
            .child(div().flex_none().w(px(1.0)).bg(rgb(COLOR_EDGE)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        row()
                            .child(heading("LOGPOINTS, NEWEST FIRST"))
                            .child(div().flex_1())
                            .child(button("clear-log", "Clear").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.act(|machine| {
                                        machine.calc.debug.take_log();
                                    });
                                    cx.notify();
                                },
                            ))),
                    )
                    .child(log),
            )
    }
}
