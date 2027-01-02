use crate::{
    interrupt::Interrupts,
    state::{Persist, Reader, StateError, Writer},
};

pub const BASE_RATE: u64 = 7_680_000_000;
pub const SIGNAL_RESET: u8 = 1 << 1;
pub const SIGNAL_ON_KEY: u8 = 1 << 2;
pub const SIGNAL_ANY_KEY: u8 = 1 << 3;

const DEFAULT_CPU_RATE: u64 = 48_000_000;
const CLOCK_RATES: [u64; CLOCK_COUNT] = [
    DEFAULT_CPU_RATE,
    60,
    24_000_000,
    12_000_000,
    6_000_000,
    32_768,
    10_000_000,
    3_000_000,
    48_000_000,
];
const CLOCK_COUNT: usize = 9;
const EVENT_COUNT: usize = 15;

const CLOCKS: [Clock; CLOCK_COUNT] = [
    Clock::Cpu,
    Clock::Frame,
    Clock::Mhz24,
    Clock::Mhz12,
    Clock::Mhz6,
    Clock::Khz32,
    Clock::Panel,
    Clock::Mhz3,
    Clock::Mhz48,
];
const CPU_RATES: [u64; 4] = [6_000_000, 12_000_000, 24_000_000, 48_000_000];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Clock {
    Cpu,
    Frame,
    Mhz24,
    Mhz12,
    Mhz6,
    Khz32,
    Panel,
    Mhz3,
    Mhz48,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    Second,
    Frame,
    Watchdog,
    TimerDelay,
    Timer1,
    Timer2,
    Timer3,
    OsTimer,
    Keypad,
    Lcd,
    Rtc,
    Usb,
    Spi,
    Uart,
    Panel,
}

pub const EVENTS: [Event; EVENT_COUNT] = [
    Event::Second,
    Event::Frame,
    Event::Watchdog,
    Event::TimerDelay,
    Event::Timer1,
    Event::Timer2,
    Event::Timer3,
    Event::OsTimer,
    Event::Keypad,
    Event::Lcd,
    Event::Rtc,
    Event::Usb,
    Event::Spi,
    Event::Uart,
    Event::Panel,
];

const EVENT_CLOCKS: [Clock; EVENT_COUNT] = [
    Clock::Khz32,
    Clock::Frame,
    Clock::Cpu,
    Clock::Cpu,
    Clock::Cpu,
    Clock::Cpu,
    Clock::Cpu,
    Clock::Khz32,
    Clock::Mhz6,
    Clock::Mhz24,
    Clock::Khz32,
    Clock::Mhz12,
    Clock::Mhz24,
    Clock::Mhz3,
    Clock::Panel,
];

#[derive(Clone, Copy, Debug)]
struct Item {
    timestamp: u64,
    active: bool,
    clock: Clock,
}

#[derive(Clone, Debug)]
pub struct Schedule {
    pub cycles: u64,
    pub base_cycles: u64,
    pub next: u64,
    pub interrupts: Interrupts,
    pub nmi: bool,
    pub ief1: bool,
    pub ei_pending: bool,
    pub ei_cycle: u64,
    pub signals: u8,
    units: [u64; CLOCK_COUNT],
    items: [Item; EVENT_COUNT],
    next_event: Event,
    next_event_cycle: u64,
    dma: Item,
    pub last_memory: u64,
}

const IDLE_DMA: Item = Item {
    timestamp: 0,
    active: false,
    clock: Clock::Mhz48,
};

fn div_ceil(value: u64, unit: u64) -> u64 {
    value.div_ceil(unit)
}

impl Schedule {
    pub fn new() -> Schedule {
        let mut units = [0; CLOCK_COUNT];
        for (unit, rate) in units.iter_mut().zip(CLOCK_RATES) {
            *unit = BASE_RATE / rate;
        }
        Schedule {
            cycles: 0,
            base_cycles: 0,
            next: 0,
            interrupts: Interrupts::default(),
            nmi: false,
            ief1: false,
            ei_pending: false,
            ei_cycle: 0,
            signals: SIGNAL_ON_KEY | SIGNAL_ANY_KEY,
            units,
            items: [Item {
                timestamp: 0,
                active: false,
                clock: Clock::Cpu,
            }; EVENT_COUNT],
            next_event: Event::Second,
            next_event_cycle: 0,
            dma: IDLE_DMA,
            last_memory: 0,
        }
    }

    pub fn reset(&mut self) {
        self.reset_from(0, 1);
    }

    pub fn reset_carrying_cycles(&mut self) {
        let start = self.second_start() / self.unit(Clock::Cpu);
        let carried = self.cycles.saturating_sub(start);
        self.reset_from(carried, 0);
    }

    fn reset_from(&mut self, carried_cycles: u64, frame_ticks: u64) {
        for (unit, rate) in self.units.iter_mut().zip(CLOCK_RATES) {
            *unit = BASE_RATE / rate;
        }
        for (item, clock) in self.items.iter_mut().zip(EVENT_CLOCKS) {
            *item = Item {
                timestamp: 0,
                active: false,
                clock,
            };
        }
        self.cycles = carried_cycles;
        self.base_cycles = 0;
        self.dma = IDLE_DMA;
        self.last_memory = 0;
        self.items[Event::Second as usize].timestamp = BASE_RATE;
        self.items[Event::Second as usize].active = true;
        self.update_next(Event::Second);
        self.set(Event::Frame, frame_ticks);
    }

    pub fn total_cycles(&self) -> u64 {
        self.base_cycles.wrapping_add(self.cycles)
    }

    pub fn unit(&self, clock: Clock) -> u64 {
        self.units[clock as usize]
    }

    pub fn cpu_rate(&self) -> u64 {
        BASE_RATE / self.unit(Clock::Cpu)
    }

    fn now(&self) -> u64 {
        self.cycles * self.unit(Clock::Cpu)
    }

    pub fn now_timestamp(&self) -> u64 {
        self.now()
    }

    pub fn timestamp_of(&self, event: Event) -> u64 {
        self.items[event as usize].timestamp
    }

    #[inline]
    pub fn memory_access_quiet(&self) -> bool {
        let now = self.now();
        now >= self.last_memory && !(self.dma.active && now >= self.dma.timestamp)
    }

    #[inline]
    pub fn quiet_memory_access(&mut self, duration: u64) {
        self.cycles += duration;
        self.last_memory = self.now();
    }

    pub fn dma_timestamp(&self) -> Option<u64> {
        self.dma.active.then_some(self.dma.timestamp)
    }

    pub fn dma_take(&mut self) {
        self.dma.active = false;
    }

    pub fn dma_repeat(&mut self, ticks: u64) {
        self.dma.timestamp += ticks * self.unit(Clock::Mhz48);
        self.dma.active = true;
    }

    pub fn dma_repeat_relative(&mut self, base: Event, offset: u64, ticks: u64) {
        self.dma.timestamp = self.relative_timestamp(Clock::Mhz48, base, offset, ticks);
        self.dma.active = true;
    }

    fn relative_timestamp(&self, clock: Clock, base: Event, offset: u64, ticks: u64) -> u64 {
        let unit = self.unit(clock);
        let base_item = self.items[base as usize];
        let base_unit = self.unit(base_item.clock);
        let mut base_timestamp = base_item.timestamp + offset * base_unit;
        let mut ticks = ticks;
        if unit != base_unit {
            let start = self.second_start();
            ticks += div_ceil(base_timestamp.saturating_sub(start), unit);
            base_timestamp = start;
        }
        base_timestamp + ticks * unit
    }

    pub fn next_event_id(&self) -> Event {
        self.next_event
    }

    pub fn event_due(&self) -> bool {
        self.next_event_cycle <= self.cycles
    }

    #[inline]
    pub fn event_due_after(&self, cycles: u64) -> bool {
        self.next_event_cycle <= self.cycles + cycles
    }

    pub fn restore_next(&mut self) {
        self.next = if self.nmi || (self.ief1 && self.interrupts.pending()) || self.signals != 0 {
            0
        } else if self.ei_pending {
            self.ei_cycle
        } else {
            self.next_event_cycle
        };
    }

    pub fn set_interrupt(&mut self, mask: u32, set: bool) {
        self.interrupts.set(mask, set);
    }

    pub fn pulse_interrupt(&mut self, mask: u32) {
        self.interrupts.set(mask, true);
        self.interrupts.set(mask, false);
    }

    pub fn trigger_nmi(&mut self) {
        self.nmi = true;
        self.restore_next();
    }

    pub fn crash(&mut self) {
        self.signals |= SIGNAL_RESET;
    }

    fn update_next(&mut self, event: Event) {
        self.next_event = event;
        self.next_event_cycle = self.cycle(event);
        self.restore_next();
    }

    fn update_events(&mut self) {
        let mut next = Event::Second;
        for event in EVENTS {
            let item = self.items[event as usize];
            if item.active && item.timestamp < self.items[next as usize].timestamp {
                next = event;
            }
        }
        self.update_next(next);
    }

    fn schedule(&mut self, event: Event, timestamp: u64) {
        let item = &mut self.items[event as usize];
        item.timestamp = timestamp;
        item.active = true;
        if event == self.next_event {
            self.update_events();
        } else if timestamp < self.items[self.next_event as usize].timestamp {
            self.update_next(event);
        }
    }

    fn second_start(&self) -> u64 {
        self.items[Event::Second as usize].timestamp - BASE_RATE
    }

    pub fn set(&mut self, event: Event, ticks: u64) {
        let unit = self.unit(self.items[event as usize].clock);
        let start = self.second_start();
        let ticks = ticks + self.now().saturating_sub(start) / unit;
        self.schedule(event, start + ticks * unit);
    }

    pub fn repeat(&mut self, event: Event, ticks: u64) {
        let item = self.items[event as usize];
        self.schedule(event, item.timestamp + ticks * self.unit(item.clock));
    }

    pub fn repeat_relative(&mut self, event: Event, base: Event, offset: u64, ticks: u64) {
        let clock = self.items[event as usize].clock;
        let timestamp = self.relative_timestamp(clock, base, offset, ticks);
        self.schedule(event, timestamp);
    }

    pub fn clear(&mut self, event: Event) {
        let item = &mut self.items[event as usize];
        if item.active {
            item.active = false;
            if event == self.next_event {
                self.update_events();
            }
        }
    }

    pub fn active(&self, event: Event) -> bool {
        self.items[event as usize].active
    }

    fn cycle(&self, event: Event) -> u64 {
        div_ceil(self.items[event as usize].timestamp, self.unit(Clock::Cpu))
    }

    pub fn ticks_remaining(&self, event: Event) -> u64 {
        let item = self.items[event as usize];
        div_ceil(
            item.timestamp.saturating_sub(self.now()),
            self.unit(item.clock),
        )
    }

    pub fn ticks_remaining_relative(&self, event: Event, base: Event, offset: u64) -> u64 {
        let item = self.items[event as usize];
        let base_item = self.items[base as usize];
        let base_timestamp = base_item.timestamp + offset * self.unit(base_item.clock);
        div_ceil(
            item.timestamp.saturating_sub(base_timestamp),
            self.unit(item.clock),
        )
    }

    pub fn set_item_clock(&mut self, event: Event, clock: Clock) {
        let item = self.items[event as usize];
        if item.active && self.unit(clock) != self.unit(item.clock) {
            let ticks = self.ticks_remaining(event);
            self.items[event as usize].clock = clock;
            self.set(event, ticks);
        } else {
            self.items[event as usize].clock = clock;
        }
    }

    pub fn set_cpu_rate(&mut self, rate: u64) {
        let old_unit = self.unit(Clock::Cpu);
        let new_unit = BASE_RATE / rate;
        let start = self.second_start();
        let relative = self.cycles.saturating_sub(start / old_unit);
        let base_tick = relative * old_unit / new_unit;
        for event in EVENTS {
            let item = self.items[event as usize];
            if item.clock == Clock::Cpu && item.active {
                let ticks = base_tick + self.ticks_remaining(event);
                self.items[event as usize].timestamp = start + ticks * new_unit;
            }
        }
        let cycles = start / new_unit + base_tick;
        self.base_cycles = self
            .base_cycles
            .wrapping_add(self.cycles)
            .wrapping_sub(cycles);
        self.cycles = cycles;
        self.units[Clock::Cpu as usize] = new_unit;
        self.update_events();
    }

    pub fn set_clock_rate(&mut self, clock: Clock, rate: u64) {
        if clock == Clock::Cpu {
            self.set_cpu_rate(rate);
            return;
        }
        let mut new_unit = BASE_RATE / rate.max(1);
        if (BASE_RATE % rate.max(1)) * 2 >= rate {
            new_unit += 1;
        }
        let start = self.second_start();
        let base_tick = self.now().saturating_sub(start) / new_unit;
        for event in EVENTS {
            let item = self.items[event as usize];
            if item.clock == clock && item.active {
                let ticks = base_tick + self.ticks_remaining(event);
                self.items[event as usize].timestamp = start + ticks * new_unit;
            }
        }
        self.units[clock as usize] = new_unit;
        self.update_events();
    }

    pub fn take_next_event(&mut self) -> Event {
        let event = self.next_event;
        if event == Event::Second {
            self.items[Event::Second as usize].timestamp += BASE_RATE;
        } else {
            self.items[event as usize].active = false;
        }
        self.update_events();
        event
    }
}

impl Default for Schedule {
    fn default() -> Schedule {
        Schedule::new()
    }
}

impl Persist for Schedule {
    fn save(&self, writer: &mut Writer) {
        writer.u64(self.cycles);
        writer.u64(self.base_cycles);
        writer.u64(self.next);
        self.interrupts.save(writer);
        writer.bool(self.nmi);
        writer.bool(self.ief1);
        writer.bool(self.ei_pending);
        writer.u64(self.ei_cycle);
        writer.u8(self.signals);
        for unit in self.units {
            writer.u64(unit);
        }
        for item in &self.items {
            writer.u64(item.timestamp);
            writer.bool(item.active);
            writer.u8(item.clock as u8);
        }
        writer.u8(self.next_event as u8);
        writer.u64(self.next_event_cycle);
        writer.u64(self.dma.timestamp);
        writer.bool(self.dma.active);
        writer.u64(self.last_memory);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.cycles = reader.u64()?;
        self.base_cycles = reader.u64()?;
        self.next = reader.u64()?;
        self.interrupts.load(reader)?;
        self.nmi = reader.bool()?;
        self.ief1 = reader.bool()?;
        self.ei_pending = reader.bool()?;
        self.ei_cycle = reader.u64()?;
        self.signals = reader.u8()?;
        for (index, unit) in self.units.iter_mut().enumerate() {
            *unit = reader.u64()?;
            let valid = if index == Clock::Cpu as usize {
                CPU_RATES.iter().any(|rate| BASE_RATE / rate == *unit)
            } else if index == Clock::Panel as usize {
                *unit != 0 && *unit <= BASE_RATE
            } else {
                *unit == BASE_RATE / CLOCK_RATES[index]
            };
            if !valid {
                return Err(StateError::Invalid("clock rate"));
            }
        }
        for item in &mut self.items {
            item.timestamp = reader.u64()?;
            item.active = reader.bool()?;
            item.clock = CLOCKS[usize::from(reader.choice(CLOCK_COUNT as u8, "event clock")?)];
        }
        self.next_event = EVENTS[usize::from(reader.choice(EVENT_COUNT as u8, "next event")?)];
        self.next_event_cycle = reader.u64()?;
        self.dma = Item {
            timestamp: reader.u64()?,
            active: reader.bool()?,
            clock: Clock::Mhz48,
        };
        self.last_memory = reader.u64()?;
        let second_end = self.items[Event::Second as usize].timestamp;
        let now = self.cycles.checked_mul(self.unit(Clock::Cpu));
        let within_second = second_end >= BASE_RATE
            && now.is_some_and(|now| now < second_end.saturating_add(BASE_RATE));
        if !self.items[Event::Second as usize].active || !within_second {
            return Err(StateError::Invalid("schedule"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earliest_event_becomes_next() {
        let mut schedule = Schedule::new();
        schedule.reset();
        schedule.signals = 0;
        schedule.set(Event::Timer1, 100);
        schedule.set(Event::Timer2, 50);
        assert_eq!(schedule.next, 50);
        schedule.cycles = 60;
        assert!(schedule.event_due());
        assert_eq!(schedule.take_next_event(), Event::Timer2);
        assert_eq!(schedule.next, 100);
    }

    #[test]
    fn changing_cpu_rate_keeps_event_time() {
        let mut schedule = Schedule::new();
        schedule.reset();
        schedule.signals = 0;
        schedule.cycles = 1000;
        schedule.set(Event::Timer1, 4000);
        schedule.set_cpu_rate(6_000_000);
        assert_eq!(schedule.cycles, 125);
        assert_eq!(schedule.next, 4125);
        assert_eq!(schedule.total_cycles(), 1000);
    }
}
