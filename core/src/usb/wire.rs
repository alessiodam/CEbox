use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

pub const WIRE_LIMIT: usize = 64;

#[derive(Debug, Default)]
pub struct Wire {
    pub to_calculator: VecDeque<Vec<u8>>,
    pub from_calculator: VecDeque<Vec<u8>>,
    pub offload_requests: VecDeque<Vec<u8>>,
    pub offload_replies: VecDeque<Vec<u8>>,
    pub capabilities: u8,
}

pub type SharedWire = Arc<Mutex<Wire>>;

pub fn new_wire() -> SharedWire {
    Arc::new(Mutex::new(Wire::default()))
}

pub fn push_from_calculator(wire: &SharedWire, frame: Vec<u8>) {
    if let Ok(mut wire) = wire.lock()
        && wire.from_calculator.len() < WIRE_LIMIT
    {
        wire.from_calculator.push_back(frame);
    }
}

pub fn pop_to_calculator(wire: &SharedWire) -> Option<Vec<u8>> {
    wire.lock().ok()?.to_calculator.pop_front()
}

pub fn clear_to_calculator(wire: &SharedWire) {
    if let Ok(mut wire) = wire.lock() {
        wire.to_calculator.clear();
    }
}
