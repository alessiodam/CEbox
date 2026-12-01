use crate::{
    schedule::{Clock, Event, Schedule},
    state::{Persist, Reader, StateError, Writer},
};

const REVISION: u32 = 0x0001_0602;
const DEFAULT_LOAD: u32 = 0x03EF_1480;
const DEFAULT_PULSE: u8 = 0xFF;
const RELOAD_KEY: u8 = 0xB9;
const CONTROL_ENABLE: u8 = 1;
const CONTROL_RESET: u8 = 2;
const CONTROL_NMI: u8 = 4;
const CONTROL_SLOW_CLOCK: u8 = 0x10;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Mode {
    #[default]
    Counter,
    Pulse,
    Expired,
    Reload,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WatchdogEffect {
    None,
    Reset,
    Nmi,
}

#[derive(Clone, Debug, Default)]
pub struct Watchdog {
    pub count: u32,
    pub load: u32,
    pub control: u8,
    pub status: u8,
    pulse_count: u8,
    pulse_load: u8,
    mode: Mode,
    block_status: bool,
    block_pulse_reload: bool,
    pending_reload: bool,
    pub expirations: u64,
}

fn byte_of(value: u32, shift: u32) -> u8 {
    (value >> shift) as u8
}

impl Watchdog {
    pub fn reset(&mut self) {
        let expirations = self.expirations;
        *self = Watchdog::default();
        self.expirations = expirations;
        self.count = DEFAULT_LOAD;
        self.load = DEFAULT_LOAD;
        self.pulse_count = DEFAULT_PULSE;
        self.pulse_load = DEFAULT_PULSE;
    }

    fn clock(&self) -> Clock {
        if self.control & CONTROL_SLOW_CLOCK != 0 {
            Clock::Khz32
        } else {
            Clock::Cpu
        }
    }

    fn counter(&self, schedule: &Schedule) -> u32 {
        if self.mode != Mode::Counter || !schedule.active(Event::Watchdog) {
            return self.count;
        }
        schedule.ticks_remaining(Event::Watchdog) as u32
    }

    fn pulse_counter(&self, schedule: &Schedule) -> u8 {
        if self.mode != Mode::Pulse || !schedule.active(Event::Watchdog) {
            return self.pulse_count;
        }
        (schedule.ticks_remaining(Event::Watchdog) as u8).wrapping_sub(1)
    }

    fn pulse(signals: u8) -> WatchdogEffect {
        if signals & CONTROL_RESET != 0 {
            WatchdogEffect::Reset
        } else if signals & CONTROL_NMI != 0 {
            WatchdogEffect::Nmi
        } else {
            WatchdogEffect::None
        }
    }

    fn repeat_counter(&mut self, schedule: &mut Schedule) {
        if self.control & CONTROL_ENABLE != 0 {
            if self.clock() == Clock::Khz32 {
                schedule.repeat(Event::Watchdog, 0);
                schedule.set_item_clock(Event::Watchdog, Clock::Khz32);
            }
            schedule.repeat(Event::Watchdog, u64::from(self.count));
        }
        self.mode = Mode::Counter;
    }

    fn repeat_expired(&mut self, schedule: &mut Schedule) {
        schedule.repeat(Event::Watchdog, 1);
        self.mode = Mode::Expired;
    }

    pub fn fired(&mut self, schedule: &mut Schedule) -> WatchdogEffect {
        match self.mode {
            Mode::Counter => {
                self.count = 0;
                if self.clock() != Clock::Cpu {
                    schedule.repeat(Event::Watchdog, 0);
                    schedule.set_item_clock(Event::Watchdog, Clock::Cpu);
                }
                self.repeat_expired(schedule);
                WatchdogEffect::None
            }
            Mode::Pulse => {
                self.pulse_count = self.pulse_load;
                self.block_pulse_reload = false;
                if self.pending_reload {
                    self.pending_reload = false;
                    schedule.repeat(Event::Watchdog, 1);
                    self.mode = Mode::Reload;
                } else if self.count != 0 {
                    self.repeat_counter(schedule);
                } else {
                    self.repeat_expired(schedule);
                }
                WatchdogEffect::None
            }
            Mode::Reload => {
                self.count = self.load;
                if self.count != 0 {
                    self.repeat_counter(schedule);
                    return WatchdogEffect::None;
                }
                self.expire(schedule)
            }
            Mode::Expired => self.expire(schedule),
        }
    }

    fn expire(&mut self, schedule: &mut Schedule) -> WatchdogEffect {
        self.count = self.load;
        let mut effect = WatchdogEffect::None;
        if self.control & CONTROL_ENABLE != 0 {
            self.expirations += 1;
            effect = Watchdog::pulse(self.control);
            if !self.block_status {
                self.status = 1;
            }
        }
        self.block_status = false;
        if self.pulse_count == 0 {
            self.block_pulse_reload = true;
            schedule.repeat(Event::Watchdog, 1);
        } else if self.control & CONTROL_ENABLE != 0 {
            schedule.repeat(Event::Watchdog, u64::from(self.pulse_count) + 1);
        }
        self.mode = Mode::Pulse;
        effect
    }

    pub fn read(&self, port: u16, schedule: &Schedule) -> u8 {
        let index = port as u8;
        let shift = u32::from(index & 3) << 3;
        match index {
            0x00..=0x03 => byte_of(self.counter(schedule), shift),
            0x04..=0x07 => byte_of(self.load, shift),
            0x0C => self.control,
            0x10 => self.status,
            0x18 => self.pulse_counter(schedule),
            0x1C..=0x1F => byte_of(REVISION, shift),
            _ => 0,
        }
    }

    pub fn write(&mut self, port: u16, value: u8, schedule: &mut Schedule) -> WatchdogEffect {
        let index = port as u8;
        let shift = u32::from(index & 3) << 3;
        match index {
            0x04..=0x07 => {
                self.load = (self.load & !(0xFF << shift)) | u32::from(value) << shift;
                if self.mode == Mode::Pulse && self.count == 0 {
                    self.count = self.load;
                }
            }
            0x08 if value == RELOAD_KEY => self.reload(schedule),
            0x0C => return self.write_control(value, schedule),
            0x14..=0x17 => {
                self.status = 0;
                if self.mode == Mode::Expired {
                    self.block_status = true;
                }
            }
            0x18..=0x1B => {
                if index == 0x18 {
                    self.pulse_load = value;
                }
                if !self.block_pulse_reload {
                    self.pulse_count = self.pulse_load;
                    if self.mode == Mode::Pulse
                        && (self.pulse_count == 0 || schedule.active(Event::Watchdog))
                    {
                        schedule.set(Event::Watchdog, u64::from(self.pulse_count) + 2);
                    }
                }
            }
            _ => {}
        }
        WatchdogEffect::None
    }

    fn reload(&mut self, schedule: &mut Schedule) {
        let active = schedule.active(Event::Watchdog);
        if self.mode == Mode::Counter && active {
            self.count = schedule.ticks_remaining(Event::Watchdog) as u32;
            schedule.set_item_clock(Event::Watchdog, Clock::Cpu);
            schedule.set(Event::Watchdog, 2);
            self.mode = Mode::Reload;
        } else if self.mode == Mode::Pulse
            && active
            && schedule.ticks_remaining(Event::Watchdog) == 1
        {
            self.pending_reload = true;
        } else {
            self.count = self.load;
            if self.mode == Mode::Counter && self.count == 0 {
                schedule.set_item_clock(Event::Watchdog, Clock::Cpu);
                if self.pulse_count == 0 {
                    self.block_pulse_reload = true;
                    schedule.set(Event::Watchdog, 1);
                }
                self.mode = Mode::Pulse;
            }
        }
    }

    fn write_control(&mut self, value: u8, schedule: &mut Schedule) -> WatchdogEffect {
        let old = self.control;
        self.control = value;
        let mut effect = WatchdogEffect::None;
        if self.mode == Mode::Counter {
            schedule.set_item_clock(Event::Watchdog, self.clock());
        } else if self.mode == Mode::Pulse && value & old & CONTROL_ENABLE != 0 {
            effect = Watchdog::pulse(value & !old);
        }
        if (value ^ old) & CONTROL_ENABLE != 0 {
            if value & CONTROL_ENABLE != 0 {
                if !schedule.active(Event::Watchdog) {
                    if self.mode == Mode::Counter {
                        schedule.set(Event::Watchdog, u64::from(self.count));
                    } else if self.mode == Mode::Pulse {
                        effect = Watchdog::pulse(value);
                        schedule.set(Event::Watchdog, u64::from(self.pulse_count) + 1);
                    }
                }
            } else if self.mode == Mode::Counter {
                self.count = schedule.ticks_remaining(Event::Watchdog) as u32;
                schedule.clear(Event::Watchdog);
            } else if self.mode == Mode::Pulse {
                self.pulse_count =
                    (schedule.ticks_remaining(Event::Watchdog) as u8).wrapping_sub(1);
                if self.pulse_count != 0 {
                    schedule.clear(Event::Watchdog);
                }
            }
        }
        effect
    }
}

const MODES: [Mode; 4] = [Mode::Counter, Mode::Pulse, Mode::Expired, Mode::Reload];

impl Persist for Watchdog {
    fn save(&self, writer: &mut Writer) {
        writer.u32(self.count);
        writer.u32(self.load);
        writer.u8(self.control);
        writer.u8(self.status);
        writer.u8(self.pulse_count);
        writer.u8(self.pulse_load);
        writer.u8(MODES
            .iter()
            .position(|mode| *mode == self.mode)
            .unwrap_or(0) as u8);
        writer.bool(self.block_status);
        writer.bool(self.block_pulse_reload);
        writer.bool(self.pending_reload);
        writer.u64(self.expirations);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.count = reader.u32()?;
        self.load = reader.u32()?;
        self.control = reader.u8()?;
        self.status = reader.u8()?;
        self.pulse_count = reader.u8()?;
        self.pulse_load = reader.u8()?;
        self.mode = MODES[usize::from(reader.choice(MODES.len() as u8, "watchdog mode")?)];
        self.block_status = reader.bool()?;
        self.block_pulse_reload = reader.bool()?;
        self.pending_reload = reader.bool()?;
        self.expirations = reader.u64()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_watchdog_with_reset_bit_resets_on_expiry() {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut watchdog = Watchdog::default();
        watchdog.reset();
        watchdog.write(0x0C, CONTROL_ENABLE | CONTROL_RESET, &mut schedule);
        assert_eq!(watchdog.fired(&mut schedule), WatchdogEffect::None);
        assert_eq!(watchdog.fired(&mut schedule), WatchdogEffect::Reset);
    }
}
