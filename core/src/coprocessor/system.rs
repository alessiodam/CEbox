use crate::coprocessor::{
    Coprocessor, ResetCause,
    cpu::{
        EXCEPTION_EXTERNAL, EXCEPTION_NMI, EXCEPTION_PENDABLE, EXCEPTION_SYSTICK, SLEEP_DEEP,
        SLEEP_ON_EXIT,
    },
};

const TICK_CONTROL: u32 = 0x010;
const TICK_RELOAD: u32 = 0x014;
const TICK_VALUE: u32 = 0x018;
const INTERRUPT_ENABLE: u32 = 0x100;
const INTERRUPT_DISABLE: u32 = 0x180;
const INTERRUPT_PEND: u32 = 0x200;
const INTERRUPT_CLEAR: u32 = 0x280;
const PRIORITIES: u32 = 0x400;
const PRIORITIES_END: u32 = 0x420;
const PROCESSOR_ID: u32 = 0xD00;
const INTERRUPT_STATE: u32 = 0xD04;
const VECTOR_TABLE: u32 = 0xD08;
const RESET_CONTROL: u32 = 0xD0C;
const SYSTEM_CONTROL: u32 = 0xD10;
const CONFIGURATION: u32 = 0xD14;
const SUPERVISOR_PRIORITY: u32 = 0xD1C;
const SYSTEM_PRIORITY: u32 = 0xD20;
const PROCESSOR_ID_VALUE: u32 = 0x410C_C601;
const CONFIGURATION_VALUE: u32 = 0x208;
const RESET_KEY: u32 = 0x05FA;
const RESET_KEY_READ: u32 = 0xFA05;
const RESET_REQUEST: u32 = 1 << 2;
const SEND_EVENT_ON_PENDING: u32 = 1 << 4;
const PRIORITY_BITS: u8 = 0xC0;
const VECTOR_MASK: u32 = 0xFFFF_FF00;
const STATE_NMI: u32 = 1 << 31;
const STATE_PENDABLE: u32 = 1 << 28;
const STATE_PENDABLE_CLEAR: u32 = 1 << 27;
const STATE_TICK: u32 = 1 << 26;
const STATE_TICK_CLEAR: u32 = 1 << 25;
const STATE_EXTERNAL: u32 = 1 << 22;

impl Coprocessor {
    fn interrupt_state(&self) -> u32 {
        let cpu = &self.cpu;
        let pending = |exception: u8| cpu.pending >> exception & 1 != 0;
        let mut value = u32::from(cpu.exception);
        if let Some((exception, _)) = cpu.best_requested() {
            value |= u32::from(exception) << 12;
        }
        for (exception, bit) in [
            (EXCEPTION_NMI, STATE_NMI),
            (EXCEPTION_PENDABLE, STATE_PENDABLE),
            (EXCEPTION_SYSTICK, STATE_TICK),
        ] {
            if pending(exception) {
                value |= bit;
            }
        }
        if cpu.pending_interrupts() != 0 {
            value |= STATE_EXTERNAL;
        }
        value
    }

    pub(super) fn load_system(&mut self, offset: u32) -> u32 {
        if offset == TICK_CONTROL {
            return self.cpu.systick.control();
        }
        self.peek_system(offset)
    }

    pub(super) fn peek_system(&self, offset: u32) -> u32 {
        let cpu = &self.cpu;
        match offset {
            TICK_CONTROL => cpu.systick.clone().control(),
            TICK_RELOAD => cpu.systick.reload(),
            TICK_VALUE => cpu.systick.value(self.cycles),
            INTERRUPT_ENABLE | INTERRUPT_DISABLE => cpu.enabled,
            INTERRUPT_PEND | INTERRUPT_CLEAR => cpu.pending_interrupts(),
            PRIORITIES..PRIORITIES_END => cpu.priority_word((offset - PRIORITIES) as usize / 4),
            PROCESSOR_ID => PROCESSOR_ID_VALUE,
            INTERRUPT_STATE => self.interrupt_state(),
            VECTOR_TABLE => cpu.vector_table,
            RESET_CONTROL => RESET_KEY_READ << 16,
            SYSTEM_CONTROL => cpu.system_control,
            CONFIGURATION => CONFIGURATION_VALUE,
            SUPERVISOR_PRIORITY => u32::from(cpu.supervisor_priority) << 24,
            SYSTEM_PRIORITY => {
                u32::from(cpu.systick_priority) << 24 | u32::from(cpu.pendable_priority) << 16
            }
            _ => 0,
        }
    }

    pub(super) fn store_system(&mut self, offset: u32, value: u32, mask: u32) {
        let now = self.cycles;
        let cpu = &mut self.cpu;
        let value = value & mask;
        match offset {
            TICK_CONTROL => cpu.systick.set_control(value, now),
            TICK_RELOAD => cpu.systick.set_reload(value, now),
            TICK_VALUE => cpu.systick.clear_value(now),
            INTERRUPT_ENABLE => cpu.enabled |= value,
            INTERRUPT_DISABLE => cpu.enabled &= !value,
            INTERRUPT_PEND => cpu.pending |= u64::from(value) << EXCEPTION_EXTERNAL,
            INTERRUPT_CLEAR => cpu.pending &= !(u64::from(value) << EXCEPTION_EXTERNAL),
            PRIORITIES..PRIORITIES_END => {
                let index = (offset - PRIORITIES) as usize / 4;
                let merged = cpu.priority_word(index) & !mask | value;
                cpu.set_priority_word(index, merged);
            }
            INTERRUPT_STATE => {
                for (bit, exception, pending) in [
                    (STATE_NMI, EXCEPTION_NMI, true),
                    (STATE_PENDABLE, EXCEPTION_PENDABLE, true),
                    (STATE_PENDABLE_CLEAR, EXCEPTION_PENDABLE, false),
                    (STATE_TICK, EXCEPTION_SYSTICK, true),
                    (STATE_TICK_CLEAR, EXCEPTION_SYSTICK, false),
                ] {
                    if value & bit != 0 {
                        cpu.set_pending(exception, pending);
                    }
                }
            }
            VECTOR_TABLE => cpu.vector_table = value & VECTOR_MASK,
            RESET_CONTROL => {
                if value >> 16 == RESET_KEY && value & RESET_REQUEST != 0 {
                    self.restart = Some(ResetCause::Software);
                }
            }
            SYSTEM_CONTROL => {
                cpu.system_control = value & (SLEEP_ON_EXIT | SLEEP_DEEP | SEND_EVENT_ON_PENDING);
            }
            SUPERVISOR_PRIORITY => cpu.supervisor_priority = (value >> 24) as u8 & PRIORITY_BITS,
            SYSTEM_PRIORITY => {
                cpu.systick_priority = (value >> 24) as u8 & PRIORITY_BITS;
                cpu.pendable_priority = (value >> 16) as u8 & PRIORITY_BITS;
            }
            _ => {}
        }
        self.cpu.attention = true;
    }
}
