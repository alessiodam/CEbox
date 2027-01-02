mod adc;
mod bootloader;
mod bus;
mod clocks;
mod clockwork;
mod counters;
mod cpu;
mod debug;
mod disassembler;
mod disk;
mod dma;
mod exceptions;
mod execute;
mod image;
mod link;
mod nvm;
mod peripherals;
mod pins;
mod sercom;
mod system;
mod systick;

use std::fmt;

pub use cpu::ArmCpu;
pub use debug::{ArmBreakpoint, ArmDebugger, ArmFrame, ArmStop};
pub use disassembler::{ArmInstruction, disassemble_arm};
pub use image::ImageError;

use crate::{
    coprocessor::{
        bootloader::{APPLICATION_START, Bootloader, STAY_MAGIC, STAY_WORD_OFFSET},
        nvm::Nvm,
        peripherals::Peripherals,
    },
    state::{Persist, Reader, StateError, Writer},
};

pub const CLOCK_RATE: u64 = 48_000_000;
pub const FLASH_BYTES: usize = 0x4_0000;
pub const RAM_BYTES: usize = 0x8000;
pub const RAM_START: u32 = 0x2000_0000;

const RESTART_DELAY: u64 = CLOCK_RATE / 50;
const MAX_TIME: u64 = 1 << 62;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultKind {
    Undefined(u16),
    Breakpoint(u8),
    SupervisorCall,
    ArmState,
    BadReturn,
    Unaligned(u32),
    Bus(u32),
    WriteProtected(u32),
}

impl fmt::Display for FaultKind {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            FaultKind::Undefined(opcode) => write!(formatter, "undefined instruction {opcode:04X}"),
            FaultKind::Breakpoint(number) => write!(formatter, "bkpt #{number} without a debugger"),
            FaultKind::SupervisorCall => write!(formatter, "svc at a priority that blocks it"),
            FaultKind::ArmState => write!(formatter, "branch to an even address (ARM state)"),
            FaultKind::BadReturn => write!(formatter, "invalid exception return"),
            FaultKind::Unaligned(address) => write!(formatter, "unaligned access to {address:08X}"),
            FaultKind::Bus(address) => write!(formatter, "no memory at {address:08X}"),
            FaultKind::WriteProtected(address) => {
                write!(formatter, "write to protected register {address:08X}")
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    pub address: u32,
    pub kind: FaultKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResetCause {
    #[default]
    Power,
    External,
    Watchdog,
    Software,
}

impl ResetCause {
    pub fn name(self) -> &'static str {
        match self {
            ResetCause::Power => "power",
            ResetCause::External => "reset line",
            ResetCause::Watchdog => "watchdog",
            ResetCause::Software => "software",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArmMonitor {
    pub resets: u64,
    pub watchdog_resets: u64,
    pub faults: u64,
    pub last_fault: Option<Fault>,
    pub flash_erases: u64,
    pub flash_writes: u64,
    pub unmodelled_accesses: u64,
    pub last_unmodelled: Option<u32>,
    pub spi_frames: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmMode {
    Held,
    Bootloader,
    Running,
    Sleeping,
    LockedUp,
}

impl ArmMode {
    pub fn name(self) -> &'static str {
        match self {
            ArmMode::Held => "off",
            ArmMode::Bootloader => "bootloader",
            ArmMode::Running => "running",
            ArmMode::Sleeping => "sleeping",
            ArmMode::LockedUp => "locked up",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Coprocessor {
    pub cpu: ArmCpu,
    pub flash: Vec<u8>,
    pub ram: Vec<u8>,
    pub cycles: u64,
    pub instructions: u64,
    pub monitor: ArmMonitor,
    pub debug: ArmDebugger,
    pub reset_cause: ResetCause,
    nvm: Nvm,
    peripherals: Peripherals,
    bootloader: Option<Box<Bootloader>>,
    held: bool,
    next_event: u64,
    restart: Option<ResetCause>,
    restart_at: u64,
    serial_out: std::collections::VecDeque<u8>,
    selected: bool,
    lost_power: bool,
    pub(crate) synced: u64,
    pub(crate) due: u64,
    pub(crate) paused: bool,
}

impl Coprocessor {
    pub fn new() -> Coprocessor {
        let mut coprocessor = Coprocessor {
            cpu: ArmCpu::default(),
            flash: vec![0xFF; FLASH_BYTES],
            ram: vec![0; RAM_BYTES],
            cycles: 0,
            instructions: 0,
            monitor: ArmMonitor::default(),
            debug: ArmDebugger::default(),
            reset_cause: ResetCause::Power,
            nvm: Nvm::new(),
            peripherals: Peripherals::new(ResetCause::Power),
            bootloader: None,
            held: false,
            next_event: u64::MAX,
            restart: None,
            restart_at: u64::MAX,
            serial_out: std::collections::VecDeque::new(),
            selected: false,
            lost_power: false,
            synced: 0,
            due: 0,
            paused: false,
        };
        coprocessor.start();
        coprocessor
    }

    pub fn mode(&self) -> ArmMode {
        if self.held {
            ArmMode::Held
        } else if self.bootloader.is_some() {
            ArmMode::Bootloader
        } else if self.cpu.locked_up {
            ArmMode::LockedUp
        } else if self.cpu.sleeping {
            ArmMode::Sleeping
        } else {
            ArmMode::Running
        }
    }

    pub fn has_firmware(&self) -> bool {
        image::valid_vectors(&self.flash[APPLICATION_START as usize..], APPLICATION_START)
    }

    pub fn has_own_bootloader(&self) -> bool {
        image::valid_vectors(&self.flash, 8)
    }

    pub fn install(&mut self, image: &[u8]) -> Result<(), ImageError> {
        self.flash = image::install(image, &self.flash)?;
        self.reset(ResetCause::Power);
        Ok(())
    }

    pub fn reset(&mut self, cause: ResetCause) {
        if cause == ResetCause::Power {
            self.ram.fill(0);
        }
        let own = matches!(cause, ResetCause::Watchdog | ResetCause::Software);
        self.monitor.resets += u64::from(own);
        self.monitor.watchdog_resets += u64::from(cause == ResetCause::Watchdog);
        self.reset_cause = cause;
        self.cpu = ArmCpu::default();
        self.nvm.reset();
        self.peripherals = Peripherals::new(cause);
        self.peripherals.select(self.selected);
        self.serial_out.clear();
        self.debug.reset();
        self.restart = None;
        self.restart_at = u64::MAX;
        self.start();
    }

    fn start(&mut self) {
        self.bootloader = None;
        let vectors = if self.has_own_bootloader() {
            0
        } else {
            let stay = &mut self.ram[STAY_WORD_OFFSET..STAY_WORD_OFFSET + 4];
            let requested = stay == STAY_MAGIC.to_le_bytes();
            if requested {
                stay.fill(0);
            }
            if requested || !self.has_firmware() {
                self.bootloader = Some(Box::new(Bootloader::new()));
                self.next_event = u64::MAX;
                return;
            }
            APPLICATION_START
        };
        self.cpu.vector_table = vectors;
        self.cpu.set_sp(self.flash_word(vectors));
        self.cpu.lr = u32::MAX;
        self.cpu.pc = self.flash_word(vectors + 4) & !1;
        self.refresh();
    }

    fn flash_word(&self, address: u32) -> u32 {
        let start = address as usize;
        self.flash.get(start..start + 4).map_or(0, |bytes| {
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        })
    }

    fn refresh(&mut self) {
        self.peripherals.arrange_dma(self.cycles);
        self.next_event = self
            .peripherals
            .next_event()
            .min(self.cpu.systick.next_event().unwrap_or(u64::MAX));
        self.cpu
            .set_lines(self.peripherals.lines() | self.nvm_line());
    }

    fn nvm_line(&self) -> u32 {
        u32::from(self.nvm.interrupt()) << 5
    }

    fn service(&mut self) {
        if self.cpu.systick.service(self.cycles) {
            self.cpu.set_pending(cpu::EXCEPTION_SYSTICK, true);
        }
        if let Some(byte) = self.peripherals.service(self.cycles) {
            self.send_serial(byte);
        }
        if self.peripherals.watchdog_bitten() {
            self.restart = Some(ResetCause::Watchdog);
        }
        self.run_dma();
        self.refresh();
    }

    fn rest(&mut self, target: u64) {
        let until = target.min(self.next_event).max(self.cycles);
        if self.deep_sleep() {
            self.cpu.systick.pause(until - self.cycles);
        }
        self.cycles = until;
    }

    pub(crate) fn run_to(&mut self, target: u64) -> Option<ArmStop> {
        while self.cycles < target {
            if self.bootloader.is_some() {
                self.cycles = target.min(self.restart_at).max(self.cycles);
                if self.cycles >= self.restart_at {
                    self.reset(ResetCause::Software);
                }
                continue;
            }
            if self.cycles >= self.next_event {
                self.service();
            }
            if let Some(cause) = self.restart.take() {
                self.reset(cause);
                if self.debug.stop_on_reset {
                    return Some(ArmStop::Reset(cause));
                }
                continue;
            }
            if self.cpu.attention {
                if self.cpu.sleeping && self.cpu.wakes() {
                    self.cpu.sleeping = false;
                }
                if !self.cpu.locked_up {
                    self.take_exception();
                }
            }
            if self.cpu.sleeping || self.cpu.locked_up {
                self.rest(target);
                continue;
            }
            if self.debug.watching() {
                if let Some(stop) = self.debug.before(self.cpu.pc) {
                    return Some(stop);
                }
                self.step();
                if let Some(stop) = self.debug.after() {
                    return Some(stop);
                }
            } else {
                self.step();
            }
        }
        None
    }

    fn reboot_when_updated(&mut self) {
        if self.restart_at == u64::MAX
            && self
                .bootloader
                .as_ref()
                .is_some_and(|bootloader| bootloader.finished && bootloader.idle())
        {
            self.restart_at = self.cycles + RESTART_DELAY;
        }
    }
}

impl Default for Coprocessor {
    fn default() -> Coprocessor {
        Coprocessor::new()
    }
}

impl Persist for Coprocessor {
    fn save(&self, writer: &mut Writer) {
        writer.bytes(&self.flash);
        writer.bytes(&self.ram);
        writer.u64(self.cycles);
        writer.u64(self.instructions);
        writer.u64(self.synced);
        writer.u64(self.due);
        writer.bool(self.lost_power);
        writer.bool(self.held);
        writer.bool(self.selected);
        writer.u8(self.reset_cause as u8);
        writer.u64(self.restart_at);
        writer.usize(self.serial_out.len());
        for byte in &self.serial_out {
            writer.u8(*byte);
        }
        self.cpu.save(writer);
        self.nvm.save(writer);
        self.peripherals.save(writer);
        writer.bool(self.bootloader.is_some());
        if let Some(bootloader) = &self.bootloader {
            bootloader.save(writer);
        }
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.bytes_into(&mut self.flash, "arm flash")?;
        reader.bytes_into(&mut self.ram, "arm ram")?;
        self.cycles = reader.u64()?;
        self.instructions = reader.u64()?;
        self.synced = reader.u64()?;
        self.due = reader.u64()?;
        self.lost_power = reader.bool()?;
        if self.cycles > MAX_TIME || self.due > MAX_TIME {
            return Err(StateError::Invalid("arm time"));
        }
        self.held = reader.bool()?;
        self.selected = reader.bool()?;
        self.reset_cause = match reader.choice(4, "arm reset cause")? {
            0 => ResetCause::Power,
            1 => ResetCause::External,
            2 => ResetCause::Watchdog,
            _ => ResetCause::Software,
        };
        self.restart_at = reader.u64()?;
        self.serial_out.clear();
        for _ in 0..reader.usize(link::MAX_SERIAL_BYTES, "arm serial output")? {
            self.serial_out.push_back(reader.u8()?);
        }
        self.cpu.load(reader)?;
        self.nvm.load(reader)?;
        self.peripherals.load(reader)?;
        self.bootloader = if reader.bool()? {
            let mut bootloader = Box::new(Bootloader::new());
            bootloader.load(reader)?;
            Some(bootloader)
        } else {
            None
        };
        self.next_event = self.cycles;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
