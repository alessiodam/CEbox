use crate::{
    coprocessor::{CLOCK_RATE, counters::Counter},
    state::{Persist, Reader, StateError, Writer},
};

const NEVER: u64 = u64::MAX;
const WATCHDOG_ENABLE: u8 = 1 << 1;
const WATCHDOG_ALWAYS_ON: u8 = 1 << 7;
const WATCHDOG_KEY: u8 = 0xA5;
const WATCHDOG_MAX_PERIOD: u8 = 11;
const WATCHDOG_BASE_TICKS: u64 = 8;
const DEFAULT_CONFIGURATION: u8 = 0xBB;
const DEFAULT_WARNING: u8 = 0x0B;
const RTC_RESET: u32 = 1 << 0;
const RTC_ENABLE: u32 = 1 << 1;
const RTC_MATCH_CLEAR: u32 = 1 << 7;
const RTC_MODE_SHORT: u32 = 1;
const RTC_COMPARE: u8 = 1 << 0;
const RTC_SYNCED: u8 = 1 << 6;
const RTC_OVERFLOW: u8 = 1 << 7;
const RTC_MAX_PRESCALER: u32 = 10;

fn merge(old: u32, value: u32, mask: u32) -> u32 {
    old & !mask | value & mask
}

fn ticks_to_cycles(ticks: u64, rate: u64) -> u64 {
    if rate == 0 {
        NEVER
    } else {
        (ticks * CLOCK_RATE).div_ceil(rate)
    }
}

#[derive(Clone, Debug)]
pub struct ChipWatchdog {
    control: u8,
    configuration: u8,
    warning: u8,
    interrupts: u8,
    flags: u8,
    started: u64,
    pub bitten: bool,
}

impl ChipWatchdog {
    pub fn new() -> ChipWatchdog {
        ChipWatchdog {
            control: 0,
            configuration: DEFAULT_CONFIGURATION,
            warning: DEFAULT_WARNING,
            interrupts: 0,
            flags: 0,
            started: 0,
            bitten: false,
        }
    }

    fn running(&self) -> bool {
        self.control & (WATCHDOG_ENABLE | WATCHDOG_ALWAYS_ON) != 0
    }

    fn after(&self, period: u8, rate: u64) -> u64 {
        let ticks = WATCHDOG_BASE_TICKS << period.min(WATCHDOG_MAX_PERIOD);
        self.started.saturating_add(ticks_to_cycles(ticks, rate))
    }

    pub fn deadline(&self, rate: u64) -> Option<u64> {
        (self.running() && rate != 0).then(|| self.after(self.configuration & 0xF, rate))
    }

    pub fn interrupt(&self) -> bool {
        self.flags & self.interrupts != 0
    }

    pub fn next_event(&self, rate: u64) -> u64 {
        let Some(deadline) = self.deadline(rate) else {
            return NEVER;
        };
        if self.interrupts & !self.flags != 0 {
            deadline.min(self.after(self.warning, rate))
        } else {
            deadline
        }
    }

    pub fn service(&mut self, now: u64, rate: u64) {
        let Some(deadline) = self.deadline(rate) else {
            return;
        };
        if now >= self.after(self.warning, rate) {
            self.flags |= 1;
        }
        if now >= deadline {
            self.bitten = true;
        }
    }

    pub fn read(&self, offset: u32) -> Option<u32> {
        Some(match offset {
            0x0 => {
                u32::from(self.control)
                    | u32::from(self.configuration) << 8
                    | u32::from(self.warning) << 16
            }
            0x4 => {
                u32::from(self.interrupts)
                    | u32::from(self.interrupts) << 8
                    | u32::from(self.flags) << 16
            }
            0x8 => 0,
            _ => return None,
        })
    }

    pub fn write(&mut self, offset: u32, value: u32, mask: u32, now: u64) -> bool {
        match offset {
            0x0 => {
                let merged = merge(self.read(0).unwrap_or(0), value, mask);
                let was_running = self.running();
                if self.control & WATCHDOG_ALWAYS_ON == 0 {
                    self.control = merged as u8;
                }
                if !was_running {
                    self.configuration = (merged >> 8) as u8;
                    self.warning = (merged >> 16) as u8 & 0xF;
                    self.started = now;
                }
            }
            0x4 => {
                let value = value & mask;
                self.interrupts &= !(value as u8);
                self.interrupts |= (value >> 8) as u8 & 1;
                self.flags &= !((value >> 16) as u8);
            }
            0x8 => {
                if mask & 0xFF != 0 && self.running() {
                    if value as u8 == WATCHDOG_KEY {
                        self.started = now;
                    } else {
                        self.bitten = true;
                    }
                }
            }
            _ => return false,
        }
        true
    }
}

impl Persist for ChipWatchdog {
    fn save(&self, writer: &mut Writer) {
        for value in [
            self.control,
            self.configuration,
            self.warning,
            self.interrupts,
            self.flags,
        ] {
            writer.u8(value);
        }
        writer.u64(self.started);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.control = reader.u8()?;
        self.configuration = reader.u8()?;
        self.warning = reader.u8()?;
        self.interrupts = reader.u8()?;
        self.flags = reader.u8()?;
        self.started = reader.u64()?;
        Ok(())
    }
}

#[derive(Clone, Debug, Default)]
pub struct ChipClock {
    control: u16,
    read_request: u16,
    events: u16,
    interrupts: u8,
    flags: u8,
    debug: u8,
    correction: u8,
    period: u16,
    compare: u32,
    counter: Counter,
}

impl ChipClock {
    fn short(&self) -> bool {
        u32::from(self.control) >> 2 & 3 == RTC_MODE_SHORT
    }

    fn top(&self) -> u64 {
        if self.short() {
            u64::from(self.period)
        } else if u32::from(self.control) & RTC_MATCH_CLEAR != 0 {
            u64::from(self.compare)
        } else {
            u64::from(u32::MAX)
        }
    }

    fn compares(&self) -> [u64; 2] {
        if self.short() {
            [
                u64::from(self.compare & 0xFFFF),
                u64::from(self.compare >> 16),
            ]
        } else {
            [u64::from(self.compare), NEVER >> 1]
        }
    }

    fn rate(&self, clock: u64) -> u64 {
        clock >> (u32::from(self.control) >> 8 & 0xF).min(RTC_MAX_PRESCALER)
    }

    pub fn interrupt(&self) -> bool {
        self.flags & self.interrupts != 0
    }

    pub fn service(&mut self, now: u64, clock: u64) {
        let crossings = self
            .counter
            .advance(now, self.rate(clock), self.top(), self.compares());
        if crossings.wrapped {
            self.flags |= RTC_OVERFLOW;
        }
        for (index, matched) in crossings.matched.iter().enumerate() {
            if *matched {
                self.flags |= RTC_COMPARE << index;
            }
        }
    }

    pub fn next_event(&self, clock: u64) -> u64 {
        let wanted = self.interrupts & !self.flags;
        let rate = self.rate(clock);
        let top = self.top();
        let mut next = NEVER;
        if wanted & RTC_OVERFLOW != 0 {
            next = self.counter.cycles_to(top + 1, rate, top);
        }
        for (index, compare) in self.compares().into_iter().enumerate() {
            if wanted & RTC_COMPARE << index != 0 && compare <= top {
                next = next.min(self.counter.cycles_to(compare, rate, top));
            }
        }
        next
    }

    pub fn read(&self, offset: u32) -> Option<u32> {
        Some(match offset {
            0x00 => u32::from(self.control) | u32::from(self.read_request) << 16,
            0x04 => {
                u32::from(self.events)
                    | u32::from(self.interrupts) << 16
                    | u32::from(self.interrupts) << 24
            }
            0x08 => u32::from(self.flags | RTC_SYNCED) | u32::from(self.debug) << 24,
            0x0C => u32::from(self.correction),
            0x10 => self.counter.value as u32,
            0x14 => u32::from(self.period),
            0x18 => self.compare,
            _ => return None,
        })
    }

    pub fn write(&mut self, offset: u32, value: u32, mask: u32, now: u64) -> bool {
        match offset {
            0x00 => {
                let control = merge(u32::from(self.control), value, mask);
                if control & RTC_RESET != 0 {
                    *self = ChipClock::default();
                    return true;
                }
                self.control = control as u16;
                self.read_request =
                    merge(u32::from(self.read_request), value >> 16, mask >> 16) as u16;
                if control & RTC_ENABLE == 0 {
                    self.counter.running = false;
                } else if !self.counter.running {
                    self.counter.start(now);
                }
            }
            0x04 => {
                self.events = merge(u32::from(self.events), value, mask) as u16;
                let value = value & mask;
                self.interrupts &= !((value >> 16) as u8);
                self.interrupts |= (value >> 24) as u8;
            }
            0x08 => {
                self.flags &= !((value & mask) as u8);
                self.debug = merge(u32::from(self.debug), value >> 24, mask >> 24) as u8;
            }
            0x0C => self.correction = merge(u32::from(self.correction), value, mask) as u8,
            0x10 => {
                self.counter.value = u64::from(merge(self.counter.value as u32, value, mask));
            }
            0x14 => self.period = merge(u32::from(self.period), value, mask) as u16,
            0x18 => self.compare = merge(self.compare, value, mask),
            _ => return false,
        }
        true
    }
}

impl Persist for ChipClock {
    fn save(&self, writer: &mut Writer) {
        writer.u16s(&[self.control, self.read_request, self.events, self.period]);
        for value in [self.interrupts, self.flags, self.debug, self.correction] {
            writer.u8(value);
        }
        writer.u32(self.compare);
        self.counter.save(writer);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.control = reader.u16()?;
        self.read_request = reader.u16()?;
        self.events = reader.u16()?;
        self.period = reader.u16()?;
        self.interrupts = reader.u8()?;
        self.flags = reader.u8()?;
        self.debug = reader.u8()?;
        self.correction = reader.u8()?;
        self.compare = reader.u32()?;
        self.counter.load(reader)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchdog_bites_after_its_period_unless_cleared() {
        let mut watchdog = ChipWatchdog::new();
        watchdog.write(0x0, 0x0002, 0xFFFF, 0);
        let rate = 1024;
        let deadline = watchdog.next_event(rate);
        assert_eq!(deadline, CLOCK_RATE / 128);
        watchdog.write(0x8, u32::from(WATCHDOG_KEY), 0xFF, 1000);
        watchdog.service(deadline, rate);
        assert!(!watchdog.bitten);
        watchdog.service(deadline + 1000, rate);
        assert!(watchdog.bitten);
    }

    #[test]
    fn a_wrong_watchdog_key_resets_at_once() {
        let mut watchdog = ChipWatchdog::new();
        watchdog.write(0x8, 0, 0xFF, 0);
        assert!(!watchdog.bitten);
        watchdog.write(0x0, 0x0002, 0xFF, 0);
        watchdog.write(0x8, 0, 0xFF, 0);
        assert!(watchdog.bitten);
    }

    #[test]
    fn clock_raises_its_compare_interrupt() {
        let mut clock = ChipClock::default();
        clock.write(0x18, 10, u32::MAX, 0);
        clock.write(0x04, 1 << 24, 0xFF00_0000, 0);
        clock.write(0x00, RTC_ENABLE, 0xFFFF, 0);
        let due = clock.next_event(1000);
        assert_eq!(due, CLOCK_RATE / 100);
        clock.service(due, 1000);
        assert!(clock.interrupt());
        assert_eq!(clock.read(0x10), Some(10));
    }
}
