use cebox_core::{coprocessor::ArmStop, debug::StopReason};

fn describe_arm(stop: ArmStop) -> String {
    match stop {
        ArmStop::Breakpoint { id, address } => format!("ARM breakpoint {id} at {address:08X}"),
        ArmStop::Watchpoint {
            id,
            address,
            access,
            value,
        } => format!("ARM watchpoint {id}: {access:?} {value:X} at {address:08X}"),
        ArmStop::Step => "Stepped the ARM".to_string(),
        ArmStop::Fault => "The ARM took a fault".to_string(),
        ArmStop::Reset(cause) => format!("The ARM reset: {}", cause.name()),
    }
}

pub fn describe(stop: Option<StopReason>, running: bool) -> String {
    if running {
        return "Running".to_string();
    }
    match stop {
        None | Some(StopReason::Limit) | Some(StopReason::Interrupted) => "Paused".to_string(),
        Some(StopReason::Step) => "Stepped".to_string(),
        Some(StopReason::Condition) => "Stop condition became true".to_string(),
        Some(StopReason::BasicBreakpoint { line }) => {
            format!("TI-BASIC breakpoint at line {}", line + 1)
        }
        Some(StopReason::Breakpoint { id, address }) => {
            format!("Breakpoint {id} at ${address:06X}")
        }
        Some(StopReason::Watchpoint {
            id,
            address,
            access,
            value,
        }) => format!("Watchpoint {id}: {access:?} ${value:02X} at ${address:06X}"),
        Some(StopReason::Port {
            port,
            access,
            value,
        }) => format!("Port {access:?} ${value:02X} at ${port:04X}"),
        Some(StopReason::Arm(stop)) => describe_arm(stop),
        Some(StopReason::Reset) => "Reset".to_string(),
        Some(StopReason::NonMaskableInterrupt) => "Non-maskable interrupt".to_string(),
        Some(StopReason::Software(command)) => {
            format!("Program asked for the debugger: {command:?}")
        }
    }
}

pub fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('\u{2009}');
        }
        grouped.push(digit);
    }
    grouped
}
