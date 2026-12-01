use crate::state::{Persist, Reader, StateError, Writer};

const PORT_COUNT: usize = 0x100;
const BRIGHTNESS_PORT: u8 = 0x24;
const FULL_LEVEL: u32 = 310;
const LEVEL_RANGE: u32 = 160;
const CHANNEL_MASK: u32 = 0xFF;
const CHANNEL_SHIFTS: [u32; 3] = [0, 8, 16];

#[derive(Clone, Debug)]
pub struct Backlight {
    pub ports: [u8; PORT_COUNT],
    pub brightness: u8,
}

impl Backlight {
    pub fn new() -> Backlight {
        let mut backlight = Backlight {
            ports: [0; PORT_COUNT],
            brightness: 0xFF,
        };
        backlight.reset();
        backlight
    }

    pub fn reset(&mut self) {
        self.ports = [0; PORT_COUNT];
        self.ports[0x00] = 0x64;
        self.ports[0x01] = 0x64;
        self.ports[0x02] = 0x61;
        self.ports[0x03] = 0x4C;
        self.ports[0x20] = 0xFF;
        self.brightness = 0xFF;
    }

    pub fn read(&self, port: u16) -> u8 {
        let index = port >> 2 & 0xFF;
        match index {
            0x02 | 0x03 | 0x04 | 0x07 => 0,
            0x09 => self.brightness,
            _ => self.ports[usize::from(index)],
        }
    }

    pub fn write(&mut self, port: u16, value: u8) {
        let index = port as u8;
        match index {
            0x01 | 0x02 | 0x03 | 0x0B => {}
            0x21 | 0x22 | 0x25 | 0x26 => {
                if value != 0 {
                    self.brightness = 0;
                }
            }
            BRIGHTNESS_PORT => self.brightness = value,
            _ => self.ports[usize::from(index)] = value,
        }
    }
}

impl Backlight {
    pub fn dim(&self, frame: &mut [u32]) {
        let level = FULL_LEVEL.saturating_sub(u32::from(self.brightness));
        if level >= LEVEL_RANGE {
            return;
        }
        for pixel in frame.iter_mut() {
            let mut dimmed = 0;
            for shift in CHANNEL_SHIFTS {
                let channel = (*pixel >> shift & CHANNEL_MASK) * level / LEVEL_RANGE;
                dimmed |= channel << shift;
            }
            *pixel = dimmed;
        }
    }
}

impl Default for Backlight {
    fn default() -> Backlight {
        Backlight::new()
    }
}

impl Persist for Backlight {
    fn save(&self, writer: &mut Writer) {
        writer.bytes(&self.ports);
        writer.u8(self.brightness);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.bytes_into(&mut self.ports, "backlight ports")?;
        self.brightness = reader.u8()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_brightness_values_keep_full_light_and_high_ones_dim() {
        let mut backlight = Backlight::new();
        let mut frame = [0x00A0_A0A0];
        backlight.brightness = 100;
        backlight.dim(&mut frame);
        assert_eq!(frame[0], 0x00A0_A0A0);
        backlight.brightness = 230;
        backlight.dim(&mut frame);
        assert_eq!(frame[0], 0x0050_5050);
        backlight.brightness = 0xFF;
        let mut frame = [0x00FF_FFFF];
        backlight.dim(&mut frame);
        assert_eq!(frame[0], 0x0057_5757);
    }
}
