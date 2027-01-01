use cebox_core::Calc;
use gpui::{Context, Div, div, prelude::*, px, rgb};

use crate::{
    debugger::{DebuggerView, Target, edit::editable, snapshot::Snapshot},
    theme::{COLOR_MUTED, row},
};

pub const TIMER_REGISTERS: usize = 13;
pub const LCD_REGISTERS: usize = 7;
const TIMER_COUNT: usize = 3;
const REGISTERS_PER_TIMER: usize = 4;
const TIMER_CONTROL: usize = 12;
const REGISTER_BYTES: usize = 4;
const LCD_CONTROL_PORT: u16 = 0x18;
const LCD_TIMING: usize = 4;
const LCD_UPPER_BASE: usize = 4;
const LCD_LOWER_BASE: usize = 5;
const LCD_CONTROL: usize = 6;
const BASE_ALIGNMENT_MASK: u32 = !7;
const TIMER_COLUMNS: [&str; 4] = ["counter", "reload", "match 1", "match 2"];
const LCD_NAMES: [&str; LCD_REGISTERS] = [
    "timing 0", "timing 1", "timing 2", "timing 3", "upbase", "lpbase", "control",
];
const NAME_WIDTH: f32 = 110.0;
const VALUE_WIDTH: f32 = 86.0;
const EDIT_PADDING: f32 = 3.0;

pub fn timer_registers(calc: &Calc) -> [u32; TIMER_REGISTERS] {
    let mut registers = [0; TIMER_REGISTERS];
    registers.copy_from_slice(&calc.timers.regs[..TIMER_REGISTERS]);
    registers
}

pub fn lcd_registers(calc: &Calc) -> [u32; LCD_REGISTERS] {
    let lcd = &calc.lcd;
    [
        lcd.timing[0],
        lcd.timing[1],
        lcd.timing[2],
        lcd.timing[3],
        lcd.upbase,
        lcd.lpbase,
        lcd.control,
    ]
}

pub fn write_timer(calc: &mut Calc, index: usize, value: u32) {
    if index >= TIMER_REGISTERS {
        return;
    }
    for byte in 0..REGISTER_BYTES {
        let port = (index * REGISTER_BYTES + byte) as u16;
        calc.timers
            .write(port, (value >> (8 * byte)) as u8, &mut calc.schedule);
    }
}

pub fn write_lcd(calc: &mut Calc, index: usize, value: u32) {
    match index {
        0..LCD_TIMING => calc.lcd.timing[index] = value,
        LCD_UPPER_BASE => calc.lcd.upbase = value & BASE_ALIGNMENT_MASK,
        LCD_LOWER_BASE => calc.lcd.lpbase = value & BASE_ALIGNMENT_MASK,
        LCD_CONTROL => {
            let cycles = calc.schedule.cycles;
            let speed = calc.control.cpu_speed;
            let serial = calc.serial_flash.is_some();
            for byte in 0..REGISTER_BYTES {
                let port = LCD_CONTROL_PORT + byte as u16;
                calc.lcd.write(
                    port,
                    (value >> (8 * byte)) as u8,
                    speed,
                    serial,
                    &mut calc.schedule,
                    &calc.ram,
                );
            }
            calc.schedule.cycles = cycles;
        }
        _ => {}
    }
}

fn label(text: &'static str, width: f32) -> Div {
    div()
        .flex_none()
        .w(px(width))
        .text_color(rgb(COLOR_MUTED))
        .child(text)
}

fn section(title: &'static str) -> Div {
    div().pt(px(6.0)).text_color(rgb(COLOR_MUTED)).child(title)
}

pub fn hardware(view: &DebuggerView, snapshot: &Snapshot, cx: &mut Context<DebuggerView>) -> Div {
    let mut list = div().flex().flex_col().gap(px(3.0));
    list = list.child(section("Timers, click a value to edit"));
    let mut heading = row().child(label("", NAME_WIDTH));
    for column in TIMER_COLUMNS {
        heading = heading.child(label(column, VALUE_WIDTH).pl(px(EDIT_PADDING)));
    }
    list = list.child(heading);
    for timer in 0..TIMER_COUNT {
        let mut line = row().child(label(["Timer 1", "Timer 2", "Timer 3"][timer], NAME_WIDTH));
        for column in 0..REGISTERS_PER_TIMER {
            let index = timer * REGISTERS_PER_TIMER + column;
            line = line.child(div().flex_none().w(px(VALUE_WIDTH)).child(editable(
                view,
                format!("timer-{index}"),
                Target::TimerRegister(index),
                format!("{:08X}", snapshot.dock.timer_registers[index]),
                cx,
            )));
        }
        list = list.child(line);
    }
    list = list.child(row().child(label("Control", NAME_WIDTH)).child(editable(
        view,
        "timer-control".to_string(),
        Target::TimerRegister(TIMER_CONTROL),
        format!("{:08X}", snapshot.dock.timer_registers[TIMER_CONTROL]),
        cx,
    )));
    list = list.child(section("LCD controller"));
    for (index, name) in LCD_NAMES.iter().enumerate() {
        list = list.child(row().child(label(name, NAME_WIDTH)).child(editable(
            view,
            format!("lcd-{index}"),
            Target::LcdRegister(index),
            format!("{:08X}", snapshot.dock.lcd_registers[index]),
            cx,
        )));
    }
    list = list.child(section("Other"));
    for (name, value) in &snapshot.dock.peripherals {
        list = list.child(row().child(label(name, NAME_WIDTH)).child(value.clone()));
    }
    list
}
