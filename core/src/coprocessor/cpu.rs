use crate::{
    coprocessor::systick::SysTick,
    state::{Persist, Reader, StateError, Writer},
};

pub const STACK_POINTER: usize = 13;
pub const LINK_REGISTER: usize = 14;
pub const PROGRAM_COUNTER: usize = 15;
pub const EXCEPTION_NMI: u8 = 2;
pub const EXCEPTION_HARD_FAULT: u8 = 3;
pub const EXCEPTION_SUPERVISOR_CALL: u8 = 11;
pub const EXCEPTION_PENDABLE: u8 = 14;
pub const EXCEPTION_SYSTICK: u8 = 15;
pub const EXCEPTION_EXTERNAL: u8 = 16;
pub const CONTROL_PROCESS_STACK: u8 = 1 << 1;
pub const SLEEP_ON_EXIT: u32 = 1 << 1;
pub const SLEEP_DEEP: u32 = 1 << 2;

const LOW_REGISTERS: usize = 13;
const INTERRUPT_COUNT: usize = 32;
const PRIORITY_MASK: u8 = 0xC0;
const CONTROL_MASK: u8 = 0x03;
const EXCEPTION_LIMIT: u8 = EXCEPTION_EXTERNAL + INTERRUPT_COUNT as u8;
const PRIORITY_IDLE: i16 = 0x100;
const PRIORITY_HARD_FAULT: i16 = -1;
const PRIORITY_NMI: i16 = -2;

#[derive(Clone, Debug, Default)]
pub struct ArmCpu {
    pub r: [u32; LOW_REGISTERS],
    pub main_stack: u32,
    pub process_stack: u32,
    pub lr: u32,
    pub pc: u32,
    pub negative: bool,
    pub zero: bool,
    pub carry: bool,
    pub overflow: bool,
    pub interrupts_masked: bool,
    pub control: u8,
    pub exception: u8,
    pub sleeping: bool,
    pub locked_up: bool,
    pub event: bool,
    pub vector_table: u32,
    pub system_control: u32,
    pub systick: SysTick,
    pub(super) active: u64,
    pub(super) pending: u64,
    pub(super) lines: u32,
    pub(super) enabled: u32,
    pub(super) priorities: [u8; INTERRUPT_COUNT],
    pub(super) supervisor_priority: u8,
    pub(super) pendable_priority: u8,
    pub(super) systick_priority: u8,
    pub(super) attention: bool,
}

impl ArmCpu {
    fn uses_process_stack(&self) -> bool {
        self.exception == 0 && self.control & CONTROL_PROCESS_STACK != 0
    }

    #[inline(always)]
    pub fn sp(&self) -> u32 {
        if self.uses_process_stack() {
            self.process_stack
        } else {
            self.main_stack
        }
    }

    #[inline(always)]
    pub fn set_sp(&mut self, value: u32) {
        let value = value & !3;
        if self.uses_process_stack() {
            self.process_stack = value;
        } else {
            self.main_stack = value;
        }
    }

    pub fn register(&self, index: usize) -> u32 {
        match index {
            STACK_POINTER => self.sp(),
            LINK_REGISTER => self.lr,
            PROGRAM_COUNTER => self.pc,
            _ => self.r.get(index).copied().unwrap_or(0),
        }
    }

    pub fn set_register(&mut self, index: usize, value: u32) {
        match index {
            STACK_POINTER => self.set_sp(value),
            LINK_REGISTER => self.lr = value,
            PROGRAM_COUNTER => self.pc = value & !1,
            _ => {
                if let Some(register) = self.r.get_mut(index) {
                    *register = value;
                }
            }
        }
    }

    pub fn flags(&self) -> u32 {
        u32::from(self.negative) << 31
            | u32::from(self.zero) << 30
            | u32::from(self.carry) << 29
            | u32::from(self.overflow) << 28
    }

    pub fn set_flags(&mut self, value: u32) {
        self.negative = value >> 31 & 1 != 0;
        self.zero = value >> 30 & 1 != 0;
        self.carry = value >> 29 & 1 != 0;
        self.overflow = value >> 28 & 1 != 0;
    }

    pub fn status(&self) -> u32 {
        self.flags() | 1 << 24 | u32::from(self.exception)
    }

    pub(super) fn priority(&self, exception: u8) -> i16 {
        match exception {
            EXCEPTION_NMI => PRIORITY_NMI,
            EXCEPTION_HARD_FAULT => PRIORITY_HARD_FAULT,
            EXCEPTION_SUPERVISOR_CALL => i16::from(self.supervisor_priority),
            EXCEPTION_PENDABLE => i16::from(self.pendable_priority),
            EXCEPTION_SYSTICK => i16::from(self.systick_priority),
            EXCEPTION_EXTERNAL..EXCEPTION_LIMIT => {
                i16::from(self.priorities[usize::from(exception - EXCEPTION_EXTERNAL)])
            }
            _ => PRIORITY_IDLE,
        }
    }

    pub(super) fn active_priority(&self) -> i16 {
        let mut active = self.active;
        let mut best = PRIORITY_IDLE;
        while active != 0 {
            best = best.min(self.priority(active.trailing_zeros() as u8));
            active &= active - 1;
        }
        best
    }

    pub(super) fn execution_priority(&self) -> i16 {
        let active = self.active_priority();
        if self.interrupts_masked {
            active.min(0)
        } else {
            active
        }
    }

    pub(super) fn requested(&self) -> u64 {
        let external = u64::from(self.lines & self.enabled) << EXCEPTION_EXTERNAL;
        let latched = self.pending
            & (u64::from(self.enabled) << EXCEPTION_EXTERNAL | ((1 << EXCEPTION_EXTERNAL) - 1));
        (latched | external) & !self.active
    }

    pub(super) fn best_requested(&self) -> Option<(u8, i16)> {
        let mut requested = self.requested();
        let mut best: Option<(u8, i16)> = None;
        while requested != 0 {
            let exception = requested.trailing_zeros() as u8;
            let priority = self.priority(exception);
            if best.is_none_or(|(_, lowest)| priority < lowest) {
                best = Some((exception, priority));
            }
            requested &= requested - 1;
        }
        best
    }

    pub(super) fn wakes(&self) -> bool {
        self.best_requested()
            .is_some_and(|(_, priority)| priority < self.active_priority())
    }

    pub(super) fn set_pending(&mut self, exception: u8, pending: bool) {
        if pending {
            self.pending |= 1 << exception;
            self.attention = true;
        } else {
            self.pending &= !(1 << exception);
        }
    }

    pub(super) fn set_lines(&mut self, lines: u32) {
        if lines == self.lines {
            return;
        }
        let rising = lines & !self.lines;
        self.lines = lines;
        self.pending |= u64::from(rising) << EXCEPTION_EXTERNAL;
        self.attention = true;
    }

    pub fn enabled_interrupts(&self) -> u32 {
        self.enabled
    }

    pub fn pending_interrupts(&self) -> u32 {
        (self.pending >> EXCEPTION_EXTERNAL) as u32 | self.lines
    }

    pub fn active_exceptions(&self) -> u64 {
        self.active
    }

    pub(super) fn priority_word(&self, index: usize) -> u32 {
        let start = index * 4;
        u32::from_le_bytes([
            self.priorities[start],
            self.priorities[start + 1],
            self.priorities[start + 2],
            self.priorities[start + 3],
        ])
    }

    pub(super) fn set_priority_word(&mut self, index: usize, value: u32) {
        for (offset, byte) in value.to_le_bytes().iter().enumerate() {
            self.priorities[index * 4 + offset] = byte & PRIORITY_MASK;
        }
        self.attention = true;
    }
}

impl Persist for ArmCpu {
    fn save(&self, writer: &mut Writer) {
        writer.u32s(&self.r);
        writer.u32s(&[
            self.main_stack,
            self.process_stack,
            self.lr,
            self.pc,
            self.flags(),
            self.vector_table,
            self.system_control,
            self.lines,
            self.enabled,
        ]);
        for value in [
            self.control,
            self.exception,
            self.supervisor_priority,
            self.pendable_priority,
            self.systick_priority,
        ] {
            writer.u8(value);
        }
        for value in [
            self.interrupts_masked,
            self.sleeping,
            self.locked_up,
            self.event,
        ] {
            writer.bool(value);
        }
        writer.u64(self.active);
        writer.u64(self.pending);
        writer.bytes(&self.priorities);
        self.systick.save(writer);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.u32s(&mut self.r)?;
        self.main_stack = reader.u32()? & !3;
        self.process_stack = reader.u32()? & !3;
        self.lr = reader.u32()?;
        self.pc = reader.u32()? & !1;
        let flags = reader.u32()?;
        self.set_flags(flags);
        self.vector_table = reader.u32()?;
        self.system_control = reader.u32()?;
        self.lines = reader.u32()?;
        self.enabled = reader.u32()?;
        self.control = reader.u8()? & CONTROL_MASK;
        self.exception = reader.choice(EXCEPTION_LIMIT, "arm exception")?;
        self.supervisor_priority = reader.u8()? & PRIORITY_MASK;
        self.pendable_priority = reader.u8()? & PRIORITY_MASK;
        self.systick_priority = reader.u8()? & PRIORITY_MASK;
        self.interrupts_masked = reader.bool()?;
        self.sleeping = reader.bool()?;
        self.locked_up = reader.bool()?;
        self.event = reader.bool()?;
        let known = (1u64 << EXCEPTION_LIMIT) - 1;
        self.active = reader.u64()? & known;
        self.pending = reader.u64()? & known;
        reader.bytes_into(&mut self.priorities, "arm priorities")?;
        for priority in &mut self.priorities {
            *priority &= PRIORITY_MASK;
        }
        self.systick.load(reader)?;
        self.attention = true;
        Ok(())
    }
}
