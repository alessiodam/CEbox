use crate::{
    interrupt::{INTERRUPT_OS_TIMER, INTERRUPT_TIMER1},
    schedule::{Clock, Event, Schedule},
    state::{Persist, Reader, StateError, Writer},
};

const REVISION: u32 = 0x0001_0801;
const REGISTER_CONTROL: usize = 12;
const REGISTER_STATUS: usize = 13;
const REGISTER_REVISION: usize = 15;
const REGISTER_COUNT: usize = 16;
const TIMER_COUNT: usize = 3;
const STATUS_MASK: u32 = 0x1FF;
const OS_TIMER_TICKS: [u64; 4] = [73, 153, 217, 313];
const DELAY_TICKS: u64 = 2;

#[derive(Clone, Debug, Default)]
pub struct Timers {
    pub regs: [u32; REGISTER_COUNT],
    delay_status: u32,
    delay_interrupt: u32,
    reset_flags: u8,
    os_timer_state: bool,
}

fn timer_event(index: usize) -> Event {
    [Event::Timer1, Event::Timer2, Event::Timer3][index]
}

fn byte_of(value: u32, shift: u32) -> u8 {
    (value >> shift) as u8
}

impl Timers {
    pub fn reset(&mut self, schedule: &mut Schedule) {
        *self = Timers::default();
        self.regs[REGISTER_REVISION] = REVISION;
        for index in 0..TIMER_COUNT {
            self.refresh(index, schedule);
        }
        schedule.set(Event::OsTimer, 0);
    }

    fn control(&self) -> u32 {
        self.regs[REGISTER_CONTROL]
    }

    fn enabled(&self, index: usize) -> bool {
        self.control() >> (index * 3) & 1 != 0
    }

    fn invert(&self, index: usize) -> u32 {
        if self.control() >> (9 + index) & 1 != 0 {
            !0
        } else {
            0
        }
    }

    fn counter(&mut self, index: usize, schedule: &Schedule) -> u32 {
        let invert = self.invert(index);
        let counter = self.regs[index * 4];
        if !self.enabled(index) || !schedule.active(timer_event(index)) {
            return counter;
        }
        if self.reset_flags & 1 << index != 0 {
            self.reset_flags &= !(1 << index);
            return invert;
        }
        let remaining = schedule.ticks_remaining(timer_event(index)) as u32;
        counter.wrapping_add(remaining.wrapping_add(invert) ^ invert)
    }

    fn next_event(&mut self, index: usize, schedule: &mut Schedule) -> u64 {
        let event = timer_event(index);
        let bit = 1 << index;
        self.reset_flags &= !bit;
        if !self.enabled(index) {
            return 0;
        }
        let base = index * 4;
        let invert = self.invert(index);
        let mut counter = self.regs[base];
        let matches = [self.regs[base + 2], self.regs[base + 3]];
        let mut status = 0;
        for (number, value) in matches.iter().enumerate() {
            if counter == *value {
                status |= 1 << number;
            }
        }
        if counter == invert {
            self.reset_flags |= bit;
            if self.control() >> (3 * index) & 4 != 0 {
                status |= 4;
            }
            counter = self.regs[base + 1];
        } else {
            counter = counter.wrapping_sub(invert | 1);
        }
        if status != 0 {
            let delay = if schedule.active(Event::TimerDelay) {
                schedule.ticks_remaining_relative(Event::TimerDelay, event, 0)
            } else {
                schedule.repeat_relative(Event::TimerDelay, event, 0, DELAY_TICKS);
                DELAY_TICKS
            };
            let delay = delay.min(DELAY_TICKS) as u32;
            self.delay_status |= status << (((2 - delay) * 3 + index as u32) * 3);
            self.delay_interrupt |= 1 << (3 * (4 - delay) + index as u32);
        }
        let clock = if self.control() >> (index * 3) & 2 != 0 {
            Clock::Khz32
        } else {
            Clock::Cpu
        };
        schedule.set_item_clock(event, clock);
        let mut next;
        if self.reset_flags & bit != 0 {
            next = 0;
            self.regs[base] = counter;
        } else {
            next = counter ^ invert;
            self.regs[base] = invert;
        }
        for number in [1, 0] {
            let distance = (counter ^ invert).wrapping_sub(matches[number] ^ invert);
            if distance < next {
                next = distance;
                self.regs[base] = matches[number];
            }
        }
        u64::from(next) + 1
    }

    fn refresh(&mut self, index: usize, schedule: &mut Schedule) {
        let event = timer_event(index);
        schedule.set_item_clock(event, Clock::Cpu);
        schedule.set(event, 0);
        let next = self.next_event(index, schedule);
        if next != 0 {
            schedule.set(event, next);
        } else {
            schedule.clear(event);
        }
    }

    pub fn timer_fired(&mut self, event: Event, schedule: &mut Schedule) {
        let index = match event {
            Event::Timer1 => 0,
            Event::Timer2 => 1,
            _ => 2,
        };
        schedule.repeat(event, 0);
        let next = self.next_event(index, schedule);
        if next != 0 {
            schedule.repeat(event, next);
        } else {
            schedule.clear(event);
        }
    }

    pub fn delay_fired(&mut self, schedule: &mut Schedule) {
        self.regs[REGISTER_STATUS] |= self.delay_status & STATUS_MASK;
        for index in 0..TIMER_COUNT {
            schedule.set_interrupt(
                INTERRUPT_TIMER1 << index,
                self.delay_interrupt & 1 << index != 0,
            );
        }
        self.delay_status >>= 9;
        if self.delay_status != 0 || self.delay_interrupt != 0 {
            schedule.repeat(Event::TimerDelay, 1);
        }
        self.delay_interrupt >>= 3;
    }

    pub fn os_timer_fired(&mut self, speed: u8, schedule: &mut Schedule) {
        schedule.set_interrupt(INTERRUPT_OS_TIMER, self.os_timer_state);
        let ticks = if self.os_timer_state {
            1
        } else {
            OS_TIMER_TICKS[usize::from(speed & 3)]
        };
        schedule.repeat(Event::OsTimer, ticks);
        self.os_timer_state = !self.os_timer_state;
    }

    fn timers_touched(index: usize) -> std::ops::Range<usize> {
        if index < TIMER_COUNT {
            index..index + 1
        } else {
            0..TIMER_COUNT
        }
    }

    pub fn read(&mut self, port: u16, schedule: &Schedule) -> u8 {
        let index = usize::from(port >> 2);
        let shift = u32::from(port & 3) << 3;
        if index < REGISTER_CONTROL && index & 3 == 0 {
            byte_of(self.counter(index >> 2, schedule), shift)
        } else if port < 0x40 {
            byte_of(self.regs[index], shift)
        } else {
            0
        }
    }

    pub fn write(&mut self, port: u16, value: u8, schedule: &mut Schedule) {
        let index = usize::from(port >> 2);
        let shift = u32::from(port & 3) << 3;
        if index == REGISTER_STATUS {
            let mask = !((u32::from(value) << shift) & STATUS_MASK);
            self.regs[REGISTER_STATUS] &= mask;
            if schedule.active(Event::TimerDelay)
                && schedule.ticks_remaining(Event::TimerDelay) == 1
            {
                self.delay_status &= mask;
            }
        } else if index < REGISTER_REVISION {
            let counter_delay = u64::from(index < REGISTER_CONTROL && index & 3 == 0);
            schedule.cycles += counter_delay;
            let touched = Timers::timers_touched(index >> 2);
            for timer in touched.clone() {
                self.regs[timer * 4] = self.counter(timer, schedule);
            }
            let register = &mut self.regs[index];
            *register = (*register & !(0xFF << shift)) | (u32::from(value) << shift);
            for timer in touched {
                self.refresh(timer, schedule);
            }
            schedule.cycles -= counter_delay;
        }
    }
}

impl Persist for Timers {
    fn save(&self, writer: &mut Writer) {
        writer.u32s(&self.regs);
        writer.u32(self.delay_status);
        writer.u32(self.delay_interrupt);
        writer.u8(self.reset_flags);
        writer.bool(self.os_timer_state);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.u32s(&mut self.regs)?;
        self.delay_status = reader.u32()?;
        self.delay_interrupt = reader.u32()?;
        self.reset_flags = reader.u8()?;
        self.os_timer_state = reader.bool()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_timer_reads_back_written_counter() {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut timers = Timers::default();
        timers.reset(&mut schedule);
        timers.write(0x00, 0x34, &mut schedule);
        assert_eq!(timers.read(0x00, &schedule), 0x34);
    }

    #[test]
    fn enabled_timer_counts_down_with_cpu_cycles() {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut timers = Timers::default();
        timers.reset(&mut schedule);
        timers.write(0x01, 0x10, &mut schedule);
        timers.write(0x30, 0x01, &mut schedule);
        schedule.cycles += 0x100;
        assert_eq!(timers.read(0x01, &schedule), 0x0F);
    }
}
