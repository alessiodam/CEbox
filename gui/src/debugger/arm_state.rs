use cebox_core::{
    Calc,
    coprocessor::{ArmBreakpoint, ArmFrame, ArmInstruction, ArmMode, Coprocessor, disassemble_arm},
    debug::{AccessMask, RunLimit},
};

use crate::{
    debugger::{DebuggerView, STEP_LIMIT_CYCLES, Step},
    emulator::Machine,
};

pub const ARM_REGISTERS: [&str; 16] = [
    "R0", "R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9", "R10", "R11", "R12", "SP", "LR",
    "PC",
];
pub const ARM_LISTING_LINES: usize = 32;
pub const ARM_MEMORY_ROWS: usize = 12;
pub const ARM_MEMORY_COLUMNS: usize = 16;
pub const ARM_LINE_MASK: u32 = !0xF;
const THUMB_MASK: u32 = !1;
const RAM_START: u32 = 0x2000_0000;

pub struct ArmView {
    pub listing: Option<u32>,
    pub memory: u32,
}

impl Default for ArmView {
    fn default() -> ArmView {
        ArmView {
            listing: None,
            memory: RAM_START,
        }
    }
}

pub struct ArmSnapshot {
    pub mode: ArmMode,
    pub firmware: bool,
    pub pc: u32,
    pub registers: [u32; ARM_REGISTERS.len()],
    pub flags: [(&'static str, bool); 4],
    pub details: Vec<(&'static str, String)>,
    pub listing: Vec<ArmInstruction>,
    pub memory: Vec<Option<u8>>,
    pub breakpoints: Vec<ArmBreakpoint>,
    pub frames: Vec<ArmFrame>,
    pub stop_on_fault: bool,
    pub stop_on_reset: bool,
}

fn details(chip: &Coprocessor) -> Vec<(&'static str, String)> {
    let monitor = &chip.monitor;
    let mut details = vec![
        ("PSR", format!("{:08X}", chip.cpu.status())),
        ("Cycles", chip.cycles.to_string()),
        ("Instructions", chip.instructions.to_string()),
        ("SPI bytes", monitor.spi_frames.to_string()),
        (
            "Flash",
            format!(
                "{} erases, {} writes",
                monitor.flash_erases, monitor.flash_writes
            ),
        ),
        (
            "Interrupts",
            format!(
                "enabled {:08X}, pending {:08X}",
                chip.cpu.enabled_interrupts(),
                chip.cpu.pending_interrupts()
            ),
        ),
        (
            "Resets",
            format!(
                "{} ({} watchdog), last: {}",
                monitor.resets,
                monitor.watchdog_resets,
                chip.reset_cause.name()
            ),
        ),
        ("Faults", monitor.faults.to_string()),
    ];
    if let Some(fault) = monitor.last_fault {
        details.push((
            "Last fault",
            format!("{} at {:08X}", fault.kind, fault.address),
        ));
    }
    if let Some(address) = monitor.last_unmodelled {
        details.push((
            "Not emulated",
            format!(
                "{} accesses, last {address:08X}",
                monitor.unmodelled_accesses
            ),
        ));
    }
    details
}

pub fn arm_snapshot(calc: &Calc, view: &ArmView) -> Option<ArmSnapshot> {
    let chip = calc.coprocessor.as_deref()?;
    let read = |address| chip.peek_half(address);
    let mut address = view.listing.unwrap_or(chip.cpu.pc) & THUMB_MASK;
    let mut listing = Vec::with_capacity(ARM_LISTING_LINES);
    for _ in 0..ARM_LISTING_LINES {
        let instruction = disassemble_arm(&read, address);
        address = address.wrapping_add(u32::from(instruction.length));
        listing.push(instruction);
    }
    Some(ArmSnapshot {
        mode: chip.mode(),
        firmware: chip.has_firmware(),
        pc: chip.cpu.pc,
        registers: std::array::from_fn(|index| chip.cpu.register(index)),
        flags: [
            ("N", chip.cpu.negative),
            ("Z", chip.cpu.zero),
            ("C", chip.cpu.carry),
            ("V", chip.cpu.overflow),
        ],
        details: details(chip),
        listing,
        memory: (0..(ARM_MEMORY_ROWS * ARM_MEMORY_COLUMNS) as u32)
            .map(|offset| chip.peek(view.memory.wrapping_add(offset)))
            .collect(),
        breakpoints: chip
            .debug
            .breakpoints()
            .iter()
            .filter(|breakpoint| !breakpoint.temporary)
            .cloned()
            .collect(),
        frames: chip.debug.frames.clone(),
        stop_on_fault: chip.debug.stop_on_fault,
        stop_on_reset: chip.debug.stop_on_reset,
    })
}

impl DebuggerView {
    pub fn with_chip(&self, action: impl FnOnce(&mut Coprocessor)) {
        self.act(|machine: &mut Machine| {
            if let Some(chip) = machine.calc.coprocessor.as_deref_mut() {
                action(chip);
            }
        });
    }

    pub fn step_arm(&mut self, step: Step) {
        self.message = None;
        let mut active = false;
        self.act(|machine| {
            active =
                machine.calc.coprocessor.as_ref().is_some_and(|chip| {
                    matches!(chip.mode(), ArmMode::Running | ArmMode::Sleeping)
                });
            if !active {
                return;
            }
            if machine.running {
                machine.pause(None);
            }
            let limit = RunLimit::cycles(STEP_LIMIT_CYCLES);
            let reason = match step {
                Step::Over => machine.calc.step_arm_over(limit),
                Step::Out => machine.calc.step_arm_out(limit),
                _ => machine.calc.step_arm(1, limit),
            };
            machine.pause(Some(reason));
        });
        if active {
            self.arm.listing = None;
        } else {
            self.message = Some("The coprocessor is not running any code".to_string());
        }
    }

    pub fn toggle_arm_breakpoint(&mut self, address: u32) {
        self.with_chip(|chip| {
            let existing = chip
                .debug
                .breakpoints()
                .iter()
                .find(|breakpoint| {
                    breakpoint.start == address && breakpoint.mask == AccessMask::EXECUTE
                })
                .map(|breakpoint| breakpoint.id);
            match existing {
                Some(id) => {
                    chip.debug.remove_breakpoint(id);
                }
                None => {
                    chip.debug
                        .add_breakpoint(address, address, AccessMask::EXECUTE);
                }
            }
        });
    }
}
