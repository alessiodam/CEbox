use crate::{
    coprocessor::{CLOCK_RATE, FLASH_BYTES, bootloader::APPLICATION_START},
    state::{Persist, Reader, StateError, Writer},
};

pub const PAGE_BYTES: usize = 64;
pub const AUXILIARY_BYTES: usize = 64;

const ROW_BYTES: usize = PAGE_BYTES * 4;
const REGION_BYTES: usize = FLASH_BYTES / 16;
const CACHE_LINES: usize = 8;
const LINE_SHIFT: u32 = 3;
const NO_LINE: u32 = u32::MAX;
const PARAMETERS: u32 = 3 << 16 | (FLASH_BYTES / PAGE_BYTES) as u32;
const DEFAULT_CONTROL: u32 = 0x80;
const MANUAL_WRITE: u32 = 1 << 7;
const CACHE_DISABLED: u32 = 1 << 18;
const READ_LOW_POWER: u32 = 1;
const READ_DETERMINISTIC: u32 = 2;
const FLAG_READY: u8 = 1 << 0;
const FLAG_ERROR: u8 = 1 << 1;
const STATUS_LOADED: u16 = 1 << 1;
const STATUS_PROGRAM_ERROR: u16 = 1 << 2;
const STATUS_LOCK_ERROR: u16 = 1 << 3;
const COMMAND_KEY: u32 = 0xA5;
const ERASE_CYCLES: u64 = CLOCK_RATE * 6 / 1000;
const WRITE_CYCLES: u64 = CLOCK_RATE * 5 / 2000;
const DEFAULT_USER_ROW: [u32; 2] = [0xD8E0_C7FA, 0xFFFF_FC5D];
const ADDRESS_MASK: u32 = 0x3F_FFFF;
const AUXILIARY_WORD_ADDRESS: u32 = 0x2000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Programmed {
    pub erased: bool,
    pub written: bool,
    pub cycles: u64,
}

#[derive(Clone, Debug)]
pub struct Nvm {
    control_a: u16,
    control_b: u32,
    interrupts: u8,
    flags: u8,
    status: u16,
    address: u32,
    unlocked: u16,
    page: [u8; PAGE_BYTES],
    pub auxiliary: [u8; AUXILIARY_BYTES],
    lines: [u32; CACHE_LINES],
    hit_wait: u64,
    miss_wait: u64,
}

impl Nvm {
    pub fn new() -> Nvm {
        let mut auxiliary = [0xFF; AUXILIARY_BYTES];
        for (index, word) in DEFAULT_USER_ROW.iter().enumerate() {
            auxiliary[index * 4..][..4].copy_from_slice(&word.to_le_bytes());
        }
        Nvm {
            control_a: 0,
            control_b: DEFAULT_CONTROL,
            interrupts: 0,
            flags: FLAG_READY,
            status: 0,
            address: 0,
            unlocked: u16::MAX,
            page: [0xFF; PAGE_BYTES],
            auxiliary,
            lines: [NO_LINE; CACHE_LINES],
            hit_wait: 0,
            miss_wait: 0,
        }
    }

    pub fn reset(&mut self) {
        let auxiliary = self.auxiliary;
        *self = Nvm::new();
        self.auxiliary = auxiliary;
    }

    #[inline(always)]
    pub fn wait(&mut self, address: u32) -> u64 {
        let line = address >> LINE_SHIFT;
        let slot = &mut self.lines[line as usize % CACHE_LINES];
        if *slot == line {
            self.hit_wait
        } else {
            *slot = line;
            self.miss_wait
        }
    }

    fn update_waits(&mut self) {
        let wait = u64::from(self.control_b >> 1 & 0xF);
        let mode = self.control_b >> 16 & 3;
        self.miss_wait = wait + u64::from(mode == READ_LOW_POWER);
        self.hit_wait = if mode == READ_DETERMINISTIC || self.control_b & CACHE_DISABLED != 0 {
            self.miss_wait
        } else {
            0
        };
    }

    pub fn flush(&mut self) {
        self.lines = [NO_LINE; CACHE_LINES];
    }

    pub fn interrupt(&self) -> bool {
        self.flags & self.interrupts != 0
    }

    fn fail(&mut self, status: u16) -> Programmed {
        self.status |= status;
        self.flags |= FLAG_ERROR;
        Programmed::default()
    }

    fn writable(&self, address: usize) -> bool {
        address >= APPLICATION_START as usize && self.unlocked >> (address / REGION_BYTES) & 1 != 0
    }

    fn target(&self) -> usize {
        (self.address as usize * 2) % FLASH_BYTES
    }

    fn erase_row(&mut self, flash: &mut [u8]) -> Programmed {
        let start = self.target() & !(ROW_BYTES - 1);
        if !self.writable(start) {
            return self.fail(STATUS_LOCK_ERROR);
        }
        flash[start..start + ROW_BYTES].fill(0xFF);
        self.flush();
        Programmed {
            erased: true,
            written: false,
            cycles: ERASE_CYCLES,
        }
    }

    fn write_page(&mut self, flash: &mut [u8]) -> Programmed {
        let start = self.target() & !(PAGE_BYTES - 1);
        if !self.writable(start) {
            return self.fail(STATUS_LOCK_ERROR);
        }
        for (byte, buffered) in flash[start..start + PAGE_BYTES].iter_mut().zip(self.page) {
            *byte &= buffered;
        }
        self.flush();
        self.clear_page();
        Programmed {
            erased: false,
            written: true,
            cycles: WRITE_CYCLES,
        }
    }

    fn clear_page(&mut self) {
        self.page = [0xFF; PAGE_BYTES];
        self.status &= !STATUS_LOADED;
    }

    fn auxiliary_selected(&self) -> bool {
        self.address & !(PAGE_BYTES as u32 / 2 - 1) == AUXILIARY_WORD_ADDRESS
    }

    fn command(&mut self, command: u32, flash: &mut [u8]) -> Programmed {
        let region = 1u16 << (self.target() / REGION_BYTES);
        match command {
            0x02 => return self.erase_row(flash),
            0x04 => return self.write_page(flash),
            0x05 if self.auxiliary_selected() => {
                self.auxiliary = [0xFF; AUXILIARY_BYTES];
                return Programmed {
                    cycles: ERASE_CYCLES,
                    ..Programmed::default()
                };
            }
            0x06 if self.auxiliary_selected() => {
                for (byte, buffered) in self.auxiliary.iter_mut().zip(self.page) {
                    *byte &= buffered;
                }
                self.clear_page();
                return Programmed {
                    cycles: WRITE_CYCLES,
                    ..Programmed::default()
                };
            }
            0x40 => self.unlocked &= !region,
            0x41 => self.unlocked |= region,
            0x42 | 0x43 => {}
            0x44 => self.clear_page(),
            0x46 => self.flush(),
            _ => return self.fail(STATUS_PROGRAM_ERROR),
        }
        Programmed::default()
    }

    pub fn buffer(&mut self, address: u32, bytes: &[u8], flash: &mut [u8]) -> Programmed {
        let start = address as usize % PAGE_BYTES;
        for (slot, byte) in self.page[start..].iter_mut().zip(bytes) {
            *slot &= *byte;
        }
        self.address = address >> 1 & ADDRESS_MASK;
        self.status |= STATUS_LOADED;
        if start + bytes.len() == PAGE_BYTES && self.control_b & MANUAL_WRITE == 0 {
            return self.write_page(flash);
        }
        Programmed::default()
    }

    pub fn read(&self, offset: u32) -> Option<u32> {
        Some(match offset {
            0x00 => u32::from(self.control_a),
            0x04 => self.control_b,
            0x08 => PARAMETERS,
            0x0C | 0x10 => u32::from(self.interrupts),
            0x14 => u32::from(self.flags),
            0x18 => u32::from(self.status),
            0x1C => self.address,
            0x20 => u32::from(self.unlocked),
            _ => return None,
        })
    }

    pub fn write(
        &mut self,
        offset: u32,
        value: u32,
        mask: u32,
        flash: &mut [u8],
    ) -> Option<Programmed> {
        let written = value & mask;
        match offset {
            0x00 => {
                self.control_a = (written & 0x7F) as u16;
                return Some(if written >> 8 & 0xFF == COMMAND_KEY {
                    self.command(written & 0x7F, flash)
                } else {
                    self.fail(STATUS_PROGRAM_ERROR)
                });
            }
            0x04 => {
                self.control_b = self.control_b & !mask | written;
                self.update_waits();
            }
            0x08 | 0x20 => {}
            0x0C => self.interrupts &= !(written as u8),
            0x10 => self.interrupts |= written as u8,
            0x14 => self.flags &= !(written as u8 & FLAG_ERROR),
            0x18 => self.status &= !(written as u16),
            0x1C => self.address = (self.address & !mask | written) & ADDRESS_MASK,
            _ => return None,
        }
        Some(Programmed::default())
    }
}

impl Persist for Nvm {
    fn save(&self, writer: &mut Writer) {
        writer.u16s(&[self.control_a, self.status, self.unlocked]);
        writer.u32s(&[self.control_b, self.address]);
        writer.u8(self.interrupts);
        writer.u8(self.flags);
        writer.bytes(&self.page);
        writer.bytes(&self.auxiliary);
        writer.u32s(&self.lines);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.control_a = reader.u16()?;
        self.status = reader.u16()?;
        self.unlocked = reader.u16()?;
        self.control_b = reader.u32()?;
        self.address = reader.u32()? & ADDRESS_MASK;
        self.interrupts = reader.u8()?;
        self.flags = reader.u8()?;
        reader.bytes_into(&mut self.page, "arm flash page")?;
        reader.bytes_into(&mut self.auxiliary, "arm user row")?;
        reader.u32s(&mut self.lines)?;
        self.update_waits();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: u32 = COMMAND_KEY << 8;

    #[test]
    fn rows_are_erased_and_pages_programmed() {
        let mut nvm = Nvm::new();
        let mut flash = vec![0; FLASH_BYTES];
        nvm.write(0x1C, 0x4100 / 2, u32::MAX, &mut flash);
        assert!(
            nvm.write(0x00, KEY | 0x02, 0xFFFF, &mut flash)
                .unwrap()
                .erased
        );
        assert_eq!(flash[0x40FF], 0);
        assert_eq!(flash[0x4100], 0xFF);
        assert_eq!(flash[0x4200], 0);
        nvm.buffer(0x4140, &[1, 2, 3, 4], &mut flash);
        assert!(
            nvm.write(0x00, KEY | 0x04, 0xFFFF, &mut flash)
                .unwrap()
                .written
        );
        assert_eq!(flash[0x4140..0x4145], [1, 2, 3, 4, 0xFF]);
    }

    #[test]
    fn the_bootloader_region_and_locked_regions_refuse_writes() {
        let mut nvm = Nvm::new();
        let mut flash = vec![0; FLASH_BYTES];
        for address in [0x1000, 0x2_0000] {
            nvm.write(0x1C, address / 2, u32::MAX, &mut flash);
            nvm.write(0x00, KEY | 0x40, 0xFFFF, &mut flash);
            assert!(
                !nvm.write(0x00, KEY | 0x02, 0xFFFF, &mut flash)
                    .unwrap()
                    .erased
            );
            assert_ne!(nvm.read(0x18).unwrap() as u16 & STATUS_LOCK_ERROR, 0);
        }
        assert!(flash.iter().all(|byte| *byte == 0));
    }
}
