use crate::usb::{
    controller::Controller,
    dusb,
    error::LinkError,
    host::{Host, IN_ENDPOINT, OUT_ENDPOINT, Phase},
};

const MINIMUM_RAW_SIZE: usize = 0x10;
const MAXIMUM_RAW_PAYLOAD: usize = 0x1000;
const MAXIMUM_VIRTUAL_SIZE: usize = 0x1_0100;
const ALLOCATION_SIZE: usize = 4;

impl Host {
    pub(super) fn queue_raw(&mut self, packet: Vec<u8>, controller: &mut Controller) {
        self.out_queue.push_back(packet);
        if self.out_current.is_empty() {
            self.start_next_out(controller);
        }
    }

    pub(super) fn start_next_out(&mut self, controller: &mut Controller) {
        self.out_position = 0;
        self.out_current = self.out_queue.pop_front().unwrap_or_default();
        if !self.out_current.is_empty() {
            controller.offer_out(OUT_ENDPOINT, self.out_current.len());
        }
    }

    pub fn transmit(
        &mut self,
        endpoint: u8,
        length: usize,
        controller: &mut Controller,
    ) -> Vec<u8> {
        if endpoint != OUT_ENDPOINT || self.out_current.is_empty() {
            return Vec::new();
        }
        let end = self
            .out_position
            .saturating_add(length)
            .min(self.out_current.len());
        let chunk = self.out_current[self.out_position..end].to_vec();
        self.out_position = end;
        let total = self.out_current.len();
        if end < total {
            controller.offer_out(OUT_ENDPOINT, total - end);
            return chunk;
        }
        let max_packet = controller.out_max_packet(OUT_ENDPOINT);
        if !chunk.is_empty() && max_packet != 0 && total.is_multiple_of(max_packet) {
            controller.offer_out(OUT_ENDPOINT, 0);
        }
        self.out_current.clear();
        self.start_next_out(controller);
        if self.phase == Phase::Draining && self.out_current.is_empty() {
            self.finish(controller);
        }
        chunk
    }

    pub fn receive(&mut self, endpoint: u8, data: &[u8], controller: &mut Controller) {
        if endpoint != IN_ENDPOINT {
            return self.fail(LinkError::Malformed("transfer endpoint"), controller);
        }
        self.raw_in.extend_from_slice(data);
        while self.attached() && self.raw_in.len() >= dusb::RAW_HEADER_SIZE {
            let size = u32::from_be_bytes([
                self.raw_in[0],
                self.raw_in[1],
                self.raw_in[2],
                self.raw_in[3],
            ]) as usize;
            if size > MAXIMUM_RAW_PAYLOAD {
                return self.fail(LinkError::Malformed("raw packet size"), controller);
            }
            if self.raw_in.len() < dusb::RAW_HEADER_SIZE + size {
                break;
            }
            let packet: Vec<u8> = self.raw_in.drain(..dusb::RAW_HEADER_SIZE + size).collect();
            self.on_raw(packet[4], &packet[dusb::RAW_HEADER_SIZE..], controller);
        }
    }

    pub(super) fn on_raw(&mut self, kind: u8, payload: &[u8], controller: &mut Controller) {
        match kind {
            dusb::RAW_BUFFER_ALLOCATION if self.phase == Phase::Negotiating => {
                let Ok(bytes) = <[u8; ALLOCATION_SIZE]>::try_from(payload) else {
                    return self.fail(LinkError::Malformed("buffer allocation"), controller);
                };
                let size = u32::from_be_bytes(bytes) as usize;
                if size < MINIMUM_RAW_SIZE {
                    return self.fail(LinkError::Malformed("buffer allocation"), controller);
                }
                self.max_raw = size.min(dusb::REQUESTED_BUFFER_SIZE as usize);
                self.phase = Phase::Ready;
                self.next_command(controller);
            }
            dusb::RAW_ACKNOWLEDGE => {
                if self.virtual_out.is_empty() {
                    return;
                }
                if self.virtual_position < self.virtual_out.len() {
                    self.send_fragment(controller);
                } else {
                    self.virtual_out.clear();
                    self.virtual_position = 0;
                    self.on_virtual_sent(controller);
                }
            }
            dusb::RAW_VIRTUAL_DATA | dusb::RAW_VIRTUAL_DATA_LAST => {
                if self.virtual_in.len() + payload.len() > MAXIMUM_VIRTUAL_SIZE {
                    return self.fail(LinkError::TooLarge, controller);
                }
                self.virtual_in.extend_from_slice(payload);
                if kind == dusb::RAW_VIRTUAL_DATA {
                    return self.queue_raw(dusb::acknowledge(), controller);
                }
                let packet = std::mem::take(&mut self.virtual_in);
                let Some((header, data)) = packet.split_at_checked(dusb::VIRTUAL_HEADER_SIZE)
                else {
                    return self.fail(LinkError::Malformed("virtual packet"), controller);
                };
                let size =
                    u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
                if size != data.len() {
                    return self.fail(LinkError::Malformed("virtual packet size"), controller);
                }
                let kind = u16::from_be_bytes([header[4], header[5]]);
                if kind == dusb::VIRTUAL_DELAY_ACKNOWLEDGE {
                    return;
                }
                self.queue_raw(dusb::acknowledge(), controller);
                self.on_virtual(kind, data, controller);
            }
            _ => self.fail(LinkError::UnexpectedPacket(u16::from(kind)), controller),
        }
    }

    pub(super) fn send_virtual(&mut self, kind: u16, payload: &[u8], controller: &mut Controller) {
        self.virtual_out = dusb::virtual_packet(kind, payload);
        self.virtual_position = 0;
        self.send_fragment(controller);
    }

    pub(super) fn send_fragment(&mut self, controller: &mut Controller) {
        let chunk = self.max_raw - dusb::RAW_HEADER_SIZE;
        let end = (self.virtual_position + chunk).min(self.virtual_out.len());
        let kind = if end == self.virtual_out.len() {
            dusb::RAW_VIRTUAL_DATA_LAST
        } else {
            dusb::RAW_VIRTUAL_DATA
        };
        let packet = dusb::raw_packet(kind, &self.virtual_out[self.virtual_position..end]);
        self.virtual_position = end;
        self.queue_raw(packet, controller);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::registers::{
        ENDPOINT_MAP, GROUP2_STATUS, GROUP2_ZERO_LENGTH_RX, OUT_ENDPOINTS,
    };

    const MAX_PACKET: u32 = 64;
    const EP2_OUT_FIFO0: u32 = 0x0300;

    fn ready() -> (Host, Controller) {
        let mut controller = Controller::new();
        controller.words[ENDPOINT_MAP] = EP2_OUT_FIFO0;
        controller.words[OUT_ENDPOINTS + 1] = MAX_PACKET;
        let mut host = Host::new();
        host.start(Vec::new(), &mut controller);
        host.phase = Phase::Ready;
        (host, controller)
    }

    #[test]
    fn packets_are_delivered_in_dma_sized_chunks_with_a_final_zero_length_packet() {
        let (mut host, mut controller) = ready();
        let packet: Vec<u8> = (0..128).collect();
        host.queue_raw(packet.clone(), &mut controller);
        let first = host.transmit(OUT_ENDPOINT, 64, &mut controller);
        assert_eq!(controller.words[GROUP2_STATUS] & GROUP2_ZERO_LENGTH_RX, 0);
        let second = host.transmit(OUT_ENDPOINT, 64, &mut controller);
        assert_eq!([first, second].concat(), packet);
        assert_ne!(controller.words[GROUP2_STATUS] & GROUP2_ZERO_LENGTH_RX, 0);
        assert!(host.transmit(OUT_ENDPOINT, 64, &mut controller).is_empty());
    }

    #[test]
    fn hostile_packets_fail_the_link_without_panicking() {
        let (mut host, mut controller) = ready();
        host.receive(IN_ENDPOINT, &[0xFF, 0xFF, 0xFF, 0xFF, 4], &mut controller);
        assert!(!host.attached());
        let (mut host, mut controller) = ready();
        host.receive(IN_ENDPOINT, &[0, 0, 0, 2, 4, 0, 0], &mut controller);
        assert!(!host.attached());
        let (mut host, mut controller) = ready();
        for byte in 0..=255u8 {
            host.receive(IN_ENDPOINT, &[0, 0, 0, 1, byte, byte], &mut controller);
        }
        assert!(!host.attached());
    }
}
