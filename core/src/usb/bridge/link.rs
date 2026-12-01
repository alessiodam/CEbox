use crate::usb::{
    bridge::{Bridge, STATION_MAC},
    controller::Controller,
};

const SETUP_SIZE: usize = 8;
const POWER_FRAMES: u32 = 100;
const SETTLE_FRAMES: u32 = 10;
const RETRY_FRAMES: u32 = 3000;
const CONTROL_TIMEOUT_FRAMES: u32 = 5000;
const RESET_TIMEOUT_FRAMES: u32 = 1000;
const INTERRUPT_ENDPOINT: u8 = 2;
const BULK_IN_ENDPOINT: u8 = 3;
const BULK_OUT_ENDPOINT: u8 = 4;
const PACKET_SIZE: usize = 64;
const VENDOR: u16 = 0x16C0;
const PRODUCT: u16 = 0x05E1;
const DESCRIPTOR_IDS: std::ops::Range<usize> = 8..12;
const GET_DEVICE_DESCRIPTOR: [u8; SETUP_SIZE] = [0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 18, 0x00];
const SET_ADDRESS: [u8; SETUP_SIZE] = [0x00, 0x05, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00];
const SET_CONFIGURATION: [u8; SETUP_SIZE] = [0x00, 0x09, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00];
const SET_NET_ADDRESS: [u8; SETUP_SIZE] = [0x21, 0x82, 0x00, 0x00, 0x00, 0x00, 0x06, 0x00];
const SET_CONTROL_LINE_STATE: u8 = 0x22;
const CLASS_INTERFACE_OUT: u8 = 0x21;
const LINE_DTR: u8 = 1;
const LINE_RTS: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Powering,
    Resetting,
    Settling,
    Descriptor,
    Address,
    Configure,
    NetAddress,
    LineState,
    Streaming,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Control {
    setup: [u8; SETUP_SIZE],
    out_data: Vec<u8>,
    out_offered: bool,
    in_data: Vec<u8>,
    age: u32,
}

#[derive(Clone, Debug)]
pub struct Link {
    pub bridge: Bridge,
    phase: Phase,
    wait: u32,
    control: Option<Control>,
    next: Option<Phase>,
    outgoing: Vec<u8>,
    outgoing_position: usize,
    drain: [bool; 2],
}

fn line_state(connected: bool) -> [u8; SETUP_SIZE] {
    let value = LINE_RTS | if connected { LINE_DTR } else { 0 };
    [
        CLASS_INTERFACE_OUT,
        SET_CONTROL_LINE_STATE,
        value,
        0,
        0,
        0,
        0,
        0,
    ]
}

impl Link {
    pub fn new(seeded: bool) -> Link {
        Link {
            bridge: Bridge::new(seeded),
            phase: Phase::Powering,
            wait: POWER_FRAMES,
            control: None,
            next: None,
            outgoing: Vec::new(),
            outgoing_position: 0,
            drain: [false; 2],
        }
    }

    pub fn start(&mut self, controller: &mut Controller) {
        controller.set_defer_in(true);
        controller.plug();
    }

    pub fn stop(&mut self, controller: &mut Controller) {
        controller.set_defer_in(false);
        controller.unplug();
        self.bridge.detach();
    }

    fn restart(&mut self, wait: u32) {
        self.phase = Phase::Powering;
        self.wait = wait;
        self.control = None;
        self.next = None;
        self.outgoing.clear();
        self.outgoing_position = 0;
        self.drain = [false; 2];
    }

    fn send(&mut self, setup: [u8; SETUP_SIZE], out_data: &[u8], controller: &mut Controller) {
        controller.setup(setup);
        self.control = Some(Control {
            setup,
            out_data: out_data.to_vec(),
            out_offered: false,
            in_data: Vec::new(),
            age: 0,
        });
    }

    fn begin(&mut self, phase: Phase, controller: &mut Controller) {
        self.phase = phase;
        match phase {
            Phase::Descriptor => self.send(GET_DEVICE_DESCRIPTOR, &[], controller),
            Phase::Address => self.send(SET_ADDRESS, &[], controller),
            Phase::Configure => self.send(SET_CONFIGURATION, &[], controller),
            Phase::NetAddress => self.send(SET_NET_ADDRESS, &STATION_MAC, controller),
            Phase::LineState => {
                let connected = self.bridge.radio.connected;
                let _ = self.bridge.take_line_change();
                self.send(line_state(connected), &[], controller);
            }
            _ => {}
        }
    }

    pub fn tick(&mut self, controller: &mut Controller) {
        controller.start_of_frame();
        self.bridge.tick();
        if self.phase == Phase::Resetting && !controller.reset_pending() {
            self.phase = Phase::Settling;
            self.wait = SETTLE_FRAMES;
            return;
        }
        if self.wait > 0 {
            self.wait -= 1;
            if self.wait > 0 {
                return;
            }
            match self.phase {
                Phase::Powering => {
                    controller.bus_reset();
                    self.phase = Phase::Resetting;
                    self.wait = RESET_TIMEOUT_FRAMES;
                }
                Phase::Resetting => self.restart(RETRY_FRAMES),
                Phase::Settling => self.begin(Phase::Descriptor, controller),
                _ => {}
            }
            return;
        }
        if self.phase == Phase::Resetting {
            return;
        }
        if let Some(phase) = self.next.take() {
            return self.begin(phase, controller);
        }
        if let Some(control) = &mut self.control {
            control.age += 1;
            if control.age > CONTROL_TIMEOUT_FRAMES {
                return self.restart(SETTLE_FRAMES);
            }
            if !control.out_data.is_empty()
                && !control.out_offered
                && !controller.setup_pending()
                && controller.control_out(control.out_data.len())
            {
                control.out_offered = true;
            }
            return;
        }
        if self.phase == Phase::Streaming {
            self.stream(controller);
        }
    }

    fn stream(&mut self, controller: &mut Controller) {
        if self.bridge.line_changed {
            return self.begin(Phase::LineState, controller);
        }
        for (index, endpoint) in [INTERRUPT_ENDPOINT, BULK_IN_ENDPOINT]
            .into_iter()
            .enumerate()
        {
            if !controller.in_acknowledged(endpoint) {
                continue;
            }
            if std::mem::take(&mut self.drain[index]) {
                controller.in_drained(endpoint, false);
            } else if controller.zero_length_requested(endpoint) {
                controller.in_drained(endpoint, true);
            }
        }
        if self.outgoing_position >= self.outgoing.len() {
            self.outgoing = self.bridge.next_transfer().unwrap_or_default();
            self.outgoing_position = 0;
        }
        if self.outgoing_position < self.outgoing.len()
            && controller.out_ready(BULK_OUT_ENDPOINT)
            && !controller.stalled(BULK_OUT_ENDPOINT, false)
        {
            controller.offer_out(
                BULK_OUT_ENDPOINT,
                self.outgoing.len() - self.outgoing_position,
            );
        }
    }

    pub fn status_stage(&mut self, controller: &mut Controller) {
        let Some(control) = self.control.take() else {
            return;
        };
        match self.phase {
            Phase::Descriptor => {
                let ids = control.in_data.get(DESCRIPTOR_IDS).map(|bytes| {
                    (
                        u16::from_le_bytes([bytes[0], bytes[1]]),
                        u16::from_le_bytes([bytes[2], bytes[3]]),
                    )
                });
                if ids == Some((VENDOR, PRODUCT)) {
                    self.next = Some(Phase::Address);
                } else {
                    self.restart(RETRY_FRAMES);
                }
            }
            Phase::Address => self.next = Some(Phase::Configure),
            Phase::Configure => {
                controller.in_drained(INTERRUPT_ENDPOINT, false);
                controller.in_drained(BULK_IN_ENDPOINT, false);
                self.next = Some(Phase::NetAddress);
            }
            Phase::NetAddress => self.next = Some(Phase::LineState),
            Phase::LineState => self.phase = Phase::Streaming,
            _ => {}
        }
    }

    pub fn stalled(&mut self) {
        self.restart(RETRY_FRAMES);
    }

    pub fn receive(&mut self, endpoint: u8, data: &[u8], controller: &mut Controller) {
        match endpoint {
            0 => {
                let Some(control) = &mut self.control else {
                    return;
                };
                control.in_data.extend_from_slice(data);
                let wanted = usize::from(u16::from_le_bytes([control.setup[6], control.setup[7]]));
                if data.len() == PACKET_SIZE && control.in_data.len() < wanted {
                    controller.control_in_ready();
                }
            }
            INTERRUPT_ENDPOINT => self.drain[0] = true,
            BULK_IN_ENDPOINT => {
                self.bridge.from_calculator(data);
                self.drain[1] = true;
            }
            _ => {}
        }
    }

    pub fn transmit(&mut self, endpoint: u8, length: usize) -> Vec<u8> {
        match endpoint {
            0 => self
                .control
                .as_ref()
                .map(|control| control.out_data[..length.min(control.out_data.len())].to_vec())
                .unwrap_or_default(),
            BULK_OUT_ENDPOINT => {
                let end = (self.outgoing_position + length).min(self.outgoing.len());
                let chunk = self.outgoing[self.outgoing_position..end].to_vec();
                self.outgoing_position = end;
                chunk
            }
            _ => Vec::new(),
        }
    }

    pub fn calculator_reset(&mut self) {
        self.restart(POWER_FRAMES);
        self.bridge.detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::registers::{FIFO_CONFIG, FIFO_MAP, GROUP2_STATUS, OUT_ENDPOINTS};

    fn usbdrvce_controller() -> Controller {
        let mut controller = Controller::new();
        controller.words[crate::usb::registers::ENDPOINT_MAP] = 0x3322_1100;
        controller.words[FIFO_MAP] = 0x0313_1201;
        controller.words[FIFO_CONFIG] = 0x2222_2323;
        controller.words[OUT_ENDPOINTS + 3] = PACKET_SIZE as u32;
        controller
    }

    #[test]
    fn enumeration_retries_until_the_lwip_descriptor_answers() {
        let mut controller = usbdrvce_controller();
        let mut link = Link::new(true);
        link.start(&mut controller);
        for _ in 0..POWER_FRAMES {
            link.tick(&mut controller);
        }
        assert!(controller.reset_pending());
        controller.words[GROUP2_STATUS] = 0;
        for _ in 0..=SETTLE_FRAMES {
            link.tick(&mut controller);
        }
        assert_eq!(link.phase, Phase::Descriptor);
        let mut texas = [0u8; 18];
        texas[8..12].copy_from_slice(&[0x51, 0x04, 0x08, 0xE0]);
        link.receive(0, &texas, &mut controller);
        link.status_stage(&mut controller);
        assert_eq!(link.phase, Phase::Powering);
        link.restart(1);
        link.tick(&mut controller);
        controller.words[GROUP2_STATUS] = 0;
        for _ in 0..=SETTLE_FRAMES {
            link.tick(&mut controller);
        }
        let mut lwip = [0u8; 18];
        lwip[8..12].copy_from_slice(&[0xC0, 0x16, 0xE1, 0x05]);
        link.receive(0, &lwip, &mut controller);
        link.status_stage(&mut controller);
        link.tick(&mut controller);
        assert_eq!(link.phase, Phase::Address);
        link.status_stage(&mut controller);
        link.tick(&mut controller);
        link.status_stage(&mut controller);
        link.tick(&mut controller);
        assert_eq!(link.phase, Phase::NetAddress);
        link.tick(&mut controller);
        controller.words[crate::usb::registers::GROUP0_STATUS] = 0;
        link.tick(&mut controller);
        assert_eq!(link.transmit(0, 6), STATION_MAC.to_vec());
        link.status_stage(&mut controller);
        link.tick(&mut controller);
        link.status_stage(&mut controller);
        assert_eq!(link.phase, Phase::Streaming);
    }

    #[test]
    fn hostile_calculator_data_never_panics() {
        let mut controller = usbdrvce_controller();
        let mut link = Link::new(true);
        for endpoint in 0..10 {
            for length in [0, 1, 63, 64, 65, 2000] {
                link.receive(endpoint, &vec![0xFF; length], &mut controller);
                let _ = link.transmit(endpoint, length);
            }
        }
        link.status_stage(&mut controller);
        link.stalled();
    }
}
