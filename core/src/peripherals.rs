use crate::{calc::Calc, usb::LinkError};

pub use crate::usb::{
    bridge::{Bridge, STATION_MAC, control_reply},
    ethernet::{ADAPTER_MAC, Ethernet},
    mass_storage::{BLOCK_SIZE, BlockStorage, MassStorage, MemoryStorage, SharedStorage},
    peripheral::{Outcome, Packet, Peripheral, Pid, Speed},
    wire::{SharedWire, WIRE_LIMIT, Wire},
};

impl Calc {
    pub fn attach_usb(&mut self, device: Box<dyn Peripheral>) -> Result<(), LinkError> {
        self.usb.attach(device, &mut self.schedule)
    }

    pub fn detach_usb(&mut self) -> Option<Box<dyn Peripheral>> {
        self.usb.detach(&mut self.schedule)
    }

    pub fn usb_peripheral(&mut self) -> Option<&mut (dyn Peripheral + 'static)> {
        self.usb.peripheral_mut()
    }

    pub fn attach_wifi_bridge(&mut self) -> Result<(), LinkError> {
        self.usb.attach_bridge(true, &mut self.schedule)
    }

    pub fn detach_wifi_bridge(&mut self) -> bool {
        self.usb.detach_bridge(&mut self.schedule)
    }

    pub fn wifi_bridge(&mut self) -> Option<&mut Bridge> {
        self.usb.bridge_mut()
    }

    pub fn network_wire(&mut self) -> Option<SharedWire> {
        if let Some(adapter) = self.ethernet() {
            return Some(adapter.wire());
        }
        self.wifi_bridge()
            .map(|bridge| SharedWire::clone(&bridge.wire))
    }

    pub fn ethernet(&mut self) -> Option<&mut Ethernet> {
        self.usb_peripheral()?
            .as_any_mut()
            .downcast_mut::<Ethernet>()
    }
}
