use std::collections::VecDeque;

use crate::{
    coprocessor::{
        FLASH_BYTES,
        disk::{DISK_SECTORS, SECTOR_BYTES, read_sector},
        image::{PAYLOAD_BYTES, parse_block},
    },
    state::{Persist, Reader, StateError, Writer},
};

pub const APPLICATION_START: u32 = 0x2000;
pub const STAY_WORD_OFFSET: usize = 0x7FFC;
pub const STAY_MAGIC: u32 = 0xF016_69EF;

const SYNC: u8 = 0xA5;
const SYNC_REPLY: u8 = 0x5A;
const COMMAND_BYTES: usize = 31;
const SETUP_BYTES: usize = 8;
const SETUP_IDENTIFY: [u8; 2] = [0xA1, 0xFE];
const SETUP_REPLY: u8 = 0xFF;
const COMMAND_MAGIC: &[u8] = b"USBC";
const STATUS_MAGIC: &[u8] = b"USBS";
const TO_HOST: u8 = 0x80;
const TEST_READY: u8 = 0x00;
const INQUIRY: u8 = 0x12;
const READ_CAPACITY: u8 = 0x25;
const READ_SECTORS: u8 = 0x28;
const WRITE_SECTORS: u8 = 0x2A;
const INQUIRY_REPLY: &[u8; 36] = b"\x00\x80\x02\x02\x20\x00\x00\x00TI      Python          1.11";
const IDENTIFY_BYTE: u8 = 0x14;
const IDENTITY: &[u8] = b"POB";
const MAX_QUEUED_FRAMES: usize = 8;
const MAX_BLOCKS: usize = FLASH_BYTES / PAYLOAD_BYTES;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Waiting,
    Command,
    Reading,
    Writing,
}

#[derive(Clone, Debug)]
pub struct Bootloader {
    phase: Phase,
    queue: VecDeque<Vec<u8>>,
    sent: usize,
    incoming: Vec<u8>,
    incoming_count: usize,
    opcode: u8,
    tag: [u8; 4],
    wanted: u32,
    moved: u32,
    failed: bool,
    sector: u32,
    sectors_left: u32,
    blocks_seen: [u8; MAX_BLOCKS / 8],
    blocks_expected: u32,
    pub finished: bool,
}

fn big_endian(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0, |value, byte| value << 8 | u32::from(*byte))
}

impl Bootloader {
    pub fn new() -> Bootloader {
        Bootloader {
            phase: Phase::Waiting,
            queue: VecDeque::new(),
            sent: 0,
            incoming: Vec::new(),
            incoming_count: 0,
            opcode: 0,
            tag: [0; 4],
            wanted: 0,
            moved: 0,
            failed: false,
            sector: 0,
            sectors_left: 0,
            blocks_seen: [0; MAX_BLOCKS / 8],
            blocks_expected: 0,
            finished: false,
        }
    }

    pub fn next_byte(&self) -> u8 {
        self.queue
            .front()
            .and_then(|frame| frame.get(self.sent))
            .copied()
            .unwrap_or(0)
    }

    pub fn transfer(&mut self, value: u8) {
        self.sent = self.sent.saturating_add(1);
        if self.queue.is_empty() && self.incoming.len() < SECTOR_BYTES {
            self.incoming.push(value);
        }
        self.incoming_count = self.incoming_count.saturating_add(1);
    }

    pub fn serial_reply(&self, value: u8) -> &'static [u8] {
        if value == IDENTIFY_BYTE {
            IDENTITY
        } else {
            &[]
        }
    }

    fn ready(&mut self) {
        self.queue.push_back(vec![0]);
        self.queue.push_back(vec![self.opcode.wrapping_add(1)]);
    }

    fn finish_command(&mut self) {
        self.phase = Phase::Waiting;
        self.ready();
        let mut status = STATUS_MAGIC.to_vec();
        status.extend_from_slice(&self.tag);
        status.extend_from_slice(&self.wanted.saturating_sub(self.moved).to_le_bytes());
        status.push(u8::from(self.failed));
        self.queue.push_back(status);
    }

    fn queue_sector(&mut self) {
        self.queue.push_back(read_sector(self.sector));
        self.sector = self.sector.wrapping_add(1);
        self.sectors_left -= 1;
        self.moved = self.moved.saturating_add(SECTOR_BYTES as u32);
    }

    pub fn end_frame(&mut self, flash: &mut [u8]) -> bool {
        self.sent = 0;
        let count = std::mem::take(&mut self.incoming_count);
        if self.queue.pop_front().is_some() {
            if self.queue.is_empty() && self.phase == Phase::Reading {
                if self.sectors_left != 0 {
                    self.queue_sector();
                } else {
                    self.finish_command();
                }
            }
            return false;
        }
        let frame = std::mem::take(&mut self.incoming);
        match self.phase {
            Phase::Waiting if count == 1 && frame[0] == SYNC => {
                self.queue.push_back(vec![0]);
                self.queue.push_back(vec![SYNC_REPLY]);
                self.phase = Phase::Command;
            }
            Phase::Waiting | Phase::Reading => {}
            Phase::Command => self.command(count, &frame),
            Phase::Writing => {
                let written = count == SECTOR_BYTES && self.accept(&frame, flash);
                if count == SECTOR_BYTES {
                    self.moved = self.moved.saturating_add(SECTOR_BYTES as u32);
                } else {
                    self.failed = true;
                }
                self.sectors_left -= 1;
                if self.sectors_left == 0 {
                    self.finish_command();
                }
                return written;
            }
        }
        false
    }

    fn command(&mut self, count: usize, frame: &[u8]) {
        self.phase = Phase::Waiting;
        if count == SETUP_BYTES && frame.starts_with(&SETUP_IDENTIFY) {
            for reply in [0, SETUP_REPLY, 0] {
                self.queue.push_back(vec![reply]);
            }
            return;
        }
        if count != COMMAND_BYTES || !frame.starts_with(COMMAND_MAGIC) {
            return;
        }
        self.tag.copy_from_slice(&frame[4..8]);
        self.wanted = u32::from_le_bytes([frame[8], frame[9], frame[10], frame[11]]);
        self.moved = 0;
        self.failed = false;
        self.opcode = frame[15];
        self.sector = big_endian(&frame[17..21]);
        self.sectors_left = big_endian(&frame[22..24]);
        let to_host = frame[12] & TO_HOST != 0;
        match (self.opcode, to_host) {
            (TEST_READY, _) if self.wanted == 0 => {}
            (INQUIRY, true) => {
                let length = (self.wanted as usize).min(INQUIRY_REPLY.len());
                self.reply(INQUIRY_REPLY[..length].to_vec());
            }
            (READ_CAPACITY, true) => {
                let mut capacity = (DISK_SECTORS - 1).to_be_bytes().to_vec();
                capacity.extend_from_slice(&(SECTOR_BYTES as u32).to_be_bytes());
                self.reply(capacity);
            }
            (READ_SECTORS, true) if self.sectors_left != 0 => {
                self.ready();
                self.queue_sector();
                self.phase = Phase::Reading;
                return;
            }
            (WRITE_SECTORS, false) if self.sectors_left != 0 => {
                self.ready();
                self.phase = Phase::Writing;
                return;
            }
            (READ_SECTORS, true) | (WRITE_SECTORS, false) => {}
            _ => self.failed = true,
        }
        self.finish_command();
    }

    fn reply(&mut self, data: Vec<u8>) {
        self.ready();
        self.moved = data.len() as u32;
        if !data.is_empty() {
            self.queue.push_back(data);
        }
    }

    fn accept(&mut self, sector: &[u8], flash: &mut [u8]) -> bool {
        let Some(block) = parse_block(sector) else {
            return false;
        };
        let start = block.address as usize;
        let inside = block.address >= APPLICATION_START
            && start.is_multiple_of(PAYLOAD_BYTES)
            && start <= FLASH_BYTES - PAYLOAD_BYTES;
        if inside {
            flash[start..start + PAYLOAD_BYTES].copy_from_slice(block.payload);
        }
        if (1..=MAX_BLOCKS as u32).contains(&block.count) && block.number < block.count {
            if self.blocks_expected == 0 {
                self.blocks_expected = block.count;
            }
            if self.blocks_expected == block.count {
                self.blocks_seen[block.number as usize / 8] |= 1 << (block.number % 8);
                let seen: u32 = self.blocks_seen.iter().map(|byte| byte.count_ones()).sum();
                self.finished = seen >= self.blocks_expected;
            }
        }
        inside
    }

    pub fn idle(&self) -> bool {
        self.phase == Phase::Waiting && self.queue.is_empty()
    }
}

impl Persist for Bootloader {
    fn save(&self, writer: &mut Writer) {
        writer.u8(self.phase as u8);
        writer.usize(self.queue.len());
        for frame in self.queue.iter().chain([&self.incoming]) {
            writer.usize(frame.len());
            writer.bytes(frame);
        }
        writer.usize(self.sent);
        writer.usize(self.incoming_count);
        writer.u8(self.opcode);
        writer.bytes(&self.tag);
        writer.u32s(&[
            self.wanted,
            self.moved,
            self.sector,
            self.sectors_left,
            self.blocks_expected,
        ]);
        writer.bool(self.failed);
        writer.bool(self.finished);
        writer.bytes(&self.blocks_seen);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        const WHAT: &str = "arm bootloader";
        self.phase = match reader.choice(4, WHAT)? {
            0 => Phase::Waiting,
            1 => Phase::Command,
            2 => Phase::Reading,
            _ => Phase::Writing,
        };
        let count = reader.usize(MAX_QUEUED_FRAMES, WHAT)?;
        let mut frames = Vec::new();
        for _ in 0..=count {
            let mut frame = vec![0; reader.usize(SECTOR_BYTES, WHAT)?];
            reader.bytes_into(&mut frame, WHAT)?;
            frames.push(frame);
        }
        self.incoming = frames.pop().unwrap_or_default();
        self.queue = frames.into();
        self.sent = reader.usize(usize::MAX, WHAT)?;
        self.incoming_count = reader.usize(usize::MAX, WHAT)?;
        self.opcode = reader.u8()?;
        reader.bytes_into(&mut self.tag, WHAT)?;
        self.wanted = reader.u32()?;
        self.moved = reader.u32()?;
        self.sector = reader.u32()?;
        self.sectors_left = reader.u32()?;
        self.blocks_expected = reader.u32()?;
        self.failed = reader.bool()?;
        self.finished = reader.bool()?;
        reader.bytes_into(&mut self.blocks_seen, WHAT)?;
        let received = self.incoming.len() == self.incoming_count.min(SECTOR_BYTES);
        let consistent = match self.phase {
            Phase::Writing => self.sectors_left != 0,
            Phase::Reading => !self.queue.is_empty(),
            _ => true,
        };
        if !consistent || (self.queue.is_empty() && !received) {
            return Err(StateError::Invalid(WHAT));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coprocessor::image;

    struct Host {
        bootloader: Bootloader,
        flash: Vec<u8>,
    }

    impl Host {
        fn new() -> Host {
            Host {
                bootloader: Bootloader::new(),
                flash: vec![0xFF; FLASH_BYTES],
            }
        }

        fn frame(&mut self, bytes: &[u8]) -> Vec<u8> {
            let reply = bytes
                .iter()
                .map(|byte| {
                    let reply = self.bootloader.next_byte();
                    self.bootloader.transfer(*byte);
                    reply
                })
                .collect();
            self.bootloader.end_frame(&mut self.flash);
            reply
        }

        fn wait(&mut self, wanted: u8) {
            assert_eq!(self.frame(&[0]), [0]);
            assert_eq!(self.frame(&[0]), [wanted]);
        }

        fn request(&mut self, opcode: u8, size: u32, to_host: bool, sector: u32) {
            self.frame(&[SYNC]);
            self.wait(SYNC_REPLY);
            let mut request = vec![0; COMMAND_BYTES];
            request[..4].copy_from_slice(COMMAND_MAGIC);
            request[4] = 7;
            request[8..12].copy_from_slice(&size.to_le_bytes());
            request[12] = if to_host { TO_HOST } else { 0 };
            request[15] = opcode;
            request[17..21].copy_from_slice(&sector.to_be_bytes());
            request[23] = 1;
            self.frame(&request);
        }

        fn status(&mut self, opcode: u8) -> u8 {
            self.wait(opcode + 1);
            let status = self.frame(&[0; 13]);
            assert_eq!(status[..5], *b"USBS\x07");
            status[12]
        }
    }

    #[test]
    fn inquiry_names_the_chip() {
        let mut host = Host::new();
        host.request(INQUIRY, 36, true, 0);
        host.wait(INQUIRY + 1);
        assert_eq!(host.frame(&[0; 36])[8..22], *b"TI      Python");
        assert_eq!(host.status(INQUIRY), 0);
        assert!(host.bootloader.idle());
    }

    #[test]
    fn written_blocks_reach_the_flash_and_finish_the_update() {
        let mut host = Host::new();
        for number in 0..2 {
            let sector = image::block(APPLICATION_START, number, 2, &[number as u8; 256]);
            host.request(WRITE_SECTORS, 512, false, 100);
            host.wait(WRITE_SECTORS + 1);
            host.frame(&sector);
            assert_eq!(host.status(WRITE_SECTORS), 0);
        }
        assert!(host.bootloader.finished);
        assert_eq!(host.flash[0x2000], 0);
        assert_eq!(host.flash[0x2100], 1);
        assert_eq!(host.flash[0x1FFF], 0xFF);
    }

    #[test]
    fn unknown_commands_fail_and_short_frames_are_ignored() {
        let mut host = Host::new();
        host.frame(&[1, 2, 3]);
        host.request(0x77, 0, true, 0);
        assert_eq!(host.status(0x77), 1);
        host.bootloader.end_frame(&mut host.flash);
        assert!(host.bootloader.idle());
    }
}
