mod framing;
pub mod link;
mod profiles;
mod radio;

use std::collections::VecDeque;

use crate::usb::wire::{SharedWire, new_wire, push_from_calculator};

pub use framing::Decoder;
pub use radio::Radio;

pub const STATION_MAC: [u8; MAC_SIZE] = [0x02, 0xCE, 0xB0, 0x57, 0xA7, 0x01];
const MAC_SIZE: usize = 6;
const CONTROL_ETHERTYPE: [u8; 2] = [0x88, 0xB5];
const ETHERTYPE_OFFSET: usize = 12;
const VERSION_OFFSET: usize = 14;
const OP_OFFSET: usize = 15;
const SEQUENCE_OFFSET: usize = 16;
const HEADER_SIZE: usize = 18;
const VERSION: u8 = 1;
const REPLY: u8 = 0x80;
const OP_EVENT: u8 = 0x40;
const BROADCAST: [u8; MAC_SIZE] = [0xFF; MAC_SIZE];
const OP_INFO: u8 = 10;
const OP_SHA: u8 = 17;
const VERSION_TEXT: &[u8] = b"2.2.0-cebox";
const QUEUE_LIMIT: usize = 32;

#[derive(Clone, Debug)]
pub struct Bridge {
    pub radio: Radio,
    pub decoder: Decoder,
    pub to_calculator: VecDeque<Vec<u8>>,
    pub wire: SharedWire,
    pub line: bool,
    pub line_changed: bool,
}

fn is_control(frame: &[u8]) -> bool {
    frame.get(ETHERTYPE_OFFSET..ETHERTYPE_OFFSET + 2) == Some(&CONTROL_ETHERTYPE[..])
}

pub fn control_reply(request: &[u8], status: u8, body: &[u8]) -> Option<Vec<u8>> {
    let header = request.get(..HEADER_SIZE)?;
    Some(control_frame(
        &header[MAC_SIZE..2 * MAC_SIZE],
        header[OP_OFFSET],
        header[SEQUENCE_OFFSET],
        status,
        body,
    ))
}

fn control_frame(destination: &[u8], op: u8, sequence: u8, status: u8, body: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(HEADER_SIZE + body.len());
    frame.extend_from_slice(destination);
    frame.extend_from_slice(&STATION_MAC);
    frame.extend_from_slice(&CONTROL_ETHERTYPE);
    frame.extend_from_slice(&[VERSION, op | REPLY, sequence, status]);
    frame.extend_from_slice(body);
    frame
}

impl Bridge {
    pub fn new(seeded: bool) -> Bridge {
        Bridge {
            radio: Radio::new(seeded),
            decoder: Decoder::default(),
            to_calculator: VecDeque::new(),
            wire: new_wire(),
            line: false,
            line_changed: false,
        }
    }

    fn queue(&mut self, frame: &[u8]) {
        if self.to_calculator.len() >= QUEUE_LIMIT {
            return;
        }
        if let Some(transfer) = framing::encode(frame) {
            self.to_calculator.push_back(transfer);
        }
    }

    pub fn tick(&mut self) {
        self.radio.tick();
        self.publish_change();
        let incoming: Vec<Vec<u8>> = self
            .wire
            .lock()
            .map(|mut wire| wire.to_calculator.drain(..).collect())
            .unwrap_or_default();
        for frame in incoming {
            self.from_network(&frame);
        }
        let replies: Vec<Vec<u8>> = self
            .wire
            .lock()
            .map(|mut wire| wire.offload_replies.drain(..).collect())
            .unwrap_or_default();
        for reply in replies {
            self.queue(&reply);
        }
    }

    fn offload(&mut self, frame: &[u8]) -> Option<(u8, Vec<u8>)> {
        let op = frame[OP_OFFSET];
        if !(OP_INFO..=OP_SHA).contains(&op) {
            return None;
        }
        let mut wire = self.wire.lock().ok()?;
        if op == OP_INFO {
            let mut body = vec![wire.capabilities, VERSION_TEXT.len() as u8];
            body.extend_from_slice(VERSION_TEXT);
            return Some((radio::STATUS_OK, body));
        }
        if wire.capabilities == 0 || wire.offload_requests.len() >= QUEUE_LIMIT {
            return Some((radio::STATUS_BAD_REQUEST, Vec::new()));
        }
        wire.offload_requests.push_back(frame.to_vec());
        None
    }

    fn control(&mut self, frame: &[u8]) {
        if frame.len() < HEADER_SIZE
            || frame[VERSION_OFFSET] != VERSION
            || frame[OP_OFFSET] == OP_EVENT
        {
            return;
        }
        let op = frame[OP_OFFSET];
        if (OP_INFO..=OP_SHA).contains(&op) {
            if let Some((status, body)) = self.offload(frame)
                && let Some(reply) = control_reply(frame, status, &body)
            {
                self.queue(&reply);
            }
            return;
        }
        let (status, body) = self.radio.handle(op, &frame[HEADER_SIZE..]);
        let reply = control_frame(
            &frame[MAC_SIZE..2 * MAC_SIZE],
            op,
            frame[SEQUENCE_OFFSET],
            status,
            &body,
        );
        self.queue(&reply);
        self.publish_change();
    }

    fn publish_change(&mut self) {
        if !std::mem::take(&mut self.radio.changed) {
            return;
        }
        if self.line != self.radio.connected {
            self.line = self.radio.connected;
            self.line_changed = true;
        }
        let event = control_frame(
            &BROADCAST,
            OP_EVENT,
            0,
            radio::STATUS_OK,
            &self.radio.status_body(),
        );
        self.queue(&event);
    }

    pub fn from_calculator(&mut self, bytes: &[u8]) {
        let mut frames = Vec::new();
        self.decoder.push(bytes, &mut frames);
        for frame in frames {
            if is_control(&frame) {
                self.control(&frame);
            } else if self.radio.connected {
                push_from_calculator(&self.wire, frame);
            }
        }
    }

    pub fn from_network(&mut self, frame: &[u8]) {
        if self.radio.connected && !is_control(frame) {
            self.queue(frame);
        }
    }

    pub fn next_transfer(&mut self) -> Option<Vec<u8>> {
        self.to_calculator.pop_front()
    }

    pub fn take_network(&mut self) -> Vec<Vec<u8>> {
        self.wire
            .lock()
            .map(|mut wire| wire.from_calculator.drain(..).collect())
            .unwrap_or_default()
    }

    pub fn take_line_change(&mut self) -> Option<bool> {
        std::mem::take(&mut self.line_changed).then_some(self.line)
    }

    pub fn detach(&mut self) {
        self.decoder.clear();
        self.to_calculator.clear();
        if let Ok(mut wire) = self.wire.lock() {
            wire.from_calculator.clear();
            wire.to_calculator.clear();
            wire.offload_requests.clear();
            wire.offload_replies.clear();
        }
        self.line_changed = self.line;
        self.line = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALCULATOR: [u8; MAC_SIZE] = [0x02, 0, 0, 0, 0, 0x42];

    fn request(op: u8, sequence: u8, body: &[u8]) -> Vec<u8> {
        let mut frame = Vec::new();
        frame.extend_from_slice(&BROADCAST);
        frame.extend_from_slice(&CALCULATOR);
        frame.extend_from_slice(&CONTROL_ETHERTYPE);
        frame.extend_from_slice(&[VERSION, op, sequence, 0]);
        frame.extend_from_slice(body);
        framing::encode(&frame).unwrap()
    }

    fn decode(transfer: &[u8]) -> Vec<u8> {
        let length = usize::from(u16::from_be_bytes([transfer[0], transfer[1]]));
        transfer[2..2 + length].to_vec()
    }

    fn connected() -> Bridge {
        let mut bridge = Bridge::new(true);
        for _ in 0..400 {
            bridge.tick();
        }
        bridge.to_calculator.clear();
        bridge
    }

    #[test]
    fn control_replies_echo_the_sequence_and_go_back_to_the_sender() {
        let mut bridge = Bridge::new(true);
        bridge.from_calculator(&request(10, 7, &[]));
        let reply = decode(&bridge.next_transfer().unwrap());
        assert_eq!(&reply[..MAC_SIZE], &CALCULATOR);
        assert_eq!(&reply[MAC_SIZE..2 * MAC_SIZE], &STATION_MAC);
        assert_eq!(&reply[OP_OFFSET..HEADER_SIZE], &[10 | REPLY, 7, 0]);
        assert_eq!(reply[HEADER_SIZE], 0);
        assert_eq!(&reply[HEADER_SIZE + 2..], VERSION_TEXT);
    }

    #[test]
    fn joining_raises_the_line_and_broadcasts_an_event() {
        let mut bridge = Bridge::new(true);
        for _ in 0..400 {
            bridge.tick();
        }
        assert_eq!(bridge.take_line_change(), Some(true));
        assert_eq!(bridge.take_line_change(), None);
        let event = decode(&bridge.next_transfer().unwrap());
        assert_eq!(&event[..MAC_SIZE], &BROADCAST);
        assert_eq!(event[OP_OFFSET], OP_EVENT | REPLY);
        assert_eq!(event[HEADER_SIZE], 1);
    }

    #[test]
    fn network_frames_flow_only_while_connected() {
        let mut offline = Bridge::new(false);
        let frame = vec![0x11; 60];
        offline.from_network(&frame);
        offline.from_calculator(&framing::encode(&frame).unwrap());
        assert!(offline.next_transfer().is_none());
        assert!(offline.take_network().is_empty());
        let mut online = connected();
        online.from_network(&frame);
        assert_eq!(decode(&online.next_transfer().unwrap()), frame);
        online.from_calculator(&framing::encode(&frame).unwrap());
        assert_eq!(online.take_network(), vec![frame]);
    }

    #[test]
    fn offload_requests_go_to_the_wire_and_replies_come_back() {
        let mut bridge = Bridge::new(true);
        bridge.from_calculator(&request(13, 4, &[8]));
        let refused = decode(&bridge.next_transfer().unwrap());
        assert_eq!(
            &refused[OP_OFFSET..HEADER_SIZE],
            &[13 | REPLY, 4, radio::STATUS_BAD_REQUEST]
        );
        bridge.wire.lock().unwrap().capabilities = 0x3F;
        bridge.from_calculator(&request(13, 5, &[8]));
        assert!(bridge.next_transfer().is_none());
        let asked = bridge
            .wire
            .lock()
            .unwrap()
            .offload_requests
            .pop_front()
            .unwrap();
        let answer = control_reply(&asked, radio::STATUS_OK, &[7; 8]).unwrap();
        bridge
            .wire
            .lock()
            .unwrap()
            .offload_replies
            .push_back(answer);
        bridge.tick();
        let reply = decode(&bridge.next_transfer().unwrap());
        assert_eq!(&reply[..MAC_SIZE], &CALCULATOR);
        assert_eq!(
            &reply[OP_OFFSET..],
            &[13 | REPLY, 5, 0, 7, 7, 7, 7, 7, 7, 7, 7]
        );
    }

    #[test]
    fn disconnect_lowers_the_line() {
        let mut bridge = connected();
        let _ = bridge.take_line_change();
        bridge.from_calculator(&request(9, 1, &[]));
        assert_eq!(bridge.take_line_change(), Some(false));
    }

    #[test]
    fn hostile_control_requests_never_panic_and_the_queue_stays_bounded() {
        let mut bridge = connected();
        let mut seed = 0x9E37_79B9u32;
        for op in 0..=u8::MAX {
            for length in [0, 1, 7, 33, 200] {
                let body: Vec<u8> = (0..length)
                    .map(|_| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        (seed >> 24) as u8
                    })
                    .collect();
                bridge.from_calculator(&request(op, op, &body));
                bridge.from_calculator(&body);
                bridge.tick();
            }
        }
        assert!(bridge.to_calculator.len() <= QUEUE_LIMIT);
        assert_eq!(control_reply(&[0; 3], 0, &[]), None);
    }
}
