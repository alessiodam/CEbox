use crate::{
    flash::FLASH_SIZE,
    state::{Persist, Reader, StateError, Writer},
};

const LINE_BITS: u32 = 5;
const SET_BITS: u32 = 7;
const SETS: usize = 1 << SET_BITS;
const NO_LINE: u32 = u32::MAX;
const NO_TAG: u16 = u16::MAX;
const SAME_LINE_CYCLES: u64 = 2;
const HIT_CYCLES: u64 = 3;
const MISS_CYCLES: u64 = 197;
const PORT_COUNT: usize = 0x80;
const COMMAND_SPACE: u16 = 0x800;
const COMMAND_SPACE_MASK: u16 = 0x7FF;
const COMMAND_BYTES: usize = 16;
const OPCODE_AT: usize = 15;
const DIRECTION_AT: usize = 12;
const DIRECTION_WRITE: u8 = 1 << 1;
const REGISTER_READY: u16 = 0x18;
const REGISTER_FINISHED: u16 = 0x24;
const REGISTER_MASK: u16 = 0x2C;
const REGISTER_MASK_END: u16 = 0x2F;
const REGISTER_REVISION: u16 = 0x30;
const REGISTER_DATA: u16 = 0x100;
const REVISION: [u8; 4] = [0x04, 0xB4, 0x0E, 0x1F];
const PORT_MODE: u16 = 0x10;
const DEFAULT_MASK: [u8; 4] = [0x00, 0x00, 0xC0, 0xFF];
const DEFAULT_STATUS: [u8; 3] = [0x28, 0x03, 0x60];
const WRITE_ENABLED: u8 = 1 << 1;
const DEVICE_ID: [u8; 2] = [0xEF, 0x15];
const JEDEC_ID: [u8; 3] = [0xEF, 0x40, 0x16];
const UNIQUE_ID: [u8; 8] = [0xFF, 0xFF, 0xFF, 0xFF, 0xDE, 0x68, 0xCE, 0xB0];
const PAGE_MASK: u32 = 0xFF;
const ADDRESS_MASK: u32 = FLASH_SIZE as u32 - 1;
const SECTOR_4K: usize = 0x1000;
const BLOCK_32K: usize = 0x8000;
const BLOCK_64K: usize = 0x1_0000;

const WRITE_STATUS_1: u8 = 0x01;
const PAGE_PROGRAM: u8 = 0x02;
const WRITE_DISABLE: u8 = 0x04;
const READ_STATUS_1: u8 = 0x05;
const WRITE_ENABLE: u8 = 0x06;
const WRITE_STATUS_3: u8 = 0x11;
const READ_STATUS_3: u8 = 0x15;
const ERASE_SECTOR: u8 = 0x20;
const WRITE_STATUS_2: u8 = 0x31;
const QUAD_PAGE_PROGRAM: u8 = 0x32;
const READ_STATUS_2: u8 = 0x35;
const PROGRAM_SECURITY: u8 = 0x42;
const ERASE_SECURITY: u8 = 0x44;
const READ_UNIQUE_ID: u8 = 0x4B;
const ERASE_32K: u8 = 0x52;
const ERASE_CHIP_ALTERNATE: u8 = 0x60;
const READ_DEVICE_ID: u8 = 0x90;
const READ_DEVICE_ID_DUAL: u8 = 0x92;
const READ_DEVICE_ID_QUAD: u8 = 0x94;
const RESET_DEVICE: u8 = 0x99;
const READ_JEDEC_ID: u8 = 0x9F;
const RELEASE_POWER_DOWN: u8 = 0xAB;
const ERASE_CHIP: u8 = 0xC7;
const ERASE_64K: u8 = 0xD8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Transfer {
    Idle,
    Write,
    Read,
}

#[derive(Clone, Copy, Debug)]
struct Set {
    recent: u16,
    older: u16,
}

const EMPTY_SET: Set = Set {
    recent: NO_TAG,
    older: NO_TAG,
};

#[derive(Clone, Debug)]
pub struct SerialFlash {
    ports: [u8; PORT_COUNT],
    command: [u8; COMMAND_BYTES],
    status: [u8; 3],
    mask_bytes: [u8; 4],
    mask: u32,
    address: u32,
    remaining: u32,
    transfer: Transfer,
    finished: bool,
    last_line: u32,
    sets: [Set; SETS],
}

impl SerialFlash {
    pub fn new() -> SerialFlash {
        let mut flash = SerialFlash {
            ports: [0; PORT_COUNT],
            command: [0; COMMAND_BYTES],
            status: DEFAULT_STATUS,
            mask_bytes: DEFAULT_MASK,
            mask: 0,
            address: 0,
            remaining: 0,
            transfer: Transfer::Idle,
            finished: false,
            last_line: NO_LINE,
            sets: [EMPTY_SET; SETS],
        };
        flash.update_mask();
        flash
    }

    pub fn reset(&mut self) {
        *self = SerialFlash::new();
    }

    fn update_mask(&mut self) {
        self.mask = !u32::from_le_bytes(self.mask_bytes) & ADDRESS_MASK;
    }

    #[inline(always)]
    pub fn mapped(&self, address: u32) -> usize {
        (address & self.mask) as usize
    }

    #[inline(always)]
    pub fn touch(&mut self, address: u32) -> u64 {
        let line = address >> LINE_BITS;
        if line == self.last_line {
            return SAME_LINE_CYCLES;
        }
        self.enter_line(line)
    }

    fn enter_line(&mut self, line: u32) -> u64 {
        self.last_line = line;
        let set = &mut self.sets[line as usize & (SETS - 1)];
        let tag = (line >> SET_BITS) as u16;
        if set.recent == tag {
            return HIT_CYCLES;
        }
        let hit = set.older == tag;
        set.older = set.recent;
        set.recent = tag;
        if hit { HIT_CYCLES } else { MISS_CYCLES }
    }

    fn flush(&mut self) {
        self.last_line = NO_LINE;
        self.sets = [EMPTY_SET; SETS];
    }

    fn opcode(&self) -> u8 {
        self.command[OPCODE_AT]
    }

    fn finish(&mut self) {
        self.finished = true;
        if matches!(
            self.opcode(),
            WRITE_DISABLE
                | WRITE_STATUS_1
                | WRITE_STATUS_2
                | WRITE_STATUS_3
                | PAGE_PROGRAM
                | QUAD_PAGE_PROGRAM
                | ERASE_SECTOR
                | ERASE_32K
                | ERASE_64K
                | ERASE_CHIP
                | ERASE_CHIP_ALTERNATE
                | ERASE_SECURITY
                | PROGRAM_SECURITY
                | RESET_DEVICE
        ) {
            self.status[0] &= !WRITE_ENABLED;
        }
    }

    fn erase(&mut self, size: usize, data: &mut [u8]) {
        if self.status[0] & WRITE_ENABLED != 0 {
            let start = (self.address & ADDRESS_MASK) as usize & !(size - 1);
            if let Some(range) = data.get_mut(start..start + size) {
                range.fill(0xFF);
            }
        }
        self.finish();
    }

    fn execute(&mut self, data: &mut [u8]) {
        self.flush();
        let long = |at: usize| {
            u32::from_le_bytes([
                self.command[at],
                self.command[at + 1],
                self.command[at + 2],
                0,
            ])
        };
        self.address = long(0);
        self.remaining = long(8);
        self.finished = false;
        self.transfer = Transfer::Idle;
        match self.opcode() {
            WRITE_ENABLE => {
                self.status[0] |= WRITE_ENABLED;
                self.finish();
            }
            WRITE_DISABLE => self.finish(),
            READ_DEVICE_ID_QUAD | READ_UNIQUE_ID | READ_JEDEC_ID => {
                self.address = 0;
                self.transfer = Transfer::Read;
            }
            READ_STATUS_1 | READ_STATUS_2 | READ_STATUS_3 => self.transfer = Transfer::Read,
            QUAD_PAGE_PROGRAM => self.transfer = Transfer::Write,
            ERASE_SECTOR => self.erase(SECTOR_4K, data),
            ERASE_32K => self.erase(BLOCK_32K, data),
            ERASE_64K => self.erase(BLOCK_64K, data),
            ERASE_CHIP | ERASE_CHIP_ALTERNATE => self.erase(FLASH_SIZE, data),
            _ => {}
        }
        if self.transfer != Transfer::Idle && self.remaining == 0 {
            self.transfer = Transfer::Idle;
            self.finish();
        } else if self.transfer == Transfer::Read {
            self.finish();
        }
    }

    fn identify(&mut self, id: &[u8]) -> u8 {
        let value = id[self.address as usize % id.len()];
        self.address = (self.address + 1) % id.len() as u32;
        value
    }

    fn read_data(&mut self) -> u8 {
        if self.command[DIRECTION_AT] & DIRECTION_WRITE != 0 || self.remaining == 0 {
            return 0;
        }
        let value = match self.opcode() {
            READ_STATUS_1 => self.status[0],
            READ_STATUS_2 => self.status[1],
            READ_STATUS_3 => self.status[2],
            RELEASE_POWER_DOWN => DEVICE_ID[1],
            READ_DEVICE_ID | READ_DEVICE_ID_DUAL | READ_DEVICE_ID_QUAD => self.identify(&DEVICE_ID),
            READ_UNIQUE_ID => self.identify(&UNIQUE_ID),
            READ_JEDEC_ID => self.identify(&JEDEC_ID),
            _ => 0,
        };
        self.byte_transferred();
        value
    }

    fn write_data(&mut self, value: u8, data: &mut [u8]) -> bool {
        if self.command[DIRECTION_AT] & DIRECTION_WRITE == 0 || self.remaining == 0 {
            return false;
        }
        let programs = self.opcode() == QUAD_PAGE_PROGRAM;
        if programs {
            if let Some(byte) = data.get_mut((self.address & ADDRESS_MASK) as usize) {
                *byte &= value;
            }
            self.address = (self.address & !PAGE_MASK) | (self.address.wrapping_add(1) & PAGE_MASK);
        }
        self.byte_transferred();
        programs
    }

    fn byte_transferred(&mut self) {
        self.remaining -= 1;
        if self.remaining == 0 {
            let wrote = self.transfer == Transfer::Write;
            self.transfer = Transfer::Idle;
            if wrote {
                self.finish();
            }
        }
    }

    pub fn read(&mut self, port: u16) -> u8 {
        if port & COMMAND_SPACE == 0 {
            return self.ports[usize::from(port) & (PORT_COUNT - 1)];
        }
        let register = port & COMMAND_SPACE_MASK;
        match register {
            0..=0x0F => self.command[usize::from(register)],
            REGISTER_READY => match self.transfer {
                Transfer::Idle => 0,
                Transfer::Write => 1,
                Transfer::Read => 2,
            },
            REGISTER_FINISHED => u8::from(self.finished),
            REGISTER_MASK..=REGISTER_MASK_END => {
                self.mask_bytes[usize::from(register - REGISTER_MASK)]
            }
            REGISTER_REVISION..=0x33 => REVISION[usize::from(register - REGISTER_REVISION)],
            REGISTER_DATA => self.read_data(),
            _ => 0,
        }
    }

    pub fn write(&mut self, port: u16, value: u8, data: &mut [u8]) -> bool {
        if port & COMMAND_SPACE == 0 {
            let index = port & (PORT_COUNT as u16 - 1);
            self.ports[usize::from(index)] = if index == PORT_MODE { value & 1 } else { value };
            return false;
        }
        let register = port & COMMAND_SPACE_MASK;
        match register {
            0..=0x0F => {
                self.command[usize::from(register)] = value;
                if usize::from(register) == OPCODE_AT {
                    let erases = self.status[0] & WRITE_ENABLED != 0
                        && matches!(
                            value,
                            ERASE_SECTOR
                                | ERASE_32K
                                | ERASE_64K
                                | ERASE_CHIP
                                | ERASE_CHIP_ALTERNATE
                        );
                    self.execute(data);
                    return erases;
                }
            }
            REGISTER_FINISHED if value & 1 != 0 => self.finished = false,
            REGISTER_MASK..=REGISTER_MASK_END => {
                self.mask_bytes[usize::from(register - REGISTER_MASK)] = value;
                self.update_mask();
            }
            REGISTER_DATA => return self.write_data(value, data),
            _ => {}
        }
        false
    }
}

impl Persist for SerialFlash {
    fn save(&self, writer: &mut Writer) {
        writer.bytes(&self.ports);
        writer.bytes(&self.command);
        writer.bytes(&self.status);
        writer.bytes(&self.mask_bytes);
        writer.u32s(&[self.address, self.remaining, self.last_line]);
        writer.u8(match self.transfer {
            Transfer::Idle => 0,
            Transfer::Write => 1,
            Transfer::Read => 2,
        });
        writer.bool(self.finished);
        for set in &self.sets {
            writer.u16s(&[set.recent, set.older]);
        }
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.bytes_into(&mut self.ports, "serial flash ports")?;
        reader.bytes_into(&mut self.command, "serial flash command")?;
        reader.bytes_into(&mut self.status, "serial flash status")?;
        reader.bytes_into(&mut self.mask_bytes, "serial flash mask")?;
        self.update_mask();
        self.address = reader.u32()?;
        self.remaining = reader.u32()?;
        self.last_line = reader.u32()?;
        self.transfer = match reader.choice(3, "serial flash transfer")? {
            0 => Transfer::Idle,
            1 => Transfer::Write,
            _ => Transfer::Read,
        };
        if self.transfer != Transfer::Idle && self.remaining == 0 {
            return Err(StateError::Invalid("serial flash transfer"));
        }
        self.finished = reader.bool()?;
        for set in &mut self.sets {
            set.recent = reader.u16()?;
            set.older = reader.u16()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(flash: &mut SerialFlash, data: &mut [u8], opcode: u8, address: u32, length: u8) {
        for (index, byte) in address.to_le_bytes().iter().enumerate() {
            flash.write(COMMAND_SPACE + index as u16, *byte, data);
        }
        flash.write(COMMAND_SPACE + 8, length, data);
        flash.write(COMMAND_SPACE + OPCODE_AT as u16, opcode, data);
    }

    #[test]
    fn erase_and_program_need_write_enable() {
        let mut flash = SerialFlash::new();
        let mut data = vec![0; FLASH_SIZE];
        command(&mut flash, &mut data, ERASE_64K, 0x12_3456, 0);
        assert_eq!(data[0x12_0000], 0);
        command(&mut flash, &mut data, WRITE_ENABLE, 0, 0);
        command(&mut flash, &mut data, ERASE_64K, 0x12_3456, 0);
        assert_eq!(data[0x12_0000], 0xFF);
        assert_eq!(data[0x12_FFFF], 0xFF);
        assert_eq!(data[0x13_0000], 0);
        flash.write(
            COMMAND_SPACE + DIRECTION_AT as u16,
            DIRECTION_WRITE,
            &mut data,
        );
        command(&mut flash, &mut data, QUAD_PAGE_PROGRAM, 0x12_00FF, 2);
        flash.write(COMMAND_SPACE + REGISTER_DATA, 0x5A, &mut data);
        flash.write(COMMAND_SPACE + REGISTER_DATA, 0xA5, &mut data);
        assert_eq!(data[0x12_00FF], 0x5A);
        assert_eq!(data[0x12_0000], 0xA5);
        assert_eq!(flash.read(COMMAND_SPACE + REGISTER_FINISHED), 1);
    }

    #[test]
    fn cache_keeps_the_two_most_recent_tags_of_a_set() {
        let mut flash = SerialFlash::new();
        let way = 1 << (LINE_BITS + SET_BITS);
        assert_eq!(flash.touch(0), MISS_CYCLES);
        assert_eq!(flash.touch(1), SAME_LINE_CYCLES);
        assert_eq!(flash.touch(way), MISS_CYCLES);
        assert_eq!(flash.touch(0), HIT_CYCLES);
        assert_eq!(flash.touch(2 * way), MISS_CYCLES);
        assert_eq!(flash.touch(0), HIT_CYCLES);
        assert_eq!(flash.touch(way), MISS_CYCLES);
    }

    #[test]
    fn identifies_itself() {
        let mut flash = SerialFlash::new();
        let mut data = vec![0; FLASH_SIZE];
        command(&mut flash, &mut data, READ_JEDEC_ID, 0, 3);
        let id: Vec<u8> = (0..3)
            .map(|_| flash.read(COMMAND_SPACE + REGISTER_DATA))
            .collect();
        assert_eq!(id, JEDEC_ID);
        assert_eq!(flash.read(COMMAND_SPACE + REGISTER_READY), 0);
    }
}
