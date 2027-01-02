use crate::{
    coprocessor::{
        Coprocessor, FLASH_BYTES, FaultKind, RAM_BYTES, RAM_START, peripherals::block_of,
    },
    state::{Persist, Reader, StateError, Writer},
};

const CHANNELS: usize = 12;
const DESCRIPTOR_BYTES: u32 = 16;
const BEAT_CYCLES: u64 = 10;
const NEVER: u64 = u64::MAX;
const SOFTWARE_RESET: u32 = 1 << 0;
const ENABLE: u32 = 1 << 1;
const STORED_WORDS: usize = 4;
const CONTROL: u32 = 0x00;
const SOFTWARE_TRIGGER: u32 = 0x10;
const PRIORITY: u32 = 0x14;
const PENDING_INTERRUPT: u32 = 0x20;
const INTERRUPT_STATUS: u32 = 0x24;
const BUSY_CHANNELS: u32 = 0x28;
const PENDING_CHANNELS: u32 = 0x2C;
const ACTIVE: u32 = 0x30;
const BASE: u32 = 0x34;
const WRITE_BACK: u32 = 0x38;
const CHANNEL_NUMBER: u32 = 0x3C;
const CHANNEL_CONTROL_A: u32 = 0x40;
const CHANNEL_CONTROL_B: u32 = 0x44;
const CHANNEL_INTERRUPTS: u32 = 0x4C;
const COMMAND: u32 = 3 << 24;
const COMMAND_SUSPEND: u32 = 1 << 24;
const COMMAND_RESUME: u32 = 2 << 24;
const ACTION_BEAT: u32 = 2;
const ACTION_TRANSACTION: u32 = 3;
const FLAG_ERROR: u8 = 1 << 0;
const FLAG_COMPLETE: u8 = 1 << 1;
const FLAG_SUSPENDED: u8 = 1 << 2;
const ALL_FLAGS: u8 = FLAG_ERROR | FLAG_COMPLETE | FLAG_SUSPENDED;
const STATUS_PENDING: u32 = 1 << 0;
const STATUS_BUSY: u32 = 1 << 1;
const STATUS_FETCH_ERROR: u32 = 1 << 2;
const BLOCK_VALID: u16 = 1 << 0;
const BLOCK_INTERRUPT: u16 = 1 << 3;
const BLOCK_SUSPEND: u16 = 1 << 4;
const SOURCE_INCREMENTS: u16 = 1 << 10;
const DESTINATION_INCREMENTS: u16 = 1 << 11;
const STEP_ON_SOURCE: u16 = 1 << 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Descriptor {
    control: u16,
    left: u16,
    source: u32,
    destination: u32,
    next: u32,
}

impl Descriptor {
    fn beat_bytes(&self) -> u32 {
        1 << (self.control >> 8 & 3).min(2)
    }

    fn address(&self, end: u32, increments: u16, steps_on_source: bool) -> u32 {
        if self.control & increments == 0 {
            return end;
        }
        let stepped = (self.control & STEP_ON_SOURCE != 0) == steps_on_source;
        let step = if stepped { self.control >> 13 } else { 0 };
        end.wrapping_sub(u32::from(self.left) * (self.beat_bytes() << step))
    }

    fn words(&self) -> [u32; 4] {
        [
            u32::from(self.control) | u32::from(self.left) << 16,
            self.source,
            self.destination,
            self.next,
        ]
    }

    fn from_words(words: [u32; 4]) -> Descriptor {
        Descriptor {
            control: words[0] as u16,
            left: (words[0] >> 16) as u16,
            source: words[1],
            destination: words[2],
            next: words[3],
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    enabled: bool,
    control: u32,
    interrupts: u8,
    flags: u8,
    fetch_error: bool,
    suspended: bool,
    triggered: bool,
    running: bool,
    loaded: bool,
    descriptor: Descriptor,
}

impl Channel {
    fn requested(&self, requests: u64) -> bool {
        let source = self.control >> 8 & 0x3F;
        self.triggered || source != 0 && requests >> source & 1 != 0
    }

    fn runnable(&self, requests: u64) -> bool {
        self.enabled && !self.suspended && (self.running || self.requested(requests))
    }

    fn suspend(&mut self) {
        self.suspended = true;
        self.flags |= FLAG_SUSPENDED;
    }

    fn stop(&mut self, flag: u8) {
        self.enabled = false;
        self.running = false;
        self.triggered = false;
        self.flags |= flag;
    }

    fn start_beat(&mut self) {
        if !self.running {
            self.triggered = false;
        }
        self.running = self.control >> 22 & 3 != ACTION_BEAT;
    }

    fn finish_block(&mut self) {
        let control = self.descriptor.control;
        if control & BLOCK_INTERRUPT != 0 {
            self.flags |= FLAG_COMPLETE;
        }
        if self.control >> 22 & 3 != ACTION_TRANSACTION {
            self.running = false;
        }
        if self.descriptor.next == 0 {
            self.stop(FLAG_COMPLETE);
        } else if control & BLOCK_SUSPEND != 0 {
            self.suspend();
        }
    }
}

#[derive(Clone, Debug)]
pub struct DmaController {
    stored: [u32; STORED_WORDS],
    priority: u32,
    base: u32,
    write_back: u32,
    selected: u8,
    channels: [Channel; CHANNELS],
    due_at: u64,
}

impl DmaController {
    pub fn new() -> DmaController {
        DmaController {
            stored: [0; STORED_WORDS],
            priority: 0,
            base: 0,
            write_back: 0,
            selected: 0,
            channels: [Channel::default(); CHANNELS],
            due_at: NEVER,
        }
    }

    pub fn next_event(&self) -> u64 {
        self.due_at
    }

    pub fn interrupt(&self) -> bool {
        self.channels
            .iter()
            .any(|channel| channel.flags & channel.interrupts != 0)
    }

    fn next_channel(&self, requests: u64) -> Option<usize> {
        if self.stored[0] & ENABLE == 0 {
            return None;
        }
        self.channels
            .iter()
            .enumerate()
            .filter(|(_, channel)| {
                channel.runnable(requests) && self.stored[0] >> (8 + channel.level()) & 1 != 0
            })
            .max_by_key(|(index, channel)| (channel.level(), std::cmp::Reverse(*index)))
            .map(|(index, _)| index)
    }

    pub fn arrange(&mut self, requests: u64, now: u64) {
        if self.next_channel(requests).is_none() {
            self.due_at = NEVER;
        } else if self.due_at == NEVER {
            self.due_at = now + BEAT_CYCLES;
        }
    }

    fn mask(&self, test: impl Fn(&Channel) -> bool) -> u32 {
        self.channels
            .iter()
            .enumerate()
            .fold(0, |mask, (index, channel)| {
                mask | u32::from(test(channel)) << index
            })
    }

    fn channel(&self) -> Option<&Channel> {
        self.channels.get(usize::from(self.selected))
    }

    fn channel_word(&self, offset: u32, requests: u64) -> u32 {
        let Some(channel) = self.channel() else {
            return 0;
        };
        match offset {
            CHANNEL_CONTROL_A => u32::from(channel.enabled) << 1,
            CHANNEL_CONTROL_B => channel.control,
            CHANNEL_INTERRUPTS => {
                let mut status = 0;
                if channel.enabled && !channel.running && channel.requested(requests) {
                    status |= STATUS_PENDING;
                }
                if channel.running {
                    status |= STATUS_BUSY;
                }
                if channel.fetch_error {
                    status |= STATUS_FETCH_ERROR;
                }
                u32::from(channel.interrupts)
                    | u32::from(channel.interrupts) << 8
                    | u32::from(channel.flags) << 16
                    | status << 24
            }
            _ => 0,
        }
    }

    fn pending_interrupt(&self) -> u32 {
        self.channels
            .iter()
            .position(|channel| channel.flags & channel.interrupts != 0)
            .map_or(0, |index| {
                index as u32 | u32::from(self.channels[index].flags) << 8
            })
    }

    pub fn read(&self, offset: u32, requests: u64) -> u32 {
        match offset {
            CONTROL..SOFTWARE_TRIGGER => self.stored[offset as usize / 4],
            SOFTWARE_TRIGGER => self.mask(|channel| channel.triggered),
            PRIORITY => self.priority,
            PENDING_INTERRUPT => self.pending_interrupt(),
            INTERRUPT_STATUS => self.mask(|channel| channel.flags & channel.interrupts != 0),
            BUSY_CHANNELS => self.mask(|channel| channel.running),
            PENDING_CHANNELS => self.mask(|channel| channel.runnable(requests) && !channel.running),
            ACTIVE => 0,
            BASE => self.base,
            WRITE_BACK => self.write_back,
            CHANNEL_NUMBER => u32::from(self.selected) << 24,
            _ => self.channel_word(offset, requests),
        }
    }

    pub fn write(&mut self, offset: u32, value: u32, mask: u32) {
        let merge = |old: u32| old & !mask | value & mask;
        let set = value & mask;
        match offset {
            CONTROL if set & SOFTWARE_RESET != 0 => *self = DmaController::new(),
            CONTROL..SOFTWARE_TRIGGER => {
                let word = &mut self.stored[offset as usize / 4];
                *word = merge(*word);
            }
            SOFTWARE_TRIGGER => {
                for (index, channel) in self.channels.iter_mut().enumerate() {
                    channel.triggered |= channel.enabled && set >> index & 1 != 0;
                }
            }
            PRIORITY => self.priority = merge(self.priority),
            BASE => self.base = merge(self.base) & !7,
            WRITE_BACK => self.write_back = merge(self.write_back) & !7,
            CHANNEL_NUMBER if mask >> 24 != 0 => self.selected = (value >> 24) as u8 & 0xF,
            _ => {
                if let Some(channel) = self.channels.get_mut(usize::from(self.selected)) {
                    channel.write(offset, value, mask);
                }
            }
        }
    }
}

impl Channel {
    fn level(&self) -> u32 {
        self.control >> 5 & 3
    }

    fn write(&mut self, offset: u32, value: u32, mask: u32) {
        let set = value & mask;
        match offset {
            CHANNEL_CONTROL_A if set & SOFTWARE_RESET != 0 => {
                if !self.enabled {
                    *self = Channel::default();
                }
            }
            CHANNEL_CONTROL_A if mask & ENABLE != 0 => {
                let enable = set & ENABLE != 0;
                if enable && !self.enabled {
                    self.loaded = false;
                    self.suspended = false;
                    self.fetch_error = false;
                }
                if !enable {
                    self.stop(0);
                }
                self.enabled = enable;
            }
            CHANNEL_CONTROL_B => {
                let stored = self.control & !mask | set;
                self.control = stored & !COMMAND;
                match stored & COMMAND {
                    COMMAND_SUSPEND if self.enabled => self.suspend(),
                    COMMAND_RESUME => self.suspended = false,
                    _ => {}
                }
            }
            CHANNEL_INTERRUPTS => {
                self.interrupts &= !(set as u8);
                self.interrupts |= (set >> 8) as u8 & ALL_FLAGS;
                self.flags &= !((set >> 16) as u8);
            }
            _ => {}
        }
    }
}

impl Coprocessor {
    pub(super) fn run_dma(&mut self) {
        if self.cycles < self.peripherals.dma.due_at {
            return;
        }
        self.peripherals.dma.due_at = NEVER;
        let requests = self.peripherals.dma_requests();
        let Some(index) = self.peripherals.dma.next_channel(requests) else {
            return;
        };
        let mut channel = self.peripherals.dma.channels[index];
        channel.start_beat();
        let place = index as u32 * DESCRIPTOR_BYTES;
        if !channel.loaded {
            let first = self.peripherals.dma.base.wrapping_add(place);
            self.load_descriptor(&mut channel, first);
        }
        if channel.loaded {
            self.move_beat(&mut channel, place);
        }
        self.peripherals.dma.channels[index] = channel;
    }

    fn load_descriptor(&mut self, channel: &mut Channel, address: u32) {
        let mut words = [0; 4];
        for (index, word) in words.iter_mut().enumerate() {
            *word = self
                .dma_load(address.wrapping_add(index as u32 * 4), 4)
                .unwrap_or(0);
        }
        channel.descriptor = Descriptor::from_words(words);
        channel.loaded = channel.descriptor.control & BLOCK_VALID != 0;
        if !channel.loaded {
            channel.fetch_error = true;
            channel.running = false;
            channel.suspend();
        }
    }

    fn move_beat(&mut self, channel: &mut Channel, place: u32) {
        let block = channel.descriptor;
        let size = block.beat_bytes();
        let source = block.address(block.source, SOURCE_INCREMENTS, true);
        let destination = block.address(block.destination, DESTINATION_INCREMENTS, false);
        let moved = self
            .dma_load(source, size)
            .and_then(|value| self.dma_store(destination, size, value));
        if moved.is_err() {
            channel.stop(FLAG_ERROR);
            return;
        }
        channel.descriptor.left = block.left.saturating_sub(1);
        if channel.descriptor.left != 0 {
            return;
        }
        let back = self.peripherals.dma.write_back.wrapping_add(place);
        for (index, word) in channel.descriptor.words().into_iter().enumerate() {
            let _ = self.dma_store(back.wrapping_add(index as u32 * 4), 4, word);
        }
        channel.finish_block();
        if channel.enabled {
            self.load_descriptor(channel, channel.descriptor.next);
        }
    }

    fn dma_load(&mut self, address: u32, size: u32) -> Result<u32, FaultKind> {
        let memory = (address as usize) < FLASH_BYTES
            || (address.wrapping_sub(RAM_START) as usize) < RAM_BYTES;
        if !memory && block_of(address).is_none() {
            return Err(FaultKind::Bus(address));
        }
        let cycles = self.cycles;
        let value = self.read(address, size);
        self.cycles = cycles;
        value
    }

    fn dma_store(&mut self, address: u32, size: u32, value: u32) -> Result<(), FaultKind> {
        let memory = (address.wrapping_sub(RAM_START) as usize) < RAM_BYTES;
        if !memory && block_of(address).is_none() {
            return Err(FaultKind::Bus(address));
        }
        let cycles = self.cycles;
        let result = self.write(address, size, value);
        self.cycles = cycles;
        result
    }
}

impl Persist for DmaController {
    fn save(&self, writer: &mut Writer) {
        writer.u32s(&self.stored);
        writer.u32s(&[self.priority, self.base, self.write_back]);
        writer.u8(self.selected);
        writer.u64(self.due_at);
        for channel in &self.channels {
            writer.u32(channel.control);
            writer.u32s(&channel.descriptor.words());
            writer.u8(channel.interrupts);
            writer.u8(channel.flags);
            for value in [
                channel.enabled,
                channel.fetch_error,
                channel.suspended,
                channel.triggered,
                channel.running,
                channel.loaded,
            ] {
                writer.bool(value);
            }
        }
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.u32s(&mut self.stored)?;
        self.priority = reader.u32()?;
        self.base = reader.u32()?;
        self.write_back = reader.u32()?;
        self.selected = reader.choice(16, "arm dma channel")?;
        self.due_at = reader.u64()?;
        for channel in &mut self.channels {
            let mut words = [0; 4];
            channel.control = reader.u32()?;
            reader.u32s(&mut words)?;
            channel.descriptor = Descriptor::from_words(words);
            channel.interrupts = reader.u8()? & ALL_FLAGS;
            channel.flags = reader.u8()? & ALL_FLAGS;
            for value in [
                &mut channel.enabled,
                &mut channel.fetch_error,
                &mut channel.suspended,
                &mut channel.triggered,
                &mut channel.running,
                &mut channel.loaded,
            ] {
                *value = reader.bool()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DMA: u32 = 0x4100_4800;
    const SERIAL: u32 = 0x4200_0800;
    const TABLE: u32 = RAM_START + 0x100;
    const BACK: u32 = RAM_START + 0x200;
    const SECOND: u32 = RAM_START + 0x300;
    const SOURCE: u32 = RAM_START + 0x400;
    const TARGET: u32 = RAM_START + 0x500;
    const BOTH_INCREMENT: u32 = (SOURCE_INCREMENTS | DESTINATION_INCREMENTS) as u32;

    fn idle_chip() -> Coprocessor {
        let mut image = vec![0xFF; 0x200];
        image[..4].copy_from_slice(&(RAM_START + RAM_BYTES as u32).to_le_bytes());
        image[4..8].copy_from_slice(&0x2101u32.to_le_bytes());
        image[0x100..0x102].copy_from_slice(&0xE7FEu16.to_le_bytes());
        let mut chip = Coprocessor::new();
        chip.install(&image).unwrap();
        for index in 0..64 {
            chip.poke(SOURCE + index, index as u8 + 1);
        }
        set(&mut chip, DMA + BASE, 4, TABLE);
        set(&mut chip, DMA + WRITE_BACK, 4, BACK);
        set(&mut chip, DMA, 2, ENABLE | 0xF00);
        chip
    }

    fn set(chip: &mut Coprocessor, address: u32, size: u32, value: u32) {
        chip.poke_device(address, size, value).unwrap();
    }

    fn describe(chip: &mut Coprocessor, address: u32, words: [u32; 4]) {
        for (index, word) in words.iter().enumerate() {
            for (byte, value) in word.to_le_bytes().into_iter().enumerate() {
                chip.poke(address + index as u32 * 4 + byte as u32, value);
            }
        }
    }

    fn bytes(chip: &Coprocessor, address: u32, count: u32) -> Vec<u8> {
        (0..count)
            .map(|index| chip.peek(address + index).unwrap())
            .collect()
    }

    #[test]
    fn a_software_trigger_copies_linked_blocks() {
        let mut chip = idle_chip();
        let words = 1 | 2 << 8 | BOTH_INCREMENT | 4 << 16;
        describe(&mut chip, TABLE, [words, SOURCE + 16, TARGET + 16, SECOND]);
        let bytes_of_second = 1 | BOTH_INCREMENT | 3 << 16;
        describe(
            &mut chip,
            SECOND,
            [bytes_of_second, SOURCE + 19, TARGET + 19, 0],
        );
        set(
            &mut chip,
            DMA + CHANNEL_CONTROL_B,
            4,
            ACTION_TRANSACTION << 22,
        );
        set(&mut chip, DMA + CHANNEL_CONTROL_A, 1, ENABLE);
        set(&mut chip, DMA + SOFTWARE_TRIGGER, 4, 1);
        chip.run_to(30);
        assert_eq!(
            bytes(&chip, TARGET, 12),
            (1..=8).chain([0; 4]).collect::<Vec<u8>>()
        );
        chip.run_to(1000);
        assert_eq!(
            bytes(&chip, TARGET, 20),
            (1..=19).chain([0]).collect::<Vec<u8>>()
        );
        assert_eq!(chip.peek(DMA + CHANNEL_CONTROL_A), Some(0));
        assert_eq!(chip.peek(DMA + CHANNEL_INTERRUPTS + 2), Some(FLAG_COMPLETE));
    }

    #[test]
    fn a_serial_slave_sends_from_memory_without_the_processor() {
        let mut chip = idle_chip();
        set(&mut chip, SERIAL + 4, 4, 1 << 6 | 1 << 9);
        set(&mut chip, SERIAL, 4, 2 << 2 | 1 << 1);
        let block = 1 | u32::from(SOURCE_INCREMENTS) | 16 << 16;
        describe(&mut chip, TABLE, [block, SOURCE + 16, SERIAL + 0x28, 0]);
        set(
            &mut chip,
            DMA + CHANNEL_CONTROL_B,
            4,
            2 << 8 | ACTION_BEAT << 22,
        );
        set(&mut chip, DMA + CHANNEL_CONTROL_A, 1, ENABLE);
        chip.run_to(100);
        chip.select(true);
        let sent: Vec<u32> = (0..16)
            .map(|_| {
                let (_, frame) = chip.next_frame();
                chip.transfer(0);
                chip.run_to(chip.cycles + 32);
                frame
            })
            .collect();
        assert_eq!(sent, (1..=16).collect::<Vec<u32>>());
    }

    #[test]
    fn an_empty_descriptor_suspends_and_a_bad_address_stops() {
        let mut chip = idle_chip();
        set(&mut chip, DMA + CHANNEL_CONTROL_A, 1, ENABLE);
        set(&mut chip, DMA + SOFTWARE_TRIGGER, 4, 1);
        chip.run_to(100);
        assert_eq!(
            chip.peek(DMA + CHANNEL_INTERRUPTS + 2),
            Some(FLAG_SUSPENDED)
        );
        set(&mut chip, DMA + CHANNEL_CONTROL_A, 1, 0);
        describe(&mut chip, TABLE, [1 | 1 << 16, 0x3000_0000, TARGET, 0]);
        set(&mut chip, DMA + CHANNEL_CONTROL_A, 1, ENABLE);
        set(&mut chip, DMA + SOFTWARE_TRIGGER, 4, 1);
        chip.run_to(200);
        assert_eq!(
            chip.peek(DMA + CHANNEL_INTERRUPTS + 2),
            Some(FLAG_SUSPENDED | FLAG_ERROR)
        );
        assert_eq!(chip.peek(DMA + CHANNEL_CONTROL_A), Some(0));
    }
}
