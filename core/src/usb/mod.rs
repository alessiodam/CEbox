pub mod bridge;
mod controller;
mod device;
mod dusb;
mod error;
pub mod ethernet;
mod frames;
mod host;
pub mod mass_storage;
mod names;
mod os;
pub mod peripheral;
mod persist;
mod port;
mod qtd;
mod registers;
mod standard;
mod transport;
pub mod wire;

use crate::{
    schedule::{Event, Schedule},
    state::{Persist, Reader, StateError, Writer},
    tifile::Variable,
};

pub use error::LinkError;
pub use host::{Command, LinkStatus, VariableInfo};
pub use names::{NAME_SIZE, to_utf8 as display_name};

use bridge::link::Link;
use controller::{Controller, Request};
use host::Host;
use peripheral::{Peripheral, Slot};
use registers::DMA_BUFFER_SIZE;

const RAM_ADDRESS_MASK: u32 = 0x7_FFFF;
const FRAME_TICKS: u64 = 12_000;

#[derive(Clone, Debug)]
pub struct Usb {
    controller: Controller,
    host: Host,
    peripheral: Slot,
    link: Option<Box<Link>>,
    scratch: Vec<u8>,
}

impl Usb {
    pub fn new() -> Usb {
        Usb {
            controller: Controller::new(),
            host: Host::new(),
            peripheral: Slot(None),
            link: None,
            scratch: vec![0; DMA_BUFFER_SIZE],
        }
    }

    pub fn reset(&mut self) {
        self.controller.reset();
        self.host.calculator_reset();
        if let Some(device) = self.peripheral.0.as_mut() {
            device.power(false);
            device.reset();
        }
        if let Some(link) = self.link.as_mut() {
            link.calculator_reset();
            link.start(&mut self.controller);
        }
    }

    fn busy(&self) -> bool {
        self.host.attached() || self.peripheral.0.is_some() || self.link.is_some()
    }

    pub fn attach_bridge(
        &mut self,
        seeded: bool,
        schedule: &mut Schedule,
    ) -> Result<(), LinkError> {
        if self.busy() {
            return Err(LinkError::Busy);
        }
        let mut link = Box::new(Link::new(seeded));
        link.start(&mut self.controller);
        self.link = Some(link);
        self.controller.update_interrupt(schedule);
        schedule.set(Event::Usb, 1);
        Ok(())
    }

    pub fn detach_bridge(&mut self, schedule: &mut Schedule) -> bool {
        let Some(mut link) = self.link.take() else {
            return false;
        };
        link.stop(&mut self.controller);
        self.controller.update_interrupt(schedule);
        true
    }

    pub fn bridge_mut(&mut self) -> Option<&mut bridge::Bridge> {
        self.link.as_mut().map(|link| &mut link.bridge)
    }

    pub fn resume(&mut self, schedule: &mut Schedule) {
        if self.peripheral.0.is_some() {
            schedule.set(Event::Usb, 1);
        }
    }

    pub fn attach(
        &mut self,
        device: Box<dyn Peripheral>,
        schedule: &mut Schedule,
    ) -> Result<(), LinkError> {
        if self.busy() {
            return Err(LinkError::Busy);
        }
        self.controller.attach_peripheral(device.speed());
        self.peripheral = Slot(Some(device));
        self.deliver_events();
        self.controller.update_interrupt(schedule);
        schedule.set(Event::Usb, 1);
        Ok(())
    }

    pub fn detach(&mut self, schedule: &mut Schedule) -> Option<Box<dyn Peripheral>> {
        let mut device = self.peripheral.0.take()?;
        device.power(false);
        self.controller.detach_peripheral();
        self.controller.update_interrupt(schedule);
        Some(device)
    }

    pub fn peripheral_mut(&mut self) -> Option<&mut (dyn Peripheral + 'static)> {
        self.peripheral.0.as_deref_mut()
    }

    fn deliver_events(&mut self) {
        let events = self.controller.take_events();
        let Some(device) = self.peripheral.0.as_mut() else {
            return;
        };
        if let Some(on) = events.power {
            device.power(on);
        }
        if events.reset {
            device.reset();
        }
    }

    pub fn status(&self) -> u8 {
        self.controller.status()
    }

    pub fn read(&mut self, port: u16) -> u8 {
        self.controller.read(port)
    }

    pub fn write(&mut self, port: u16, value: u8, schedule: &mut Schedule, ram: &mut [u8]) {
        let request = self.controller.write(port, value, schedule);
        if self.peripheral.0.is_some() {
            self.deliver_events();
            return;
        }
        if let Some(link) = self.link.as_mut() {
            match request {
                Request::None => {}
                Request::StatusStage => link.status_stage(&mut self.controller),
                Request::Stall => link.stalled(),
                Request::Dma {
                    endpoint,
                    to_host: true,
                    length,
                } => {
                    let data = read_ram(ram, self.controller.dma_address(), length);
                    link.receive(endpoint, &data, &mut self.controller);
                    self.controller.finish_dma(length);
                }
                Request::Dma {
                    endpoint,
                    to_host: false,
                    length,
                } => {
                    let data = link.transmit(endpoint, length);
                    write_ram(ram, self.controller.dma_address(), &data);
                    self.controller.finish_dma(data.len());
                }
            }
            self.controller.update_interrupt(schedule);
            return;
        }
        if request == Request::None || !self.host.attached() {
            return;
        }
        match request {
            Request::None | Request::Stall => {}
            Request::StatusStage => self.host.status_stage(&mut self.controller),
            Request::Dma {
                endpoint,
                to_host: true,
                length,
            } => {
                let data = read_ram(ram, self.controller.dma_address(), length);
                self.host.receive(endpoint, &data, &mut self.controller);
                if self.host.attached() {
                    self.controller.finish_dma(length);
                }
            }
            Request::Dma {
                endpoint,
                to_host: false,
                length,
            } => {
                let data = self.host.transmit(endpoint, length, &mut self.controller);
                write_ram(ram, self.controller.dma_address(), &data);
                self.controller.finish_dma(data.len());
            }
        }
        self.controller.update_interrupt(schedule);
    }

    pub fn fired(&mut self, schedule: &mut Schedule, ram: &mut [u8]) {
        if let Some(link) = self.link.as_mut() {
            link.tick(&mut self.controller);
            self.controller.update_interrupt(schedule);
            schedule.repeat(Event::Usb, FRAME_TICKS);
            return;
        }
        if let Some(device) = self.peripheral.0.as_mut() {
            device.frame();
            frames::frame(
                &mut self.controller,
                ram,
                device.as_mut(),
                &mut self.scratch,
            );
            self.controller.update_interrupt(schedule);
            schedule.repeat(Event::Usb, FRAME_TICKS);
            return;
        }
        if !self.host.attached() {
            return;
        }
        self.controller.start_of_frame();
        self.host.tick(&mut self.controller);
        self.controller.update_interrupt(schedule);
        if self.host.attached() {
            schedule.repeat(Event::Usb, FRAME_TICKS);
        }
    }

    pub fn start_link(
        &mut self,
        commands: Vec<Command>,
        schedule: &mut Schedule,
    ) -> Result<(), LinkError> {
        if self.busy() {
            return Err(LinkError::Busy);
        }
        self.host.start(commands, &mut self.controller);
        self.controller.update_interrupt(schedule);
        schedule.set(Event::Usb, 1);
        Ok(())
    }

    pub fn cancel_link(&mut self, error: LinkError, schedule: &mut Schedule) {
        if self.host.attached() {
            self.host.fail(error, &mut self.controller);
            self.controller.update_interrupt(schedule);
        }
    }

    pub fn link_status(&self) -> LinkStatus {
        self.host.status()
    }

    pub fn take_listed(&mut self) -> Vec<VariableInfo> {
        self.host.take_listed()
    }

    pub fn take_received(&mut self) -> Option<Variable> {
        self.host.take_received()
    }
}

fn read_ram(ram: &[u8], address: u32, length: usize) -> Vec<u8> {
    (0..length as u32)
        .map(|offset| {
            let index = (address.wrapping_add(offset) & RAM_ADDRESS_MASK) as usize;
            ram.get(index).copied().unwrap_or(0)
        })
        .collect()
}

fn write_ram(ram: &mut [u8], address: u32, data: &[u8]) {
    for (offset, byte) in (0u32..).zip(data) {
        let index = (address.wrapping_add(offset) & RAM_ADDRESS_MASK) as usize;
        if let Some(target) = ram.get_mut(index) {
            *target = *byte;
        }
    }
}

impl Default for Usb {
    fn default() -> Usb {
        Usb::new()
    }
}

impl Persist for Usb {
    fn save(&self, writer: &mut Writer) {
        self.controller.save(writer);
        self.host.save(writer);
        writer.bool(self.link.is_some());
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.controller.load(reader)?;
        self.host.load(reader)?;
        if self.peripheral.0.is_none() {
            self.controller.detach_peripheral();
        }
        self.link = None;
        self.controller.set_defer_in(false);
        if reader.bool()? {
            let mut link = Box::new(Link::new(true));
            link.calculator_reset();
            link.start(&mut self.controller);
            self.link = Some(link);
        }
        Ok(())
    }
}
