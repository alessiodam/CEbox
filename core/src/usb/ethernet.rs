use std::any::Any;

use crate::usb::{
    peripheral::{Outcome, Packet, Peripheral, Pid, Speed},
    standard::{
        Answer, DESCRIPTOR_CONFIGURATION, DESCRIPTOR_DEVICE, DESCRIPTOR_STRING, Function, Pipe,
        SETUP_SIZE, string_descriptor,
    },
    wire::{SharedWire, clear_to_calculator, new_wire, pop_to_calculator, push_from_calculator},
};

pub const ADAPTER_MAC: [u8; 6] = [0x02, 0xCE, 0xB0, 0x00, 0x00, 0x02];
const MAX_PACKET: usize = 64;
const MIN_FRAME: usize = 14;
const MAX_FRAME: usize = 1518;
const NOTIFICATION_ENDPOINT: u8 = 1;
const BULK_IN_ENDPOINT: u8 = 2;
const BULK_OUT_ENDPOINT: u8 = 3;
const DATA_INTERFACE: u16 = 1;
const DATA_ALTERNATE: u8 = 1;
const SET_PACKET_FILTER: u8 = 0x43;
const CLASS_INTERFACE_OUT: u8 = 0x21;
const STRING_MANUFACTURER: u8 = 1;
const STRING_PRODUCT: u8 = 2;
const STRING_MAC: u8 = 3;
const NETWORK_CONNECTION: u8 = 0x00;
const NOTIFICATION_TYPE: u8 = 0xA1;
const DEVICE_DESCRIPTOR: [u8; 18] = [
    18, 1, 0x00, 0x02, 0, 0, 0, 64, 0x09, 0x12, 0x01, 0x00, 0x00, 0x01, 1, 2, 0, 1,
];
const CONFIGURATION_DESCRIPTOR: [u8; 80] = [
    9, 2, 80, 0, 2, 1, 0, 0x80, 50, 9, 4, 0, 0, 1, 0x02, 0x06, 0, 0, 5, 0x24, 0x00, 0x10, 0x01, 5,
    0x24, 0x06, 0, 1, 13, 0x24, 0x0F, STRING_MAC, 0, 0, 0, 0, 0xEA, 0x05, 0, 0, 0, 7, 5, 0x81, 3,
    16, 0, 16, 9, 4, 1, 0, 0, 0x0A, 0, 0, 0, 9, 4, 1, 1, 2, 0x0A, 0, 0, 0, 7, 5, 0x82, 2, 64, 0, 0,
    7, 5, 0x03, 2, 64, 0, 0,
];
const MANUFACTURER: &str = "CEbox";
const PRODUCT: &str = "CEbox Ethernet";
const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

#[derive(Clone, Debug)]
struct Network {
    configured: bool,
    alternate: u8,
    link: bool,
    notified: bool,
    wire: SharedWire,
    current: Option<(Vec<u8>, usize)>,
    zero_length: bool,
}

#[derive(Clone, Debug)]
pub struct Ethernet {
    pipe: Pipe,
    network: Network,
}

fn mac_text() -> String {
    ADAPTER_MAC
        .iter()
        .flat_map(|byte| {
            [
                HEX_DIGITS[usize::from(byte >> 4)],
                HEX_DIGITS[usize::from(byte & 0xF)],
            ]
        })
        .map(char::from)
        .collect()
}

impl Network {
    fn new(link: bool, wire: SharedWire) -> Network {
        Network {
            configured: false,
            alternate: 0,
            link,
            notified: false,
            wire,
            current: None,
            zero_length: false,
        }
    }

    fn data_ready(&self) -> bool {
        self.configured && self.alternate == DATA_ALTERNATE
    }

    fn notification(&mut self, data: &mut [u8]) -> Outcome {
        if !self.data_ready() || self.notified || data.len() < SETUP_SIZE {
            return Outcome::Nak;
        }
        self.notified = true;
        let message = [
            NOTIFICATION_TYPE,
            NETWORK_CONNECTION,
            u8::from(self.link),
            0,
            0,
            0,
            0,
            0,
        ];
        data[..SETUP_SIZE].copy_from_slice(&message);
        Outcome::Ack(SETUP_SIZE)
    }

    fn bulk_in(&mut self, data: &mut [u8]) -> Outcome {
        if !self.data_ready() || !self.link {
            clear_to_calculator(&self.wire);
            return Outcome::Nak;
        }
        if std::mem::take(&mut self.zero_length) {
            return Outcome::Ack(0);
        }
        if self.current.is_none() {
            self.current = pop_to_calculator(&self.wire).map(|frame| (frame, 0));
        }
        let Some((frame, position)) = self.current.as_mut() else {
            return Outcome::Nak;
        };
        let count = (frame.len() - *position).min(data.len());
        data[..count].copy_from_slice(&frame[*position..*position + count]);
        *position += count;
        if *position == frame.len() {
            self.zero_length = count == data.len() && frame.len().is_multiple_of(MAX_PACKET);
            self.current = None;
        }
        Outcome::Ack(count)
    }

    fn bulk_out(&mut self, data: &[u8]) -> Outcome {
        if !self.data_ready() {
            return Outcome::Nak;
        }
        if self.link && (MIN_FRAME..=MAX_FRAME).contains(&data.len()) {
            push_from_calculator(&self.wire, data.to_vec());
        }
        Outcome::Ack(data.len())
    }
}

impl Function for Network {
    fn descriptor(&self, kind: u8, index: u8) -> Option<Vec<u8>> {
        match (kind, index) {
            (DESCRIPTOR_DEVICE, _) => Some(DEVICE_DESCRIPTOR.to_vec()),
            (DESCRIPTOR_CONFIGURATION, 0) => Some(CONFIGURATION_DESCRIPTOR.to_vec()),
            (DESCRIPTOR_STRING, STRING_MANUFACTURER) => Some(string_descriptor(MANUFACTURER)),
            (DESCRIPTOR_STRING, STRING_PRODUCT) => Some(string_descriptor(PRODUCT)),
            (DESCRIPTOR_STRING, STRING_MAC) => Some(string_descriptor(&mac_text())),
            _ => None,
        }
    }

    fn configured(&mut self, configuration: u8) {
        self.configured = configuration != 0;
        self.alternate = 0;
        self.notified = false;
    }

    fn set_interface(&mut self, interface: u16, alternate: u16) -> bool {
        match (interface, alternate) {
            (DATA_INTERFACE, 0 | 1) => {
                self.alternate = alternate as u8;
                self.notified = false;
                self.current = None;
                clear_to_calculator(&self.wire);
                true
            }
            (0, 0) => true,
            _ => false,
        }
    }

    fn interface(&self, interface: u16) -> u8 {
        if interface == DATA_INTERFACE {
            self.alternate
        } else {
            0
        }
    }

    fn class(&mut self, setup: &[u8; SETUP_SIZE]) -> Answer {
        if setup[0] == CLASS_INTERFACE_OUT && setup[1] == SET_PACKET_FILTER {
            Answer::Done
        } else {
            Answer::Stall
        }
    }
}

impl Default for Ethernet {
    fn default() -> Ethernet {
        Ethernet::new()
    }
}

impl Ethernet {
    pub fn new() -> Ethernet {
        Ethernet {
            pipe: Pipe::new(),
            network: Network::new(true, new_wire()),
        }
    }

    pub fn wire(&self) -> SharedWire {
        SharedWire::clone(&self.network.wire)
    }

    pub fn set_link(&mut self, up: bool) {
        if self.network.link != up {
            self.network.link = up;
            self.network.notified = false;
        }
    }

    pub fn link(&self) -> bool {
        self.network.link
    }

    pub fn configured(&self) -> bool {
        self.network.data_ready()
    }

    pub fn receive(&mut self, frame: Vec<u8>) {
        if let Ok(mut wire) = self.network.wire.lock() {
            wire.to_calculator.push_back(frame);
        }
    }

    pub fn take_sent(&mut self) -> Vec<Vec<u8>> {
        self.network
            .wire
            .lock()
            .map(|mut wire| wire.from_calculator.drain(..).collect())
            .unwrap_or_default()
    }
}

impl Peripheral for Ethernet {
    fn speed(&self) -> Speed {
        Speed::Full
    }

    fn power(&mut self, on: bool) {
        if !on {
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.pipe = Pipe::new();
        clear_to_calculator(&self.network.wire);
        self.network = Network::new(self.network.link, self.wire());
    }

    fn transfer(&mut self, packet: &Packet, data: &mut [u8]) -> Outcome {
        if !self.pipe.addressed(packet.address) {
            return Outcome::NoResponse;
        }
        if packet.endpoint == 0 {
            return self.pipe.control(packet.pid, data, &mut self.network);
        }
        if self.pipe.halted(packet.endpoint) {
            return Outcome::Stall;
        }
        match (packet.endpoint, packet.pid) {
            (NOTIFICATION_ENDPOINT, Pid::In) => self.network.notification(data),
            (BULK_IN_ENDPOINT, Pid::In) => self.network.bulk_in(data),
            (BULK_OUT_ENDPOINT, Pid::Out) => self.network.bulk_out(data),
            _ => Outcome::Stall,
        }
    }

    fn frame(&mut self) {}

    fn duplicate(&self) -> Box<dyn Peripheral> {
        Box::new(self.clone())
    }

    fn name(&self) -> &'static str {
        "CDC-ECM Ethernet adapter"
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::standard::testing::{control_in, control_out, packet};

    const SET_ADDRESS: u8 = 5;
    const GET_DESCRIPTOR: u8 = 6;
    const SET_CONFIGURATION: u8 = 9;
    const SET_INTERFACE: u8 = 11;

    fn enumerated() -> Ethernet {
        let mut device = Ethernet::new();
        control_out(&mut device, 0, [0, SET_ADDRESS, 3, 0, 0, 0, 0, 0]);
        control_out(&mut device, 3, [0, SET_CONFIGURATION, 1, 0, 0, 0, 0, 0]);
        control_out(&mut device, 3, [1, SET_INTERFACE, 1, 0, 1, 0, 0, 0]);
        device
    }

    #[test]
    fn descriptors_follow_what_lwip_ce_walks() {
        let mut device = Ethernet::new();
        let short = control_in(&mut device, 0, [0x80, GET_DESCRIPTOR, 0, 1, 0, 0, 8, 0], 8);
        assert_eq!(short, DEVICE_DESCRIPTOR[..8]);
        assert_eq!(DEVICE_DESCRIPTOR[4], 0);
        assert_eq!(
            usize::from(CONFIGURATION_DESCRIPTOR[2]),
            CONFIGURATION_DESCRIPTOR.len()
        );
        let header = control_in(&mut device, 0, [0x80, GET_DESCRIPTOR, 0, 2, 0, 0, 4, 0], 4);
        assert_eq!(header, [9, 2, 80, 0]);
        let mac = control_in(
            &mut device,
            0,
            [0x80, GET_DESCRIPTOR, 3, 3, 0, 0, 0, 1],
            256,
        );
        assert_eq!(mac.len(), 26);
        assert_eq!(&mac[2..6], &[b'0', 0, b'2', 0]);
    }

    #[test]
    fn the_address_applies_after_the_status_stage() {
        let mut device = Ethernet::new();
        let mut setup = [0, SET_ADDRESS, 9, 0, 0, 0, 0, 0];
        device.transfer(&packet(0, 0, Pid::Setup), &mut setup);
        assert!(device.pipe.addressed(0));
        device.transfer(&packet(0, 0, Pid::In), &mut []);
        assert!(device.pipe.addressed(9));
        assert_eq!(
            device.transfer(&packet(0, 0, Pid::Setup), &mut [0; 8]),
            Outcome::NoResponse
        );
    }

    #[test]
    fn link_up_is_announced_once_then_frames_flow_both_ways() {
        let mut device = enumerated();
        let mut notice = [0; 64];
        assert_eq!(
            device.transfer(&packet(3, 1, Pid::In), &mut notice),
            Outcome::Ack(8)
        );
        assert_eq!(notice[..3], [NOTIFICATION_TYPE, NETWORK_CONNECTION, 1]);
        assert_eq!(
            device.transfer(&packet(3, 1, Pid::In), &mut notice),
            Outcome::Nak
        );
        let mut buffer = [0; 1536];
        assert_eq!(
            device.transfer(&packet(3, 2, Pid::In), &mut buffer),
            Outcome::Nak
        );
        device.receive(vec![7; 128]);
        assert_eq!(
            device.transfer(&packet(3, 2, Pid::In), &mut buffer),
            Outcome::Ack(128)
        );
        let mut frame = [5; 60];
        assert_eq!(
            device.transfer(&packet(3, 3, Pid::Out), &mut frame),
            Outcome::Ack(60)
        );
        assert_eq!(device.take_sent(), vec![vec![5; 60]]);
    }

    #[test]
    fn unknown_requests_stall_and_the_next_setup_recovers() {
        let mut device = Ethernet::new();
        let mut setup = [0xA1, 0x81, 0, 0, 0, 0, 6, 0];
        device.transfer(&packet(0, 0, Pid::Setup), &mut setup);
        assert_eq!(
            device.transfer(&packet(0, 0, Pid::In), &mut [0; 6]),
            Outcome::Stall
        );
        let descriptor = control_in(
            &mut device,
            0,
            [0x80, GET_DESCRIPTOR, 0, 1, 0, 0, 18, 0],
            18,
        );
        assert_eq!(descriptor, DEVICE_DESCRIPTOR);
    }

    #[test]
    fn hostile_traffic_never_panics() {
        let mut device = enumerated();
        for endpoint in 0..16 {
            for pid in [Pid::Setup, Pid::In, Pid::Out] {
                for length in [0, 1, 7, 8, 9, 64, 2000] {
                    let mut data = vec![0xFF; length];
                    let _ = device.transfer(&packet(3, endpoint, pid), &mut data);
                }
            }
        }
    }
}
