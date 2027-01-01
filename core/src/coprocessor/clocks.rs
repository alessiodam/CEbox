use crate::state::{Persist, Reader, StateError, Writer};

pub const CLOCK_WATCHDOG: usize = 0x03;
pub const CLOCK_RTC: usize = 0x04;
pub const CLOCK_SERCOM_0: usize = 0x14;
pub const CLOCK_TIMER_3: usize = 0x1B;
pub const CLOCK_TIMER_4_5: usize = 0x1C;
pub const CLOCK_ADC: usize = 0x1E;

const PERIPHERAL_CLOCKS: usize = 0x25;
const GENERATORS: usize = 9;
const SELECTOR_MASK: u32 = 0x3F;
const GENERATOR_MASK: u32 = 0xF;
const SOFTWARE_RESET: u32 = 1;
const CLOCK_ENABLED: u16 = 1 << 14;
const GENERATOR_ENABLED: u32 = 1 << 16;
const DIVIDE_BY_POWER: u32 = 1 << 20;
const MAX_DIVIDER_POWER: u32 = 31;
const SOURCE_GENERATOR_1: u32 = 2;
const SOURCE_INTERNAL_32K: std::ops::RangeInclusive<u32> = 3..=5;
const SOURCE_INTERNAL_8M: u32 = 6;
const SOURCE_DFLL: u32 = 7;
const SOURCE_DPLL: u32 = 8;
const RATE_32K: u64 = 32_768;
const RATE_8M: u64 = 8_000_000;
const RATE_DFLL: u64 = 48_000_000;
const RATE_DPLL: u64 = 96_000_000;
const DEFAULT_PRESCALER_POWER: u32 = 3;
const WATCHDOG_GENERATOR: usize = 2;
const MAIN_GENERATOR_CONTROL: u32 = GENERATOR_ENABLED | SOURCE_INTERNAL_8M << 8;
const WATCHDOG_GENERATOR_CONTROL: u32 = GENERATOR_ENABLED | 3 << 8;
const WATCHDOG_DIVIDER: u32 = 32 << 8;

#[derive(Clone, Debug)]
pub struct Clocks {
    peripherals: [u16; PERIPHERAL_CLOCKS],
    controls: [u32; GENERATORS],
    dividers: [u32; GENERATORS],
    selected_peripheral: u8,
    selected_control: u8,
    selected_divider: u8,
    pub internal_prescaler: u32,
}

fn merge(old: u32, value: u32, mask: u32) -> u32 {
    old & !mask | value & mask
}

impl Clocks {
    pub fn new() -> Clocks {
        let mut clocks = Clocks {
            peripherals: [0; PERIPHERAL_CLOCKS],
            controls: [0; GENERATORS],
            dividers: [0; GENERATORS],
            selected_peripheral: 0,
            selected_control: 0,
            selected_divider: 0,
            internal_prescaler: DEFAULT_PRESCALER_POWER,
        };
        clocks.controls[0] = MAIN_GENERATOR_CONTROL;
        clocks.controls[WATCHDOG_GENERATOR] = WATCHDOG_GENERATOR_CONTROL;
        clocks.dividers[WATCHDOG_GENERATOR] = WATCHDOG_DIVIDER;
        clocks.peripherals[CLOCK_WATCHDOG] = CLOCK_ENABLED | (WATCHDOG_GENERATOR as u16) << 8;
        clocks
    }

    pub fn read(&self, offset: u32) -> Option<u32> {
        let chosen = usize::from(self.selected_peripheral);
        Some(match offset {
            0x0 => {
                (u32::from(self.peripherals.get(chosen).copied().unwrap_or(0)) | chosen as u32)
                    << 16
            }
            0x4 => {
                let chosen = usize::from(self.selected_control);
                self.controls.get(chosen).copied().unwrap_or(0) | chosen as u32
            }
            0x8 => {
                let chosen = usize::from(self.selected_divider);
                self.dividers.get(chosen).copied().unwrap_or(0) | chosen as u32
            }
            _ => return None,
        })
    }

    pub fn write(&mut self, offset: u32, value: u32, mask: u32) -> bool {
        match offset {
            0x0 => {
                if value & mask & SOFTWARE_RESET != 0 {
                    let prescaler = self.internal_prescaler;
                    *self = Clocks::new();
                    self.internal_prescaler = prescaler;
                }
                let (value, mask) = (value >> 16, mask >> 16);
                if mask & SELECTOR_MASK != 0 {
                    self.selected_peripheral = (value & SELECTOR_MASK) as u8;
                }
                if let Some(clock) = self
                    .peripherals
                    .get_mut(usize::from(self.selected_peripheral))
                {
                    *clock = merge(u32::from(*clock), value, mask & 0xFF00) as u16;
                }
            }
            0x4 => {
                if mask & GENERATOR_MASK != 0 {
                    self.selected_control = (value & GENERATOR_MASK) as u8;
                }
                if let Some(control) = self.controls.get_mut(usize::from(self.selected_control)) {
                    *control = merge(*control, value, mask & !0xFF);
                }
            }
            0x8 => {
                if mask & GENERATOR_MASK != 0 {
                    self.selected_divider = (value & GENERATOR_MASK) as u8;
                }
                if let Some(divider) = self.dividers.get_mut(usize::from(self.selected_divider)) {
                    *divider = merge(*divider, value, mask & !0xFF);
                }
            }
            _ => return false,
        }
        true
    }

    fn generator_rate(&self, generator: usize) -> u64 {
        let Some(control) = self.controls.get(generator).copied() else {
            return 0;
        };
        if control & GENERATOR_ENABLED == 0 {
            return 0;
        }
        let source = control >> 8 & 0x1F;
        let rate = match source {
            SOURCE_GENERATOR_1 if generator != 1 => self.generator_rate(1),
            _ if SOURCE_INTERNAL_32K.contains(&source) => RATE_32K,
            SOURCE_INTERNAL_8M => RATE_8M >> self.internal_prescaler,
            SOURCE_DFLL => RATE_DFLL,
            SOURCE_DPLL => RATE_DPLL,
            _ => 0,
        };
        let divider = self.dividers[generator] >> 8 & 0xFFFF;
        if control & DIVIDE_BY_POWER != 0 {
            rate >> (divider + 1).min(MAX_DIVIDER_POWER)
        } else {
            rate / u64::from(divider.max(1))
        }
    }

    pub fn rate(&self, peripheral: usize) -> u64 {
        let clock = self.peripherals.get(peripheral).copied().unwrap_or(0);
        if clock & CLOCK_ENABLED == 0 {
            return 0;
        }
        self.generator_rate(usize::from(clock >> 8 & 0xF))
    }
}

impl Persist for Clocks {
    fn save(&self, writer: &mut Writer) {
        writer.u16s(&self.peripherals);
        writer.u32s(&self.controls);
        writer.u32s(&self.dividers);
        writer.u8(self.selected_peripheral);
        writer.u8(self.selected_control);
        writer.u8(self.selected_divider);
        writer.u8(self.internal_prescaler as u8);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.u16s(&mut self.peripherals)?;
        reader.u32s(&mut self.controls)?;
        reader.u32s(&mut self.dividers)?;
        self.selected_peripheral = reader.choice(SELECTOR_MASK as u8 + 1, "arm clock")?;
        self.selected_control = reader.choice(GENERATOR_MASK as u8 + 1, "arm clock")?;
        self.selected_divider = reader.choice(GENERATOR_MASK as u8 + 1, "arm clock")?;
        self.internal_prescaler = u32::from(reader.choice(4, "arm clock")?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchdog_clock_runs_at_one_kilohertz_after_reset() {
        assert_eq!(Clocks::new().rate(CLOCK_WATCHDOG), 1024);
    }

    #[test]
    fn peripheral_clock_follows_its_generator() {
        let mut clocks = Clocks::new();
        assert_eq!(clocks.rate(CLOCK_SERCOM_0), 0);
        clocks.write(0x4, GENERATOR_ENABLED | SOURCE_DFLL << 8, u32::MAX);
        clocks.write(0x0, 0x4014 << 16, 0xFFFF_0000);
        assert_eq!(clocks.rate(CLOCK_SERCOM_0), 48_000_000);
        clocks.write(0x8, 3 << 8, u32::MAX);
        assert_eq!(clocks.rate(CLOCK_SERCOM_0), 16_000_000);
    }
}
