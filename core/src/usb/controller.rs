use crate::{
    interrupt::INTERRUPT_USB,
    schedule::Schedule,
    state::{Persist, Reader, StateError, Writer},
    usb::{peripheral::Speed, port::PortEvents, registers::*},
};

pub const EP0_DATA_SIZE: usize = 8;
const EP0_LANE_SIZE: usize = 4;
const PORT_BYTE_MASK: u16 = 3;
const STATUS_STATUS_BYTE: u8 = 0x80;
const STATUS_B_DEVICE_BYTE: u8 = 0x40;
const SPEED_NONE: u8 = 0;
const SPEED_LOW: u8 = 1;
const SPEED_FULL: u8 = 2;
const SPEED_CHOICES: u8 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Request {
    None,
    StatusStage,
    Stall,
    Dma {
        endpoint: u8,
        to_host: bool,
        length: usize,
    },
}

#[derive(Clone, Debug)]
pub struct Controller {
    pub words: [u32; WORD_COUNT],
    pub(super) ep0_data: [u8; EP0_DATA_SIZE],
    pub(super) ep0_lanes: u8,
    pub(super) peripheral: Option<Speed>,
    pub(super) powered: bool,
    pub(super) events: PortEvents,
    pub(super) defer_in: bool,
    pub(super) out_acknowledged: u8,
}

impl Controller {
    pub fn new() -> Controller {
        let mut controller = Controller {
            words: [0; WORD_COUNT],
            ep0_data: [0; EP0_DATA_SIZE],
            ep0_lanes: 0,
            peripheral: None,
            powered: false,
            events: PortEvents::default(),
            defer_in: false,
            out_acknowledged: ALL_FIFOS,
        };
        controller.reset();
        controller
    }

    pub fn reset(&mut self) {
        self.words = [0; WORD_COUNT];
        for (offset, value) in DEFAULTS {
            self.words[offset / 4] = value;
        }
        for endpoint in 0..ENDPOINT_REGISTER_COUNT {
            self.words[ENDPOINT_START + endpoint] = ENDPOINT_DEFAULT;
        }
        self.ep0_data = [0; EP0_DATA_SIZE];
        self.ep0_lanes = 0;
        self.powered = false;
        self.events = PortEvents::default();
        self.out_acknowledged = ALL_FIFOS;
        if let Some(speed) = self.peripheral.take() {
            self.attach_peripheral(speed);
        }
    }

    pub fn status(&self) -> u8 {
        let control = self.words[OTG_CONTROL];
        (if control & OTG_SESSION_VALID != 0 {
            STATUS_STATUS_BYTE
        } else {
            0
        }) | if control & OTG_B_DEVICE != 0 {
            STATUS_B_DEVICE_BYTE
        } else {
            0
        }
    }

    pub fn update_interrupt(&mut self, schedule: &mut Schedule) {
        let mut group = 0;
        for index in 0..3 {
            if self.words[GROUP0_STATUS + index] & !self.words[GROUP_MASK + 1 + index] != 0 {
                group |= 1 << index;
            }
        }
        self.words[GROUP_STATUS] = group;
        let device = group & !self.words[GROUP_MASK] != 0
            && self.words[DEVICE_CONTROL] & DEVICE_GLOBAL_INTERRUPT != 0;
        let otg = self.words[OTG_INTERRUPT_STATUS] & self.words[OTG_INTERRUPT_ENABLE] != 0;
        let host = self.words[USB_STATUS] & self.words[USB_INTERRUPT_ENABLE] != 0;
        let status = (if device { GLOBAL_DEVICE } else { 0 }
            | if otg { GLOBAL_OTG } else { 0 }
            | if host { GLOBAL_HOST } else { 0 })
            & !self.words[GLOBAL_MASK];
        self.words[GLOBAL_STATUS] = status;
        schedule.set_interrupt(INTERRUPT_USB, status != 0);
    }

    fn gated(&self, port: u16) -> bool {
        (self.words[DMA_CONTROL] >> DMA_GATE_SHIFT) & self.words[PHY_TEST] & PHY_UNPLUG != 0
            && (GATED_START..GATED_END).contains(&port)
    }

    fn ep0_advance(&mut self, lane: u16) -> usize {
        let bit = 1u8 << lane;
        let index = usize::from(lane)
            + if self.ep0_lanes & bit != 0 {
                EP0_LANE_SIZE
            } else {
                0
            };
        if self.words[DMA_FIFO] & DMA_FIFO_CX != 0 {
            self.words[GROUP0_STATUS] &= !GROUP0_SETUP;
            self.ep0_lanes ^= bit;
        }
        index
    }

    pub fn read(&mut self, port: u16) -> u8 {
        if (EP0_DATA_START..EP0_DATA_END).contains(&port) {
            let index = self.ep0_advance(port & PORT_BYTE_MASK);
            return self.ep0_data[index];
        }
        if self.gated(port) {
            return 0;
        }
        let shift = u32::from(port & PORT_BYTE_MASK) << 3;
        self.words
            .get(usize::from(port >> 2))
            .map_or(0, |value| (value >> shift) as u8)
    }

    pub fn write(&mut self, port: u16, value: u8, schedule: &mut Schedule) -> Request {
        if self.gated(port) {
            return Request::None;
        }
        let request = self.write_register(port, value, schedule);
        self.update_interrupt(schedule);
        request
    }

    fn write_register(&mut self, port: u16, value: u8, schedule: &mut Schedule) -> Request {
        if (EP0_DATA_START..EP0_DATA_END).contains(&port) {
            self.ep0_advance(port & PORT_BYTE_MASK);
            return Request::None;
        }
        let word = usize::from(port >> 2);
        if word >= WORD_COUNT {
            return Request::None;
        }
        let shift = u32::from(port & PORT_BYTE_MASK) << 3;
        let byte_mask = BYTE_MASK << shift;
        let shifted = u32::from(value) << shift;
        if word == ENDPOINT_MAP || word == ENDPOINT_MAP + 1 || word == FIFO_MAP {
            let mask = if word == FIFO_MAP {
                FIFO_MAP_MASK << shift
            } else {
                byte_mask
            };
            self.words[word] = (self.words[word] & !byte_mask) | (shifted & mask);
            return Request::None;
        }
        if word == PORT_STATUS {
            self.write_port_status(shift, shifted, schedule);
            return Request::None;
        }
        if word == CX_FIFO {
            if shifted & CX_FINISHED != 0 {
                self.words[GROUP0_STATUS] &= !GROUP0_END;
                return Request::StatusStage;
            }
            if shifted & CX_STALL != 0 {
                return Request::Stall;
            }
            return Request::None;
        }
        let mut held = 0;
        if word == GROUP1_STATUS {
            for fifo in 0..FIFO_COUNT {
                let bits = GROUP1_RX_BITS << (fifo * 2);
                if shifted & bits != 0 {
                    self.out_acknowledged |= 1 << fifo;
                }
                if self.words[FIFO_STATUS + fifo] & FIFO_COUNT_MASK != 0 {
                    held |= self.words[GROUP1_STATUS] & bits;
                }
            }
        }
        match kind(word * 4) {
            Kind::ReadOnly => {}
            Kind::Masked(mask) => {
                self.words[word] = (self.words[word] & !byte_mask) | (shifted & mask & byte_mask);
            }
            Kind::ClearOnWrite(mask) => self.words[word] &= !(shifted & mask),
        }
        self.words[word] |= held;
        if word == USB_COMMAND {
            self.write_command(shifted);
        }
        if word == OTG_CONTROL {
            self.sync_bus_power();
        }
        if word == DMA_CONTROL && shifted & DMA_START != 0 {
            return self.start_dma();
        }
        Request::None
    }

    fn write_command(&mut self, shifted: u32) {
        let command = self.words[USB_COMMAND];
        let status = &mut self.words[USB_STATUS];
        *status &= !(STATUS_ASYNC | STATUS_PERIODIC | STATUS_HALTED);
        if command & COMMAND_ASYNC != 0 {
            *status |= STATUS_ASYNC;
        }
        if command & COMMAND_PERIODIC != 0 {
            *status |= STATUS_PERIODIC;
        }
        if command & COMMAND_RUN == 0 {
            *status |= STATUS_HALTED;
        }
        if shifted & COMMAND_RESET != 0 {
            self.words[USB_COMMAND] = COMMAND_DEFAULT;
            self.words[USB_STATUS] = STATUS_HALTED;
            self.words[USB_INTERRUPT_ENABLE] = 0;
            self.words[FRAME_INDEX] = 0;
            self.words[SEGMENT] = 0;
            if self.peripheral.is_some() && self.words[PORT_STATUS] & PORT_CONNECTED != 0 {
                self.words[PORT_STATUS] |= PORT_CONNECT_CHANGE;
                self.words[USB_STATUS] |= STATUS_PORT_CHANGE;
            }
        }
    }

    fn write_port_status(&mut self, shift: u32, shifted: u32, schedule: &mut Schedule) {
        let byte_mask = BYTE_MASK << shift;
        let old = self.words[PORT_STATUS];
        let mut port = old;
        port &= !((shifted & PORT_CLEAR_MASK) | (PORT_RESET_FIELD & byte_mask))
            ^ (PORT_ENABLED & byte_mask);
        port |= shifted & PORT_WRITE_MASK;
        self.words[PORT_STATUS] = port;
        if (old ^ port) & PORT_RESET != 0 && self.peripheral.is_some() {
            self.finish_host_reset(old & PORT_RESET != 0);
            self.update_interrupt(schedule);
            return;
        }
        if (old ^ port) & PORT_RESET != 0 {
            let reset_completed = old & PORT_RESET != 0;
            let mut updated = port & !PORT_ENABLED;
            if reset_completed {
                updated |= PORT_ENABLED;
            }
            if (port ^ updated) & PORT_ENABLED != 0 {
                updated |= PORT_ENABLE_CHANGE;
                self.words[PORT_STATUS] = updated;
                self.words[USB_STATUS] |= STATUS_PORT_CHANGE;
                self.update_interrupt(schedule);
            } else {
                self.words[PORT_STATUS] = updated;
            }
            let otg = &mut self.words[OTG_CONTROL];
            *otg |= OTG_SESSION_VALID;
            *otg &= !OTG_SPEED_MASK;
            if self.words[DEVICE_CONTROL] & DEVICE_FULL_SPEED_FORCED == 0 {
                self.words[OTG_CONTROL] |= OTG_SPEED_HIGH;
            }
        }
    }
}

impl Persist for Controller {
    fn save(&self, writer: &mut Writer) {
        writer.u32s(&self.words);
        writer.bytes(&self.ep0_data);
        writer.u8(self.ep0_lanes);
        writer.u8(match self.peripheral {
            None => SPEED_NONE,
            Some(Speed::Low) => SPEED_LOW,
            Some(Speed::Full) => SPEED_FULL,
        });
        writer.bool(self.powered);
        writer.u8(self.out_acknowledged);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.u32s(&mut self.words)?;
        reader.bytes_into(&mut self.ep0_data, "usb setup packet")?;
        self.ep0_lanes = reader.u8()?;
        self.peripheral = match reader.choice(SPEED_CHOICES, "usb peripheral speed")? {
            SPEED_LOW => Some(Speed::Low),
            SPEED_FULL => Some(Speed::Full),
            _ => None,
        };
        self.powered = reader.bool()?;
        self.out_acknowledged = reader.u8()? & ALL_FIFOS;
        self.events = PortEvents::default();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnected_controller_reports_b_device() {
        assert_eq!(Controller::new().status(), 0x40);
    }

    #[test]
    fn host_controller_reset_restores_command_register() {
        let mut schedule = Schedule::new();
        let mut controller = Controller::new();
        controller.write(0x10, 0x01, &mut schedule);
        assert_eq!(controller.read(0x10), 0x01);
        controller.write(0x10, 0x02, &mut schedule);
        assert_eq!(controller.read(0x10), 0x00);
        assert_eq!(controller.read(0x11), 0x0B);
    }

    #[test]
    fn setup_packet_is_read_through_the_ep0_port() {
        let mut schedule = Schedule::new();
        let mut controller = Controller::new();
        controller.setup([0, 5, 1, 0, 0, 0, 0, 0]);
        controller.write(0x1C0, 0x10, &mut schedule);
        let bytes: Vec<u8> = (0..8)
            .map(|index| controller.read(0x1D0 + index % 4))
            .collect();
        assert_eq!(bytes, [0, 5, 1, 0, 0, 0, 0, 0]);
        assert_eq!(controller.words[GROUP0_STATUS] & GROUP0_SETUP, 0);
    }

    #[test]
    fn oversized_dma_reports_an_error() {
        let mut schedule = Schedule::new();
        let mut controller = Controller::new();
        controller.write(0x1C0, 0x01, &mut schedule);
        controller.words[ENDPOINT_MAP] = 0;
        for (index, byte) in 0xFFFF_FF01u32.to_le_bytes().into_iter().enumerate().rev() {
            let request = controller.write(0x1C8 + index as u16, byte, &mut schedule);
            assert_eq!(request, Request::None);
        }
        assert_ne!(controller.words[GROUP2_STATUS] & GROUP2_DMA_ERROR, 0);
    }

    #[test]
    fn dma_to_a_mapped_fifo_is_handed_to_the_host() {
        let mut schedule = Schedule::new();
        let mut controller = Controller::new();
        controller.write(0x1C0, 0x01, &mut schedule);
        controller.words[ENDPOINT_MAP] = 0;
        controller.write(0x1C9, 0x09, &mut schedule);
        let request = controller.write(0x1C8, 0x03, &mut schedule);
        assert_eq!(
            request,
            Request::Dma {
                endpoint: 1,
                to_host: true,
                length: 9
            }
        );
    }
}
