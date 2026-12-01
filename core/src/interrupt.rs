use crate::state::{Persist, Reader, StateError, Writer};

pub const INTERRUPT_ON: u32 = 1 << 0;
pub const INTERRUPT_TIMER1: u32 = 1 << 1;
pub const INTERRUPT_OS_TIMER: u32 = 1 << 4;
pub const INTERRUPT_KEYPAD: u32 = 1 << 10;
pub const INTERRUPT_LCD: u32 = 1 << 11;
pub const INTERRUPT_RTC: u32 = 1 << 12;
pub const INTERRUPT_USB: u32 = 1 << 13;
pub const INTERRUPT_POWER: u32 = 1 << 15;
pub const INTERRUPT_UART: u32 = 1 << 16;
pub const INTERRUPT_SPI: u32 = 1 << 18;
pub const INTERRUPT_WAKE: u32 = 1 << 19;

const LINE_MASK: u32 = 0x3F_FFFF;
const REVISION: u32 = 0x0001_0900;
const LINE_COUNT: u8 = 22;
const REGISTER_STATUS: u16 = 0;
const REGISTER_ENABLED: u16 = 1;
const REGISTER_ACKNOWLEDGE: u16 = 2;
const REGISTER_LATCHED: u16 = 3;
const REGISTER_INVERTED: u16 = 4;
const REGISTER_MASKED: u16 = 5;
const REGISTER_REVISION: u16 = 20;
const REGISTER_LINE_COUNT: u16 = 21;
const SECOND_BANK: u16 = 8;

#[derive(Clone, Copy, Default, Debug)]
pub struct Bank {
    pub status: u32,
    pub enabled: u32,
    pub latched: u32,
    pub inverted: u32,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Interrupts {
    pub banks: [Bank; 2],
}

fn byte_of(value: u32, shift: u32) -> u8 {
    (value >> shift) as u8
}

fn with_byte(value: u32, shift: u32, byte: u8) -> u32 {
    (value & !(0xFF << shift)) | (u32::from(byte) << shift)
}

impl Interrupts {
    pub fn reset(&mut self) {
        *self = Interrupts::default();
        self.set(INTERRUPT_POWER, true);
    }

    pub fn pending(&self) -> bool {
        self.banks[0].status & self.banks[0].enabled != 0
    }

    pub fn set(&mut self, mask: u32, set: bool) {
        let mask = mask & LINE_MASK;
        for bank in &mut self.banks {
            if set ^ (bank.inverted & mask != 0) {
                bank.status |= mask;
            } else {
                bank.status &= !mask | bank.latched;
            }
        }
    }

    fn decode(port: u16) -> (u16, usize, u32) {
        let index = port >> 2 & 0x3F;
        let bank = usize::from(port >> 5 & 1);
        let shift = u32::from(port & 3) << 3;
        (index, bank, shift)
    }

    pub fn read(&self, port: u16) -> u8 {
        let (index, bank, shift) = Interrupts::decode(port);
        let bank_state = &self.banks[bank];
        let register = if (SECOND_BANK..SECOND_BANK * 2).contains(&index) {
            index - SECOND_BANK
        } else {
            index
        };
        match register {
            REGISTER_STATUS if index < REGISTER_REVISION => byte_of(bank_state.status, shift),
            REGISTER_ENABLED => byte_of(bank_state.enabled, shift),
            REGISTER_LATCHED => byte_of(bank_state.latched, shift),
            REGISTER_INVERTED => byte_of(bank_state.inverted, shift),
            REGISTER_MASKED => byte_of(bank_state.status & bank_state.enabled, shift),
            REGISTER_REVISION => byte_of(REVISION, shift),
            REGISTER_LINE_COUNT if shift & 16 == 0 => LINE_COUNT,
            _ => 0,
        }
    }

    pub fn write(&mut self, port: u16, value: u8) {
        let (index, bank, shift) = Interrupts::decode(port);
        if index >= SECOND_BANK * 2 {
            return;
        }
        let bank_state = &mut self.banks[bank];
        match index % SECOND_BANK {
            REGISTER_ENABLED => {
                bank_state.enabled = with_byte(bank_state.enabled, shift, value) & LINE_MASK
            }
            REGISTER_ACKNOWLEDGE => {
                bank_state.status &= !((u32::from(value) << shift) & bank_state.latched)
            }
            REGISTER_LATCHED => {
                bank_state.latched = with_byte(bank_state.latched, shift, value) & LINE_MASK
            }
            REGISTER_INVERTED => {
                bank_state.inverted = with_byte(bank_state.inverted, shift, value) & LINE_MASK
            }
            _ => {}
        }
    }
}

impl Persist for Interrupts {
    fn save(&self, writer: &mut Writer) {
        for bank in &self.banks {
            writer.u32s(&[bank.status, bank.enabled, bank.latched, bank.inverted]);
        }
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        for bank in &mut self.banks {
            bank.status = reader.u32()? & LINE_MASK;
            bank.enabled = reader.u32()? & LINE_MASK;
            bank.latched = reader.u32()? & LINE_MASK;
            bank.inverted = reader.u32()? & LINE_MASK;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latched_line_stays_set_until_acknowledged() {
        let mut interrupts = Interrupts::default();
        interrupts.write(0x0C, 0x10);
        interrupts.write(0x04, 0x10);
        interrupts.set(INTERRUPT_OS_TIMER, true);
        interrupts.set(INTERRUPT_OS_TIMER, false);
        assert!(interrupts.pending());
        interrupts.write(0x08, 0x10);
        assert!(!interrupts.pending());
    }
}
