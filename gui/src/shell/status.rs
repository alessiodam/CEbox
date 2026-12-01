use cebox_core::LinkStatus;
use gpui::{Context, Div, SharedString, div, prelude::*, px, rgb};

use crate::{
    debugger::{describe, thousands},
    shell::Shell,
    theme::{
        COLOR_ACCENT, COLOR_BAD, COLOR_EDGE, COLOR_FAINT, COLOR_GOOD, COLOR_MUTED, COLOR_SURFACE,
        COLOR_WARN, progress,
    },
};

const STATUS_HEIGHT: f32 = 24.0;
const PERCENT: f64 = 100.0;
const SECONDS_PER_MINUTE: f64 = 60.0;
const PROGRESS_WIDTH: f32 = 100.0;
const DOT_SIZE: f32 = 7.0;
const CALCULATOR_KEYS: &str = "Alt+S save  Alt+L load  F6 turbo  F7 pause  F8 faster  F9 screenshot  F10 reset  F11 full screen";
const DEBUGGER_KEYS: &str =
    "F5 run  F10 over  F11 into  Shift+F11 out  F4 to cursor  F9 breakpoint  G go to";

fn item(text: impl Into<SharedString>, color: u32) -> Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .text_color(rgb(color))
        .child(text.into())
}

impl Shell {
    pub fn status_bar(&self, cx: &mut Context<Shell>) -> Div {
        let machine = &self.screen.machine;
        let (dot, state) = if machine.running {
            (COLOR_GOOD, "Running".to_string())
        } else if machine.stop.is_some() {
            (COLOR_WARN, describe(machine.stop, false))
        } else {
            (COLOR_MUTED, "Paused".to_string())
        };
        let minutes = (machine.seconds / SECONDS_PER_MINUTE).floor();
        let seconds = machine.seconds - minutes * SECONDS_PER_MINUTE;
        let last_step = self
            .debugger
            .read(cx)
            .changes
            .since_last_stop()
            .filter(|_| !machine.running);
        let link = match &machine.link {
            Some(LinkStatus::Busy {
                progress: done,
                total,
            }) => Some(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(item(format!("Sending {done}/{total}"), COLOR_ACCENT))
                    .child(div().w(px(PROGRESS_WIDTH)).child(progress(
                        *done as f32 / (*total).max(1) as f32,
                        COLOR_ACCENT,
                    ))),
            ),
            Some(LinkStatus::Failed(reason)) => {
                Some(item(format!("Transfer failed: {reason}"), COLOR_BAD))
            }
            _ => None,
        };
        let keys = if self.active.is_debugger() {
            DEBUGGER_KEYS
        } else {
            CALCULATOR_KEYS
        };
        div()
            .flex_none()
            .h(px(STATUS_HEIGHT))
            .px(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(14.0))
            .bg(rgb(COLOR_SURFACE))
            .border_t_1()
            .border_color(rgb(COLOR_EDGE))
            .text_size(px(11.5))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().size(px(DOT_SIZE)).bg(rgb(dot)))
                    .child(item(state, COLOR_MUTED)),
            )
            .child(item(
                if machine.throttle {
                    format!(
                        "{:.0}% of {}%",
                        machine.speed * PERCENT,
                        machine.target_percent
                    )
                } else {
                    format!("{:.0}% turbo", machine.speed * PERCENT)
                },
                COLOR_MUTED,
            ))
            .child(item(format!("{minutes:.0}:{seconds:04.1}"), COLOR_FAINT))
            .child(item(format!("PC {:06X}", machine.pc), COLOR_FAINT))
            .child(item(
                format!("{} cycles", thousands(machine.cycles)),
                COLOR_FAINT,
            ))
            .when_some(last_step, |bar, (cycles, instructions)| {
                bar.child(item(
                    format!(
                        "last step {} cycles, {} instructions",
                        thousands(cycles),
                        thousands(instructions)
                    ),
                    COLOR_FAINT,
                ))
            })
            .children(link)
            .child(div().flex_1())
            .when_some(self.message.clone(), |bar, message| {
                bar.child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_color(rgb(COLOR_MUTED))
                        .child(message),
                )
            })
            .child(
                div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_color(rgb(COLOR_FAINT))
                    .child(keys),
            )
    }
}
