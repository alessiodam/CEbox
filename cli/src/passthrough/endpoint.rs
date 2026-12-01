use std::time::Duration;

use cebox_core::peripherals::Outcome;
use nusb::{
    Endpoint, MaybeFuture,
    transfer::{Buffer, Bulk, Completion, In, Interrupt, Out, TransferError},
};

const FIRST_WAIT: Duration = Duration::from_millis(3);

pub enum Pipe {
    BulkIn(Endpoint<Bulk, In>),
    InterruptIn(Endpoint<Interrupt, In>),
    BulkOut(Endpoint<Bulk, Out>),
    InterruptOut(Endpoint<Interrupt, Out>),
}

pub struct Channel {
    pipe: Pipe,
    in_flight: bool,
    carry: Vec<u8>,
}

fn status(result: Result<(), TransferError>) -> Option<Outcome> {
    match result {
        Ok(()) => None,
        Err(TransferError::Stall) => Some(Outcome::Stall),
        Err(_) => Some(Outcome::NoResponse),
    }
}

impl Channel {
    pub fn new(pipe: Pipe) -> Channel {
        Channel {
            pipe,
            in_flight: false,
            carry: Vec::new(),
        }
    }

    fn max_packet(&self) -> usize {
        match &self.pipe {
            Pipe::BulkIn(endpoint) => endpoint.max_packet_size(),
            Pipe::InterruptIn(endpoint) => endpoint.max_packet_size(),
            Pipe::BulkOut(endpoint) => endpoint.max_packet_size(),
            Pipe::InterruptOut(endpoint) => endpoint.max_packet_size(),
        }
        .max(1)
    }

    fn submit(&mut self, buffer: Buffer) {
        match &mut self.pipe {
            Pipe::BulkIn(endpoint) => endpoint.submit(buffer),
            Pipe::InterruptIn(endpoint) => endpoint.submit(buffer),
            Pipe::BulkOut(endpoint) => endpoint.submit(buffer),
            Pipe::InterruptOut(endpoint) => endpoint.submit(buffer),
        }
    }

    fn poll(&mut self, fresh: bool) -> Option<Completion> {
        let wait = if fresh { FIRST_WAIT } else { Duration::ZERO };
        match &mut self.pipe {
            Pipe::BulkIn(endpoint) => endpoint.wait_next_complete(wait),
            Pipe::InterruptIn(endpoint) => endpoint.wait_next_complete(Duration::ZERO),
            Pipe::BulkOut(endpoint) => endpoint.wait_next_complete(wait),
            Pipe::InterruptOut(endpoint) => endpoint.wait_next_complete(wait),
        }
    }

    pub fn receive(&mut self, data: &mut [u8]) -> Outcome {
        if !self.carry.is_empty() {
            let count = self.carry.len().min(data.len());
            data[..count].copy_from_slice(&self.carry[..count]);
            self.carry.drain(..count);
            return Outcome::Ack(count);
        }
        let fresh = !self.in_flight;
        if fresh {
            let packet = self.max_packet();
            let wanted = data.len().max(1).div_ceil(packet) * packet;
            let mut buffer = Buffer::new(wanted);
            buffer.set_requested_len(wanted);
            self.submit(buffer);
            self.in_flight = true;
        }
        let Some(completion) = self.poll(fresh) else {
            return Outcome::Nak;
        };
        self.in_flight = false;
        if let Some(failed) = status(completion.status) {
            return failed;
        }
        let received = &completion.buffer[..completion.actual_len.min(completion.buffer.len())];
        let count = received.len().min(data.len());
        data[..count].copy_from_slice(&received[..count]);
        self.carry.extend_from_slice(&received[count..]);
        Outcome::Ack(count)
    }

    pub fn send(&mut self, data: &[u8]) -> Outcome {
        let fresh = !self.in_flight;
        if fresh {
            let mut buffer = Buffer::new(data.len());
            buffer.extend_from_slice(data);
            self.submit(buffer);
            self.in_flight = true;
        }
        let Some(completion) = self.poll(fresh) else {
            return Outcome::Nak;
        };
        self.in_flight = false;
        status(completion.status).unwrap_or(Outcome::Ack(data.len()))
    }

    pub fn cancel(&mut self) {
        match &mut self.pipe {
            Pipe::BulkIn(endpoint) => endpoint.cancel_all(),
            Pipe::InterruptIn(endpoint) => endpoint.cancel_all(),
            Pipe::BulkOut(endpoint) => endpoint.cancel_all(),
            Pipe::InterruptOut(endpoint) => endpoint.cancel_all(),
        }
        self.in_flight = false;
        self.carry.clear();
    }

    pub fn clear_halt(&mut self) -> bool {
        self.cancel();
        match &mut self.pipe {
            Pipe::BulkIn(endpoint) => endpoint.clear_halt().wait().is_ok(),
            Pipe::InterruptIn(endpoint) => endpoint.clear_halt().wait().is_ok(),
            Pipe::BulkOut(endpoint) => endpoint.clear_halt().wait().is_ok(),
            Pipe::InterruptOut(endpoint) => endpoint.clear_halt().wait().is_ok(),
        }
    }
}
