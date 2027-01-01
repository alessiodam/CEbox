use cebox_core::{
    debug::AccessMask,
    disassembler::{Kind, disassemble},
};
use gpui::{
    Context, Div, FontWeight, MouseButton, ScrollEvent, SharedString, div, prelude::*, px, rgb,
};

use crate::{
    debugger::{
        DebuggerView, Target,
        edit::editable,
        snapshot::{Line, Snapshot},
        thousands,
    },
    theme::{
        COLOR_ACCENT, COLOR_BAD, COLOR_EDGE, COLOR_FAINT, COLOR_GOOD, COLOR_HIGHLIGHT, COLOR_MUTED,
        COLOR_TEXT, COLOR_WARN, row, small_button,
    },
};

const MAX_INSTRUCTION_BYTES: u32 = 6;
const ADDRESS_MASK: u32 = 0xFF_FFFF;
const BYTES_WIDTH: f32 = 120.0;
const COLOR_PC_LINE: u32 = 0x1F3326;
const LINE_HEIGHT: f32 = 18.0;
const WHEEL_LINE: f32 = 20.0;

pub(super) fn mnemonic_color(kind: Kind) -> u32 {
    match kind {
        Kind::Jump(_) => COLOR_WARN,
        Kind::Call(_) | Kind::Restart(_) => COLOR_ACCENT,
        Kind::Return => COLOR_GOOD,
        Kind::Halt | Kind::Trap => COLOR_BAD,
        Kind::Normal => COLOR_TEXT,
    }
}

fn target(kind: Kind) -> Option<u32> {
    match kind {
        Kind::Jump(target) | Kind::Call(target) => target,
        Kind::Restart(target) => Some(target),
        _ => None,
    }
}

impl DebuggerView {
    fn scroll_listing(&mut self, lines: i32, top: u32) {
        let adl = self
            .emulator()
            .with(|machine| machine.calc.cpu.adl)
            .unwrap_or(true);
        let symbols = self.symbols().clone();
        let address = self.emulator().with(|machine| {
            let calc = &machine.calc;
            let mut address = top;
            for _ in 0..lines.unsigned_abs() {
                if lines > 0 {
                    address = (1..=MAX_INSTRUCTION_BYTES)
                        .find(|back| {
                            let start = address.wrapping_sub(*back) & ADDRESS_MASK;
                            let mut read = |at: u32| calc.peek(at);
                            u32::from(disassemble(&mut read, start, adl, &symbols).length) == *back
                        })
                        .map_or(address.wrapping_sub(1), |back| address.wrapping_sub(back))
                        & ADDRESS_MASK;
                } else {
                    let mut read = |at: u32| calc.peek(at);
                    let length = disassemble(&mut read, address, adl, &symbols).length.max(1);
                    address = address.wrapping_add(u32::from(length)) & ADDRESS_MASK;
                }
            }
            address
        });
        if let Some(address) = address {
            self.listing_address = Some(address);
        }
    }

    fn listing_line(
        &self,
        index: usize,
        line: &Line,
        snapshot: &Snapshot,
        cx: &mut Context<DebuggerView>,
    ) -> Div {
        let instruction = &line.instruction;
        let address = instruction.address;
        let at_pc = address == snapshot.pc;
        let selected = self.selected == Some(address);
        let breakpoint = snapshot
            .breakpoints
            .iter()
            .find(|breakpoint| {
                breakpoint.mask == AccessMask::EXECUTE && breakpoint.start == address
            })
            .map(|breakpoint| breakpoint.enabled && breakpoint.log.is_none());
        let logpoint = snapshot.breakpoints.iter().any(|breakpoint| {
            breakpoint.mask == AccessMask::EXECUTE
                && breakpoint.start == address
                && breakpoint.log.is_some()
        });
        let (mnemonic, operands) = instruction
            .text
            .split_once(' ')
            .unwrap_or((instruction.text.as_str(), ""));
        let bytes: String = line
            .bytes
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        let jump = target(instruction.kind);
        let gutter = div()
            .id(SharedString::from(format!("gutter-{index}")))
            .flex_none()
            .w(px(18.0))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_breakpoint(address);
                cx.notify();
            }))
            .child(
                div()
                    .size(px(9.0))
                    .rounded_full()
                    .when(breakpoint == Some(true), |dot| dot.bg(rgb(COLOR_BAD)))
                    .when(breakpoint == Some(false), |dot| {
                        dot.border_1().border_color(rgb(COLOR_BAD))
                    })
                    .when(logpoint, |dot| dot.bg(rgb(COLOR_ACCENT)))
                    .when(breakpoint.is_none() && !logpoint, |dot| {
                        dot.hover(|style| style.bg(rgb(COLOR_EDGE)))
                    }),
            );
        let operand_view = match jump {
            Some(destination) => div()
                .id(SharedString::from(format!("operand-{index}")))
                .cursor_pointer()
                .text_color(rgb(COLOR_ACCENT))
                .hover(|style| style.underline())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(destination);
                    cx.notify();
                }))
                .child(operands.to_string()),
            None => div()
                .id(SharedString::from(format!("operand-{index}")))
                .child(operands.to_string()),
        };
        let mut block = div().flex().flex_col();
        if let Some(label) = &line.label {
            block = block.child(
                div()
                    .pl(px(42.0))
                    .pt(px(4.0))
                    .text_color(rgb(COLOR_GOOD))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{label}:")),
            );
        }
        block.child(
            row()
                .id(SharedString::from(format!("line-{index}")))
                .h(px(LINE_HEIGHT))
                .gap(px(6.0))
                .rounded(px(2.0))
                .when(at_pc, |line| line.bg(rgb(COLOR_PC_LINE)))
                .when(selected && !at_pc, |line| line.bg(rgb(COLOR_HIGHLIGHT)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.selected = Some(address);
                        cx.notify();
                    }),
                )
                .child(gutter)
                .child(
                    div()
                        .flex_none()
                        .w(px(12.0))
                        .text_color(rgb(COLOR_GOOD))
                        .child(if at_pc { "\u{25b6}" } else { "" }),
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
                        .w(px(BYTES_WIDTH))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_color(rgb(COLOR_FAINT))
                        .child(bytes),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(52.0))
                        .text_color(rgb(mnemonic_color(instruction.kind)))
                        .child(mnemonic.to_string()),
                )
                .child(operand_view),
        )
    }

    pub fn listing(&mut self, snapshot: &Snapshot, cx: &mut Context<DebuggerView>) -> Div {
        let follow = self.listing_address.is_none();
        let top = snapshot
            .listing
            .first()
            .map_or(snapshot.pc, |line| line.instruction.address);
        let header = row()
            .gap(px(6.0))
            .child(
                small_button("follow", if follow { "Following PC" } else { "Follow PC" })
                    .when(follow, |button| button.text_color(rgb(COLOR_GOOD)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.follow_pc();
                        cx.notify();
                    })),
            )
            .child(
                small_button("back", "\u{2190} Back")
                    .when(self.back.is_empty(), |button| {
                        button.text_color(rgb(COLOR_FAINT))
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.go_back();
                        cx.notify();
                    })),
            )
            .child(div().text_color(rgb(COLOR_MUTED)).child("Go to"))
            .child(editable(
                self,
                "listing-goto",
                Target::ListingGoto,
                "address, symbol or expression",
                cx,
            ))
            .child(div().flex_1())
            .child(div().text_color(rgb(COLOR_FAINT)).child(format!(
                "{} since mark",
                thousands(snapshot.cycles.saturating_sub(snapshot.cycle_mark))
            )))
            .child(
                small_button("mark", "Mark").on_click(cx.listener(|this, _, _, cx| {
                    this.mark_cycles();
                    cx.notify();
                })),
            );
        let mut lines = div().flex().flex_col();
        for (index, line) in snapshot.listing.iter().enumerate() {
            lines = lines.child(self.listing_line(index, line, snapshot, cx));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(header)
            .child(
                div()
                    .id("listing")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_hidden()
                    .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                        let delta = event.delta.pixel_delta(px(WHEEL_LINE)).y;
                        let lines = this.scroll_lines(f32::from(delta) / WHEEL_LINE);
                        if lines != 0 {
                            this.scroll_listing(lines, top);
                            cx.notify();
                        }
                    }))
                    .child(lines),
            )
    }
}
