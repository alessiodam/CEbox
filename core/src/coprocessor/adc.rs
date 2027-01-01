use crate::{
    coprocessor::CLOCK_RATE,
    state::{Persist, Reader, StateError, Writer},
};

const NEVER: u64 = u64::MAX;
const SOFTWARE_RESET: u32 = 1 << 0;
const ENABLE: u8 = 1 << 1;
const START: u32 = 1 << 1;
const FLUSH: u32 = 1 << 0;
const LEFT_ADJUST: u16 = 1 << 1;
const FREE_RUNNING: u16 = 1 << 2;
const FLAG_READY: u8 = 1 << 0;
const FLAG_OVERRUN: u8 = 1 << 1;
const FLAG_SYNCED: u8 = 1 << 3;
const RESOLUTION_ACCUMULATE: u16 = 1;
const RESOLUTION_10_BIT: u16 = 2;
const RESOLUTION_8_BIT: u16 = 3;
const FULL_SCALE: u64 = 4095;
const MAX_AVERAGE: u8 = 10;
const ACCUMULATED_BITS: u8 = 4;
const CONVERSION_HALF_CLOCKS: u64 = 13;
const SUPPLY_MILLIVOLTS: u64 = 3300;
const CORE_MILLIVOLTS: u64 = 1200;
const BANDGAP_MILLIVOLTS: u64 = 1100;
const TEMPERATURE_MILLIVOLTS: u64 = 667;
const INTERNAL_REFERENCE_MILLIVOLTS: u64 = 1000;
const INPUT_TEMPERATURE: u32 = 0x18;
const INPUT_BANDGAP: u32 = 0x19;
const INPUT_CORE: u32 = 0x1A;
const INPUT_SUPPLY: u32 = 0x1B;
const GAIN_HALF: u32 = 0xF;
const MAX_GAIN_POWER: u32 = 4;
const NOISE_SEED: u32 = 0x2545_F491;

pub const TEMPERATURE_ROOM_READING: u32 = (TEMPERATURE_MILLIVOLTS * FULL_SCALE / 1000) as u32;
pub const TEMPERATURE_HOT_READING: u32 =
    ((TEMPERATURE_MILLIVOLTS + 144) * FULL_SCALE / 1000) as u32;

#[derive(Clone, Debug)]
pub struct Adc {
    control_a: u8,
    reference: u8,
    average: u8,
    sampling: u8,
    control_b: u16,
    window: u8,
    input: u32,
    events: u8,
    interrupts: u8,
    flags: u8,
    result: u16,
    limits: [u32; 2],
    corrections: u32,
    calibration: u16,
    debug: u8,
    done_at: u64,
    noise: u32,
}

fn merge(old: u32, value: u32, mask: u32) -> u32 {
    old & !mask | value & mask
}

impl Adc {
    pub fn new() -> Adc {
        Adc {
            control_a: 0,
            reference: 0,
            average: 0,
            sampling: 0,
            control_b: 0,
            window: 0,
            input: 0,
            events: 0,
            interrupts: 0,
            flags: 0,
            result: 0,
            limits: [0; 2],
            corrections: 0,
            calibration: 0,
            debug: 0,
            done_at: NEVER,
            noise: NOISE_SEED,
        }
    }

    fn reset(&mut self) {
        let noise = self.noise;
        *self = Adc::new();
        self.noise = noise;
    }

    fn samples(&self) -> u64 {
        1 << (self.average & 0xF).min(MAX_AVERAGE)
    }

    fn conversion_cycles(&self, clock: u64) -> u64 {
        if clock == 0 {
            return NEVER;
        }
        let prescaler = 4u64 << (self.control_b >> 8 & 7);
        let half_clocks = CONVERSION_HALF_CLOCKS + u64::from(self.sampling & 0x3F) + 1;
        (half_clocks * prescaler * self.samples() * CLOCK_RATE).div_ceil(clock * 2)
    }

    fn noise(&mut self) -> u64 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        u64::from(self.noise & 3)
    }

    fn sample(&mut self) -> u64 {
        let millivolts = match self.input & 0x1F {
            INPUT_TEMPERATURE => TEMPERATURE_MILLIVOLTS,
            INPUT_BANDGAP => BANDGAP_MILLIVOLTS,
            INPUT_CORE => CORE_MILLIVOLTS / 4,
            INPUT_SUPPLY => SUPPLY_MILLIVOLTS / 4,
            _ => 0,
        };
        let reference = match self.reference & 0xF {
            0 => INTERNAL_REFERENCE_MILLIVOLTS,
            1 => SUPPLY_MILLIVOLTS * 100 / 148,
            2 => SUPPLY_MILLIVOLTS / 2,
            _ => SUPPLY_MILLIVOLTS,
        };
        let gain = self.input >> 24 & 0xF;
        let reading = millivolts * FULL_SCALE / reference;
        let reading = if gain == GAIN_HALF {
            reading / 2
        } else {
            reading << gain.min(MAX_GAIN_POWER)
        };
        (reading + self.noise()).min(FULL_SCALE)
    }

    fn convert(&mut self) -> u16 {
        let total: u64 = (0..self.samples()).map(|_| self.sample()).sum();
        let resolution = self.control_b >> 4 & 3;
        let accumulated = total >> (self.average & 0xF).saturating_sub(ACCUMULATED_BITS);
        let value = match resolution {
            RESOLUTION_ACCUMULATE => accumulated >> (self.average >> 4 & 7),
            RESOLUTION_10_BIT => (total / self.samples()) >> 2,
            RESOLUTION_8_BIT => (total / self.samples()) >> 4,
            _ => total / self.samples(),
        };
        let shift = match resolution {
            _ if self.control_b & LEFT_ADJUST == 0 => 0,
            RESOLUTION_ACCUMULATE => 0,
            RESOLUTION_10_BIT => 6,
            RESOLUTION_8_BIT => 8,
            _ => 4,
        };
        (value << shift) as u16
    }

    pub fn interrupt(&self) -> bool {
        self.flags & self.interrupts != 0
    }

    pub fn next_event(&self) -> u64 {
        self.done_at
    }

    pub fn service(&mut self, now: u64, clock: u64) {
        if self.done_at > now {
            return;
        }
        if self.flags & FLAG_READY != 0 {
            self.flags |= FLAG_OVERRUN;
        }
        self.result = self.convert();
        self.flags |= FLAG_READY;
        self.done_at = if self.control_b & FREE_RUNNING != 0 {
            now.saturating_add(self.conversion_cycles(clock).max(1))
        } else {
            NEVER
        };
    }

    pub fn read(&mut self, offset: u32, lanes: u32) -> Option<u32> {
        Some(match offset {
            0x00 => {
                u32::from(self.control_a)
                    | u32::from(self.reference) << 8
                    | u32::from(self.average) << 16
                    | u32::from(self.sampling) << 24
            }
            0x04 => u32::from(self.control_b),
            0x08 => u32::from(self.window),
            0x0C => 0,
            0x10 => self.input,
            0x14 => {
                u32::from(self.events)
                    | u32::from(self.interrupts) << 16
                    | u32::from(self.interrupts) << 24
            }
            0x18 => {
                let value = u32::from(self.flags | FLAG_SYNCED) | u32::from(self.result) << 16;
                if lanes & 0xFFFF_0000 != 0 {
                    self.flags &= !FLAG_READY;
                }
                value
            }
            0x1C => self.limits[0],
            0x20 => self.limits[1],
            0x24 => self.corrections,
            0x28 => u32::from(self.calibration) | u32::from(self.debug) << 16,
            _ => return None,
        })
    }

    pub fn write(&mut self, offset: u32, value: u32, mask: u32, now: u64, clock: u64) -> bool {
        match offset {
            0x00 => {
                if value & mask & SOFTWARE_RESET != 0 {
                    self.reset();
                    return true;
                }
                let bytes = merge(self.read(0, 0).unwrap_or(0), value, mask).to_le_bytes();
                [self.control_a, self.reference, self.average, self.sampling] = bytes;
                if self.control_a & ENABLE == 0 {
                    self.done_at = NEVER;
                }
            }
            0x04 => self.control_b = merge(u32::from(self.control_b), value, mask) as u16,
            0x08 => self.window = merge(u32::from(self.window), value, mask) as u8,
            0x0C => {
                let value = value & mask;
                if value & FLUSH != 0 {
                    self.done_at = NEVER;
                }
                if value & START != 0 && self.control_a & ENABLE != 0 {
                    self.done_at = now.saturating_add(self.conversion_cycles(clock).max(1));
                }
            }
            0x10 => self.input = merge(self.input, value, mask),
            0x14 => {
                self.events = merge(u32::from(self.events), value, mask) as u8;
                let value = value & mask;
                self.interrupts &= !((value >> 16) as u8);
                self.interrupts |= (value >> 24) as u8;
            }
            0x18 => self.flags &= !((value & mask) as u8),
            0x1C => self.limits[0] = merge(self.limits[0], value, mask),
            0x20 => self.limits[1] = merge(self.limits[1], value, mask),
            0x24 => self.corrections = merge(self.corrections, value, mask),
            0x28 => {
                self.calibration = merge(u32::from(self.calibration), value, mask) as u16;
                self.debug = merge(u32::from(self.debug), value >> 16, mask >> 16) as u8;
            }
            _ => return false,
        }
        true
    }
}

impl Persist for Adc {
    fn save(&self, writer: &mut Writer) {
        for value in [
            self.control_a,
            self.reference,
            self.average,
            self.sampling,
            self.window,
            self.events,
            self.interrupts,
            self.flags,
            self.debug,
        ] {
            writer.u8(value);
        }
        writer.u16s(&[self.control_b, self.result, self.calibration]);
        writer.u32s(&[self.input, self.corrections, self.noise]);
        writer.u32s(&self.limits);
        writer.u64(self.done_at);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.control_a = reader.u8()?;
        self.reference = reader.u8()?;
        self.average = reader.u8()?;
        self.sampling = reader.u8()?;
        self.window = reader.u8()?;
        self.events = reader.u8()?;
        self.interrupts = reader.u8()?;
        self.flags = reader.u8()?;
        self.debug = reader.u8()?;
        self.control_b = reader.u16()?;
        self.result = reader.u16()?;
        self.calibration = reader.u16()?;
        self.input = reader.u32()?;
        self.corrections = reader.u32()?;
        self.noise = reader.u32()?;
        reader.u32s(&mut self.limits)?;
        self.done_at = reader.u64()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supply_reading_matches_a_quarter_of_the_supply() {
        let mut adc = Adc::new();
        adc.write(0x10, INPUT_SUPPLY, u32::MAX, 0, CLOCK_RATE);
        adc.write(0x00, u32::from(ENABLE), 0xFF, 0, CLOCK_RATE);
        adc.write(0x0C, START, 0xFF, 0, CLOCK_RATE);
        let due = adc.next_event();
        assert_ne!(due, NEVER);
        adc.service(due, CLOCK_RATE);
        let result = adc.read(0x18, u32::MAX).unwrap() >> 16;
        let millivolts = result * 4 * 1000 / 4095;
        assert!((3290..3310).contains(&millivolts), "{millivolts}");
        assert_eq!(adc.read(0x18, 0).unwrap() & 1, 0);
        assert_eq!(adc.next_event(), NEVER);
    }

    #[test]
    fn averaging_sixteen_samples_gives_sixteen_bits() {
        let mut adc = Adc::new();
        adc.write(0x10, INPUT_TEMPERATURE, u32::MAX, 0, CLOCK_RATE);
        adc.write(0x04, 1 << 4, 0xFFFF, 0, CLOCK_RATE);
        adc.write(0x00, u32::from(ENABLE) | 4 << 16, u32::MAX, 0, CLOCK_RATE);
        let value = u64::from(adc.convert());
        let expected = u64::from(TEMPERATURE_ROOM_READING) * 16;
        assert!((expected..expected + 64).contains(&value), "{value}");
    }
}
