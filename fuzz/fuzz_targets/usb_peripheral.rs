#![no_main]

use std::sync::{Arc, Mutex};

use cebox_core::peripherals::{
    BLOCK_SIZE, BlockStorage, Ethernet, MassStorage, MemoryStorage, Packet, Peripheral, Pid,
};
use libfuzzer_sys::fuzz_target;

const DISK_BLOCKS: usize = 64;
const SETUP_SIZE: usize = 8;
const MAX_PACKET: usize = 64;
const PID_MASK: u8 = 0x03;
const ENDPOINT_SHIFT: u8 = 2;
const ENDPOINT_MASK: u8 = 0x07;
const ADDRESS_SHIFT: u8 = 5;
const PID_SETUP: u8 = 0;
const PID_OUT: u8 = 1;
const PID_IN: u8 = 2;
const MAX_STEPS: usize = 4096;

fn device(choice: u8) -> Box<dyn Peripheral> {
    if choice & 1 == 0 {
        let storage: Box<dyn BlockStorage> = Box::new(MemoryStorage {
            blocks: vec![0; DISK_BLOCKS * BLOCK_SIZE],
        });
        Box::new(MassStorage::new(Arc::new(Mutex::new(storage))))
    } else {
        let mut ethernet = Ethernet::new();
        ethernet.set_link(choice & 2 != 0);
        Box::new(ethernet)
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&choice, mut rest)) = data.split_first() else {
        return;
    };
    let mut device = device(choice);
    device.power(true);
    for _ in 0..MAX_STEPS {
        let Some((&operation, tail)) = rest.split_first() else {
            break;
        };
        rest = tail;
        let pid = match operation & PID_MASK {
            PID_SETUP => Pid::Setup,
            PID_OUT => Pid::Out,
            PID_IN => Pid::In,
            _ => {
                match operation >> ADDRESS_SHIFT {
                    0 => device.reset(),
                    1 => device.power(false),
                    2 => {
                        if let Some(ethernet) = device.as_any_mut().downcast_mut::<Ethernet>() {
                            ethernet.receive(rest.get(..MAX_PACKET).unwrap_or(rest).to_vec());
                            let _ = ethernet.take_sent();
                        }
                    }
                    3 => device = device.duplicate(),
                    _ => device.frame(),
                }
                continue;
            }
        };
        let packet = Packet {
            address: operation >> ADDRESS_SHIFT,
            endpoint: (operation >> ENDPOINT_SHIFT) & ENDPOINT_MASK,
            pid,
            periodic: false,
            max_packet: MAX_PACKET,
        };
        let length = match pid {
            Pid::Setup => SETUP_SIZE,
            _ => {
                let Some((&length, tail)) = rest.split_first() else {
                    break;
                };
                rest = tail;
                usize::from(length) % (MAX_PACKET + 1)
            }
        };
        let mut buffer = vec![0u8; length];
        if pid != Pid::In {
            let available = length.min(rest.len());
            buffer[..available].copy_from_slice(&rest[..available]);
            rest = &rest[available..];
        }
        let _ = device.transfer(&packet, &mut buffer);
    }
    let _ = device.name();
    let _ = device.speed();
});
