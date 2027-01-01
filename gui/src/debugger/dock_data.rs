use cebox_core::{
    Calc,
    basic::detokenize,
    os::{OP_COUNT, format_float},
};

use crate::{
    debugger::{
        arm_state::arm_snapshot,
        hardware::{lcd_registers, timer_registers},
        snapshot::{
            BasicSnapshot, DockData, MEMORY_COLUMNS, MEMORY_ROWS, PROFILE_ENTRIES, Request, decode,
        },
        system::{floating_stack, operator_stack},
    },
    layout::Panel,
};

fn peripherals(calc: &Calc) -> Vec<(&'static str, String)> {
    let interrupts = &calc.schedule.interrupts.banks[0];
    vec![
        (
            "CPU clock",
            format!("{} MHz", calc.schedule.cpu_rate() / 1_000_000),
        ),
        (
            "Interrupts",
            format!(
                "status {:06X} enabled {:06X}",
                interrupts.status, interrupts.enabled
            ),
        ),
        (
            "Keypad",
            format!(
                "control {:08X} status {:02X}",
                calc.keypad.control, calc.keypad.status
            ),
        ),
        ("Backlight", format!("{}", calc.backlight.brightness)),
        (
            "Flash",
            format!(
                "wait states {} mapped {:06X}",
                calc.flash_controller.wait_states, calc.flash_controller.mapped_bytes
            ),
        ),
        (
            "Protection",
            format!(
                "privileged {:06X} stack limit {:06X}",
                calc.control.privileged, calc.control.stack_limit
            ),
        ),
        (
            "Watchdog",
            format!(
                "control {:02X} count {:08X}",
                calc.watchdog.control, calc.watchdog.count
            ),
        ),
    ]
}

pub fn dock_data(calc: &Calc, request: &Request) -> DockData {
    let mut data = DockData {
        memory: calc.peek_range(request.memory_address, MEMORY_ROWS * MEMORY_COLUMNS),
        ..DockData::default()
    };
    for panel in request.panels {
        data_for(&mut data, *panel, calc, request);
    }
    data
}

fn data_for(data: &mut DockData, panel: Panel, calc: &Calc, request: &Request) {
    match panel {
        Panel::Console => {
            data.console = String::from_utf8_lossy(&calc.debug.console.output).into_owned();
        }
        Panel::Hardware => {
            data.peripherals = peripherals(calc);
            data.timer_registers = timer_registers(calc);
            data.lcd_registers = lcd_registers(calc);
        }
        Panel::System => {
            data.op_registers = (0..OP_COUNT)
                .map(|index| {
                    let bytes = calc.op_register(index);
                    let hex = bytes
                        .iter()
                        .map(|byte| format!("{byte:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let value = format_float(&bytes).unwrap_or_default();
                    (format!("OP{} {hex}", index + 1), value)
                })
                .collect();
            data.vat = calc
                .vat()
                .into_iter()
                .map(|entry| {
                    let summary = calc.variable_summary(&entry);
                    (entry, summary)
                })
                .collect();
            data.floating_stack = floating_stack(calc);
            data.operator_stack = operator_stack(calc);
        }
        Panel::Basic => {
            data.basic = calc.basic_position().map(|position| BasicSnapshot {
                source: detokenize(&position.tokens),
                line: position.line,
                breakpoints: calc
                    .debug
                    .basic_breakpoints()
                    .iter()
                    .filter(|breakpoint| breakpoint.program == position.name)
                    .map(|breakpoint| breakpoint.line)
                    .collect(),
                name: position.name,
            });
        }
        Panel::History => {
            data.history = calc
                .debug
                .history()
                .into_iter()
                .rev()
                .map(|(address, cycles)| {
                    (decode(calc, address, calc.cpu.adl, request.symbols), cycles)
                })
                .collect();
        }
        Panel::Profiler => {
            data.profile = calc
                .debug
                .profile(PROFILE_ENTRIES)
                .into_iter()
                .map(|(address, cycles)| {
                    (
                        address,
                        cycles,
                        request.symbols.name(address).map(str::to_string),
                    )
                })
                .collect();
        }
        Panel::Coprocessor => data.arm = arm_snapshot(calc, request.arm),
        _ => {}
    }
}
