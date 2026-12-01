mod control;
mod endpoint;

use std::{
    any::Any,
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use cebox_core::peripherals::{Outcome, Packet, Peripheral, Pid, Speed};
use nusb::{Device, DeviceInfo, Interface, MaybeFuture};

use crate::passthrough::endpoint::Channel;

pub(super) const SETUP_SIZE: usize = 8;
pub(super) const CONTROL_TIMEOUT: Duration = Duration::from_secs(1);
pub(super) const DIRECTION_IN: u8 = 0x80;
pub(super) const DESCRIPTOR_CONFIGURATION: u8 = 2;
const DESCRIPTOR_QUALIFIER: u8 = 6;
const DESCRIPTOR_OTHER_SPEED: u8 = 7;
const DESCRIPTOR_ENDPOINT: u8 = 5;
const CLASS_HUB: u8 = 9;
const FULL_SPEED_PACKET: u16 = 64;
const REOPEN_ATTEMPTS: u32 = 40;
const REOPEN_DELAY: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Control {
    Idle,
    In(Vec<u8>, usize),
    Out {
        setup: [u8; SETUP_SIZE],
        data: Vec<u8>,
    },
    Status(Option<u8>),
    Stalled,
}

pub(super) struct Inner {
    pub(super) device: Device,
    pub(super) speed: Speed,
    pub(super) device_descriptor: Vec<u8>,
    pub(super) configurations: Vec<Vec<u8>>,
    pub(super) address: u8,
    pub(super) control: Control,
    pub(super) interfaces: Vec<Interface>,
    pub(super) channels: HashMap<u8, Channel>,
    pub(super) gone: bool,
    location: String,
}

#[derive(Clone)]
pub struct Passthrough {
    inner: Arc<Mutex<Inner>>,
    name: String,
}

impl std::fmt::Debug for Passthrough {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(formatter, "Passthrough({})", self.name)
    }
}

fn location(info: &DeviceInfo) -> String {
    let ports: Vec<String> = info.port_chain().iter().map(u8::to_string).collect();
    format!("{}-{}", info.bus_id(), ports.join("."))
}

fn matches(info: &DeviceInfo, wanted: &str) -> bool {
    if let Some((vendor, product)) = wanted.split_once(':') {
        let parse = |text: &str| u16::from_str_radix(text.trim(), 16).ok();
        return parse(vendor) == Some(info.vendor_id())
            && parse(product) == Some(info.product_id());
    }
    location(info) == wanted
}

fn find(wanted: &str) -> Result<DeviceInfo, String> {
    let devices = nusb::list_devices()
        .wait()
        .map_err(|error| format!("could not list USB devices: {error}"))?;
    let mut found: Vec<DeviceInfo> = devices.filter(|info| matches(info, wanted)).collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(format!("no USB device matches {wanted}")),
        _ => Err(format!(
            "{wanted} matches more than one device, use bus-port"
        )),
    }
}

impl Inner {
    fn restart(&mut self) {
        self.release();
        self.address = 0;
        self.control = Control::Idle;
        if self.device.reset().wait().is_err() {
            return;
        }
        for _ in 0..REOPEN_ATTEMPTS {
            std::thread::sleep(REOPEN_DELAY);
            if let Ok(device) = find(&self.location)
                .and_then(|info| info.open().wait().map_err(|error| error.to_string()))
            {
                self.device = device;
                self.gone = false;
                return;
            }
        }
        self.gone = true;
    }
}

pub fn list() -> Result<Vec<String>, String> {
    let devices = nusb::list_devices()
        .wait()
        .map_err(|error| format!("could not list USB devices: {error}"))?;
    Ok(devices
        .filter(|info| info.class() != CLASS_HUB)
        .map(|info| {
            let ports: Vec<String> = info.port_chain().iter().map(u8::to_string).collect();
            format!(
                "{:04x}:{:04x}  {}-{}  {}",
                info.vendor_id(),
                info.product_id(),
                info.bus_id(),
                ports.join("."),
                info.product_string().unwrap_or("")
            )
        })
        .collect())
}

fn full_speed_view(device: &Device, high_speed: bool) -> (Vec<u8>, Vec<Vec<u8>>) {
    let mut descriptor = device.device_descriptor().as_bytes().to_vec();
    let mut configurations: Vec<Vec<u8>> = device
        .configurations()
        .map(|configuration| configuration.as_bytes().to_vec())
        .collect();
    if !high_speed {
        return (descriptor, configurations);
    }
    let qualifier = device
        .get_descriptor(DESCRIPTOR_QUALIFIER, 0, 0, CONTROL_TIMEOUT)
        .wait()
        .ok()
        .filter(|qualifier| qualifier.len() >= 10 && descriptor.len() >= 18);
    if let Some(qualifier) = qualifier {
        descriptor[2..8].copy_from_slice(&qualifier[2..8]);
        descriptor[17] = qualifier[8];
        let other: Vec<Vec<u8>> = (0..qualifier[8])
            .filter_map(|index| {
                device
                    .get_descriptor(DESCRIPTOR_OTHER_SPEED, index, 0, CONTROL_TIMEOUT)
                    .wait()
                    .ok()
            })
            .map(|mut configuration| {
                if configuration.len() > 1 {
                    configuration[1] = DESCRIPTOR_CONFIGURATION;
                }
                configuration
            })
            .collect();
        if !other.is_empty() {
            return (descriptor, other);
        }
    }
    descriptor[7] = descriptor[7].min(FULL_SPEED_PACKET as u8);
    for configuration in &mut configurations {
        let mut at = 0;
        while at + 1 < configuration.len() {
            let length = usize::from(configuration[at]);
            if length == 0 {
                break;
            }
            if configuration[at + 1] == DESCRIPTOR_ENDPOINT && at + 6 <= configuration.len() {
                let size = u16::from_le_bytes([configuration[at + 4], configuration[at + 5]]);
                let clamped = size.min(FULL_SPEED_PACKET).to_le_bytes();
                configuration[at + 4..at + 6].copy_from_slice(&clamped);
            }
            at += length;
        }
    }
    (descriptor, configurations)
}

impl Passthrough {
    pub fn open(wanted: &str) -> Result<Passthrough, String> {
        let info = find(wanted)?;
        if info.class() == CLASS_HUB {
            return Err("USB hubs cannot be passed through".to_string());
        }
        let device = info.open().wait().map_err(|error| {
            format!("could not open {wanted}: {error}. On Linux this needs a udev rule that gives you access to the device")
        })?;
        let high_speed = !matches!(device.speed(), Some(nusb::Speed::Low | nusb::Speed::Full));
        let speed = if device.speed() == Some(nusb::Speed::Low) {
            Speed::Low
        } else {
            Speed::Full
        };
        let (device_descriptor, configurations) = full_speed_view(&device, high_speed);
        Ok(Passthrough {
            name: info.product_string().unwrap_or(wanted).to_string(),
            inner: Arc::new(Mutex::new(Inner {
                device,
                speed,
                device_descriptor,
                configurations,
                address: 0,
                control: Control::Idle,
                interfaces: Vec::new(),
                channels: HashMap::new(),
                gone: false,
                location: location(&info),
            })),
        })
    }
}

impl Peripheral for Passthrough {
    fn speed(&self) -> Speed {
        self.inner.lock().map_or(Speed::Full, |inner| inner.speed)
    }

    fn power(&mut self, on: bool) {
        if !on {
            self.reset();
        }
    }

    fn reset(&mut self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.restart();
        }
    }

    fn transfer(&mut self, packet: &Packet, data: &mut [u8]) -> Outcome {
        let Ok(mut inner) = self.inner.lock() else {
            return Outcome::NoResponse;
        };
        if inner.gone || packet.address != inner.address {
            return Outcome::NoResponse;
        }
        if packet.endpoint == 0 {
            return inner.control(packet.pid, data);
        }
        let address = packet.endpoint
            | if packet.pid == Pid::In {
                DIRECTION_IN
            } else {
                0
            };
        let Some(channel) = inner.channels.get_mut(&address) else {
            return Outcome::Stall;
        };
        let outcome = match packet.pid {
            Pid::In => channel.receive(data),
            _ => channel.send(data),
        };
        if outcome == Outcome::NoResponse {
            inner.gone = true;
        }
        outcome
    }

    fn frame(&mut self) {}

    fn duplicate(&self) -> Box<dyn Peripheral> {
        Box::new(self.clone())
    }

    fn name(&self) -> &'static str {
        "USB passthrough"
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
