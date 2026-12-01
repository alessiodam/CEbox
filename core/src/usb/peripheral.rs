use std::{any::Any, fmt::Debug};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speed {
    Low,
    Full,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pid {
    Setup,
    Out,
    In,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Packet {
    pub address: u8,
    pub endpoint: u8,
    pub pid: Pid,
    pub periodic: bool,
    pub max_packet: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Ack(usize),
    Nak,
    Stall,
    NoResponse,
    Babble,
}

pub trait Peripheral: Debug + Send + Sync {
    fn speed(&self) -> Speed;
    fn power(&mut self, on: bool);
    fn reset(&mut self);
    fn transfer(&mut self, packet: &Packet, data: &mut [u8]) -> Outcome;
    fn frame(&mut self);
    fn duplicate(&self) -> Box<dyn Peripheral>;
    fn name(&self) -> &'static str;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

pub struct Slot(pub Option<Box<dyn Peripheral>>);

impl Clone for Slot {
    fn clone(&self) -> Slot {
        Slot(self.0.as_ref().map(|device| device.duplicate()))
    }
}

impl Debug for Slot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        match &self.0 {
            Some(device) => write!(formatter, "Slot({})", device.name()),
            None => write!(formatter, "Slot(empty)"),
        }
    }
}
