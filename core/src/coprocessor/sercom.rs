use crate::{
    coprocessor::CLOCK_RATE,
    state::{Persist, Reader, StateError, Writer},
};

const ENABLE: u32 = 1 << 1;
const SOFTWARE_RESET: u32 = 1 << 0;
const MODE_USART_INTERNAL: u32 = 1;
const MODE_SPI_SLAVE: u32 = 2;
const MODE_SPI_MASTER: u32 = 3;
const IMMEDIATE_OVERFLOW: u32 = 1 << 8;
const LEAST_BIT_FIRST: u32 = 1 << 30;
const TWO_STOP_BITS: u32 = 1 << 6;
const PRELOAD: u32 = 1 << 6;
const SELECT_DETECT: u32 = 1 << 9;
const TRANSMIT_ENABLE: u32 = 1 << 16;
const RECEIVE_ENABLE: u32 = 1 << 17;
const DYNAMIC_CONTROL: u32 = TRANSMIT_ENABLE | RECEIVE_ENABLE;
const FLAG_EMPTY: u8 = 1 << 0;
const FLAG_COMPLETE: u8 = 1 << 1;
const FLAG_RECEIVED: u8 = 1 << 2;
const FLAG_SELECTED: u8 = 1 << 3;
const FLAG_ERROR: u8 = 1 << 7;
const STATUS_OVERFLOW: u16 = 1 << 2;
const RECEIVE_DEPTH: usize = 2;
const DATA_MASK: u32 = 0x1FF;
const IDLE_LINE: u16 = 0xFF;
const NEVER: u64 = u64::MAX;

#[derive(Clone, Debug)]
pub struct Sercom {
    control_a: u32,
    control_b: u32,
    baud: u16,
    pulse: u8,
    interrupts: u8,
    flags: u8,
    status: u16,
    address: u32,
    debug: u8,
    buffer: Option<u16>,
    shift: Option<u16>,
    last: u16,
    received: [u16; RECEIVE_DEPTH],
    received_count: u8,
    overflowed: bool,
    selected: bool,
    finish_at: u64,
}

fn merge(old: u32, value: u32, mask: u32) -> u32 {
    old & !mask | value & mask
}

impl Sercom {
    pub fn new() -> Sercom {
        Sercom {
            control_a: 0,
            control_b: 0,
            baud: 0,
            pulse: 0,
            interrupts: 0,
            flags: 0,
            status: 0,
            address: 0,
            debug: 0,
            buffer: None,
            shift: None,
            last: 0,
            received: [0; RECEIVE_DEPTH],
            received_count: 0,
            overflowed: false,
            selected: false,
            finish_at: NEVER,
        }
    }

    pub fn reset(&mut self) {
        let selected = self.selected;
        *self = Sercom::new();
        self.selected = selected;
    }

    fn enabled(&self) -> bool {
        self.control_a & ENABLE != 0
    }

    fn mode(&self) -> u32 {
        self.control_a >> 2 & 7
    }

    fn slave_ready(&self) -> bool {
        self.enabled() && self.mode() == MODE_SPI_SLAVE
    }

    fn spi_mode(&self) -> bool {
        matches!(self.mode(), MODE_SPI_SLAVE | MODE_SPI_MASTER)
    }

    fn character_bits(&self) -> u32 {
        let size = self.control_b & 7;
        if self.spi_mode() || size < 5 {
            8 + (size & 1)
        } else {
            size
        }
    }

    fn ordered(&self, value: u16) -> u16 {
        let flip = (self.control_a & LEAST_BIT_FIRST != 0) == self.spi_mode();
        if flip {
            value.reverse_bits() >> (16 - self.character_bits())
        } else {
            value
        }
    }

    fn character_cycles(&self, clock: u64) -> u64 {
        if clock == 0 {
            return NEVER;
        }
        let baud = u64::from(self.baud);
        let bits = u64::from(self.character_bits());
        if self.spi_mode() {
            return (bits * 2 * (baud + 1) * CLOCK_RATE).div_ceil(clock);
        }
        let frame = 2
            + bits
            + u64::from(self.control_a >> 24 & 1)
            + u64::from(self.control_b & TWO_STOP_BITS != 0);
        let sampling = self.control_a >> 13 & 7;
        let samples: u64 = match sampling {
            0 | 1 => 16,
            2 | 3 => 8,
            _ => 3,
        };
        if matches!(sampling, 1 | 3) {
            let eighths = ((baud & 0x1FFF) * 8 + (baud >> 13)).max(8);
            return (frame * samples * eighths * CLOCK_RATE).div_ceil(clock * 8);
        }
        (frame * samples * 0x1_0000 * CLOCK_RATE).div_ceil(clock * (0x1_0000 - baud))
    }

    fn set_flag(&mut self, flag: u8, set: bool) {
        if set {
            self.flags |= flag;
        } else {
            self.flags &= !flag;
        }
    }

    fn drop_received(&mut self) {
        self.received_count = 0;
        self.overflowed = false;
        self.set_flag(FLAG_RECEIVED, false);
        self.status &= !STATUS_OVERFLOW;
    }

    fn report_overflow(&mut self) {
        self.status |= STATUS_OVERFLOW;
        self.flags |= FLAG_ERROR;
    }

    fn push_received(&mut self, value: u16) {
        if self.control_b & RECEIVE_ENABLE == 0 {
            return;
        }
        let count = usize::from(self.received_count);
        if count == RECEIVE_DEPTH {
            if self.control_a & IMMEDIATE_OVERFLOW != 0 {
                self.report_overflow();
            } else {
                self.overflowed = true;
            }
            return;
        }
        self.received[count] = value;
        self.received_count += 1;
        self.flags |= FLAG_RECEIVED;
    }

    fn pop_received(&mut self) -> u16 {
        let value = self.received[0];
        if self.received_count != 0 {
            self.received[0] = self.received[1];
            self.received_count -= 1;
            if self.received_count == 0 {
                self.set_flag(FLAG_RECEIVED, false);
                if std::mem::take(&mut self.overflowed) {
                    self.report_overflow();
                }
            }
        }
        value
    }

    pub fn has_data(&self) -> bool {
        self.flags & FLAG_RECEIVED != 0
    }

    pub fn wants_data(&self) -> bool {
        self.enabled() && self.flags & FLAG_EMPTY != 0
    }

    pub fn interrupt(&self) -> bool {
        self.flags & self.interrupts != 0
    }

    pub fn next_event(&self) -> u64 {
        self.finish_at
    }

    pub fn service(&mut self, now: u64, clock: u64) -> Option<u8> {
        if self.finish_at > now {
            return None;
        }
        let sent = self.shift.take();
        self.shift = self.buffer.take();
        self.flags |= FLAG_EMPTY;
        if self.shift.is_some() {
            self.finish_at = self
                .finish_at
                .saturating_add(self.character_cycles(clock).max(1));
        } else {
            self.finish_at = NEVER;
            self.flags |= FLAG_COMPLETE;
        }
        if self.mode() == MODE_SPI_MASTER {
            self.push_received(IDLE_LINE);
            return None;
        }
        sent.map(|value| self.ordered(value) as u8)
    }

    pub fn receive(&mut self, value: u8) {
        if self.enabled() && self.mode() <= MODE_USART_INTERNAL {
            self.push_received(self.ordered(u16::from(value)));
        }
    }

    pub fn select(&mut self, selected: bool) {
        if self.selected == selected {
            return;
        }
        self.selected = selected;
        if !self.slave_ready() {
            return;
        }
        if selected {
            if self.control_b & SELECT_DETECT != 0 {
                self.flags |= FLAG_SELECTED;
            }
        } else {
            self.flags |= FLAG_COMPLETE;
            self.last = self.shift.take().unwrap_or(self.last);
            self.set_flag(FLAG_EMPTY, self.buffer.is_none());
        }
    }

    pub fn next_frame(&mut self) -> (u8, u32) {
        if !self.slave_ready() {
            return (8, 0);
        }
        let value = match self.shift.or_else(|| self.buffer.take()) {
            Some(value) => value,
            None => self.last,
        };
        self.shift = Some(value);
        self.set_flag(FLAG_EMPTY, self.buffer.is_none());
        (self.character_bits() as u8, u32::from(self.ordered(value)))
    }

    pub fn transfer(&mut self, frame: u32) {
        if !self.slave_ready() {
            return;
        }
        let value = self.ordered((frame & DATA_MASK) as u16);
        self.push_received(value);
        self.last = value;
        self.shift = self.buffer.take();
        self.flags |= FLAG_EMPTY;
    }

    pub fn read(&mut self, offset: u32, lanes: u32) -> Option<u32> {
        Some(match offset {
            0x00 => self.control_a,
            0x04 => self.control_b,
            0x0C => u32::from(self.baud) | u32::from(self.pulse) << 16,
            0x14 => u32::from(self.interrupts) | u32::from(self.interrupts) << 16,
            0x18 => u32::from(self.flags) | u32::from(self.status) << 16,
            0x1C => 0,
            0x24 => self.address,
            0x28 if lanes & 0xFFFF != 0 => u32::from(self.pop_received()),
            0x28 => 0,
            0x30 => u32::from(self.debug),
            _ => return None,
        })
    }

    pub fn write(&mut self, offset: u32, value: u32, mask: u32, now: u64, clock: u64) -> bool {
        match offset {
            0x00 => self.store_control(merge(self.control_a, value, mask)),
            0x04 => {
                let allowed = if self.enabled() {
                    DYNAMIC_CONTROL
                } else {
                    u32::MAX
                };
                self.control_b = merge(self.control_b, value, mask & allowed);
                if self.control_b & RECEIVE_ENABLE == 0 {
                    self.drop_received();
                }
            }
            0x0C => {
                if !self.enabled() {
                    self.baud = merge(u32::from(self.baud), value, mask) as u16;
                }
                self.pulse = merge(u32::from(self.pulse), value >> 16, mask >> 16) as u8;
            }
            0x14 => {
                let value = value & mask;
                self.interrupts &= !(value as u8);
                self.interrupts |= (value >> 16) as u8;
            }
            0x18 => {
                let value = value & mask;
                self.flags &= !(value as u8 & !(FLAG_EMPTY | FLAG_RECEIVED));
                self.status &= !((value >> 16) as u16);
            }
            0x24 => self.address = merge(self.address, value, mask),
            0x28 => {
                if mask & 0xFFFF != 0 {
                    self.write_data((value & mask & DATA_MASK) as u16, now, clock);
                }
            }
            0x30 => self.debug = (value & mask) as u8 & 1,
            _ => return false,
        }
        true
    }

    fn store_control(&mut self, value: u32) {
        if value & SOFTWARE_RESET != 0 {
            self.reset();
            return;
        }
        let was_enabled = self.enabled();
        if !was_enabled {
            self.control_a = value;
            if self.enabled() {
                self.set_flag(FLAG_EMPTY, self.buffer.is_none());
            }
        } else if value & ENABLE == 0 {
            self.control_a &= !ENABLE;
            self.buffer = None;
            self.shift = None;
            self.finish_at = NEVER;
            self.drop_received();
            self.set_flag(FLAG_EMPTY, false);
        }
    }

    fn write_data(&mut self, value: u16, now: u64, clock: u64) {
        self.set_flag(FLAG_COMPLETE, false);
        if self.mode() == MODE_SPI_SLAVE {
            if self.control_b & PRELOAD != 0 && self.shift.is_none() {
                self.shift = Some(value);
            } else {
                self.buffer = Some(value);
                self.set_flag(FLAG_EMPTY, false);
            }
            return;
        }
        if !self.enabled()
            || (self.mode() <= MODE_USART_INTERNAL && self.control_b & TRANSMIT_ENABLE == 0)
        {
            return;
        }
        if self.shift.is_none() {
            self.shift = Some(value);
            self.finish_at = now.saturating_add(self.character_cycles(clock).max(1));
        } else {
            self.buffer = Some(value);
            self.set_flag(FLAG_EMPTY, false);
        }
    }
}

fn save_slot(writer: &mut Writer, slot: Option<u16>) {
    writer.bool(slot.is_some());
    writer.u16(slot.unwrap_or(0));
}

fn load_slot(reader: &mut Reader) -> Result<Option<u16>, StateError> {
    let present = reader.bool()?;
    let value = reader.u16()? & DATA_MASK as u16;
    Ok(present.then_some(value))
}

impl Persist for Sercom {
    fn save(&self, writer: &mut Writer) {
        writer.u32s(&[self.control_a, self.control_b, self.address]);
        writer.u16s(&[self.baud, self.status, self.last]);
        writer.u16s(&self.received);
        for value in [
            self.pulse,
            self.interrupts,
            self.flags,
            self.debug,
            self.received_count,
        ] {
            writer.u8(value);
        }
        save_slot(writer, self.buffer);
        save_slot(writer, self.shift);
        writer.bool(self.overflowed);
        writer.bool(self.selected);
        writer.u64(self.finish_at);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.control_a = reader.u32()?;
        self.control_b = reader.u32()?;
        self.address = reader.u32()?;
        self.baud = reader.u16()?;
        self.status = reader.u16()?;
        self.last = reader.u16()? & DATA_MASK as u16;
        reader.u16s(&mut self.received)?;
        self.pulse = reader.u8()?;
        self.interrupts = reader.u8()?;
        self.flags = reader.u8()?;
        self.debug = reader.u8()?;
        self.received_count = reader.choice(RECEIVE_DEPTH as u8 + 1, "arm serial fifo")?;
        self.buffer = load_slot(reader)?;
        self.shift = load_slot(reader)?;
        self.overflowed = reader.bool()?;
        self.selected = reader.bool()?;
        self.finish_at = reader.u64()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: u32 = u32::MAX;

    fn slave() -> Sercom {
        let mut port = Sercom::new();
        port.write(0x04, PRELOAD | SELECT_DETECT | RECEIVE_ENABLE, ALL, 0, 0);
        port.write(0x00, MODE_SPI_SLAVE << 2 | ENABLE, ALL, 0, 0);
        port
    }

    #[test]
    fn slave_sends_preloaded_data_then_repeats_what_it_received() {
        let mut port = slave();
        port.write(0x28, 0x5A, ALL, 0, 0);
        port.select(true);
        assert_eq!(port.next_frame(), (8, 0x5A));
        port.transfer(0xC3);
        assert_eq!(port.next_frame(), (8, 0xC3));
        assert_eq!(port.read(0x28, ALL), Some(0xC3));
        port.select(false);
        let flags = port.read(0x18, ALL).unwrap() as u8;
        assert_eq!(flags & FLAG_COMPLETE, FLAG_COMPLETE);
        assert_eq!(flags & FLAG_SELECTED, FLAG_SELECTED);
        assert_eq!(flags & FLAG_RECEIVED, 0);
    }

    #[test]
    fn a_third_unread_character_overflows() {
        let mut port = slave();
        for value in 1..=3 {
            port.transfer(value);
        }
        assert_eq!(port.read(0x28, ALL), Some(1));
        assert_eq!(port.read(0x28, ALL), Some(2));
        let word = port.read(0x18, ALL).unwrap();
        assert_ne!(word >> 16 & u32::from(STATUS_OVERFLOW), 0);
        assert_ne!(word & u32::from(FLAG_ERROR), 0);
    }

    #[test]
    fn usart_character_takes_ten_bits_at_the_programmed_rate() {
        let mut port = Sercom::new();
        port.write(0x0C, 63019, ALL, 0, 0);
        port.write(0x04, TRANSMIT_ENABLE, ALL, 0, 0);
        let control = MODE_USART_INTERNAL << 2 | LEAST_BIT_FIRST | ENABLE;
        port.write(0x00, control, ALL, 0, 0);
        port.write(0x28, 0x41, ALL, 0, CLOCK_RATE);
        let cycles = port.next_event();
        assert!((4150..4180).contains(&cycles), "{cycles}");
        assert_eq!(port.service(cycles, CLOCK_RATE), Some(0x41));
        assert_eq!(port.next_event(), NEVER);
    }
}
