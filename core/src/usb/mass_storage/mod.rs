use std::{any::Any, fmt::Debug, sync::Arc};

mod scsi;
mod storage;

pub use storage::{BlockStorage, MemoryStorage, SharedStorage};

use crate::usb::{
    peripheral::{Outcome, Packet, Peripheral, Pid, Speed},
    standard::{
        Answer, DESCRIPTOR_CONFIGURATION, DESCRIPTOR_DEVICE, DESCRIPTOR_STRING, Function, Pipe,
        SETUP_SIZE, string_descriptor,
    },
};

pub const BLOCK_SIZE: usize = 512;
const IN_ENDPOINT: u8 = 1;
const OUT_ENDPOINT: u8 = 2;
const STATUS_SIZE: usize = 13;
const STATUS_SIGNATURE: [u8; 4] = *b"USBS";
const STATUS_GOOD: u8 = 0;
const STATUS_FAILED: u8 = 1;
const NO_SENSE: Sense = (0, 0, 0);
const READ_ERROR: Sense = (0x03, 0x11, 0x00);
const WRITE_ERROR: Sense = (0x03, 0x0C, 0x00);
const GET_MAX_LUN: [u8; 2] = [0xA1, 0xFE];
const MASS_STORAGE_RESET: [u8; 2] = [0x21, 0xFF];
const STRING_MANUFACTURER: u8 = 1;
const STRING_PRODUCT: u8 = 2;
const DEVICE_DESCRIPTOR: [u8; 18] = [
    18, 1, 0x00, 0x02, 0, 0, 0, 64, 0x09, 0x12, 0x02, 0x00, 0x00, 0x01, 1, 2, 0, 1,
];
const CONFIGURATION_DESCRIPTOR: [u8; 32] = [
    9, 2, 32, 0, 1, 1, 0, 0x80, 50, 9, 4, 0, 0, 2, 0x08, 0x06, 0x50, 0, 7, 5, 0x81, 2, 64, 0, 0, 7,
    5, 0x02, 2, 64, 0, 0,
];

type Sense = (u8, u8, u8);

#[derive(Clone, Debug)]
enum Source {
    Bytes(Vec<u8>),
    Zeros(usize),
    Blocks { lba: u32, count: u32 },
}

#[derive(Clone, Debug)]
enum Phase {
    Command,
    DataIn {
        tag: [u8; 4],
        expected: usize,
        sent: usize,
        source: Source,
        status: u8,
    },
    DataOut {
        tag: [u8; 4],
        expected: usize,
        received: usize,
        lba: Option<u32>,
        status: u8,
    },
    Status([u8; STATUS_SIZE]),
}

#[derive(Clone, Debug)]
struct Disk {
    storage: SharedStorage,
    phase: Phase,
    sense: Sense,
    block: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct MassStorage {
    pipe: Pipe,
    disk: Disk,
}

fn status(tag: [u8; 4], residue: usize, result: u8) -> [u8; STATUS_SIZE] {
    let mut wrapper = [0; STATUS_SIZE];
    wrapper[..4].copy_from_slice(&STATUS_SIGNATURE);
    wrapper[4..8].copy_from_slice(&tag);
    wrapper[8..12].copy_from_slice(&(residue as u32).to_le_bytes());
    wrapper[12] = result;
    wrapper
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

impl Disk {
    fn blocks(&self) -> u32 {
        self.storage
            .lock()
            .map_or(0, |storage| storage.block_count())
    }

    fn writable(&self) -> bool {
        self.storage.lock().is_ok_and(|storage| storage.writable())
    }

    fn fail(&mut self, sense: Sense) -> u8 {
        self.sense = sense;
        STATUS_FAILED
    }

    fn range(&mut self, block: &[u8]) -> Option<(u32, u32)> {
        let lba = be32(&block[2..6]);
        let count = u32::from(u16::from_be_bytes([block[7], block[8]]));
        let end = u64::from(lba) + u64::from(count);
        (end <= u64::from(self.blocks())).then_some((lba, count))
    }

    fn fill(&mut self, source: &Source, start: usize, data: &mut [u8]) -> bool {
        match source {
            Source::Bytes(bytes) => {
                let available = bytes.len().saturating_sub(start).min(data.len());
                data[..available].copy_from_slice(&bytes[start..start + available]);
                data[available..].fill(0);
                true
            }
            Source::Zeros(_) => {
                data.fill(0);
                true
            }
            Source::Blocks { lba, count } => {
                let Ok(mut storage) = self.storage.lock() else {
                    return false;
                };
                let mut block = [0; BLOCK_SIZE];
                let total = *count as usize * BLOCK_SIZE;
                let mut ok = true;
                for (offset, byte) in data.iter_mut().enumerate() {
                    let position = start + offset;
                    if position >= total {
                        *byte = 0;
                        continue;
                    }
                    let within = position % BLOCK_SIZE;
                    if offset == 0 || within == 0 {
                        ok &= storage.read(lba + (position / BLOCK_SIZE) as u32, &mut block);
                    }
                    *byte = block[within];
                }
                ok
            }
        }
    }

    fn source_length(source: &Source) -> usize {
        match source {
            Source::Bytes(bytes) => bytes.len(),
            Source::Zeros(length) => *length,
            Source::Blocks { count, .. } => *count as usize * BLOCK_SIZE,
        }
    }

    fn bulk_in(&mut self, data: &mut [u8]) -> Outcome {
        match std::mem::replace(&mut self.phase, Phase::Command) {
            Phase::Status(wrapper) => {
                let count = STATUS_SIZE.min(data.len());
                data[..count].copy_from_slice(&wrapper[..count]);
                Outcome::Ack(count)
            }
            Phase::DataIn {
                tag,
                expected,
                sent,
                source,
                status: result,
            } => {
                let available = Disk::source_length(&source).min(expected);
                let count = available.saturating_sub(sent).min(data.len());
                let mut result = result;
                if !self.fill(&source, sent, &mut data[..count]) {
                    result = self.fail(READ_ERROR);
                }
                let sent = sent + count;
                self.phase = if sent >= available {
                    Phase::Status(status(tag, expected - sent, result))
                } else {
                    Phase::DataIn {
                        tag,
                        expected,
                        sent,
                        source,
                        status: result,
                    }
                };
                Outcome::Ack(count)
            }
            other => {
                self.phase = other;
                Outcome::Nak
            }
        }
    }

    fn bulk_out(&mut self, data: &[u8]) -> Outcome {
        match std::mem::replace(&mut self.phase, Phase::Command) {
            Phase::DataOut {
                tag,
                expected,
                received,
                lba,
                status: result,
            } => {
                let take = data.len().min(expected - received);
                let mut result = result;
                if let Some(base) = lba {
                    self.block.extend_from_slice(&data[..take]);
                    let first = (received / BLOCK_SIZE) as u32;
                    let whole = self.block.len() / BLOCK_SIZE;
                    if let Ok(mut storage) = self.storage.lock() {
                        for index in 0..whole {
                            let chunk = &self.block[index * BLOCK_SIZE..(index + 1) * BLOCK_SIZE];
                            let block: [u8; BLOCK_SIZE] =
                                chunk.try_into().unwrap_or([0; BLOCK_SIZE]);
                            if !storage.write(base + first + index as u32, &block) {
                                result = STATUS_FAILED;
                            }
                        }
                    } else {
                        result = STATUS_FAILED;
                    }
                    self.block.drain(..whole * BLOCK_SIZE);
                    if result == STATUS_FAILED {
                        self.sense = WRITE_ERROR;
                    }
                }
                let received = received + take;
                self.phase = if received >= expected {
                    Phase::Status(status(tag, 0, result))
                } else {
                    Phase::DataOut {
                        tag,
                        expected,
                        received,
                        lba,
                        status: result,
                    }
                };
                Outcome::Ack(data.len())
            }
            _ => {
                if !self.command(data) {
                    return Outcome::Stall;
                }
                Outcome::Ack(data.len())
            }
        }
    }
}

impl Function for Disk {
    fn descriptor(&self, kind: u8, index: u8) -> Option<Vec<u8>> {
        match (kind, index) {
            (DESCRIPTOR_DEVICE, _) => Some(DEVICE_DESCRIPTOR.to_vec()),
            (DESCRIPTOR_CONFIGURATION, 0) => Some(CONFIGURATION_DESCRIPTOR.to_vec()),
            (DESCRIPTOR_STRING, STRING_MANUFACTURER) => Some(string_descriptor("CEbox")),
            (DESCRIPTOR_STRING, STRING_PRODUCT) => Some(string_descriptor("CEbox Disk")),
            _ => None,
        }
    }

    fn configured(&mut self, _configuration: u8) {
        self.phase = Phase::Command;
    }

    fn class(&mut self, setup: &[u8; SETUP_SIZE]) -> Answer {
        if setup[..2] == GET_MAX_LUN {
            Answer::Data(vec![0])
        } else if setup[..2] == MASS_STORAGE_RESET {
            self.phase = Phase::Command;
            self.block.clear();
            Answer::Done
        } else {
            Answer::Stall
        }
    }
}

impl MassStorage {
    pub fn new(storage: SharedStorage) -> MassStorage {
        MassStorage {
            pipe: Pipe::new(),
            disk: Disk {
                storage,
                phase: Phase::Command,
                sense: NO_SENSE,
                block: Vec::new(),
            },
        }
    }

    pub fn storage(&self) -> SharedStorage {
        Arc::clone(&self.disk.storage)
    }
}

impl Peripheral for MassStorage {
    fn speed(&self) -> Speed {
        Speed::Full
    }

    fn power(&mut self, on: bool) {
        if !on {
            self.reset();
            if let Ok(mut storage) = self.disk.storage.lock() {
                storage.flush();
            }
        }
    }

    fn reset(&mut self) {
        self.pipe = Pipe::new();
        self.disk.phase = Phase::Command;
        self.disk.sense = NO_SENSE;
        self.disk.block.clear();
    }

    fn transfer(&mut self, packet: &Packet, data: &mut [u8]) -> Outcome {
        if !self.pipe.addressed(packet.address) {
            return Outcome::NoResponse;
        }
        if packet.endpoint == 0 {
            return self.pipe.control(packet.pid, data, &mut self.disk);
        }
        if self.pipe.halted(packet.endpoint) {
            return Outcome::Stall;
        }
        match (packet.endpoint, packet.pid) {
            (IN_ENDPOINT, Pid::In) => self.disk.bulk_in(data),
            (OUT_ENDPOINT, Pid::Out) => match self.disk.bulk_out(data) {
                Outcome::Stall => {
                    self.pipe.halted[usize::from(IN_ENDPOINT)] = true;
                    Outcome::Ack(data.len())
                }
                other => other,
            },
            _ => Outcome::Stall,
        }
    }

    fn frame(&mut self) {}

    fn duplicate(&self) -> Box<dyn Peripheral> {
        Box::new(self.clone())
    }

    fn name(&self) -> &'static str {
        "USB mass storage"
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::{scsi::*, *};
    use crate::usb::standard::testing::{control_in, control_out, packet};

    const BLOCKS: usize = 64;

    fn disk() -> MassStorage {
        let storage: Box<dyn BlockStorage> = Box::new(MemoryStorage {
            blocks: (0..BLOCKS * BLOCK_SIZE)
                .map(|index| (index / BLOCK_SIZE) as u8)
                .collect(),
        });
        let mut device = MassStorage::new(Arc::new(Mutex::new(storage)));
        control_out(&mut device, 0, [0, 5, 1, 0, 0, 0, 0, 0]);
        control_out(&mut device, 1, [0, 9, 1, 0, 0, 0, 0, 0]);
        device
    }

    fn wrapper(tag: u8, expected: u32, data_in: bool, block: &[u8]) -> Vec<u8> {
        let mut command = vec![0; COMMAND_SIZE];
        command[..4].copy_from_slice(&COMMAND_SIGNATURE);
        command[4] = tag;
        command[8..12].copy_from_slice(&expected.to_le_bytes());
        command[12] = if data_in { FLAG_DATA_IN } else { 0 };
        command[14] = block.len() as u8;
        command[15..15 + block.len()].copy_from_slice(block);
        command
    }

    fn run(
        device: &mut MassStorage,
        command: &[u8],
        data: &mut [u8],
    ) -> (usize, [u8; STATUS_SIZE]) {
        let mut bytes = command.to_vec();
        assert_eq!(
            device.transfer(&packet(1, OUT_ENDPOINT, Pid::Out), &mut bytes),
            Outcome::Ack(COMMAND_SIZE)
        );
        let mut moved = 0;
        if !data.is_empty() {
            let pid = if command[12] & FLAG_DATA_IN != 0 {
                Pid::In
            } else {
                Pid::Out
            };
            let endpoint = if pid == Pid::In {
                IN_ENDPOINT
            } else {
                OUT_ENDPOINT
            };
            let Outcome::Ack(count) = device.transfer(&packet(1, endpoint, pid), data) else {
                panic!("data phase failed");
            };
            moved = count;
        }
        let mut wrapper = [0; STATUS_SIZE];
        assert_eq!(
            device.transfer(&packet(1, IN_ENDPOINT, Pid::In), &mut wrapper),
            Outcome::Ack(STATUS_SIZE)
        );
        (moved, wrapper)
    }

    #[test]
    fn msddrvce_startup_commands_answer() {
        let mut device = disk();
        assert_eq!(
            control_in(&mut device, 1, [0xA1, 0xFE, 0, 0, 0, 0, 1, 0], 1),
            [0]
        );
        let mut inquiry = [0; 5];
        let (count, status) = run(
            &mut device,
            &wrapper(1, 5, true, &[INQUIRY, 0, 0, 0, 5, 0]),
            &mut inquiry,
        );
        assert_eq!((count, status[12]), (5, STATUS_GOOD));
        let (_, ready) = run(
            &mut device,
            &wrapper(2, 0, false, &[TEST_UNIT_READY; 6]),
            &mut [],
        );
        assert_eq!(ready[12], STATUS_GOOD);
        let mut capacity = [0; 8];
        run(
            &mut device,
            &wrapper(3, 8, true, &[READ_CAPACITY, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            &mut capacity,
        );
        assert_eq!(be32(&capacity), BLOCKS as u32 - 1);
        assert_eq!(be32(&capacity[4..]), BLOCK_SIZE as u32);
    }

    #[test]
    fn blocks_read_back_what_was_written() {
        let mut device = disk();
        let mut payload: Vec<u8> = (0..2 * BLOCK_SIZE).map(|index| (index * 7) as u8).collect();
        let write = [WRITE, 0, 0, 0, 0, 5, 0, 0, 2, 0];
        let (_, status) = run(&mut device, &wrapper(4, 1024, false, &write), &mut payload);
        assert_eq!(status[12], STATUS_GOOD);
        let mut back = vec![0; 2 * BLOCK_SIZE];
        let read = [READ, 0, 0, 0, 0, 5, 0, 0, 2, 0];
        let (count, status) = run(&mut device, &wrapper(5, 1024, true, &read), &mut back);
        assert_eq!((count, status[12]), (1024, STATUS_GOOD));
        assert_eq!(back, payload);
        assert_eq!(&status[4..8], &[5, 0, 0, 0]);
    }

    #[test]
    fn out_of_range_reads_pad_the_data_and_report_sense() {
        let mut device = disk();
        let mut back = vec![0xAA; BLOCK_SIZE];
        let read = [READ, 0, 0, 0, 0, 200, 0, 0, 1, 0];
        let (count, status) = run(&mut device, &wrapper(6, 512, true, &read), &mut back);
        assert_eq!((count, status[12]), (512, STATUS_FAILED));
        assert!(back.iter().all(|byte| *byte == 0));
        let mut sense = [0; SENSE_SIZE];
        run(
            &mut device,
            &wrapper(7, 18, true, &[REQUEST_SENSE, 0, 0, 0, 18, 0]),
            &mut sense,
        );
        assert_eq!((sense[2], sense[12]), (OUT_OF_RANGE.0, OUT_OF_RANGE.1));
    }

    #[test]
    fn a_failed_read_of_any_length_streams_zeros_without_buffering_them() {
        let mut device = disk();
        let read = [READ, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0xFF, 0xFF, 0];
        let mut command = wrapper(10, u32::MAX, true, &read);
        device.transfer(&packet(1, OUT_ENDPOINT, Pid::Out), &mut command);
        let mut data = [0xAA; 64];
        assert_eq!(
            device.transfer(&packet(1, IN_ENDPOINT, Pid::In), &mut data),
            Outcome::Ack(64)
        );
        assert_eq!(data, [0; 64]);
    }

    #[test]
    fn a_bad_command_wrapper_stalls_in_until_cleared() {
        let mut device = disk();
        let mut junk = vec![0xEE; COMMAND_SIZE];
        device.transfer(&packet(1, OUT_ENDPOINT, Pid::Out), &mut junk);
        assert_eq!(
            device.transfer(&packet(1, IN_ENDPOINT, Pid::In), &mut [0; 13]),
            Outcome::Stall
        );
        control_out(&mut device, 1, [0x02, 0x01, 0, 0, 0x81, 0, 0, 0]);
        let (_, status) = run(
            &mut device,
            &wrapper(8, 0, false, &[TEST_UNIT_READY; 6]),
            &mut [],
        );
        assert_eq!(status[12], STATUS_GOOD);
    }

    #[test]
    fn hostile_traffic_never_panics() {
        let mut device = disk();
        for opcode in 0..=255u8 {
            for expected in [0u32, 1, 13, 512, 0x10000, u32::MAX] {
                let mut command = wrapper(
                    9,
                    expected,
                    opcode & 1 == 0,
                    &[opcode, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF],
                );
                device.transfer(&packet(1, OUT_ENDPOINT, Pid::Out), &mut command);
                for _ in 0..3 {
                    let _ = device.transfer(&packet(1, IN_ENDPOINT, Pid::In), &mut [0; 600]);
                    let _ = device.transfer(&packet(1, OUT_ENDPOINT, Pid::Out), &mut [0; 600]);
                }
                device.pipe.halted = [false; crate::usb::standard::ENDPOINTS];
            }
        }
    }
}
