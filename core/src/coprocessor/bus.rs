use crate::coprocessor::{
    Coprocessor, FLASH_BYTES, FaultKind, RAM_BYTES, RAM_START,
    execute::Step,
    nvm::AUXILIARY_BYTES,
    peripherals::{FLASH_CONTROLLER, PINS, block_of, constant},
    pins,
};

const AUXILIARY_START: u32 = 0x0080_4000;
const AUXILIARY_END: u32 = 0x0080_8000;
const FACTORY_END: u32 = 0x0081_0000;
const FAST_PINS: u32 = 0x6000_0000;
const FAST_PINS_BYTES: u32 = 0x80;
const SYSTEM_START: u32 = 0xE000_E000;
const SYSTEM_END: u32 = 0xE000_F000;
const TABLE_START: u32 = 0xE00F_F000;
const TABLE_END: u32 = 0xE010_0000;
const BLOCK_OFFSET: u32 = 0x3FF;
const UNPRIVILEGED: u8 = 1;
const EMPTY_WORD: u32 = u32::MAX;
const DEBUG_LANES: u32 = 0;

fn lanes(address: u32, size: u32) -> u32 {
    (u32::MAX >> (32 - 8 * size)) << (8 * (address & 3))
}

fn word_at(memory: &[u8], offset: usize) -> u32 {
    memory.get(offset..offset + 4).map_or(EMPTY_WORD, |bytes| {
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    })
}

fn pick(word: u32, address: u32, size: u32) -> u32 {
    (word & lanes(address, size)) >> (8 * (address & 3))
}

impl Coprocessor {
    #[inline(always)]
    pub(super) fn fetch(&mut self, address: u32) -> Result<u16, FaultKind> {
        let offset = address as usize;
        if offset < FLASH_BYTES - 1 {
            self.cycles += self.nvm.wait(address);
            return Ok(u16::from_le_bytes([
                self.flash[offset],
                self.flash[offset + 1],
            ]));
        }
        let offset = address.wrapping_sub(RAM_START) as usize;
        match self.ram.get(offset..offset.saturating_add(2)) {
            Some(bytes) => Ok(u16::from_le_bytes([bytes[0], bytes[1]])),
            None => Err(FaultKind::Bus(address)),
        }
    }

    #[inline]
    pub(super) fn read(&mut self, address: u32, size: u32) -> Result<u32, FaultKind> {
        if address & (size - 1) != 0 {
            return Err(FaultKind::Unaligned(address));
        }
        self.cycles += 1;
        let aligned = address & !3;
        let offset = aligned.wrapping_sub(RAM_START) as usize;
        let word = if offset < RAM_BYTES {
            word_at(&self.ram, offset)
        } else if (aligned as usize) < FLASH_BYTES {
            self.cycles += self.nvm.wait(address);
            word_at(&self.flash, aligned as usize)
        } else {
            self.load_device(address, lanes(address, size))?
        };
        let value = pick(word, address, size);
        if self.debug.watches_data {
            self.debug.data(address, size, value, false);
        }
        Ok(value)
    }

    #[inline(never)]
    fn load_device(&mut self, address: u32, lanes: u32) -> Result<u32, FaultKind> {
        let aligned = address & !3;
        if let Some(block) = block_of(address) {
            let offset = aligned & BLOCK_OFFSET;
            if block == FLASH_CONTROLLER {
                return self.nvm.read(offset).ok_or(FaultKind::Bus(address));
            }
            let value = self.peripherals.read(block, offset, lanes, self.cycles);
            self.count_unmodelled(address, value.is_some());
            self.cpu
                .set_lines(self.peripherals.lines() | self.nvm_line());
            return Ok(value.unwrap_or(0));
        }
        match aligned {
            FAST_PINS.. if aligned < FAST_PINS + FAST_PINS_BYTES => {
                self.cycles -= 1;
                Ok(pins::read(self.peripherals.pins(), aligned - FAST_PINS).unwrap_or(0))
            }
            SYSTEM_START..SYSTEM_END => {
                if self.unprivileged() {
                    return Err(FaultKind::Bus(address));
                }
                Ok(self.load_system(aligned - SYSTEM_START))
            }
            _ => self.load_factory(aligned).ok_or(FaultKind::Bus(address)),
        }
    }

    fn load_factory(&self, aligned: u32) -> Option<u32> {
        match aligned {
            AUXILIARY_START..AUXILIARY_END => {
                let offset = (aligned - AUXILIARY_START) as usize;
                Some(if offset < AUXILIARY_BYTES {
                    word_at(&self.nvm.auxiliary, offset)
                } else {
                    constant(aligned).unwrap_or(EMPTY_WORD)
                })
            }
            AUXILIARY_END..FACTORY_END => Some(constant(aligned).unwrap_or(EMPTY_WORD)),
            TABLE_START..TABLE_END => Some(0),
            _ => None,
        }
    }

    fn unprivileged(&self) -> bool {
        self.cpu.exception == 0 && self.cpu.control & UNPRIVILEGED != 0
    }

    fn count_unmodelled(&mut self, address: u32, known: bool) {
        if std::mem::take(&mut self.peripherals.unmodelled) || !known {
            self.monitor.unmodelled_accesses += 1;
            self.monitor.last_unmodelled = Some(address);
        }
    }

    #[inline]
    pub(super) fn write(&mut self, address: u32, size: u32, value: u32) -> Step {
        if address & (size - 1) != 0 {
            return Err(FaultKind::Unaligned(address));
        }
        self.cycles += 1;
        if self.debug.watches_data {
            self.debug.data(address, size, value, true);
        }
        let offset = address.wrapping_sub(RAM_START) as usize;
        if offset < RAM_BYTES {
            let bytes = value.to_le_bytes();
            let size = size as usize;
            self.ram[offset..offset + size].copy_from_slice(&bytes[..size]);
            return Ok(());
        }
        self.store_device(address, size, value)
    }

    #[inline(never)]
    fn store_device(&mut self, address: u32, size: u32, value: u32) -> Step {
        let aligned = address & !3;
        let mask = lanes(address, size);
        let value = value << (8 * (address & 3));
        if let Some(block) = block_of(address) {
            if self.peripherals.write_protected(block) {
                return Err(FaultKind::WriteProtected(address));
            }
            self.store_block(block, address, value, mask)?;
            self.refresh();
            return Ok(());
        }
        match aligned {
            FAST_PINS.. if aligned < FAST_PINS + FAST_PINS_BYTES => {
                self.cycles -= 1;
                if self.peripherals.write_protected(PINS) {
                    return Err(FaultKind::WriteProtected(address));
                }
                self.peripherals
                    .store_pins(aligned - FAST_PINS, value, mask);
                Ok(())
            }
            SYSTEM_START..SYSTEM_END => {
                if self.unprivileged() {
                    return Err(FaultKind::Bus(address));
                }
                self.store_system(aligned - SYSTEM_START, value, mask);
                self.refresh();
                Ok(())
            }
            _ if size > 1 && self.page_buffer(address) => {
                let start = (address & 3) as usize;
                let bytes = value.to_le_bytes();
                let done = self.nvm.buffer(
                    address,
                    &bytes[start..start + size as usize],
                    &mut self.flash,
                );
                self.count_programming(done);
                Ok(())
            }
            _ => Err(FaultKind::Bus(address)),
        }
    }

    fn page_buffer(&self, address: u32) -> bool {
        (address as usize) < FLASH_BYTES
            || (AUXILIARY_START..AUXILIARY_START + AUXILIARY_BYTES as u32).contains(&address)
    }

    fn count_programming(&mut self, done: crate::coprocessor::nvm::Programmed) {
        self.monitor.flash_erases += u64::from(done.erased);
        self.monitor.flash_writes += u64::from(done.written);
        self.cycles += done.cycles;
    }

    fn store_block(&mut self, block: usize, address: u32, value: u32, mask: u32) -> Step {
        let offset = address & BLOCK_OFFSET & !3;
        if block == FLASH_CONTROLLER {
            let done = self
                .nvm
                .write(offset, value, mask, &mut self.flash)
                .ok_or(FaultKind::Bus(address))?;
            self.count_programming(done);
            return Ok(());
        }
        let known = self
            .peripherals
            .write(block, offset, value, mask, self.cycles);
        self.count_unmodelled(address, known);
        if self.peripherals.watchdog_bitten() {
            self.restart = Some(crate::coprocessor::ResetCause::Watchdog);
        }
        Ok(())
    }

    pub fn peek(&self, address: u32) -> Option<u8> {
        if let Some(byte) = self.flash.get(address as usize) {
            return Some(*byte);
        }
        if let Some(byte) = self.ram.get(address.wrapping_sub(RAM_START) as usize) {
            return Some(*byte);
        }
        let aligned = address & !3;
        let word = self.peek_device(aligned)?;
        Some(word.to_le_bytes()[(address & 3) as usize])
    }

    fn peek_device(&self, aligned: u32) -> Option<u32> {
        if let Some(block) = block_of(aligned) {
            let offset = aligned & BLOCK_OFFSET;
            if block == FLASH_CONTROLLER {
                return self.nvm.read(offset);
            }
            return self
                .peripherals
                .clone()
                .read(block, offset, DEBUG_LANES, self.cycles);
        }
        match aligned {
            FAST_PINS.. if aligned < FAST_PINS + FAST_PINS_BYTES => {
                pins::read(self.peripherals.pins(), aligned - FAST_PINS)
            }
            SYSTEM_START..SYSTEM_END => Some(self.peek_system(aligned - SYSTEM_START)),
            _ => self.load_factory(aligned),
        }
    }

    pub fn peek_half(&self, address: u32) -> u16 {
        u16::from_le_bytes([
            self.peek(address).unwrap_or(0xFF),
            self.peek(address.wrapping_add(1)).unwrap_or(0xFF),
        ])
    }

    pub fn poke(&mut self, address: u32, value: u8) -> bool {
        if let Some(byte) = self.flash.get_mut(address as usize) {
            *byte = value;
            self.nvm.flush();
            return true;
        }
        if let Some(byte) = self.ram.get_mut(address.wrapping_sub(RAM_START) as usize) {
            *byte = value;
            return true;
        }
        false
    }

    pub fn poke_device(&mut self, address: u32, size: u32, value: u32) -> Result<(), FaultKind> {
        if !matches!(size, 1 | 2 | 4) || address & (size - 1) != 0 {
            return Err(FaultKind::Unaligned(address));
        }
        let cycles = self.cycles;
        let result = self.store_device(address, size, value & (u32::MAX >> (32 - 8 * size)));
        self.cycles = cycles;
        result
    }
}
