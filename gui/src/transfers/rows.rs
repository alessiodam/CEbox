use cebox_core::LinkStatus;
use gpui::{Context, Div, SharedString, div, prelude::*, px, rgb};

use crate::{
    theme::{
        COLOR_ACCENT, COLOR_BAD, COLOR_EDGE, COLOR_FAINT, COLOR_GOOD, COLOR_HIGHLIGHT, COLOR_MUTED,
        COLOR_TEXT, badge, checkbox, ghost_button, progress, row, small_button,
    },
    transfers::{
        TransfersView,
        entry::{Entry, format_size},
    },
};

impl TransfersView {
    pub(super) fn entry_row(
        &self,
        index: usize,
        entry: &Entry,
        cx: &mut Context<TransfersView>,
    ) -> Div {
        let folder = entry
            .path
            .parent()
            .map(|folder| folder.display().to_string())
            .unwrap_or_default();
        let missing = entry.size.is_none();
        let line = div()
            .id(SharedString::from(format!("transfer-{index}")))
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(entry) = this.entries.get_mut(index) {
                    entry.selected = !entry.selected;
                }
                this.save();
                cx.notify();
            }))
            .child(checkbox(entry.selected))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(
                        row()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_color(rgb(if missing { COLOR_BAD } else { COLOR_TEXT }))
                                    .child(entry.name()),
                            )
                            .child(badge(entry.kind(), COLOR_ACCENT)),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(11.0))
                            .text_color(rgb(COLOR_FAINT))
                            .child(if missing {
                                format!("missing, {folder}")
                            } else {
                                folder
                            }),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.0))
                    .text_color(rgb(COLOR_MUTED))
                    .child(entry.size.map(format_size).unwrap_or_default()),
            );
        let path = entry.path.clone();
        row()
            .px(px(6.0))
            .py(px(3.0))
            .rounded(px(2.0))
            .hover(|style| style.bg(rgb(COLOR_HIGHLIGHT)))
            .child(line)
            .child(
                small_button(SharedString::from(format!("send-{index}")), "Send").on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.send_paths(vec![path.clone()]);
                        cx.notify();
                    }),
                ),
            )
            .child(
                ghost_button(SharedString::from(format!("remove-{index}")), "\u{2715}")
                    .h(px(22.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if index < this.entries.len() {
                            this.entries.remove(index);
                        }
                        this.save();
                        cx.notify();
                    })),
            )
    }

    pub(super) fn link_footer(&self, cx: &mut Context<TransfersView>) -> Option<Div> {
        let status = self.emulator.with(|machine| machine.calc.link_status())?;
        let (text, fraction, color, busy) = match status {
            LinkStatus::Busy {
                progress: done,
                total,
            } => (
                format!("Sending in turbo, step {done} of {total}"),
                done as f32 / total.max(1) as f32,
                COLOR_ACCENT,
                true,
            ),
            LinkStatus::Done => ("Transfer finished".to_string(), 1.0, COLOR_GOOD, false),
            LinkStatus::Failed(reason) => {
                (format!("Transfer failed: {reason}"), 1.0, COLOR_BAD, false)
            }
            LinkStatus::Idle => return None,
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(10.0))
                .rounded(px(2.0))
                .border_1()
                .border_color(rgb(COLOR_EDGE))
                .child(
                    row()
                        .justify_between()
                        .child(div().text_size(px(11.5)).text_color(rgb(color)).child(text))
                        .when(busy, |line| {
                            line.child(small_button("cancel-link", "Cancel").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.emulator.with(|machine| machine.calc.cancel_link());
                                    cx.notify();
                                },
                            )))
                        }),
                )
                .child(progress(fraction, color)),
        )
    }
}
