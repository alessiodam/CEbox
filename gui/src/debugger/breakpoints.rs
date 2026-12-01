use cebox_core::debug::Breakpoint;
use gpui::{Context, Div, SharedString, div, prelude::*, px, rgb};

use crate::{
    debugger::{
        DebuggerView, Target,
        edit::{BREAK_KINDS, editable},
        snapshot::Snapshot,
    },
    theme::{
        COLOR_ACCENT, COLOR_EDGE, COLOR_FAINT, COLOR_MUTED, badge, checkbox, ghost_button, row,
        segment, segment_button, toggle_button,
    },
};

fn kind_label(breakpoint: &Breakpoint) -> &'static str {
    match (
        breakpoint.mask.read,
        breakpoint.mask.write,
        breakpoint.mask.execute,
        breakpoint.log.is_some(),
    ) {
        (_, _, true, true) => "LOG",
        (_, _, true, false) => "EXEC",
        (true, true, _, _) => "R/W",
        (true, false, _, _) => "READ",
        _ => "WRITE",
    }
}

fn label(text: &'static str) -> Div {
    div()
        .flex_none()
        .w(px(64.0))
        .text_color(rgb(COLOR_FAINT))
        .child(text)
}

impl DebuggerView {
    fn breakpoint_row(&self, breakpoint: &Breakpoint, cx: &mut Context<DebuggerView>) -> Div {
        let id = breakpoint.id;
        let enabled = breakpoint.enabled;
        let range = if breakpoint.start == breakpoint.end {
            format!("${:06X}", breakpoint.start)
        } else {
            format!("${:06X}..${:06X}", breakpoint.start, breakpoint.end)
        };
        let symbol = self.symbols().name(breakpoint.start).map(str::to_string);
        let start = breakpoint.start;
        let header = row()
            .gap(px(8.0))
            .child(
                div()
                    .id(SharedString::from(format!("enable-{id}")))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.act(|machine| {
                            machine.calc.debug.set_enabled(id, !enabled);
                        });
                        cx.notify();
                    }))
                    .child(checkbox(enabled)),
            )
            .child(badge(kind_label(breakpoint), COLOR_ACCENT))
            .child(
                div()
                    .id(SharedString::from(format!("range-{id}")))
                    .cursor_pointer()
                    .hover(|style| style.underline())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate(start);
                        cx.notify();
                    }))
                    .child(range),
            )
            .children(symbol.map(|name| div().text_color(rgb(COLOR_ACCENT)).child(name)))
            .child(div().flex_1())
            .child(
                div()
                    .text_color(rgb(COLOR_MUTED))
                    .child(format!("{} hits", breakpoint.hits)),
            )
            .child(
                ghost_button(SharedString::from(format!("remove-{id}")), "\u{2715}")
                    .h(px(20.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.act(|machine| {
                            machine.calc.debug.remove_breakpoint(id);
                        });
                        cx.notify();
                    })),
            );
        let condition = breakpoint.condition.as_ref().map_or_else(
            || "always".to_string(),
            |condition| condition.text().to_string(),
        );
        let log = breakpoint
            .log
            .as_ref()
            .map_or_else(|| "stop".to_string(), |log| log.text().to_string());
        let target = match breakpoint.hit_target {
            0 => "every hit".to_string(),
            hits => format!("from hit {hits}"),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .py(px(5.0))
            .border_b_1()
            .border_color(rgb(COLOR_EDGE))
            .child(header)
            .child(
                row()
                    .pl(px(24.0))
                    .child(label("when"))
                    .child(editable(
                        self,
                        format!("condition-{id}"),
                        Target::Condition(id),
                        condition,
                        cx,
                    ))
                    .child(label("hits"))
                    .child(editable(
                        self,
                        format!("target-{id}"),
                        Target::HitCount(id),
                        target,
                        cx,
                    )),
            )
            .child(row().pl(px(24.0)).child(label("then")).child(editable(
                self,
                format!("log-{id}"),
                Target::Log(id),
                log,
                cx,
            )))
    }

    pub fn breakpoints_panel(&self, snapshot: &Snapshot, cx: &mut Context<DebuggerView>) -> Div {
        let kinds = BREAK_KINDS
            .into_iter()
            .fold(segment(), |kinds, (kind, name)| {
                kinds.child(
                    segment_button(format!("kind-{name}"), name, self.break_kind == kind).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.break_kind = kind;
                            cx.notify();
                        }),
                    ),
                )
            });
        let add = row()
            .gap(px(8.0))
            .child(div().text_color(rgb(COLOR_MUTED)).child("Add"))
            .child(kinds)
            .child(editable(
                self,
                "breakpoint-new",
                Target::NewBreakpoint,
                "address, symbol or expression, then Enter",
                cx,
            ))
            .child(div().flex_1())
            .child(
                toggle_button("break-reset", "Break on reset", snapshot.break_on_reset).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.act(|machine| {
                            machine.calc.debug.break_on_reset = !machine.calc.debug.break_on_reset
                        });
                        cx.notify();
                    }),
                ),
            )
            .child(
                toggle_button("break-nmi", "Break on NMI", snapshot.break_on_nmi).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.act(|machine| {
                            machine.calc.debug.break_on_nmi = !machine.calc.debug.break_on_nmi
                        });
                        cx.notify();
                    }),
                ),
            );
        let mut list = div().flex().flex_col();
        for breakpoint in &snapshot.breakpoints {
            list = list.child(self.breakpoint_row(breakpoint, cx));
        }
        for (port, watch) in &snapshot.ports {
            let port = *port;
            list = list.child(
                row()
                    .py(px(5.0))
                    .gap(px(8.0))
                    .border_b_1()
                    .border_color(rgb(COLOR_EDGE))
                    .child(badge("PORT", COLOR_ACCENT))
                    .child(format!("${port:04X}"))
                    .child(div().text_color(rgb(COLOR_MUTED)).child(format!(
                        "read {} write {} freeze {}",
                        watch.read, watch.write, watch.freeze
                    )))
                    .child(div().flex_1())
                    .child(
                        ghost_button(SharedString::from(format!("port-{port:04X}")), "\u{2715}")
                            .h(px(20.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.act(|machine| {
                                    machine.calc.debug.watch_port(port, Default::default())
                                });
                                cx.notify();
                            })),
                    ),
            );
        }
        for (index, (program, line)) in snapshot.basic_breakpoints.iter().enumerate() {
            let program = program.clone();
            let line = *line;
            list = list.child(
                row()
                    .py(px(5.0))
                    .gap(px(8.0))
                    .border_b_1()
                    .border_color(rgb(COLOR_EDGE))
                    .child(badge("BASIC", COLOR_ACCENT))
                    .child(format!("prgm{program} line {}", line + 1))
                    .child(div().flex_1())
                    .child(
                        ghost_button(SharedString::from(format!("basic-{index}")), "\u{2715}")
                            .h(px(20.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.act(|machine| {
                                    machine
                                        .calc
                                        .debug
                                        .set_basic_breakpoint(&program, line, false)
                                });
                                cx.notify();
                            })),
                    ),
            );
        }
        if snapshot.breakpoints.is_empty()
            && snapshot.ports.is_empty()
            && snapshot.basic_breakpoints.is_empty()
        {
            list = list.child(div().text_color(rgb(COLOR_FAINT)).child(
                "No breakpoints. Click the gutter in the disassembly, press F9, or add one above. Click \"always\" to give it a condition such as a == 5 && [hl] != 0, and \"stop\" to log a message like hl={hl:x} instead of stopping.",
            ));
        }
        div().flex().flex_col().gap(px(8.0)).child(add).child(list)
    }
}
