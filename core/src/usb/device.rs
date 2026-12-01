use crate::usb::{
    controller::{Controller, EP0_DATA_SIZE, Request},
    registers::*,
};

impl Controller {
    pub(super) fn endpoint_map(&self, endpoint: u8) -> u8 {
        let index = usize::from(endpoint.clamp(1, ENDPOINT_COUNT) - 1);
        (self.words[ENDPOINT_MAP + index / 4] >> ((index % 4) * 8)) as u8
    }

    pub(super) fn out_fifo(&self, endpoint: u8) -> usize {
        usize::from((self.endpoint_map(endpoint) >> ENDPOINT_OUT_SHIFT) & FIFO_INDEX_MASK)
    }

    pub(super) fn start_dma(&mut self) -> Request {
        let control = self.words[DMA_CONTROL];
        let length = ((control >> DMA_LENGTH_SHIFT) & DMA_LENGTH_MASK) as usize;
        if length > DMA_BUFFER_SIZE {
            self.words[GROUP2_STATUS] |= GROUP2_DMA_ERROR;
            return Request::None;
        }
        let to_host = control & DMA_MEMORY_TO_FIFO != 0;
        if self.words[DMA_FIFO] & DMA_FIFO_CX != 0 {
            let cx = &mut self.words[CX_FIFO];
            *cx = (*cx & CX_BYTE_COUNT_MASK & !CX_FIFO_FULL) | CX_FIFO_EMPTY;
            return Request::Dma {
                endpoint: 0,
                to_host,
                length,
            };
        }
        for endpoint in 1..=ENDPOINT_COUNT {
            let map = self.endpoint_map(endpoint);
            let fifo = usize::from(
                (if to_host {
                    map
                } else {
                    map >> ENDPOINT_OUT_SHIFT
                }) & FIFO_INDEX_MASK,
            );
            if self.words[DMA_FIFO] & (1 << fifo) != 0 {
                if !(self.defer_in && to_host) {
                    self.words[CX_FIFO] |= 1 << (fifo as u32 + CX_FIFO_EMPTY_SHIFT);
                    self.words[GROUP1_STATUS] |= 1 << (fifo as u32 + GROUP1_IN_SHIFT);
                }
                self.words[GROUP1_STATUS] &= !(GROUP1_RX_BITS << (fifo * 2));
                self.words[FIFO_STATUS + fifo] &= FIFO_RESET;
                return Request::Dma {
                    endpoint,
                    to_host,
                    length,
                };
            }
        }
        self.words[GROUP2_STATUS] |= GROUP2_DMA_ERROR;
        Request::None
    }

    pub fn dma_address(&self) -> u32 {
        self.words[DMA_ADDRESS]
    }

    pub fn finish_dma(&mut self, transferred: usize) {
        self.words[DMA_CONTROL] &= !DMA_START;
        if transferred != 0 {
            self.words[GROUP2_STATUS] |= GROUP2_DMA_FINISHED;
        }
    }

    pub fn plug(&mut self) {
        let old = self.words[OTG_CONTROL];
        let otg = (old | OTG_SESSION_VALID) & !OTG_B_SESSION_END;
        self.words[OTG_CONTROL] = otg;
        if otg != old {
            self.words[SOF_FRAME] = 0;
            self.words[GROUP2_STATUS] |= GROUP2_RESUME;
        }
    }

    pub fn unplug(&mut self) {
        let old = self.words[OTG_CONTROL];
        let otg = (old & !OTG_SESSION_VALID) | OTG_B_SESSION_END;
        self.words[OTG_CONTROL] = otg;
        if otg != old {
            self.words[OTG_INTERRUPT_STATUS] |= OTG_B_SESSION_END_INTERRUPT;
        }
    }

    pub fn bus_reset(&mut self) {
        self.words[GROUP2_STATUS] |= GROUP2_RESET;
    }

    pub fn setup(&mut self, packet: [u8; EP0_DATA_SIZE]) {
        self.words[CX_FIFO] = (self.words[CX_FIFO] & !CX_SETUP_CLEAR) | CX_FIFO_EMPTY;
        self.ep0_data = packet;
        self.ep0_lanes = 0;
        self.words[GROUP0_STATUS] |= GROUP0_SETUP;
    }

    pub fn reset_pending(&self) -> bool {
        self.words[GROUP2_STATUS] & GROUP2_RESET != 0
    }

    pub fn setup_pending(&self) -> bool {
        self.words[GROUP0_STATUS] & GROUP0_SETUP != 0
    }

    pub fn set_defer_in(&mut self, defer: bool) {
        self.defer_in = defer;
    }

    pub fn control_out(&mut self, length: usize) -> bool {
        if self.words[GROUP0_STATUS] & GROUP0_CX_OUT != 0 || length > CX_PACKET_SIZE {
            return false;
        }
        let mut cx = self.words[CX_FIFO] & !(CX_BYTE_COUNT_FIELD << CX_BYTE_COUNT_SHIFT);
        cx |= (length as u32) << CX_BYTE_COUNT_SHIFT;
        cx &= !(CX_FIFO_EMPTY | CX_FIFO_FULL);
        if length == CX_PACKET_SIZE {
            cx |= CX_FIFO_FULL;
        }
        self.words[CX_FIFO] = cx;
        self.words[GROUP0_STATUS] |= GROUP0_CX_OUT;
        true
    }

    pub fn control_in_ready(&mut self) -> bool {
        if self.words[GROUP0_STATUS] & GROUP0_CX_IN != 0 {
            return false;
        }
        self.words[GROUP0_STATUS] |= GROUP0_CX_IN;
        true
    }

    pub fn fifo(&self, endpoint: u8, to_host: bool) -> Option<usize> {
        if !(1..=ENDPOINT_COUNT).contains(&endpoint) {
            return None;
        }
        let map = self.endpoint_map(endpoint);
        let fifo = usize::from(
            if to_host {
                map
            } else {
                map >> ENDPOINT_OUT_SHIFT
            } & FIFO_INDEX_MASK,
        );
        let direction = (self.words[FIFO_MAP] >> (fifo * 8 + FIFO_MAP_DIRECTION_SHIFT as usize))
            & FIFO_MAP_DIRECTION_MASK;
        let wanted = if to_host {
            FIFO_DIRECTION_IN
        } else {
            FIFO_DIRECTION_OUT
        };
        let enabled = (self.words[FIFO_CONFIG] >> (fifo * 8)) & FIFO_CONFIG_ENABLE != 0;
        (enabled && (direction == wanted || direction == FIFO_DIRECTION_BOTH)).then_some(fifo)
    }

    fn endpoint_register(&self, endpoint: u8, to_host: bool) -> usize {
        let base = if to_host {
            ENDPOINT_START
        } else {
            OUT_ENDPOINTS
        };
        base + usize::from(endpoint.saturating_sub(1)).min(usize::from(ENDPOINT_COUNT) - 1)
    }

    pub fn stalled(&self, endpoint: u8, to_host: bool) -> bool {
        self.words[self.endpoint_register(endpoint, to_host)] & ENDPOINT_STALL != 0
    }

    pub fn out_ready(&self, endpoint: u8) -> bool {
        let Some(fifo) = self.fifo(endpoint, false) else {
            return false;
        };
        self.words[FIFO_STATUS + fifo] & FIFO_COUNT_MASK == 0
            && self.words[GROUP1_STATUS] & (GROUP1_RX_BITS << (fifo * 2)) == 0
            && self.out_acknowledged & (1 << fifo) != 0
            && self.words[RX_ZERO_LENGTH] & (1 << (endpoint - 1)) == 0
            && self.words[GROUP2_STATUS] & GROUP2_ZERO_LENGTH_RX == 0
    }

    pub fn in_acknowledged(&self, endpoint: u8) -> bool {
        self.fifo(endpoint, true).is_some_and(|fifo| {
            self.words[GROUP1_STATUS] & (1 << (fifo as u32 + GROUP1_IN_SHIFT)) == 0
        })
    }

    pub fn zero_length_requested(&self, endpoint: u8) -> bool {
        self.words[self.endpoint_register(endpoint, true)] & ENDPOINT_ZERO_LENGTH_TX != 0
    }

    pub fn in_drained(&mut self, endpoint: u8, zero_length: bool) {
        let Some(fifo) = self.fifo(endpoint, true) else {
            return;
        };
        self.words[CX_FIFO] |= 1 << (fifo as u32 + CX_FIFO_EMPTY_SHIFT);
        self.words[GROUP1_STATUS] |= 1 << (fifo as u32 + GROUP1_IN_SHIFT);
        self.words[FIFO_STATUS + fifo] &= FIFO_RESET;
        if zero_length {
            let register = self.endpoint_register(endpoint, true);
            self.words[register] &= !ENDPOINT_ZERO_LENGTH_TX;
            self.words[TX_ZERO_LENGTH] |= 1 << (endpoint - 1);
            self.words[GROUP2_STATUS] |= GROUP2_ZERO_LENGTH_TX;
        }
    }

    pub fn out_max_packet(&self, endpoint: u8) -> usize {
        (self.words[OUT_ENDPOINTS + usize::from(endpoint - 1)] & MAX_PACKET_MASK) as usize
    }

    pub fn offer_out(&mut self, endpoint: u8, length: usize) {
        let fifo = self.out_fifo(endpoint);
        if length == 0 {
            self.words[RX_ZERO_LENGTH] |= 1 << (endpoint - 1);
            self.words[GROUP2_STATUS] |= GROUP2_ZERO_LENGTH_RX;
            return;
        }
        let max_packet = self.out_max_packet(endpoint);
        self.out_acknowledged &= !(1 << fifo);
        self.words[CX_FIFO] &= !(1 << (fifo as u32 + CX_FIFO_EMPTY_SHIFT));
        self.words[GROUP1_STATUS] &= !(1 << (fifo as u32 + GROUP1_IN_SHIFT));
        let reset = self.words[FIFO_STATUS + fifo] & FIFO_RESET;
        let (count, bits) = if length >= max_packet {
            (max_packet, GROUP1_OUT_BIT)
        } else {
            (length, GROUP1_RX_BITS)
        };
        self.words[FIFO_STATUS + fifo] = reset | count as u32;
        self.words[GROUP1_STATUS] |= bits << (fifo * 2);
    }

    pub fn start_of_frame(&mut self) {
        let otg = self.words[OTG_CONTROL];
        if otg & OTG_A_VBUS_VALID != 0 && otg & OTG_ROLE_DEVICE != 0 {
            self.words[SOF_FRAME] = (self.words[SOF_FRAME] + 1) & SOF_FRAME_MASK;
        }
    }
}
