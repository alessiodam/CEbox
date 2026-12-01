use cebox_core::peripherals::{Outcome, Pid};
use nusb::{
    MaybeFuture,
    descriptors::TransferType,
    transfer::{ControlIn, ControlOut, ControlType, Direction, Recipient},
};

use crate::passthrough::{
    CONTROL_TIMEOUT, Control, DESCRIPTOR_CONFIGURATION, DIRECTION_IN, Inner, SETUP_SIZE,
    endpoint::{Channel, Pipe},
};

const TYPE_SHIFT: u8 = 5;
const TYPE_MASK: u8 = 3;
const RECIPIENT_MASK: u8 = 0x1F;
const SET_ADDRESS: u8 = 5;
const GET_DESCRIPTOR: u8 = 6;
const SET_CONFIGURATION: u8 = 9;
const SET_INTERFACE: u8 = 11;
const CLEAR_FEATURE: u8 = 1;
const SET_FEATURE: u8 = 3;
const FEATURE_ENDPOINT_HALT: u16 = 0;
const FEATURE_HNP: u16 = 3;
const DESCRIPTOR_DEVICE: u8 = 1;
const ADDRESS_MASK: u16 = 0x7F;

impl Inner {
    pub(super) fn release(&mut self) {
        for channel in self.channels.values_mut() {
            channel.cancel();
        }
        self.channels.clear();
        self.interfaces.clear();
    }

    pub(super) fn configure(&mut self, value: u8) -> bool {
        self.release();
        if value == 0 {
            return true;
        }
        let active = self
            .device
            .active_configuration()
            .map(|configuration| configuration.configuration_value())
            .ok();
        if active != Some(value) && self.device.set_configuration(value).wait().is_err() {
            return false;
        }
        let Ok(configuration) = self.device.active_configuration() else {
            return false;
        };
        let numbers: Vec<u8> = configuration
            .interface_alt_settings()
            .map(|setting| setting.interface_number())
            .collect();
        let mut claimed = Vec::new();
        for number in numbers {
            if claimed.contains(&number) {
                continue;
            }
            claimed.push(number);
            match self.device.detach_and_claim_interface(number).wait() {
                Ok(interface) => self.interfaces.push(interface),
                Err(_) => return false,
            }
        }
        self.open_channels();
        true
    }

    pub(super) fn open_channels(&mut self) {
        self.channels.clear();
        for interface in &self.interfaces {
            let Some(descriptor) = interface.descriptor() else {
                continue;
            };
            for endpoint in descriptor.endpoints() {
                let address = endpoint.address();
                let pipe = match (endpoint.transfer_type(), endpoint.direction()) {
                    (TransferType::Bulk, Direction::In) => {
                        interface.endpoint(address).map(Pipe::BulkIn)
                    }
                    (TransferType::Bulk, Direction::Out) => {
                        interface.endpoint(address).map(Pipe::BulkOut)
                    }
                    (TransferType::Interrupt, Direction::In) => {
                        interface.endpoint(address).map(Pipe::InterruptIn)
                    }
                    (TransferType::Interrupt, Direction::Out) => {
                        interface.endpoint(address).map(Pipe::InterruptOut)
                    }
                    _ => continue,
                };
                if let Ok(pipe) = pipe {
                    self.channels.insert(address, Channel::new(pipe));
                }
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn control_in(&self, request: ControlIn) -> Option<Vec<u8>> {
        self.device.control_in(request, CONTROL_TIMEOUT).wait().ok()
    }

    #[cfg(not(target_os = "windows"))]
    fn control_out(&self, request: ControlOut) -> Option<()> {
        self.device
            .control_out(request, CONTROL_TIMEOUT)
            .wait()
            .ok()
    }

    #[cfg(target_os = "windows")]
    fn control_interface(&self, recipient: Recipient, index: u16) -> Option<&nusb::Interface> {
        let number = index.to_le_bytes()[0];
        match recipient {
            Recipient::Interface => self
                .interfaces
                .iter()
                .find(|interface| interface.interface_number() == number),
            _ => self.interfaces.first(),
        }
    }

    #[cfg(target_os = "windows")]
    fn control_in(&self, request: ControlIn) -> Option<Vec<u8>> {
        self.control_interface(request.recipient, request.index)?
            .control_in(request, CONTROL_TIMEOUT)
            .wait()
            .ok()
    }

    #[cfg(target_os = "windows")]
    fn control_out(&self, request: ControlOut) -> Option<()> {
        self.control_interface(request.recipient, request.index)?
            .control_out(request, CONTROL_TIMEOUT)
            .wait()
            .ok()
    }

    pub(super) fn forward(&mut self, setup: &[u8; SETUP_SIZE], data: &[u8]) -> Control {
        let control_type = match (setup[0] >> TYPE_SHIFT) & TYPE_MASK {
            0 => ControlType::Standard,
            1 => ControlType::Class,
            _ => ControlType::Vendor,
        };
        let recipient = match setup[0] & RECIPIENT_MASK {
            0 => Recipient::Device,
            1 => Recipient::Interface,
            2 => Recipient::Endpoint,
            _ => Recipient::Other,
        };
        let value = u16::from_le_bytes([setup[2], setup[3]]);
        let index = u16::from_le_bytes([setup[4], setup[5]]);
        let length = u16::from_le_bytes([setup[6], setup[7]]);
        if setup[0] & DIRECTION_IN != 0 {
            let request = ControlIn {
                control_type,
                recipient,
                request: setup[1],
                value,
                index,
                length,
            };
            match self.control_in(request) {
                Some(reply) => Control::In(reply, 0),
                None => Control::Stalled,
            }
        } else {
            let request = ControlOut {
                control_type,
                recipient,
                request: setup[1],
                value,
                index,
                data,
            };
            match self.control_out(request) {
                Some(()) => Control::Status(None),
                None => Control::Stalled,
            }
        }
    }

    pub(super) fn setup(&mut self, setup: [u8; SETUP_SIZE]) -> Control {
        let value = u16::from_le_bytes([setup[2], setup[3]]);
        let index = u16::from_le_bytes([setup[4], setup[5]]);
        let length = usize::from(u16::from_le_bytes([setup[6], setup[7]]));
        let standard = (setup[0] >> TYPE_SHIFT) & TYPE_MASK == 0;
        let reply = |mut data: Vec<u8>| {
            data.truncate(length);
            Control::In(data, 0)
        };
        if !standard {
            return if setup[0] & DIRECTION_IN == 0 && length > 0 {
                Control::Out {
                    setup,
                    data: Vec::new(),
                }
            } else {
                self.forward(&setup, &[])
            };
        }
        match setup[1] {
            SET_ADDRESS => Control::Status(Some((value & ADDRESS_MASK) as u8)),
            GET_DESCRIPTOR if (value >> 8) as u8 == DESCRIPTOR_DEVICE => {
                reply(self.device_descriptor.clone())
            }
            GET_DESCRIPTOR if (value >> 8) as u8 == DESCRIPTOR_CONFIGURATION => {
                match self.configurations.get(usize::from(value as u8)) {
                    Some(configuration) => reply(configuration.clone()),
                    None => Control::Stalled,
                }
            }
            SET_CONFIGURATION => {
                if self.configure(value as u8) {
                    Control::Status(None)
                } else {
                    Control::Stalled
                }
            }
            SET_INTERFACE => {
                let interface = self
                    .interfaces
                    .iter()
                    .find(|interface| u16::from(interface.interface_number()) == index)
                    .cloned();
                match interface.map(|interface| interface.set_alt_setting(value as u8).wait()) {
                    Some(Ok(())) => {
                        self.open_channels();
                        Control::Status(None)
                    }
                    _ => Control::Stalled,
                }
            }
            CLEAR_FEATURE if value == FEATURE_ENDPOINT_HALT => {
                match self
                    .channels
                    .get_mut(&(index as u8))
                    .map(Channel::clear_halt)
                {
                    Some(true) => Control::Status(None),
                    Some(false) => Control::Stalled,
                    None => self.forward(&setup, &[]),
                }
            }
            SET_FEATURE if value == FEATURE_HNP => Control::Status(None),
            _ if setup[0] & DIRECTION_IN == 0 && length > 0 => Control::Out {
                setup,
                data: Vec::new(),
            },
            _ => self.forward(&setup, &[]),
        }
    }

    pub(super) fn control(&mut self, pid: Pid, data: &mut [u8]) -> Outcome {
        let control = std::mem::replace(&mut self.control, Control::Idle);
        let (next, outcome) = match (pid, control) {
            (Pid::Setup, _) => match <[u8; SETUP_SIZE]>::try_from(&data[..]) {
                Ok(setup) => (self.setup(setup), Outcome::Ack(SETUP_SIZE)),
                Err(_) => (Control::Stalled, Outcome::Ack(data.len())),
            },
            (Pid::In, Control::In(reply, position)) => {
                let count = (reply.len() - position).min(data.len());
                data[..count].copy_from_slice(&reply[position..position + count]);
                let position = position + count;
                let next = if position == reply.len() {
                    Control::Status(None)
                } else {
                    Control::In(reply, position)
                };
                (next, Outcome::Ack(count))
            }
            (
                Pid::Out,
                Control::Out {
                    setup,
                    data: mut collected,
                },
            ) => {
                collected.extend_from_slice(data);
                let wanted = usize::from(u16::from_le_bytes([setup[6], setup[7]]));
                let next = if collected.len() >= wanted {
                    self.forward(&setup, &collected)
                } else {
                    Control::Out {
                        setup,
                        data: collected,
                    }
                };
                (next, Outcome::Ack(data.len()))
            }
            (Pid::In | Pid::Out, Control::Status(address)) => {
                if let Some(address) = address {
                    self.address = address;
                }
                (Control::Idle, Outcome::Ack(0))
            }
            (Pid::Out, Control::In(..)) => (Control::Idle, Outcome::Ack(0)),
            (_, other) => (other, Outcome::Stall),
        };
        self.control = next;
        outcome
    }
}
