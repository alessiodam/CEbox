use cebox_core::{
    Calc,
    os::format_float,
    tifile::{Variable, display_name, type_name},
};
use gpui::{Div, div, prelude::*, px, rgb};

use crate::{
    debugger::snapshot::Snapshot,
    theme::{COLOR_ACCENT, COLOR_GOOD, COLOR_MUTED, COLOR_WARN, row},
};

const STACK_ENTRY_BYTES: u32 = 9;
const STACK_ENTRIES_SHOWN: u32 = 10;
const MAX_STACK_BYTES: u32 = 0x1_0000;
const NAME_LENGTH: usize = 8;

pub struct StackEntry {
    pub address: u32,
    pub hex: String,
    pub value: String,
}

fn entry(calc: &Calc, address: u32) -> StackEntry {
    let bytes = calc.peek_range(address, STACK_ENTRY_BYTES as usize);
    StackEntry {
        address,
        hex: bytes
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(" "),
        value: format_float(&bytes).unwrap_or_default(),
    }
}

pub fn floating_stack(calc: &Calc) -> Vec<StackEntry> {
    let stacks = calc.stacks();
    let used = stacks.floating_top.wrapping_sub(stacks.floating_base);
    if used > MAX_STACK_BYTES {
        return Vec::new();
    }
    (1..=(used / STACK_ENTRY_BYTES).min(STACK_ENTRIES_SHOWN))
        .map(|index| entry(calc, stacks.floating_top - index * STACK_ENTRY_BYTES))
        .collect()
}

pub fn operator_stack(calc: &Calc) -> Vec<StackEntry> {
    let stacks = calc.stacks();
    let used = stacks.operator_base.wrapping_sub(stacks.operator_top);
    if used > MAX_STACK_BYTES {
        return Vec::new();
    }
    (0..(used / STACK_ENTRY_BYTES).min(STACK_ENTRIES_SHOWN))
        .map(|index| entry(calc, stacks.operator_top + index * STACK_ENTRY_BYTES))
        .collect()
}

fn heading(text: String) -> Div {
    div().pt(px(8.0)).text_color(rgb(COLOR_MUTED)).child(text)
}

fn stack_rows(mut list: Div, entries: &[StackEntry]) -> Div {
    if entries.is_empty() {
        return list.child(div().text_color(rgb(COLOR_MUTED)).child("empty"));
    }
    for entry in entries {
        list = list.child(
            row()
                .child(
                    div()
                        .w(px(52.0))
                        .text_color(rgb(COLOR_MUTED))
                        .child(format!("{:06X}", entry.address)),
                )
                .child(entry.hex.clone())
                .child(
                    div()
                        .text_color(rgb(COLOR_ACCENT))
                        .child(entry.value.clone()),
                ),
        );
    }
    list
}

pub fn system(snapshot: &Snapshot) -> Div {
    let mut list = div().flex().flex_col().gap(px(3.0));
    for (bytes, value) in &snapshot.dock.op_registers {
        list = list.child(
            row()
                .child(bytes.clone())
                .child(div().text_color(rgb(COLOR_ACCENT)).child(value.clone())),
        );
    }
    list = list.child(heading(format!(
        "FP stack ({}), newest first",
        snapshot.dock.floating_stack.len()
    )));
    list = stack_rows(list, &snapshot.dock.floating_stack);
    list = list.child(heading(format!(
        "OP stack ({}), newest first",
        snapshot.dock.operator_stack.len()
    )));
    list = stack_rows(list, &snapshot.dock.operator_stack);
    list = list.child(heading(format!("Variables ({})", snapshot.dock.vat.len())));
    for (entry, summary) in snapshot.dock.vat.iter().take(40) {
        let mut name = [0u8; NAME_LENGTH];
        for (slot, byte) in name.iter_mut().zip(&entry.name) {
            *slot = *byte;
        }
        let variable = Variable {
            type_id: entry.type_id,
            name,
            version: entry.version,
            archived: entry.archived,
            data: Vec::new(),
        };
        list = list.child(
            row()
                .child(div().w(px(90.0)).child(display_name(&variable)))
                .child(
                    div()
                        .w(px(120.0))
                        .text_color(rgb(COLOR_MUTED))
                        .child(type_name(entry.type_id)),
                )
                .child(
                    div()
                        .w(px(70.0))
                        .child(format!("{:06X}", entry.data_address)),
                )
                .child(
                    div()
                        .text_color(rgb(if entry.archived {
                            COLOR_WARN
                        } else {
                            COLOR_GOOD
                        }))
                        .child(summary.clone()),
                ),
        );
    }
    list
}
