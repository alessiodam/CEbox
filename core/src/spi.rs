use crate::{
    coprocessor::Coprocessor,
    interrupt::INTERRUPT_SPI,
    panel::Panel,
    schedule::{Event, Schedule},
    state::{Persist, Reader, StateError, Writer},
};

const FIFO_DEPTH: u8 = 16;
const FIFO_MASK: u8 = FIFO_DEPTH - 1;
const WIDTH: u32 = 32;
const FEATURES: u32 = 0xE;
const PANEL_FRAME_BITS: u8 = 9;
const CR0_MASKS: [u32; 16] = [
    0xF18C, 0xF8EF, 0xF0AC, 0xF3FC, 0xF18C, 0xF4C0, 0xF3AC, 0xF3AC, 0xF18C, 0xFBEF, 0xF0AC, 0xF3FC,
    0xF18C, 0xF4C0, 0xF3AC, 0xF3AC,
];
const CR0_LOOPBACK: u32 = 1 << 7;
const CR0_FLASH: u32 = 1 << 11;
const CR2_ENABLE: u32 = 1 << 0;
const CR2_RECEIVE: u32 = 1 << 7;
const CR2_TRANSMIT: u32 = 1 << 8;
const CR2_CLEAR_RX: u32 = 1 << 2;
const CR2_CLEAR_TX: u32 = 1 << 3;
const STATUS_TX_UNDERFLOW: u8 = 1 << 1;
const STATUS_THRESHOLDS: u8 = 1 << 3 | 1 << 2;
const REVISION: u32 = 0x01 << 16 | 0x21 << 8;

pub enum SpiDevice<'a> {
    Panel(&'a mut Panel),
    Coprocessor(&'a mut Coprocessor),
}

impl SpiDevice<'_> {
    fn next_frame(&mut self) -> (u8, u32) {
        match self {
            SpiDevice::Panel(_) => (PANEL_FRAME_BITS, 0),
            SpiDevice::Coprocessor(chip) => {
                let (bits, frame) = chip.next_frame();
                (bits, frame << (WIDTH - u32::from(bits)))
            }
        }
    }

    fn transfer(&mut self, frame: u32, schedule: &mut Schedule) {
        match self {
            SpiDevice::Panel(panel) => panel.transfer(frame, schedule),
            SpiDevice::Coprocessor(chip) => chip.transfer(frame),
        }
    }

    fn answers(&self) -> bool {
        matches!(self, SpiDevice::Coprocessor(_))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Spi {
    pub cr0: u32,
    pub cr1: u32,
    pub cr2: u32,
    pub interrupt_control: u32,
    pub interrupt_status: u8,
    rx_frame: u32,
    tx_frame: u32,
    device_frame: u32,
    transfer_bits: u8,
    device_bits: u8,
    rx_index: u8,
    rx_count: u8,
    tx_index: u8,
    tx_count: u8,
    rx_fifo: [u32; FIFO_DEPTH as usize],
    tx_fifo: [u32; FIFO_DEPTH as usize],
    pub selected: bool,
}

impl Spi {
    pub fn reset(&mut self) {
        *self = Spi::default();
    }

    fn threshold_status(&self) -> u8 {
        let tx_threshold = (self.interrupt_control >> 12 & 0x1F) as u8;
        let rx_threshold = (self.interrupt_control >> 7 & 0x1F) as u8;
        u8::from(tx_threshold != 0 && self.tx_count <= tx_threshold) << 3
            | u8::from(rx_threshold != 0 && self.rx_count >= rx_threshold) << 2
    }

    fn update_interrupt(&self, schedule: &mut Schedule) {
        schedule.set_interrupt(
            INTERRUPT_SPI,
            self.interrupt_control & u32::from(self.interrupt_status) != 0,
        );
    }

    fn update_thresholds(&mut self, schedule: &mut Schedule) {
        if self.interrupt_control & (0x1F << 12 | 0x1F << 7) != 0 {
            let difference = (self.interrupt_status & STATUS_THRESHOLDS) ^ self.threshold_status();
            if difference != 0 {
                self.interrupt_status ^= difference;
                self.update_interrupt(schedule);
            }
        }
    }

    fn bit_time(&self) -> u64 {
        u64::from(self.cr1 & 0xFFFF) + 1
    }

    fn next_transfer(&mut self, device: Option<&mut SpiDevice>, schedule: &mut Schedule) -> u64 {
        if self.transfer_bits == 0 {
            let transmit = self.cr2 & CR2_TRANSMIT != 0;
            let available = transmit && self.tx_count != 0;
            if self.cr2 & CR2_RECEIVE != 0 {
                if self.cr0 & CR0_FLASH == 0 && transmit && self.tx_count == 0 {
                    return 0;
                }
                if self.rx_count >= FIFO_DEPTH - u8::from(self.tx_count == 0) {
                    return 0;
                }
            } else if !available {
                return 0;
            }
            self.transfer_bits = ((self.cr1 >> 16 & 0x1F) + 1) as u8;
            self.tx_frame = self.tx_fifo[usize::from(self.tx_index & FIFO_MASK)]
                << (WIDTH - u32::from(self.transfer_bits));
            if available {
                self.tx_index = self.tx_index.wrapping_add(1);
                self.tx_count -= 1;
                self.update_thresholds(schedule);
            } else if transmit {
                self.interrupt_status |= STATUS_TX_UNDERFLOW;
                self.update_interrupt(schedule);
            }
        }
        if self.device_bits == 0
            && let Some(device) = device
        {
            (self.device_bits, self.device_frame) = device.next_frame();
        }
        u64::from(self.transfer_bits.min(self.device_bits)) * self.bit_time()
    }

    pub fn fired(&mut self, device: &mut SpiDevice, schedule: &mut Schedule) {
        if self.transfer_bits != 0 {
            let bits = self.transfer_bits.min(self.device_bits);
            let shift = u32::from(bits);
            self.rx_frame = self.rx_frame.checked_shl(shift).unwrap_or(0);
            if self.cr0 & CR0_LOOPBACK != 0 {
                self.rx_frame |= self.tx_frame >> (WIDTH - shift);
            } else if device.answers() {
                self.rx_frame |= self.device_frame >> (WIDTH - shift);
            }
            self.device_frame = self.device_frame.checked_shl(shift).unwrap_or(0)
                | self.tx_frame >> (WIDTH - shift);
            self.tx_frame = self.tx_frame.checked_shl(shift).unwrap_or(0);
            self.device_bits -= bits;
            if self.device_bits == 0 {
                device.transfer(self.device_frame, schedule);
                (self.device_bits, self.device_frame) = device.next_frame();
            }
            self.transfer_bits -= bits;
            if self.transfer_bits == 0 && self.cr2 & CR2_RECEIVE != 0 {
                let slot = usize::from(self.rx_index.wrapping_add(self.rx_count) & FIFO_MASK);
                self.rx_fifo[slot] = self.rx_frame;
                self.rx_count += 1;
                self.update_thresholds(schedule);
            }
        }
        let ticks = self.next_transfer(Some(device), schedule);
        if ticks != 0 {
            schedule.repeat(Event::Spi, ticks);
        }
    }

    pub fn update(&mut self, schedule: &mut Schedule) {
        self.update_thresholds(schedule);
        if self.cr2 & CR2_ENABLE == 0 {
            if self.device_bits != 0 || schedule.active(Event::Spi) {
                self.selected = false;
                self.device_frame = 0;
                self.device_bits = 0;
                self.tx_frame = 0;
                self.transfer_bits = 0;
                schedule.clear(Event::Spi);
            }
        } else if !schedule.active(Event::Spi) {
            if self.device_bits == 0 {
                self.selected = true;
                schedule.set(Event::Spi, self.bit_time());
            } else {
                let ticks = self.next_transfer(None, schedule);
                if ticks != 0 {
                    schedule.set(Event::Spi, ticks);
                }
            }
        }
    }

    pub fn read(&mut self, port: u16, schedule: &mut Schedule) -> u8 {
        let shift = u32::from(port & 3) << 3;
        let value = match port >> 2 {
            0x00 => self.cr0 & CR0_MASKS[(self.cr0 >> 12 & 0xF) as usize],
            0x01 => self.cr1,
            0x02 => self.cr2,
            0x03 => {
                u32::from(self.tx_count) << 12
                    | u32::from(self.rx_count) << 4
                    | u32::from(self.transfer_bits != 0) << 2
                    | u32::from(self.tx_count != FIFO_DEPTH) << 1
                    | u32::from(self.rx_count == FIFO_DEPTH)
            }
            0x04 => self.interrupt_control,
            0x05 => {
                let value = u32::from(self.interrupt_status);
                self.interrupt_status &= !(STATUS_TX_UNDERFLOW | 1);
                self.update_interrupt(schedule);
                value
            }
            0x06 => {
                let value = self.rx_fifo[usize::from(self.rx_index & FIFO_MASK)];
                if shift == 0 && self.rx_count != 0 {
                    self.rx_index = self.rx_index.wrapping_add(1);
                    self.rx_count -= 1;
                    self.update(schedule);
                }
                value
            }
            0x18 => REVISION,
            0x07 | 0x19 => {
                FEATURES << 24
                    | u32::from(FIFO_DEPTH - 1) << 16
                    | u32::from(FIFO_DEPTH - 1) << 8
                    | (WIDTH - 1)
            }
            _ => 0,
        };
        (value >> shift) as u8
    }

    pub fn write(&mut self, port: u16, byte: u8, schedule: &mut Schedule) {
        let shift = u32::from(port & 3) << 3;
        let value = u32::from(byte) << shift;
        let keep = !(0xFFu32 << shift);
        let mut changed = false;
        match port >> 2 {
            0x00 => {
                if (self.cr0 ^ value) & !keep & CR0_FLASH != 0 {
                    changed = true;
                }
                self.cr0 = (self.cr0 & keep) | (value & 0xFFFF);
            }
            0x01 => self.cr1 = (self.cr1 & keep) | (value & 0x7F_FFFF),
            0x02 => {
                if value & CR2_CLEAR_RX != 0 {
                    self.rx_index = 0;
                    self.rx_count = 0;
                    changed = true;
                }
                if value & CR2_CLEAR_TX != 0 {
                    self.tx_index = 0;
                    self.tx_count = 0;
                    changed = true;
                }
                if (self.cr2 ^ value) & !keep & (CR2_TRANSMIT | CR2_RECEIVE | CR2_ENABLE) != 0 {
                    changed = true;
                }
                self.cr2 = (self.cr2 & keep) | (value & 0xF83);
            }
            0x04 => {
                self.interrupt_control = (self.interrupt_control & keep) | (value & 0x1_FFBF);
                self.interrupt_status &= !STATUS_THRESHOLDS;
                self.interrupt_status |= self.threshold_status();
                self.update_interrupt(schedule);
            }
            0x06 => {
                let slot = usize::from(self.tx_index.wrapping_add(self.tx_count) & FIFO_MASK);
                self.tx_fifo[slot] = (self.tx_fifo[slot] & keep) | value;
                if shift == 0 && self.tx_count != FIFO_DEPTH {
                    self.tx_count += 1;
                    changed = true;
                }
            }
            _ => {}
        }
        if changed {
            self.update(schedule);
        }
    }
}

impl Persist for Spi {
    fn save(&self, writer: &mut Writer) {
        writer.u32s(&[
            self.cr0,
            self.cr1,
            self.cr2,
            self.interrupt_control,
            self.rx_frame,
            self.tx_frame,
            self.device_frame,
        ]);
        for value in [
            self.interrupt_status,
            self.transfer_bits,
            self.device_bits,
            self.rx_index,
            self.rx_count,
            self.tx_index,
            self.tx_count,
        ] {
            writer.u8(value);
        }
        writer.u32s(&self.rx_fifo);
        writer.u32s(&self.tx_fifo);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.cr0 = reader.u32()?;
        self.cr1 = reader.u32()?;
        self.cr2 = reader.u32()?;
        self.interrupt_control = reader.u32()?;
        self.rx_frame = reader.u32()?;
        self.tx_frame = reader.u32()?;
        self.device_frame = reader.u32()?;
        self.interrupt_status = reader.u8()?;
        self.transfer_bits = reader.choice(33, "spi transfer")?;
        self.device_bits = reader.choice(33, "spi transfer")?;
        self.rx_index = reader.u8()?;
        self.rx_count = reader.choice(FIFO_DEPTH + 1, "spi fifo")?;
        self.tx_index = reader.u8()?;
        self.tx_count = reader.choice(FIFO_DEPTH + 1, "spi fifo")?;
        reader.u32s(&mut self.rx_fifo)?;
        reader.u32s(&mut self.tx_fifo)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_frame_drains_from_fifo() {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut spi = Spi::default();
        let mut panel = Panel::default();
        spi.write(0x18, 0x2A, &mut schedule);
        assert_eq!(spi.read(0x0D, &mut schedule) >> 4, 1);
        spi.write(0x05, 0x00, &mut schedule);
        spi.write(0x18, 0x08, &mut schedule);
        spi.write(0x08, 0x01, &mut schedule);
        spi.write(0x09, 0x01, &mut schedule);
        for _ in 0..4 {
            spi.fired(&mut SpiDevice::Panel(&mut panel), &mut schedule);
        }
        assert_eq!(spi.read(0x0D, &mut schedule) >> 4, 0);
    }
}
