use crate::state::{Persist, Reader, StateError, Writer};

const ENABLE: u32 = 1 << 0;
const INTERRUPT: u32 = 1 << 1;
const CORE_CLOCK: u32 = 1 << 2;
const WRITABLE: u32 = ENABLE | INTERRUPT | CORE_CLOCK;
const COUNT_FLAG: u32 = 1 << 16;
const COUNTER_MASK: u32 = 0xFF_FFFF;

#[derive(Clone, Debug, Default)]
pub struct SysTick {
    control: u32,
    reload: u32,
    held_value: u32,
    zero_at: u64,
    counted: bool,
}

impl SysTick {
    fn running(&self) -> bool {
        self.control & ENABLE != 0
    }

    fn period(&self) -> u64 {
        u64::from(self.reload) + 1
    }

    pub fn next_event(&self) -> Option<u64> {
        (self.running() && self.reload != 0).then_some(self.zero_at)
    }

    pub fn service(&mut self, now: u64) -> bool {
        if !self.next_event().is_some_and(|zero_at| zero_at <= now) {
            return false;
        }
        let missed = (now - self.zero_at) / self.period() + 1;
        self.zero_at += missed * self.period();
        self.counted = true;
        self.control & INTERRUPT != 0
    }

    pub fn pause(&mut self, cycles: u64) {
        self.zero_at = self.zero_at.saturating_add(cycles);
    }

    pub fn control(&mut self) -> u32 {
        let counted = std::mem::take(&mut self.counted);
        self.control | CORE_CLOCK | if counted { COUNT_FLAG } else { 0 }
    }

    pub fn set_control(&mut self, value: u32, now: u64) {
        let was_running = self.running();
        if was_running {
            self.held_value = self.value(now);
        }
        self.control = value & WRITABLE;
        if self.running() && !was_running {
            self.zero_at = now
                + if self.held_value == 0 {
                    self.period()
                } else {
                    u64::from(self.held_value)
                };
        }
    }

    pub fn reload(&self) -> u32 {
        self.reload
    }

    pub fn set_reload(&mut self, value: u32, now: u64) {
        if self.running() && self.reload == 0 {
            self.zero_at = now + u64::from(value & COUNTER_MASK) + 1;
        }
        self.reload = value & COUNTER_MASK;
    }

    pub fn value(&self, now: u64) -> u32 {
        if self.running() && self.reload != 0 {
            self.zero_at.saturating_sub(now).min(u64::from(self.reload)) as u32
        } else {
            self.held_value
        }
    }

    pub fn clear_value(&mut self, now: u64) {
        self.held_value = 0;
        self.counted = false;
        self.zero_at = now + self.period();
    }
}

impl Persist for SysTick {
    fn save(&self, writer: &mut Writer) {
        writer.u32s(&[self.control, self.reload, self.held_value]);
        writer.u64(self.zero_at);
        writer.bool(self.counted);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.control = reader.u32()? & WRITABLE;
        self.reload = reader.u32()? & COUNTER_MASK;
        self.held_value = reader.u32()? & COUNTER_MASK;
        self.zero_at = reader.u64()?;
        self.counted = reader.bool()?;
        Ok(())
    }
}
