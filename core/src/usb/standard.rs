use crate::usb::peripheral::{Outcome, Pid};

pub const SETUP_SIZE: usize = 8;
pub const DIRECTION_IN: u8 = 0x80;
pub const DESCRIPTOR_DEVICE: u8 = 1;
pub const DESCRIPTOR_CONFIGURATION: u8 = 2;
pub const DESCRIPTOR_STRING: u8 = 3;
pub const ENDPOINTS: usize = 16;
const TYPE_MASK: u8 = 0x60;
const TYPE_STANDARD: u8 = 0x00;
const RECIPIENT_MASK: u8 = 0x1F;
const RECIPIENT_ENDPOINT: u8 = 2;
const GET_STATUS: u8 = 0;
const CLEAR_FEATURE: u8 = 1;
const SET_FEATURE: u8 = 3;
const SET_ADDRESS: u8 = 5;
const GET_DESCRIPTOR: u8 = 6;
const GET_CONFIGURATION: u8 = 8;
const SET_CONFIGURATION: u8 = 9;
const GET_INTERFACE: u8 = 10;
const SET_INTERFACE: u8 = 11;
const ENDPOINT_NUMBER_MASK: u16 = 0x0F;
const ADDRESS_MASK: u16 = 0x7F;
const LANGUAGE_ENGLISH: [u8; 4] = [4, DESCRIPTOR_STRING, 0x09, 0x04];

pub enum Answer {
    Data(Vec<u8>),
    Done,
    Stall,
}

pub trait Function {
    fn descriptor(&self, kind: u8, index: u8) -> Option<Vec<u8>>;

    fn configured(&mut self, _configuration: u8) {}

    fn set_interface(&mut self, interface: u16, alternate: u16) -> bool {
        interface == 0 && alternate == 0
    }

    fn interface(&self, _interface: u16) -> u8 {
        0
    }

    fn class(&mut self, _setup: &[u8; SETUP_SIZE]) -> Answer {
        Answer::Stall
    }

    fn endpoint_halt(&mut self, _endpoint: usize, _halted: bool) {}
}

pub fn string_descriptor(text: &str) -> Vec<u8> {
    let mut descriptor = vec![0, DESCRIPTOR_STRING];
    for unit in text.encode_utf16() {
        descriptor.extend_from_slice(&unit.to_le_bytes());
    }
    descriptor[0] = descriptor.len() as u8;
    descriptor
}

pub fn languages() -> Vec<u8> {
    LANGUAGE_ENGLISH.to_vec()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Control {
    Idle,
    In { data: Vec<u8>, position: usize },
    Out,
    Status { address: Option<u8> },
    Stalled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pipe {
    pub address: u8,
    pub configuration: u8,
    pub halted: [bool; ENDPOINTS],
    control: Control,
}

impl Default for Pipe {
    fn default() -> Pipe {
        Pipe::new()
    }
}

impl Pipe {
    pub fn new() -> Pipe {
        Pipe {
            address: 0,
            configuration: 0,
            halted: [false; ENDPOINTS],
            control: Control::Idle,
        }
    }

    pub fn addressed(&self, address: u8) -> bool {
        self.address == address
    }

    pub fn halted(&self, endpoint: u8) -> bool {
        self.halted
            .get(usize::from(endpoint))
            .copied()
            .unwrap_or(true)
    }

    fn setup(&mut self, setup: &[u8; SETUP_SIZE], function: &mut impl Function) -> Control {
        let request_type = setup[0];
        let request = setup[1];
        let value = u16::from_le_bytes([setup[2], setup[3]]);
        let index = u16::from_le_bytes([setup[4], setup[5]]);
        let length = usize::from(u16::from_le_bytes([setup[6], setup[7]]));
        let reply = |mut data: Vec<u8>| {
            data.truncate(length);
            Control::In { data, position: 0 }
        };
        let done = Control::Status { address: None };
        let endpoint = usize::from(index & ENDPOINT_NUMBER_MASK);
        if request_type & TYPE_MASK != TYPE_STANDARD {
            return match function.class(setup) {
                Answer::Data(data) => reply(data),
                Answer::Done => done,
                Answer::Stall => Control::Stalled,
            };
        }
        match request {
            GET_DESCRIPTOR if request_type & DIRECTION_IN != 0 => {
                let (kind, number) = ((value >> 8) as u8, value as u8);
                let found = if (kind, number) == (DESCRIPTOR_STRING, 0) {
                    Some(languages())
                } else {
                    function.descriptor(kind, number)
                };
                found.map_or(Control::Stalled, reply)
            }
            SET_ADDRESS => Control::Status {
                address: Some((value & ADDRESS_MASK) as u8),
            },
            SET_CONFIGURATION if value <= 1 => {
                self.configuration = value as u8;
                self.halted = [false; ENDPOINTS];
                function.configured(self.configuration);
                done
            }
            GET_CONFIGURATION => reply(vec![self.configuration]),
            SET_INTERFACE if function.set_interface(index, value) => done,
            GET_INTERFACE => reply(vec![function.interface(index)]),
            GET_STATUS => reply(vec![0, 0]),
            CLEAR_FEATURE | SET_FEATURE
                if request_type & RECIPIENT_MASK == RECIPIENT_ENDPOINT && endpoint < ENDPOINTS =>
            {
                let halted = request == SET_FEATURE;
                self.halted[endpoint] = halted;
                function.endpoint_halt(endpoint, halted);
                done
            }
            _ => Control::Stalled,
        }
    }

    pub fn control(&mut self, pid: Pid, data: &mut [u8], function: &mut impl Function) -> Outcome {
        match (pid, &mut self.control) {
            (Pid::Setup, _) => {
                let Ok(setup) = <[u8; SETUP_SIZE]>::try_from(&data[..]) else {
                    self.control = Control::Stalled;
                    return Outcome::Ack(data.len());
                };
                let next = self.setup(&setup, function);
                let expects_data = setup[0] & DIRECTION_IN == 0 && setup[6..8] != [0, 0];
                self.control = match next {
                    Control::Status { .. } if expects_data => Control::Out,
                    other => other,
                };
                Outcome::Ack(SETUP_SIZE)
            }
            (
                Pid::In,
                Control::In {
                    data: reply,
                    position,
                },
            ) => {
                let count = (reply.len() - *position).min(data.len());
                data[..count].copy_from_slice(&reply[*position..*position + count]);
                *position += count;
                if *position == reply.len() {
                    self.control = Control::Status { address: None };
                }
                Outcome::Ack(count)
            }
            (Pid::Out, Control::Out) => {
                self.control = Control::Status { address: None };
                Outcome::Ack(data.len())
            }
            (Pid::In | Pid::Out, Control::Status { address }) => {
                if let Some(address) = address.take() {
                    self.address = address;
                }
                self.control = Control::Idle;
                Outcome::Ack(0)
            }
            (Pid::Out, Control::In { .. }) => {
                self.control = Control::Idle;
                Outcome::Ack(0)
            }
            _ => Outcome::Stall,
        }
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use crate::usb::peripheral::{Packet, Peripheral};

    pub fn packet(address: u8, endpoint: u8, pid: Pid) -> Packet {
        Packet {
            address,
            endpoint,
            pid,
            periodic: false,
            max_packet: 64,
        }
    }

    pub fn control_in(
        device: &mut dyn Peripheral,
        address: u8,
        setup: [u8; SETUP_SIZE],
        length: usize,
    ) -> Vec<u8> {
        let mut bytes = setup;
        assert_eq!(
            device.transfer(&packet(address, 0, Pid::Setup), &mut bytes),
            Outcome::Ack(SETUP_SIZE)
        );
        let mut data = vec![0; length];
        let Outcome::Ack(count) = device.transfer(&packet(address, 0, Pid::In), &mut data) else {
            panic!("no data stage");
        };
        assert_eq!(
            device.transfer(&packet(address, 0, Pid::Out), &mut []),
            Outcome::Ack(0)
        );
        data.truncate(count);
        data
    }

    pub fn control_out(device: &mut dyn Peripheral, address: u8, setup: [u8; SETUP_SIZE]) {
        let mut bytes = setup;
        assert_eq!(
            device.transfer(&packet(address, 0, Pid::Setup), &mut bytes),
            Outcome::Ack(SETUP_SIZE)
        );
        assert_eq!(
            device.transfer(&packet(address, 0, Pid::In), &mut []),
            Outcome::Ack(0)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE: [u8; 4] = [4, DESCRIPTOR_DEVICE, 0xAA, 0xBB];
    const GET_DEVICE: [u8; SETUP_SIZE] = [0x80, GET_DESCRIPTOR, 0, DESCRIPTOR_DEVICE, 0, 0, 64, 0];

    #[derive(Default)]
    struct Recorder {
        configured: Vec<u8>,
        halts: Vec<(usize, bool)>,
    }

    impl Function for Recorder {
        fn descriptor(&self, kind: u8, _index: u8) -> Option<Vec<u8>> {
            (kind == DESCRIPTOR_DEVICE).then(|| DEVICE.to_vec())
        }

        fn configured(&mut self, configuration: u8) {
            self.configured.push(configuration);
        }

        fn endpoint_halt(&mut self, endpoint: usize, halted: bool) {
            self.halts.push((endpoint, halted));
        }
    }

    fn setup(pipe: &mut Pipe, function: &mut Recorder, request: [u8; SETUP_SIZE]) -> Outcome {
        let mut bytes = request;
        pipe.control(Pid::Setup, &mut bytes, function)
    }

    fn read(pipe: &mut Pipe, function: &mut Recorder, size: usize) -> (Outcome, Vec<u8>) {
        let mut data = vec![0; size];
        let outcome = pipe.control(Pid::In, &mut data, function);
        if let Outcome::Ack(count) = outcome {
            data.truncate(count);
        }
        (outcome, data)
    }

    #[test]
    fn descriptors_are_sent_in_packets_and_cut_to_the_requested_length() {
        let (mut pipe, mut function) = (Pipe::new(), Recorder::default());
        assert_eq!(
            setup(&mut pipe, &mut function, GET_DEVICE),
            Outcome::Ack(SETUP_SIZE)
        );
        assert_eq!(read(&mut pipe, &mut function, 3).1, DEVICE[..3]);
        assert_eq!(read(&mut pipe, &mut function, 3).1, DEVICE[3..]);
        assert_eq!(
            pipe.control(Pid::Out, &mut [], &mut function),
            Outcome::Ack(0)
        );
        let mut short = GET_DEVICE;
        short[6] = 2;
        setup(&mut pipe, &mut function, short);
        assert_eq!(read(&mut pipe, &mut function, 64).1, DEVICE[..2]);
    }

    #[test]
    fn the_address_changes_only_after_the_status_stage() {
        let (mut pipe, mut function) = (Pipe::new(), Recorder::default());
        setup(
            &mut pipe,
            &mut function,
            [0, SET_ADDRESS, 0xA5, 0, 0, 0, 0, 0],
        );
        assert!(pipe.addressed(0));
        assert_eq!(read(&mut pipe, &mut function, 0).0, Outcome::Ack(0));
        assert!(pipe.addressed(0x25));
    }

    #[test]
    fn configuration_clears_halts_and_endpoint_features_toggle_them() {
        let (mut pipe, mut function) = (Pipe::new(), Recorder::default());
        setup(
            &mut pipe,
            &mut function,
            [2, SET_FEATURE, 0, 0, 0x81, 0, 0, 0],
        );
        assert!(pipe.halted(1));
        setup(
            &mut pipe,
            &mut function,
            [0, SET_CONFIGURATION, 1, 0, 0, 0, 0, 0],
        );
        assert!(!pipe.halted(1));
        assert_eq!(pipe.configuration, 1);
        setup(
            &mut pipe,
            &mut function,
            [0x80, GET_CONFIGURATION, 0, 0, 0, 0, 1, 0],
        );
        assert_eq!(read(&mut pipe, &mut function, 8).1, [1]);
        setup(
            &mut pipe,
            &mut function,
            [2, CLEAR_FEATURE, 0, 0, 0x81, 0, 0, 0],
        );
        assert_eq!(function.configured, [1]);
        assert_eq!(function.halts, [(1, true), (1, false)]);
        assert!(pipe.halted(ENDPOINTS as u8));
    }

    #[test]
    fn bad_requests_stall_until_the_next_setup() {
        let (mut pipe, mut function) = (Pipe::new(), Recorder::default());
        for request in [
            [0, SET_CONFIGURATION, 2, 0, 0, 0, 0, 0],
            [0x80, GET_DESCRIPTOR, 0, 9, 0, 0, 64, 0],
            [0x21, 0xFF, 0, 0, 0, 0, 0, 0],
            [0, 0x7F, 0, 0, 0, 0, 0, 0],
        ] {
            setup(&mut pipe, &mut function, request);
            assert_eq!(read(&mut pipe, &mut function, 8).0, Outcome::Stall);
        }
        let mut truncated = [0u8; 3];
        assert_eq!(
            pipe.control(Pid::Setup, &mut truncated, &mut function),
            Outcome::Ack(3)
        );
        assert_eq!(read(&mut pipe, &mut function, 8).0, Outcome::Stall);
        setup(&mut pipe, &mut function, GET_DEVICE);
        assert_eq!(read(&mut pipe, &mut function, 64).1, DEVICE);
    }

    #[test]
    fn string_descriptors_hold_utf16_text_and_language_zero_is_english() {
        assert_eq!(
            string_descriptor("Hi"),
            [6, DESCRIPTOR_STRING, b'H', 0, b'i', 0]
        );
        let (mut pipe, mut function) = (Pipe::new(), Recorder::default());
        setup(
            &mut pipe,
            &mut function,
            [0x80, GET_DESCRIPTOR, 0, DESCRIPTOR_STRING, 0, 0, 255, 0],
        );
        assert_eq!(read(&mut pipe, &mut function, 64).1, LANGUAGE_ENGLISH);
    }
}
