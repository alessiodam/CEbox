use crate::state::{Persist, Reader, StateError, Writer};

const PORT_COUNT: usize = 0x80;
const DEFAULT_PROTECTED: u32 = 0xD1_887C;
const DEFAULT_PRIVILEGED: u32 = 0xFF_FFFF;
const CPU_RATES: [u64; 4] = [6_000_000, 12_000_000, 24_000_000, 48_000_000];
const BATTERY_FULL: u8 = 5;
const SLEEP_VALUE: u8 = 0xC4;
const PANEL_RESET_BIT: u8 = 1 << 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ControlEffect {
    None,
    Crash,
    CpuRate(u64),
    LcdDisable,
    LcdEnable,
    PanelReset,
}

#[derive(Clone, Debug)]
pub struct Control {
    pub ports: [u8; PORT_COUNT],
    pub cpu_speed: u8,
    pub battery_level: u8,
    pub battery_status: u8,
    pub charging: bool,
    pub privileged: u32,
    pub stack_limit: u32,
    pub protected_start: u32,
    pub protected_end: u32,
    pub protection_status: u8,
    pub protected_ports_unlocked: u8,
    pub flash_unlocked: u8,
    pub off: bool,
}

fn byte_of(value: u32, index: u8, base: u8) -> u8 {
    (value >> ((index - base) * 8)) as u8
}

fn with_byte(value: u32, index: u8, base: u8, byte: u8) -> u32 {
    let shift = (index - base) * 8;
    (value & !(0xFF << shift)) | (u32::from(byte) << shift)
}

impl Control {
    pub fn new() -> Control {
        Control {
            ports: [0; PORT_COUNT],
            cpu_speed: 0,
            battery_level: BATTERY_FULL,
            battery_status: 0,
            charging: false,
            privileged: DEFAULT_PRIVILEGED,
            stack_limit: 0,
            protected_start: DEFAULT_PROTECTED,
            protected_end: DEFAULT_PROTECTED,
            protection_status: 0,
            protected_ports_unlocked: 0,
            flash_unlocked: 0,
            off: false,
        }
    }

    pub fn reset(&mut self) {
        let battery_level = self.battery_level;
        let charging = self.charging;
        *self = Control::new();
        self.battery_level = battery_level;
        self.charging = charging;
        self.ports[0x0F] = 0x02;
    }

    #[inline]
    pub fn protects(&self, address: u32) -> bool {
        address >= self.protected_start && address <= self.protected_end
    }

    pub fn protected_ports_unlocked(&self) -> bool {
        self.protected_ports_unlocked & 4 != 0
    }

    pub fn flash_unlocked(&self) -> bool {
        self.flash_unlocked & 0x0C == 0x0C
    }

    pub fn read(&self, port: u16, usb_status: u8) -> u8 {
        let index = port as u8;
        match index {
            0x02 => self.battery_status,
            0x03 => 0,
            0x06 => self.protected_ports_unlocked,
            0x08 => 0x7F,
            0x0B => self.ports[0x0B] | u8::from(self.charging) << 1,
            0x0F => self.ports[0x0F] | usb_status,
            0x1C => 0x80,
            0x1D..=0x1F => byte_of(self.privileged, index, 0x1D),
            0x20..=0x22 => byte_of(self.protected_start, index, 0x20),
            0x23..=0x25 => byte_of(self.protected_end, index, 0x23),
            0x28 => self.flash_unlocked,
            0x3A..=0x3C => byte_of(self.stack_limit, index, 0x3A),
            0x3D => self.protection_status,
            _ => self.ports.get(usize::from(index)).copied().unwrap_or(0),
        }
    }

    fn battery_step(&self, level: u8, value: u8, high: u8, low: u8) -> u8 {
        if self.battery_level == level {
            0
        } else if value & 0x80 != 0 {
            high
        } else {
            low
        }
    }

    pub fn write(&mut self, port: u16, value: u8) -> ControlEffect {
        let index = port as u8;
        match index {
            0x00 => {
                self.ports[0] = value & 0x93;
                if value & 0x40 != 0 {
                    self.off = true;
                }
                self.battery_status = match self.battery_status {
                    3 => self.battery_step(1, value, 5, 0),
                    5 => self.battery_step(2, value, 0, 7),
                    7 => self.battery_step(3, value, 9, 0),
                    9 => self.battery_step(4, value, 0, 11),
                    other => other,
                };
                if value & 0x10 != 0 {
                    return ControlEffect::Crash;
                }
            }
            0x01 => {
                self.ports[1] = value & 19;
                self.cpu_speed = value & 3;
                return ControlEffect::CpuRate(CPU_RATES[usize::from(self.cpu_speed)]);
            }
            0x05 => {
                let crash = (self.ports[5] & !value) & 0x40 != 0;
                self.ports[5] = value & 0x1F;
                if crash {
                    return ControlEffect::Crash;
                }
            }
            0x06 => {
                self.protected_ports_unlocked = value & 7;
                if !self.protected_ports_unlocked() {
                    self.flash_unlocked &= !0x08;
                }
            }
            0x07 => {
                self.battery_status = u8::from(value & 0x90 != 0);
                self.ports[7] = value;
            }
            0x09 => return self.write_port_9(value),
            0x0A => {
                if self.battery_status == 3 {
                    self.battery_status += 1;
                }
                self.ports[0x0A] = value;
            }
            0x0C => {
                self.battery_status = 0;
                self.ports[0x0C] = value;
            }
            0x0D => {
                self.ports[0x0D] = (value & 0xF) << 4 | (value & 0xF);
                return if value & 0x08 == 0 {
                    ControlEffect::LcdDisable
                } else {
                    ControlEffect::LcdEnable
                };
            }
            0x0F => self.ports[0x0F] = value & 3,
            0x1D..=0x1F => self.privileged = with_byte(self.privileged, index, 0x1D, value),
            0x20..=0x22 => {
                self.protected_start = with_byte(self.protected_start, index, 0x20, value)
            }
            0x23..=0x25 => self.protected_end = with_byte(self.protected_end, index, 0x23, value),
            0x28 => self.flash_unlocked = (self.flash_unlocked | 5) & value,
            0x29 => self.ports[0x29] = value & 1,
            0x3A..=0x3C => self.stack_limit = with_byte(self.stack_limit, index, 0x3A, value),
            0x3E => self.protection_status &= !value,
            _ => {
                if let Some(slot) = self.ports.get_mut(usize::from(index)) {
                    *slot = value;
                }
            }
        }
        ControlEffect::None
    }

    fn write_port_9(&mut self, value: u8) -> ControlEffect {
        if self.battery_status == 1 {
            self.battery_status = if self.battery_level == 0 || value & 0x80 != 0 {
                0
            } else {
                3
            };
        }
        if self.battery_status == 0
            && self.battery_level != 0
            && self.ports[7] & 0x90 != 0
            && self.ports[0] & 0x80 != 0
            && value & 0xA0 == 0xA0
        {
            self.battery_status = 1;
        }
        let panel_reset = (self.ports[9] & !value) & PANEL_RESET_BIT != 0;
        self.ports[9] = value;
        if value & !0x10 == SLEEP_VALUE {
            self.ports[0] |= 0x40;
            return ControlEffect::Crash;
        }
        if panel_reset {
            return ControlEffect::PanelReset;
        }
        ControlEffect::None
    }
}

impl Default for Control {
    fn default() -> Control {
        Control::new()
    }
}

impl Persist for Control {
    fn save(&self, writer: &mut Writer) {
        writer.bytes(&self.ports);
        for value in [
            self.cpu_speed,
            self.battery_level,
            self.battery_status,
            self.protection_status,
            self.protected_ports_unlocked,
            self.flash_unlocked,
        ] {
            writer.u8(value);
        }
        writer.bool(self.charging);
        writer.bool(self.off);
        writer.u32s(&[
            self.privileged,
            self.stack_limit,
            self.protected_start,
            self.protected_end,
        ]);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.bytes_into(&mut self.ports, "control ports")?;
        self.cpu_speed = reader.choice(4, "cpu speed")?;
        self.battery_level = reader.choice(BATTERY_FULL + 1, "battery level")?;
        self.battery_status = reader.u8()?;
        self.protection_status = reader.u8()?;
        self.protected_ports_unlocked = reader.u8()?;
        self.flash_unlocked = reader.u8()?;
        self.charging = reader.bool()?;
        self.off = reader.bool()?;
        self.privileged = reader.u32()?;
        self.stack_limit = reader.u32()?;
        self.protected_start = reader.u32()?;
        self.protected_end = reader.u32()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flash_unlock_needs_both_bits() {
        let mut control = Control::new();
        control.flash_unlocked = 0x08;
        control.write(0x28, 0x04);
        assert!(!control.flash_unlocked());
        control.flash_unlocked = 0x08;
        control.write(0x28, 0x0C);
        assert!(control.flash_unlocked());
    }

    #[test]
    fn speed_port_selects_cpu_rate() {
        let mut control = Control::new();
        assert_eq!(
            control.write(0x01, 0x03),
            ControlEffect::CpuRate(48_000_000)
        );
    }
}
