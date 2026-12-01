use crate::{
    interrupt::INTERRUPT_RTC,
    schedule::{Event, Schedule},
    state::{Persist, Reader, StateError, Writer},
};

const TICKS_PER_SECOND: u64 = 32_768;
const LATCH_TICK_OFFSET: u64 = 16_429;
const LOAD_LATCH_TICK_OFFSET: u64 = LATCH_TICK_OFFSET + 7;
const DATETIME_BITS: u8 = 40;
const LOAD_SECOND_FINISHED: u8 = 1 + 8;
const LOAD_MINUTE_FINISHED: u8 = LOAD_SECOND_FINISHED + 8;
const LOAD_HOUR_FINISHED: u8 = LOAD_MINUTE_FINISHED + 8;
const LOAD_DAY_FINISHED: u8 = LOAD_HOUR_FINISHED + 16;
const LOAD_TOTAL_TICKS: u8 = LOAD_DAY_FINISHED + 10;
const LOAD_PENDING: u8 = u8::MAX;
const CONTROL_ENABLE: u8 = 1;
const CONTROL_LOAD: u8 = 64;
const CONTROL_LATCH: u8 = 128;
const INTERRUPT_LOAD_DONE: u8 = 32;
const INTERRUPT_ALARM: u8 = 16;
const REVISION: u32 = 0x0001_0500;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct DateTime {
    pub day: u16,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl DateTime {
    fn pack(self) -> u64 {
        u64::from(self.second) << 32
            | u64::from(self.minute) << 24
            | u64::from(self.hour) << 16
            | u64::from(self.day)
    }

    fn unpack(value: u64) -> DateTime {
        DateTime {
            day: value as u16,
            hour: (value >> 16) as u8,
            minute: (value >> 24) as u8,
            second: (value >> 32) as u8,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Mode {
    Tick,
    #[default]
    Latch,
    LoadLatch,
}

#[derive(Clone, Debug, Default)]
pub struct Rtc {
    mode: Mode,
    pub control: u8,
    pub interrupt: u8,
    load_ticks: u8,
    pub counter: DateTime,
    pub latched: DateTime,
    pub load: DateTime,
    pub alarm: DateTime,
}

impl Rtc {
    pub fn reset(&mut self, schedule: &mut Schedule) {
        *self = Rtc::default();
        self.load_ticks = LOAD_TOTAL_TICKS;
        schedule.repeat_relative(Event::Rtc, Event::Second, 0, LATCH_TICK_OFFSET);
    }

    fn process_load(&mut self, end: u8) {
        let start = self.load_ticks;
        if end <= start {
            return;
        }
        self.load_ticks = end;
        if start >= DATETIME_BITS {
            return;
        }
        let end = if end >= DATETIME_BITS {
            self.control &= !CONTROL_LOAD;
            DATETIME_BITS
        } else {
            end
        };
        let full = (1u64 << DATETIME_BITS) - 1;
        let write_mask = (full >> start) & !(full >> end);
        let value = (self.counter.pack() & !write_mask) | (self.load.pack() & write_mask);
        self.counter = DateTime::unpack(value);
    }

    fn update_load(&mut self, schedule: &Schedule) {
        if self.load_ticks >= LOAD_TOTAL_TICKS {
            return;
        }
        let remaining = schedule.ticks_remaining(Event::Rtc);
        let span = if self.mode == Mode::Tick {
            TICKS_PER_SECOND - LATCH_TICK_OFFSET
        } else {
            LOAD_LATCH_TICK_OFFSET - LATCH_TICK_OFFSET
        };
        let ticks = span.wrapping_sub(remaining) as u16 as u64;
        let end = if ticks < u64::from(LOAD_TOTAL_TICKS) {
            ticks as u8 + 1
        } else {
            LOAD_TOTAL_TICKS
        };
        self.process_load(end);
    }

    pub fn fired(&mut self, schedule: &mut Schedule) {
        match self.mode {
            Mode::Tick => {
                if self.load_ticks < LOAD_TOTAL_TICKS {
                    self.process_load(LOAD_TOTAL_TICKS);
                }
                self.mode = Mode::Latch;
                schedule.repeat(Event::Rtc, LATCH_TICK_OFFSET);
                if self.control & CONTROL_ENABLE == 0 {
                    return;
                }
                let mut interrupts = self.advance();
                let time = u32::from(self.counter.hour) << 16
                    | u32::from(self.counter.minute) << 8
                    | u32::from(self.counter.second);
                let alarm = u32::from(self.alarm.hour) << 16
                    | u32::from(self.alarm.minute) << 8
                    | u32::from(self.alarm.second);
                if time == alarm {
                    interrupts |= INTERRUPT_ALARM;
                }
                interrupts &= self.control >> 1;
                if interrupts != 0 {
                    if self.interrupt == 0 {
                        schedule.set_interrupt(INTERRUPT_RTC, true);
                    }
                    self.interrupt |= interrupts;
                }
            }
            Mode::Latch => {
                if self.control & CONTROL_LATCH != 0 {
                    self.latched = self.counter;
                }
                if self.control & CONTROL_LOAD != 0 {
                    self.load_ticks = 0;
                    self.mode = Mode::LoadLatch;
                    schedule.repeat(Event::Rtc, LOAD_LATCH_TICK_OFFSET - LATCH_TICK_OFFSET);
                } else {
                    self.mode = Mode::Tick;
                    schedule.repeat(Event::Rtc, TICKS_PER_SECOND - LATCH_TICK_OFFSET);
                }
            }
            Mode::LoadLatch => {
                self.latched = self.load;
                self.interrupt |= INTERRUPT_LOAD_DONE;
                schedule.set_interrupt(INTERRUPT_RTC, true);
                self.mode = Mode::Tick;
                schedule.repeat(Event::Rtc, TICKS_PER_SECOND - LOAD_LATCH_TICK_OFFSET);
            }
        }
    }

    fn advance(&mut self) -> u8 {
        let mut interrupts = 1;
        let counter = &mut self.counter;
        counter.second = counter.second.wrapping_add(1);
        if counter.second >= 60 {
            if counter.second == 60 {
                interrupts |= 2;
                counter.minute = counter.minute.wrapping_add(1);
                if counter.minute >= 60 {
                    if counter.minute == 60 {
                        interrupts |= 4;
                        counter.hour = counter.hour.wrapping_add(1);
                        if counter.hour >= 24 {
                            if counter.hour == 24 {
                                interrupts |= 8;
                                counter.day = counter.day.wrapping_add(1);
                            }
                            counter.hour = 0;
                        }
                    }
                    counter.minute = 0;
                }
            }
            counter.second = 0;
        }
        interrupts
    }

    fn load_status(&self) -> u8 {
        let ticks = self.load_ticks as i8;
        if ticks >= LOAD_TOTAL_TICKS as i8 {
            return 0;
        }
        let ticks = ticks as i16;
        8 | u8::from(ticks < i16::from(LOAD_SECOND_FINISHED)) << 4
            | u8::from(ticks < i16::from(LOAD_MINUTE_FINISHED)) << 5
            | u8::from(ticks < i16::from(LOAD_HOUR_FINISHED)) << 6
            | u8::from(ticks < i16::from(LOAD_DAY_FINISHED)) << 7
    }

    pub fn read(&mut self, port: u16, schedule: &Schedule) -> u8 {
        let index = port as u8;
        let shift = u32::from(index & 3) << 3;
        match index {
            0x00 => self.latched.second,
            0x04 => self.latched.minute,
            0x08 => self.latched.hour,
            0x0C | 0x0D => (u32::from(self.latched.day) >> shift) as u8,
            0x10 => self.alarm.second,
            0x14 => self.alarm.minute,
            0x18 => self.alarm.hour,
            0x20 => {
                self.update_load(schedule);
                self.control
            }
            0x24 => self.load.second,
            0x28 => self.load.minute,
            0x2C => self.load.hour,
            0x30 | 0x31 => (u32::from(self.load.day) >> shift) as u8,
            0x34 => self.interrupt,
            0x3C..=0x3F => (REVISION >> shift) as u8,
            0x40 => {
                self.update_load(schedule);
                self.load_status()
            }
            0x44..=0x47 => {
                let latched = self.latched;
                let combined = u32::from(latched.second)
                    | u32::from(latched.minute) << 6
                    | u32::from(latched.hour) << 12
                    | u32::from(latched.day) << 17;
                (combined >> shift) as u8
            }
            _ => 0,
        }
    }

    pub fn write(&mut self, port: u16, value: u8, schedule: &mut Schedule) {
        let index = port as u8;
        let shift = u32::from(index & 3) << 3;
        match index {
            0x10 => self.alarm.second = value & 63,
            0x14 => self.alarm.minute = value & 63,
            0x18 => self.alarm.hour = value & 31,
            0x20 => {
                if value & CONTROL_LOAD != 0 {
                    self.update_load(schedule);
                    if self.control & CONTROL_LOAD == 0 {
                        self.load_ticks = LOAD_PENDING;
                    }
                    self.control = value;
                } else {
                    self.control = value | (self.control & CONTROL_LOAD);
                }
            }
            0x24 => {
                self.update_load(schedule);
                self.load.second = value & 63;
            }
            0x28 => {
                self.update_load(schedule);
                self.load.minute = value & 63;
            }
            0x2C => {
                self.update_load(schedule);
                self.load.hour = value & 31;
            }
            0x30 | 0x31 => {
                self.update_load(schedule);
                let day = u32::from(self.load.day);
                self.load.day = ((day & !(0xFF << shift)) | u32::from(value) << shift) as u16;
            }
            0x34 => {
                self.interrupt &= !value;
                schedule.set_interrupt(INTERRUPT_RTC, self.interrupt != 0);
            }
            _ => {}
        }
    }
}

const MODES: [Mode; 3] = [Mode::Tick, Mode::Latch, Mode::LoadLatch];

impl Persist for Rtc {
    fn save(&self, writer: &mut Writer) {
        writer.u8(MODES
            .iter()
            .position(|mode| *mode == self.mode)
            .unwrap_or(0) as u8);
        writer.u8(self.control);
        writer.u8(self.interrupt);
        writer.u8(self.load_ticks);
        for time in [self.counter, self.latched, self.load, self.alarm] {
            writer.u64(time.pack());
        }
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.mode = MODES[usize::from(reader.choice(MODES.len() as u8, "clock mode")?)];
        self.control = reader.u8()?;
        self.interrupt = reader.u8()?;
        self.load_ticks = reader.u8()?;
        if self.load_ticks > LOAD_TOTAL_TICKS && self.load_ticks != LOAD_PENDING {
            return Err(StateError::Invalid("clock load"));
        }
        self.counter = DateTime::unpack(reader.u64()?);
        self.latched = DateTime::unpack(reader.u64()?);
        self.load = DateTime::unpack(reader.u64()?);
        self.alarm = DateTime::unpack(reader.u64()?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_roll_over_into_minutes() {
        let mut rtc = Rtc::default();
        rtc.counter.second = 59;
        let interrupts = rtc.advance();
        assert_eq!(rtc.counter.second, 0);
        assert_eq!(rtc.counter.minute, 1);
        assert_eq!(interrupts, 3);
    }

    #[test]
    fn pack_round_trips() {
        let time = DateTime {
            day: 300,
            hour: 23,
            minute: 59,
            second: 58,
        };
        assert_eq!(DateTime::unpack(time.pack()), time);
    }
}
