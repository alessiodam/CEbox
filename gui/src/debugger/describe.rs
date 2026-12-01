use cebox_core::debug::StopReason;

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
