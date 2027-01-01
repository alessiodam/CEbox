use crate::{
    coprocessor::CLOCK_RATE,
    state::{Persist, Reader, StateError, Writer},
};

const NEVER: u64 = u64::MAX;
const COMPARES: usize = 2;
const FLAG_OVERFLOW: u8 = 1 << 0;
const FLAG_COMPARE: u8 = 1 << 4;
const SOFTWARE_RESET: u32 = 1 << 0;
const ENABLE: u32 = 1 << 1;
const MODE_BYTE: u32 = 1;
const MODE_WORD: u32 = 2;
const WAVE_MATCH: u32 = 1;
const PRESCALERS: [u64; 8] = [1, 2, 4, 8, 16, 64, 256, 1024];
const ONE_SHOT: u8 = 1 << 2;
const COMMAND_RETRIGGER: u8 = 1;
const COMMAND_STOP: u8 = 2;
const STATUS_STOPPED: u32 = 1 << 3;
const DEFAULT_PERIOD: u8 = 0xFF;

#[derive(Clone, Debug, Default)]
pub struct Counter {
    pub running: bool,
    pub value: u64,
    origin: u64,
    fraction: u64,
}

pub struct Crossings {
    pub wrapped: bool,
    pub matched: [bool; COMPARES],
}

impl Counter {
    pub fn start(&mut self, now: u64) {
        self.origin = now;
        self.fraction = 0;
        self.running = true;
    }

    pub fn advance(
        &mut self,
        now: u64,
        rate: u64,
        top: u64,
        compares: [u64; COMPARES],
    ) -> Crossings {
        let mut crossings = Crossings {
            wrapped: false,
            matched: [false; COMPARES],
        };
        if !self.running {
            return crossings;
        }
        let elapsed = now.saturating_sub(self.origin);
        self.origin = now;
        if elapsed == 0 || rate == 0 {
            return crossings;
        }
        let total = u128::from(elapsed) * u128::from(rate) + u128::from(self.fraction);
        let ticks = total / u128::from(CLOCK_RATE);
        self.fraction = (total % u128::from(CLOCK_RATE)) as u64;
        let period = u128::from(top) + 1;
        let end = u128::from(self.value) + ticks;
        crossings.wrapped = end >= period;
        for (matched, compare) in crossings.matched.iter_mut().zip(compares) {
            let compare = u128::from(compare);
            *matched = compare < period
                && ((compare > u128::from(self.value) && compare <= end)
                    || (crossings.wrapped && compare + period <= end));
        }
        self.value = (end % period) as u64;
        crossings
    }

    pub fn cycles_to(&self, target: u64, rate: u64, top: u64) -> u64 {
        if !self.running || rate == 0 || target > top + 1 {
            return NEVER;
        }
        let ticks = if target > self.value {
            target - self.value
        } else {
            target + (top + 1).saturating_sub(self.value)
        };
        let needed = u128::from(ticks) * u128::from(CLOCK_RATE);
        let cycles = needed
            .saturating_sub(u128::from(self.fraction))
            .div_ceil(u128::from(rate));
        u64::try_from(cycles).map_or(NEVER, |cycles| self.origin.saturating_add(cycles.max(1)))
    }
}

impl Persist for Counter {
    fn save(&self, writer: &mut Writer) {
        writer.bool(self.running);
        writer.u64(self.value);
        writer.u64(self.origin);
        writer.u64(self.fraction);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.running = reader.bool()?;
        self.value = reader.u64()? & u64::from(u32::MAX);
        self.origin = reader.u64()?;
        self.fraction = reader.u64()? % CLOCK_RATE;
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Timer {
    control: u16,
    read_request: u16,
    control_b: u8,
    control_c: u8,
    debug: u8,
    events: u16,
    interrupts: u8,
    flags: u8,
    period: u8,
    compares: [u32; COMPARES],
    counter: Counter,
}

fn merge(old: u32, value: u32, mask: u32) -> u32 {
    old & !mask | value & mask
}

impl Timer {
    pub fn new() -> Timer {
        Timer {
            control: 0,
            read_request: 0,
            control_b: 0,
            control_c: 0,
            debug: 0,
            events: 0,
            interrupts: 0,
            flags: 0,
            period: DEFAULT_PERIOD,
            compares: [0; COMPARES],
            counter: Counter::default(),
        }
    }

    fn mode(&self) -> u32 {
        u32::from(self.control >> 2 & 3)
    }

    fn width_mask(&self) -> u32 {
        match self.mode() {
            MODE_BYTE => 0xFF,
            MODE_WORD => u32::MAX,
            _ => 0xFFFF,
        }
    }

    fn top(&self) -> u64 {
        if u32::from(self.control >> 5) & WAVE_MATCH != 0 {
            u64::from(self.compares[0])
        } else if self.mode() == MODE_BYTE {
            u64::from(self.period)
        } else {
            u64::from(self.width_mask())
        }
    }

    fn rate(&self, clock: u64) -> u64 {
        clock / PRESCALERS[usize::from(self.control >> 8 & 7)]
    }

    pub fn interrupt(&self) -> bool {
        self.flags & self.interrupts != 0
    }

    pub fn service(&mut self, now: u64, clock: u64) {
        let crossings = self.counter.advance(
            now,
            self.rate(clock),
            self.top(),
            self.compares.map(u64::from),
        );
        if crossings.wrapped {
            self.flags |= FLAG_OVERFLOW;
            if self.control_b & ONE_SHOT != 0 {
                self.counter.running = false;
                self.counter.value = 0;
            }
        }
        for (index, matched) in crossings.matched.iter().enumerate() {
            if *matched {
                self.flags |= FLAG_COMPARE << index;
            }
        }
    }

    pub fn next_event(&self, clock: u64) -> u64 {
        let wanted = self.interrupts & !self.flags;
        let rate = self.rate(clock);
        let top = self.top();
        let mut next = NEVER;
        if wanted & FLAG_OVERFLOW != 0 || self.control_b & ONE_SHOT != 0 {
            next = self.counter.cycles_to(top + 1, rate, top);
        }
        for (index, compare) in self.compares.iter().enumerate() {
            if wanted & FLAG_COMPARE << index != 0 && u64::from(*compare) <= top {
                next = next.min(self.counter.cycles_to(u64::from(*compare), rate, top));
            }
        }
        next
    }

    pub fn read(&self, offset: u32) -> Option<u32> {
        Some(match offset {
            0x00 => u32::from(self.control) | u32::from(self.read_request) << 16,
            0x04 => (u32::from(self.control_b) * 0x101) | (u32::from(self.control_c) << 16),
            0x08 => u32::from(self.debug) | u32::from(self.events) << 16,
            0x0C => {
                let stopped = if self.counter.running {
                    0
                } else {
                    STATUS_STOPPED
                };
                (u32::from(self.interrupts) * 0x101) | (u32::from(self.flags) << 16) | stopped << 24
            }
            0x10 => self.counter.value as u32,
            0x14 if self.mode() == MODE_BYTE => u32::from(self.period),
            0x18 => match self.mode() {
                MODE_BYTE => self.compares[0] | self.compares[1] << 8,
                MODE_WORD => self.compares[0],
                _ => self.compares[0] | self.compares[1] << 16,
            },
            0x1C if self.mode() == MODE_WORD => self.compares[1],
            _ => return None,
        })
    }

    pub fn write(&mut self, offset: u32, value: u32, mask: u32, now: u64) -> bool {
        match offset {
            0x00 => {
                let was_enabled = u32::from(self.control) & ENABLE != 0;
                let control = merge(u32::from(self.control), value, mask);
                if control & SOFTWARE_RESET != 0 {
                    *self = Timer::new();
                    return true;
                }
                self.control = control as u16;
                self.read_request =
                    merge(u32::from(self.read_request), value >> 16, mask >> 16) as u16;
                let enabled = control & ENABLE != 0;
                if enabled && !was_enabled {
                    self.counter.start(now);
                } else if !enabled {
                    self.counter.running = false;
                }
            }
            0x04 => {
                let value = value & mask;
                self.control_b &= !(value as u8);
                self.control_b |= (value >> 8) as u8;
                self.control_c = merge(u32::from(self.control_c), value >> 16, mask >> 16) as u8;
                match self.control_b >> 6 {
                    COMMAND_RETRIGGER => {
                        self.counter.value = 0;
                        if u32::from(self.control) & ENABLE != 0 {
                            self.counter.start(now);
                        }
                    }
                    COMMAND_STOP => self.counter.running = false,
                    _ => {}
                }
                self.control_b &= 0x3F;
            }
            0x08 => {
                self.debug = merge(u32::from(self.debug), value, mask) as u8;
                self.events = merge(u32::from(self.events), value >> 16, mask >> 16) as u16;
            }
            0x0C => {
                let value = value & mask;
                self.interrupts &= !(value as u8);
                self.interrupts |= (value >> 8) as u8;
                self.flags &= !((value >> 16) as u8);
            }
            0x10 => {
                self.counter.value =
                    u64::from(merge(self.counter.value as u32, value, mask) & self.width_mask());
            }
            0x14 if self.mode() == MODE_BYTE => {
                self.period = merge(u32::from(self.period), value, mask) as u8;
            }
            0x18 => match self.mode() {
                MODE_BYTE => {
                    let merged = merge(self.compares[0] | self.compares[1] << 8, value, mask);
                    self.compares = [merged & 0xFF, merged >> 8 & 0xFF];
                }
                MODE_WORD => self.compares[0] = merge(self.compares[0], value, mask),
                _ => {
                    let merged = merge(self.compares[0] | self.compares[1] << 16, value, mask);
                    self.compares = [merged & 0xFFFF, merged >> 16];
                }
            },
            0x1C if self.mode() == MODE_WORD => {
                self.compares[1] = merge(self.compares[1], value, mask);
            }
            _ => return false,
        }
        true
    }
}

impl Persist for Timer {
    fn save(&self, writer: &mut Writer) {
        writer.u16s(&[self.control, self.read_request, self.events]);
        for value in [
            self.control_b,
            self.control_c,
            self.debug,
            self.interrupts,
            self.flags,
            self.period,
        ] {
            writer.u8(value);
        }
        writer.u32s(&self.compares);
        self.counter.save(writer);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.control = reader.u16()?;
        self.read_request = reader.u16()?;
        self.events = reader.u16()?;
        self.control_b = reader.u8()? & 0x3F;
        self.control_c = reader.u8()?;
        self.debug = reader.u8()?;
        self.interrupts = reader.u8()?;
        self.flags = reader.u8()?;
        self.period = reader.u8()?;
        reader.u32s(&mut self.compares)?;
        self.counter.load(reader)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_frequency_timer_wraps_at_its_compare_value() {
        let mut timer = Timer::new();
        timer.write(0x18, 999, 0xFFFF, 0);
        timer.write(0x0C, u32::from(FLAG_COMPARE) << 8, 0xFF00, 0);
        timer.write(0x00, ENABLE | WAVE_MATCH << 5, 0xFFFF, 0);
        assert_eq!(timer.next_event(CLOCK_RATE), 999);
        timer.service(999, CLOCK_RATE);
        assert!(timer.interrupt());
        timer.service(2500, CLOCK_RATE);
        assert_eq!(timer.read(0x10), Some(500));
        assert_eq!(timer.read(0x0C).unwrap() >> 16 & 1, 1);
    }

    #[test]
    fn one_shot_timer_stops_after_the_wrap() {
        let mut timer = Timer::new();
        timer.write(0x00, MODE_BYTE << 2, 0xFFFF, 0);
        timer.write(0x04, u32::from(ONE_SHOT) << 8, 0xFF00, 0);
        timer.write(0x00, MODE_BYTE << 2 | ENABLE, 0xFFFF, 0);
        assert_eq!(timer.next_event(CLOCK_RATE), 256);
        timer.service(300, CLOCK_RATE);
        timer.service(400, CLOCK_RATE);
        assert_eq!(timer.read(0x10), Some(0));
        assert_eq!(timer.next_event(CLOCK_RATE), NEVER);
    }
}
