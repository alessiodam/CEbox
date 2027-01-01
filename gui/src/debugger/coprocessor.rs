use cebox_core::coprocessor::ArmInstruction;
use gpui::{Context, Div, PathPromptOptions, ScrollEvent, SharedString, div, prelude::*, px, rgb};

use crate::{
    debugger::{
        DebuggerView, Step, Target,
        arm_state::{ARM_LINE_MASK, ARM_MEMORY_COLUMNS, ARM_REGISTERS, ArmSnapshot},
        edit::{BREAK_KINDS, BreakKind, editable},
        listing::mnemonic_color,
        snapshot::Snapshot,
    },
    files,
    theme::{
        COLOR_ACCENT, COLOR_BAD, COLOR_BUTTON, COLOR_EDGE, COLOR_FAINT, COLOR_GOOD, COLOR_MUTED,
        COLOR_TEXT, badge, ghost_button, heading, row, segment, segment_button, small_button,
        toggle_button,
    },
};

const COLOR_PC_LINE: u32 = 0x1F3326;
const LINE_HEIGHT: f32 = 18.0;
const WHEEL_LINE: f32 = 20.0;
const SIDE_WIDTH: f32 = 330.0;
const LISTING_WIDTH: f32 = 380.0;
const REGISTER_WIDTH: f32 = 108.0;
const DETAIL_WIDTH: f32 = 88.0;
const HALFWORD: u32 = 2;
const FRAMES_SHOWN: usize = 8;
const JUMPS: [(&str, u32); 3] = [
    ("Flash", 0),
    ("RAM", 0x2000_0000),
    ("Peripherals", 0x4000_0000),
];

impl DebuggerView {
    fn choose_firmware(&mut self, cx: &mut Context<DebuggerView>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Coprocessor firmware (.uf2 or .bin)".into()),
        });
        cx.spawn(async move |this, cx| {
            let Some(paths) = receiver.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                if let Some(path) = paths.first() {
                    view.message = Some(
                        files::load_arm_firmware(view.emulator(), path)
                            .unwrap_or_else(|message| message),
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn arm_header(&self, chip: &ArmSnapshot, cx: &mut Context<DebuggerView>) -> Div {
        let step = |id: &'static str, label: &'static str, step: Step| (id, label, step);
        let mut header = row()
            .flex_wrap()
            .child(badge(chip.mode.name(), COLOR_ACCENT));
        for (id, label, step) in [
            step("arm-into", "Step", Step::Into),
            step("arm-over", "Over", Step::Over),
            step("arm-out", "Out", Step::Out),
        ] {
            header = header.child(small_button(id, label).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.step_arm(step);
                    cx.notify();
                },
            )));
        }
        header
            .child(
                toggle_button("arm-fault", "Stop on fault", chip.stop_on_fault).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.with_chip(|chip| chip.debug.stop_on_fault = !chip.debug.stop_on_fault);
                        cx.notify();
                    }),
                ),
            )
            .child(
                toggle_button("arm-reset-stop", "Stop on reset", chip.stop_on_reset).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.with_chip(|chip| chip.debug.stop_on_reset = !chip.debug.stop_on_reset);
                        cx.notify();
                    }),
                ),
            )
            .child(
                small_button("arm-reset", "Reset chip").on_click(cx.listener(|this, _, _, cx| {
                    this.act(|machine| {
                        machine.calc.reset_arm();
                    });
                    cx.notify();
                })),
            )
            .child(
                small_button("arm-firmware", "Load firmware\u{2026}")
                    .on_click(cx.listener(|this, _, _, cx| this.choose_firmware(cx))),
            )
            .when(!chip.firmware, |header| {
                header.child(
                    div()
                        .text_color(rgb(COLOR_FAINT))
                        .child("No firmware on the chip"),
                )
            })
    }

    fn arm_line(
        &self,
        index: usize,
        instruction: &ArmInstruction,
        chip: &ArmSnapshot,
        cx: &mut Context<DebuggerView>,
    ) -> Div {
        let address = instruction.address;
        let marked = chip
            .breakpoints
            .iter()
            .any(|breakpoint| breakpoint.mask.execute && breakpoint.start == address);
        let (mnemonic, operands) = instruction
            .text
            .split_once(' ')
            .unwrap_or((instruction.text.as_str(), ""));
        row()
            .h(px(LINE_HEIGHT))
            .rounded(px(2.0))
            .when(address == chip.pc, |line| line.bg(rgb(COLOR_PC_LINE)))
            .child(
                div()
                    .id(SharedString::from(format!("arm-gutter-{index}")))
                    .flex_none()
                    .w(px(18.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_arm_breakpoint(address);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(9.0))
                            .rounded_full()
                            .when(marked, |dot| dot.bg(rgb(COLOR_BAD)))
                            .when(!marked, |dot| dot.hover(|style| style.bg(rgb(COLOR_EDGE)))),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(68.0))
                    .text_color(rgb(COLOR_MUTED))
                    .child(format!("{address:08X}")),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(52.0))
                    .text_color(rgb(mnemonic_color(instruction.kind)))
                    .child(mnemonic.to_string()),
            )
            .child(
                div()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(operands.to_string()),
            )
    }

    fn arm_listing(&self, chip: &ArmSnapshot, cx: &mut Context<DebuggerView>) -> Div {
        let top = chip
            .listing
            .first()
            .map_or(chip.pc, |instruction| instruction.address);
        let follow = self.arm.listing.is_none();
        let mut lines = div().flex().flex_col();
        for (index, instruction) in chip.listing.iter().enumerate() {
            lines = lines.child(self.arm_line(index, instruction, chip, cx));
        }
        div()
            .flex_1()
            .min_w(px(LISTING_WIDTH))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                row()
                    .child(
                        small_button(
                            "arm-follow",
                            if follow { "Following PC" } else { "Follow PC" },
                        )
                        .when(follow, |button| button.text_color(rgb(COLOR_GOOD)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.arm.listing = None;
                            cx.notify();
                        })),
                    )
                    .child(div().text_color(rgb(COLOR_MUTED)).child("Go to"))
                    .child(editable(
                        self,
                        "arm-listing-goto",
                        Target::ArmListing,
                        "address or expression",
                        cx,
                    )),
            )
            .child(
                div()
                    .id("arm-listing")
                    .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                        let delta = event.delta.pixel_delta(px(WHEEL_LINE)).y;
                        let lines = this.scroll_lines(f32::from(delta) / WHEEL_LINE);
                        if lines != 0 {
                            let distance = lines.unsigned_abs() * HALFWORD;
                            this.arm.listing = Some(if lines > 0 {
                                top.saturating_sub(distance)
                            } else {
                                top.saturating_add(distance)
                            });
                            cx.notify();
                        }
                    }))
                    .child(lines),
            )
    }

    fn arm_registers(&self, chip: &ArmSnapshot, cx: &mut Context<DebuggerView>) -> Div {
        let mut grid = div().flex().flex_row().flex_wrap().gap_y(px(2.0));
        for (index, (name, value)) in ARM_REGISTERS.iter().zip(chip.registers).enumerate() {
            grid = grid.child(
                row()
                    .w(px(REGISTER_WIDTH))
                    .gap(px(2.0))
                    .child(
                        div()
                            .flex_none()
                            .w(px(26.0))
                            .text_color(rgb(COLOR_MUTED))
                            .child(*name),
                    )
                    .child(editable(
                        self,
                        format!("arm-register-{index}"),
                        Target::ArmRegister(index),
                        format!("{value:08X}"),
                        cx,
                    )),
            );
        }
        let mut flags = row().gap(px(3.0));
        for (name, set) in chip.flags {
            flags = flags.child(
                div()
                    .px(px(5.0))
                    .rounded(px(2.0))
                    .bg(rgb(if set { COLOR_GOOD } else { COLOR_BUTTON }))
                    .text_color(rgb(if set { 0x0D0F12 } else { COLOR_FAINT }))
                    .child(name),
            );
        }
        let mut details = div().flex().flex_col();
        for (name, value) in &chip.details {
            details = details.child(
                row()
                    .items_start()
                    .child(
                        div()
                            .flex_none()
                            .w(px(DETAIL_WIDTH))
                            .text_color(rgb(COLOR_MUTED))
                            .child(*name),
                    )
                    .child(div().flex_1().min_w(px(0.0)).child(value.clone())),
            );
        }
        let mut calls = div().flex().flex_col();
        for frame in chip.frames.iter().rev().take(FRAMES_SHOWN) {
            calls = calls.child(
                row()
                    .child(
                        div()
                            .text_color(rgb(COLOR_ACCENT))
                            .child(format!("{:08X}", frame.target)),
                    )
                    .child(
                        div()
                            .text_color(rgb(COLOR_FAINT))
                            .child(format!("\u{2190} {:08X}", frame.return_address)),
                    ),
            );
        }
        div()
            .flex_none()
            .w(px(SIDE_WIDTH))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(grid)
            .child(flags)
            .child(details)
            .child(heading("Calls"))
            .child(if chip.frames.is_empty() {
                div().text_color(rgb(COLOR_FAINT)).child("No active calls")
            } else {
                calls
            })
            .child(heading("Breakpoints"))
            .child(self.arm_breakpoints(chip, cx))
    }

    fn arm_breakpoints(&self, chip: &ArmSnapshot, cx: &mut Context<DebuggerView>) -> Div {
        let mut kinds = segment();
        for (kind, name) in BREAK_KINDS {
            if kind == BreakKind::Port {
                continue;
            }
            kinds = kinds.child(
                segment_button(format!("arm-kind-{name}"), name, self.break_kind == kind).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.break_kind = kind;
                        cx.notify();
                    }),
                ),
            );
        }
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(row().child(kinds))
            .child(editable(
                self,
                "arm-breakpoint-new",
                Target::ArmBreakpoint,
                "+ address or expression",
                cx,
            ));
        for breakpoint in &chip.breakpoints {
            let id = breakpoint.id;
            let mask = breakpoint.mask;
            let kind = match (mask.execute, mask.read, mask.write) {
                (true, _, _) => "EXEC",
                (_, true, true) => "R/W",
                (_, true, _) => "READ",
                _ => "WRITE",
            };
            list = list.child(
                row()
                    .child(badge(kind, COLOR_ACCENT))
                    .child(format!("{:08X}", breakpoint.start))
                    .child(
                        div()
                            .flex_1()
                            .text_color(rgb(COLOR_MUTED))
                            .child(format!("{} hits", breakpoint.hits)),
                    )
                    .child(
                        ghost_button(SharedString::from(format!("arm-remove-{id}")), "\u{2715}")
                            .h(px(LINE_HEIGHT))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.with_chip(|chip| {
                                    chip.debug.remove_breakpoint(id);
                                });
                                cx.notify();
                            })),
                    ),
            );
        }
        list
    }

    fn arm_memory(&self, chip: &ArmSnapshot, cx: &mut Context<DebuggerView>) -> Div {
        let mut header = row().child(heading("Memory")).child(editable(
            self,
            "arm-memory-goto",
            Target::ArmMemory,
            format!("{:08X}", self.arm.memory),
            cx,
        ));
        for (label, address) in JUMPS {
            header = header.child(
                small_button(SharedString::from(format!("arm-jump-{label}")), label).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.arm.memory = address;
                        cx.notify();
                    }),
                ),
            );
        }
        let mut rows = div().flex().flex_col();
        for (index, chunk) in chip.memory.chunks(ARM_MEMORY_COLUMNS).enumerate() {
            let base = self
                .arm
                .memory
                .wrapping_add((index * ARM_MEMORY_COLUMNS) as u32);
            let mut line = row().gap(px(1.0)).child(
                div()
                    .flex_none()
                    .w(px(68.0))
                    .text_color(rgb(COLOR_MUTED))
                    .child(format!("{base:08X}")),
            );
            for (column, byte) in chunk.iter().enumerate() {
                let address = base.wrapping_add(column as u32);
                line = line.child(match byte {
                    Some(byte) => editable(
                        self,
                        format!("arm-byte-{address:08X}"),
                        Target::ArmByte(address),
                        format!("{byte:02X}"),
                        cx,
                    )
                    .text_color(rgb(if *byte == 0 {
                        COLOR_FAINT
                    } else {
                        COLOR_TEXT
                    })),
                    None => div()
                        .id(SharedString::from(format!("arm-gap-{address:08X}")))
                        .flex_none()
                        .px(px(4.0))
                        .text_color(rgb(COLOR_FAINT))
                        .child("--"),
                });
            }
            rows = rows.child(line);
        }
        div().flex().flex_col().gap(px(4.0)).child(header).child(
            div()
                .id("arm-memory")
                .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                    let delta = event.delta.pixel_delta(px(WHEEL_LINE)).y;
                    let lines = this.scroll_lines(f32::from(delta) / WHEEL_LINE);
                    let distance = lines.unsigned_abs() * ARM_MEMORY_COLUMNS as u32;
                    if lines != 0 {
                        this.arm.memory = if lines > 0 {
                            this.arm.memory.wrapping_sub(distance)
                        } else {
                            this.arm.memory.wrapping_add(distance)
                        } & ARM_LINE_MASK;
                        cx.notify();
                    }
                }))
                .child(rows),
        )
    }

    pub(super) fn coprocessor_panel(
        &self,
        snapshot: &Snapshot,
        cx: &mut Context<DebuggerView>,
    ) -> Div {
        let Some(chip) = &snapshot.dock.arm else {
            return div().text_color(rgb(COLOR_MUTED)).child(
                "This calculator has no coprocessor. Open the ROM of a TI-84 Plus CE Python.",
            );
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(self.arm_header(chip, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(12.0))
                    .child(self.arm_listing(chip, cx))
                    .child(self.arm_registers(chip, cx)),
            )
            .child(self.arm_memory(chip, cx))
    }
}
