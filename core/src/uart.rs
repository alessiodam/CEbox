use crate::{
    coprocessor::Coprocessor,
    interrupt::INTERRUPT_UART,
    schedule::{Event, Schedule},
    state::{Persist, Reader, StateError, Writer},
};

const FIFO_DEPTH: u8 = 16;
const FIFO_MASK: u8 = FIFO_DEPTH - 1;
const RX_TIMEOUT_DELAY: u8 = 4;
const MODEM_BITS: u8 = 0x0F;
const LCR_CHARACTER_LENGTH: u8 = 3;
const LCR_STOP_BITS: u8 = 1 << 2;
const LCR_PARITY_ENABLE: u8 = 1 << 3;
const LCR_PARITY_EVEN: u8 = 1 << 4;
const LCR_PARITY_STICK: u8 = 1 << 5;
const LCR_BREAK: u8 = 1 << 6;
const LCR_DIVISOR_LATCH: u8 = 1 << 7;
const MCR_LOOPBACK: u8 = 1 << 4;
const LSR_DATA_READY: u8 = 1 << 0;
const LSR_OVERRUN: u8 = 1 << 1;
const LSR_ERRORS: u8 = 0x1E;
const LSR_HOLDING_EMPTY: u8 = 1 << 5;
const LSR_TRANSMITTER_EMPTY: u8 = 1 << 6;
const LSR_FIFO_ERROR: u8 = 1 << 7;
const ISR_RECEIVE: u8 = 1 << 0;
const ISR_TRANSMIT: u8 = 1 << 1;
const ISR_LINE: u8 = 1 << 2;
const ISR_MODEM: u8 = 1 << 3;
const FIFO_ENABLE: u8 = 1 << 0;
const FIFO_CLEAR_RX: u8 = 1 << 1;
const FIFO_CLEAR_TX: u8 = 1 << 2;
const TRIGGER_LEVELS: u32 = 0x0D08_0401;
const COPROCESSOR_LINE_CONTROL: u8 = 3;
const COPROCESSOR_DIVISOR: u16 = 13;
const REVISION_REGISTERS: [(u16, u8); 3] = [(0x68, 0x01), (0x6C, 0x01), (0x70, 0x10)];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Transfer {
    character: u8,
    line_control: u8,
    divisor: u16,
}

#[derive(Clone, Debug, Default)]
pub struct Uart {
    divisor: u16,
    interrupt_enable: u8,
    interrupt_status: u8,
    fifo_control: u8,
    line_control: u8,
    modem_control: u8,
    line_status: u8,
    modem_status: u8,
    scratch: u8,
    transmitting: bool,
    tx_index: u8,
    tx_count: u8,
    shift: u8,
    rx_timeout: bool,
    rx_timeout_characters: u8,
    rx_index: u8,
    rx_count: u8,
    rx_errors: u8,
    tx_fifo: [u8; FIFO_DEPTH as usize],
    rx_fifo: [u8; FIFO_DEPTH as usize],
    rx_status: [u8; FIFO_DEPTH as usize],
    loopback: Option<Transfer>,
    linked: bool,
}

impl Uart {
    pub fn reset(&mut self, schedule: &mut Schedule) {
        let loopback = self.loopback;
        let linked = self.linked;
        *self = Uart {
            loopback,
            linked,
            line_status: LSR_TRANSMITTER_EMPTY | LSR_HOLDING_EMPTY,
            ..Uart::default()
        };
        self.set_timer(true, schedule);
    }

    fn loopback_mode(&self) -> bool {
        self.modem_control & MCR_LOOPBACK != 0
    }

    fn modem_inputs(&self) -> u8 {
        if self.loopback_mode() {
            self.modem_control & MODEM_BITS
        } else {
            self.modem_status >> 4 & MODEM_BITS
        }
    }

    fn fifo_enabled(&self) -> bool {
        self.fifo_control & FIFO_ENABLE != 0
    }

    fn character_ticks(&self) -> u64 {
        let divisor = u64::from(self.divisor.wrapping_sub(1)) + 1;
        let control = self.line_control;
        let bits = 1
            + 5
            + u64::from(control & 3)
            + u64::from(control >> 3 & 1)
            + 1
            + u64::from(control >> 2 & 1);
        divisor * bits
    }

    fn timer_should_run(&self) -> bool {
        self.linked || self.transmitting || self.rx_timeout_characters != 0
    }

    fn update_interrupt(&self, schedule: &mut Schedule) {
        schedule.set_interrupt(
            INTERRUPT_UART,
            self.interrupt_enable & self.interrupt_status != 0,
        );
    }

    fn set_timer(&self, force: bool, schedule: &mut Schedule) {
        if self.timer_should_run() {
            if force || !schedule.active(Event::Uart) {
                schedule.set(Event::Uart, self.character_ticks());
            }
        } else {
            schedule.clear(Event::Uart);
        }
    }

    fn reset_rx_timeout(&mut self, schedule: &mut Schedule) {
        self.rx_timeout = false;
        self.rx_timeout_characters = if self.rx_count != 0 && self.fifo_enabled() {
            RX_TIMEOUT_DELAY
        } else {
            0
        };
        self.set_timer(false, schedule);
    }

    fn update_rx_trigger(&mut self) {
        let level = if self.fifo_enabled() && !self.rx_timeout {
            (TRIGGER_LEVELS >> (u32::from(self.fifo_control >> 6 & 3) * 8)) as u8
        } else {
            1
        };
        self.interrupt_status &= !ISR_RECEIVE;
        if self.rx_count >= level {
            self.interrupt_status |= ISR_RECEIVE;
        }
    }

    fn next_transmit(&mut self) {
        let bits = 5 + (self.line_control & 3);
        self.shift =
            self.tx_fifo[usize::from(self.tx_index & FIFO_MASK)] & ((1u16 << bits) - 1) as u8;
        self.tx_index = self.tx_index.wrapping_add(1);
        self.tx_count -= 1;
        if self.tx_count == 0 {
            self.line_status |= LSR_HOLDING_EMPTY;
            self.interrupt_status |= ISR_TRANSMIT;
        }
    }

    pub fn set_linked(&mut self, linked: bool, schedule: &mut Schedule) {
        if linked != self.linked {
            self.linked = linked;
            self.set_timer(false, schedule);
        }
    }

    fn receive_character(&mut self, chip: Option<&mut Coprocessor>) -> bool {
        let received = if self.loopback_mode() {
            self.loopback.take()
        } else {
            chip.and_then(Coprocessor::serial_take)
                .map(|character| Transfer {
                    character,
                    line_control: COPROCESSOR_LINE_CONTROL,
                    divisor: COPROCESSOR_DIVISOR,
                })
        };
        let Some(transfer) = received else {
            return false;
        };
        let mut character = transfer.character;
        let mut status = 0;
        if transfer.divisor != self.divisor {
            status = 1 << 3;
        } else {
            let difference = (self.line_control
                & (LCR_CHARACTER_LENGTH
                    | LCR_STOP_BITS
                    | LCR_PARITY_ENABLE
                    | LCR_PARITY_EVEN
                    | LCR_PARITY_STICK))
                ^ transfer.line_control;
            if difference != 0 {
                if difference & LCR_BREAK != 0 {
                    character = 0;
                    status = 1 << 4 | 1 << 3;
                } else if difference & (LCR_CHARACTER_LENGTH | LCR_STOP_BITS | LCR_PARITY_ENABLE)
                    != 0
                {
                    status = 1 << 3;
                } else if transfer.line_control & LCR_PARITY_ENABLE != 0 {
                    let mut parity = difference & LCR_PARITY_EVEN != 0;
                    if difference & LCR_PARITY_STICK != 0 {
                        parity ^= character.count_ones() % 2 == 1;
                    }
                    status = u8::from(parity) << 2;
                }
            }
        }
        let index = usize::from(self.rx_index.wrapping_add(self.rx_count) & FIFO_MASK);
        if self.fifo_enabled() {
            if self.rx_count == FIFO_DEPTH {
                self.line_status |= LSR_OVERRUN;
                self.interrupt_status |= ISR_LINE;
                return false;
            }
            self.rx_fifo[index] = character;
            self.rx_status[index] = status;
            if status != 0 {
                self.rx_errors += 1;
                self.line_status |= LSR_FIFO_ERROR;
            }
            if self.rx_timeout_characters == 0 {
                self.rx_timeout_characters = RX_TIMEOUT_DELAY;
            }
        } else {
            self.rx_fifo[index] = character;
            if self.rx_count == 1 {
                self.line_status |= LSR_OVERRUN | status;
                self.interrupt_status |= ISR_LINE;
                return true;
            }
        }
        let was_empty = self.rx_count == 0;
        self.rx_count += 1;
        if was_empty {
            self.line_status |= LSR_DATA_READY | status;
            if status != 0 {
                self.interrupt_status |= ISR_LINE;
            }
        }
        true
    }

    pub fn fired(&mut self, mut chip: Option<&mut Coprocessor>, schedule: &mut Schedule) {
        if self.transmitting {
            if self.loopback_mode() {
                self.loopback = Some(Transfer {
                    character: self.shift,
                    line_control: self.line_control,
                    divisor: self.divisor,
                });
            } else if let Some(chip) = &mut chip {
                chip.serial_receive(self.shift);
            }
            if self.tx_count != 0 {
                self.next_transmit();
            } else {
                self.transmitting = false;
                self.line_status |= LSR_TRANSMITTER_EMPTY;
            }
        }
        if !self.receive_character(chip) && self.rx_timeout_characters != 0 {
            self.rx_timeout_characters -= 1;
            self.rx_timeout = self.rx_timeout_characters == 0;
        }
        self.update_rx_trigger();
        self.update_interrupt(schedule);
        if self.timer_should_run() {
            schedule.repeat(Event::Uart, self.character_ticks());
        }
    }

    pub fn read(&mut self, port: u16, schedule: &mut Schedule) -> u8 {
        let latched = self.line_control & LCR_DIVISOR_LATCH != 0;
        match port {
            0x00 if latched => self.divisor as u8,
            0x00 if self.rx_count == 0 => 0,
            0x00 => {
                let index = usize::from(self.rx_index & FIFO_MASK);
                let value = self.rx_fifo[index];
                if self.rx_status[index] != 0 {
                    self.rx_errors = self.rx_errors.saturating_sub(1);
                    if self.rx_errors == 0 {
                        self.line_status &= !LSR_FIFO_ERROR;
                    }
                }
                self.rx_index = self.rx_index.wrapping_add(1);
                self.rx_count -= 1;
                if self.rx_count != 0 {
                    let next = self.rx_status[usize::from(self.rx_index & FIFO_MASK)];
                    self.line_status |= next;
                    if next != 0 {
                        self.interrupt_status |= ISR_LINE;
                    }
                } else {
                    self.line_status &= !LSR_DATA_READY;
                }
                self.reset_rx_timeout(schedule);
                self.update_rx_trigger();
                self.update_interrupt(schedule);
                value
            }
            0x04 if latched => (self.divisor >> 8) as u8,
            0x04 => self.interrupt_enable,
            0x08 => {
                let pending = self.interrupt_enable & self.interrupt_status;
                let mut value = if pending & ISR_LINE != 0 {
                    6
                } else if pending & ISR_RECEIVE != 0 {
                    4 | u8::from(self.rx_timeout) << 3
                } else if pending & ISR_TRANSMIT != 0 {
                    self.interrupt_status &= !ISR_TRANSMIT;
                    schedule.set_interrupt(INTERRUPT_UART, pending & !ISR_TRANSMIT != 0);
                    2
                } else {
                    u8::from(pending == 0)
                };
                value |= self.tx_count & FIFO_DEPTH;
                if self.fifo_enabled() {
                    value |= 0xC0;
                }
                value
            }
            0x0C => self.line_control,
            0x10 => self.modem_control,
            0x14 => {
                let value = self.line_status;
                self.line_status &= !LSR_ERRORS;
                if self.interrupt_status & ISR_LINE != 0 {
                    self.interrupt_status &= !ISR_LINE;
                    self.update_interrupt(schedule);
                }
                value
            }
            0x18 => {
                let value = self.modem_inputs() << 4 | (self.modem_status & MODEM_BITS);
                self.modem_status &= !MODEM_BITS;
                if self.interrupt_status & ISR_MODEM != 0 {
                    self.interrupt_status &= !ISR_MODEM;
                    self.update_interrupt(schedule);
                }
                value
            }
            0x1C => self.scratch,
            _ => REVISION_REGISTERS
                .iter()
                .find(|(address, _)| *address == port)
                .map_or(0, |(_, value)| *value),
        }
    }

    pub fn write(&mut self, port: u16, value: u8, schedule: &mut Schedule) {
        let latched = self.line_control & LCR_DIVISOR_LATCH != 0;
        match port {
            0x00 if latched => {
                self.divisor = (self.divisor & 0xFF00) | u16::from(value);
                self.set_timer(true, schedule);
            }
            0x00 => {
                let limit = if self.fifo_enabled() { FIFO_DEPTH } else { 1 };
                if self.tx_count != limit {
                    let slot = usize::from(self.tx_index.wrapping_add(self.tx_count) & FIFO_MASK);
                    self.tx_fifo[slot] = value;
                    self.tx_count += 1;
                    self.line_status &= !(LSR_TRANSMITTER_EMPTY | LSR_HOLDING_EMPTY);
                    self.interrupt_status &= !ISR_TRANSMIT;
                    if !self.transmitting {
                        self.next_transmit();
                        self.transmitting = true;
                        self.set_timer(true, schedule);
                    }
                    self.update_interrupt(schedule);
                }
            }
            0x04 if latched => {
                self.divisor = (self.divisor & 0x00FF) | u16::from(value) << 8;
                self.set_timer(true, schedule);
            }
            0x04 => {
                self.interrupt_enable = value;
                self.update_interrupt(schedule);
            }
            0x08 => {
                let difference = self.fifo_control ^ value;
                self.fifo_control = value & !(FIFO_CLEAR_TX | FIFO_CLEAR_RX);
                if difference & (FIFO_CLEAR_TX | FIFO_ENABLE) != 0 {
                    self.tx_index = 0;
                    self.tx_count = 0;
                    self.interrupt_status |= ISR_TRANSMIT;
                    self.line_status |= LSR_TRANSMITTER_EMPTY | LSR_HOLDING_EMPTY;
                    if self.transmitting {
                        self.line_status &= !LSR_TRANSMITTER_EMPTY;
                    }
                }
                if difference & (FIFO_CLEAR_RX | FIFO_ENABLE) != 0 {
                    self.rx_status = [0; FIFO_DEPTH as usize];
                    self.rx_index = 0;
                    self.rx_count = 0;
                    self.rx_errors = 0;
                    self.line_status &= !(LSR_FIFO_ERROR | LSR_DATA_READY);
                    self.reset_rx_timeout(schedule);
                }
                self.update_rx_trigger();
                self.update_interrupt(schedule);
            }
            0x0C => {
                let difference = self.line_control ^ value;
                self.line_control = value;
                if difference & (LCR_CHARACTER_LENGTH | LCR_STOP_BITS | LCR_PARITY_ENABLE) != 0 {
                    self.set_timer(true, schedule);
                }
            }
            0x10 => {
                let before = self.modem_inputs();
                self.modem_control = value;
                let difference = before ^ self.modem_inputs();
                if difference != 0 {
                    self.modem_status |= difference;
                    self.interrupt_status |= ISR_MODEM;
                    self.update_interrupt(schedule);
                }
            }
            0x1C => self.scratch = value,
            _ => {}
        }
    }
}

impl Persist for Uart {
    fn save(&self, writer: &mut Writer) {
        writer.u16(self.divisor);
        for value in [
            self.interrupt_enable,
            self.interrupt_status,
            self.fifo_control,
            self.line_control,
            self.modem_control,
            self.line_status,
            self.modem_status,
            self.scratch,
            self.tx_index,
            self.tx_count,
            self.shift,
            self.rx_timeout_characters,
            self.rx_index,
            self.rx_count,
            self.rx_errors,
        ] {
            writer.u8(value);
        }
        writer.bool(self.transmitting);
        writer.bool(self.rx_timeout);
        writer.bytes(&self.tx_fifo);
        writer.bytes(&self.rx_fifo);
        writer.bytes(&self.rx_status);
        writer.bool(self.loopback.is_some());
        let loopback = self.loopback.unwrap_or_default();
        writer.u8(loopback.character);
        writer.u8(loopback.line_control);
        writer.u16(loopback.divisor);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.divisor = reader.u16()?;
        self.interrupt_enable = reader.u8()?;
        self.interrupt_status = reader.u8()?;
        self.fifo_control = reader.u8()?;
        self.line_control = reader.u8()?;
        self.modem_control = reader.u8()?;
        self.line_status = reader.u8()?;
        self.modem_status = reader.u8()?;
        self.scratch = reader.u8()?;
        self.tx_index = reader.u8()?;
        self.tx_count = reader.choice(FIFO_DEPTH + 1, "uart fifo")?;
        self.shift = reader.u8()?;
        self.rx_timeout_characters = reader.u8()?;
        self.rx_index = reader.u8()?;
        self.rx_count = reader.choice(FIFO_DEPTH + 1, "uart fifo")?;
        self.rx_errors = reader.u8()?;
        self.transmitting = reader.bool()?;
        self.rx_timeout = reader.bool()?;
        reader.bytes_into(&mut self.tx_fifo, "uart fifo")?;
        reader.bytes_into(&mut self.rx_fifo, "uart fifo")?;
        reader.bytes_into(&mut self.rx_status, "uart fifo")?;
        let present = reader.bool()?;
        let transfer = Transfer {
            character: reader.u8()?,
            line_control: reader.u8()?,
            divisor: reader.u16()?,
        };
        self.loopback = present.then_some(transfer);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_returns_transmitted_byte() {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut uart = Uart::default();
        uart.reset(&mut schedule);
        uart.write(0x0C, LCR_DIVISOR_LATCH | 3, &mut schedule);
        uart.write(0x00, 1, &mut schedule);
        uart.write(0x0C, 3, &mut schedule);
        uart.write(0x10, MCR_LOOPBACK, &mut schedule);
        uart.write(0x00, 0x5A, &mut schedule);
        uart.fired(None, &mut schedule);
        uart.fired(None, &mut schedule);
        assert_eq!(
            uart.read(0x14, &mut schedule) & LSR_DATA_READY,
            LSR_DATA_READY
        );
        assert_eq!(uart.read(0x00, &mut schedule), 0x5A);
    }
}
