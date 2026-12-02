use crate::state::{Persist, Reader, StateError, Writer};

pub const FLASH_SIZE: usize = 0x40_0000;

const SECTOR_8K: usize = 0x2000;
const SECTOR_64K: usize = 0x1_0000;
const SMALL_SECTORS: usize = 8;
const LARGE_SECTORS: usize = FLASH_SIZE / SECTOR_64K;
const COMMAND_ADDRESS_MASK: u32 = 0xFFF;
const MAX_WRITES: usize = 6;
const RESET_BYTE: u8 = 0xF0;
const WAKE_BYTE: u8 = 0xAB;
const ERASE_STATUS: u8 = 0x80;
const ERASE_STATUS_READS: u8 = 3;
const CFI_START: u32 = 0x20;
const CFI_END: u32 = 0xB0;
const CFI_4MB: [u8; 72] = [
    0x51, 0x52, 0x59, 0x02, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x27, 0x36, 0x00, 0x00, 0x03,
    0x04, 0x08, 0x0E, 0x03, 0x05, 0x03, 0x03, 0x16, 0x02, 0x00, 0x05, 0x00, 0x02, 0x07, 0x00, 0x20,
    0x00, 0x3E, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x50, 0x52, 0x49, 0x31, 0x33, 0x0C, 0x02, 0x01, 0x00, 0x08, 0x00, 0x00, 0x02, 0x95, 0xA5,
    0x02, 0x01, 0x01, 0x08, 0x0F, 0x09, 0x05, 0x05,
];
const PORT_ENABLE: u8 = 0x00;
const PORT_SIZE: u8 = 0x01;
const PORT_MAP: u8 = 0x02;
const PORT_WAIT_STATES: u8 = 0x05;
const PORT_MODE: u8 = 0x08;
const BASE_WAIT_STATES: u32 = 6;
const MAPPED_UNIT: u32 = 0x1_0000;
const MAX_SIZE_PORT: u8 = 0x3F;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Command {
    None,
    SectorErase,
    ChipErase,
    ReadSectorProtection,
    DeepPowerDown,
    ReadCfi,
    IpbMode,
    DpbMode,
    WaitProtectionExit,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Program,
    EraseSector,
    EraseChip,
    ReadCfi,
    ReadProtection,
    DeepPowerDown,
    EnterIpb,
    EnterDpb,
    EraseIpb,
    ProgramIpb,
    ProgramDpb,
    ExitProtection,
}

#[derive(Clone, Copy)]
struct Step {
    address: u32,
    address_mask: u32,
    value: u8,
    value_mask: u8,
}

const fn step(address: u32, value: u8) -> Step {
    Step {
        address,
        address_mask: COMMAND_ADDRESS_MASK,
        value,
        value_mask: 0xFF,
    }
}

const fn any_address(value: u8, value_mask: u8) -> Step {
    Step {
        address: 0,
        address_mask: 0,
        value,
        value_mask,
    }
}

const UNLOCK_1: Step = step(0xAAA, 0xAA);
const UNLOCK_2: Step = step(0x555, 0x55);

const PATTERNS: [(&[Step], Action); 12] = [
    (
        &[UNLOCK_1, UNLOCK_2, step(0xAAA, 0xA0), any_address(0, 0)],
        Action::Program,
    ),
    (
        &[
            UNLOCK_1,
            UNLOCK_2,
            step(0xAAA, 0x80),
            UNLOCK_1,
            UNLOCK_2,
            any_address(0x30, 0xFF),
        ],
        Action::EraseSector,
    ),
    (
        &[
            UNLOCK_1,
            UNLOCK_2,
            step(0xAAA, 0x80),
            UNLOCK_1,
            UNLOCK_2,
            step(0xAAA, 0x10),
        ],
        Action::EraseChip,
    ),
    (&[step(0xAA, 0x98)], Action::ReadCfi),
    (
        &[UNLOCK_1, UNLOCK_2, step(0xAAA, 0x90)],
        Action::ReadProtection,
    ),
    (
        &[UNLOCK_1, UNLOCK_2, any_address(0xB9, 0xFF)],
        Action::DeepPowerDown,
    ),
    (&[UNLOCK_1, UNLOCK_2, step(0xAAA, 0xC0)], Action::EnterIpb),
    (&[UNLOCK_1, UNLOCK_2, step(0xAAA, 0xE0)], Action::EnterDpb),
    (
        &[any_address(0x80, 0xFF), any_address(0x30, 0xFF)],
        Action::EraseIpb,
    ),
    (
        &[any_address(0xA0, 0xFF), any_address(0x00, 0xFF)],
        Action::ProgramIpb,
    ),
    (
        &[any_address(0xA0, 0xFF), any_address(0x00, 0xFE)],
        Action::ProgramDpb,
    ),
    (
        &[any_address(0x90, 0xFF), any_address(0x00, 0xFF)],
        Action::ExitProtection,
    ),
];

#[derive(Clone, Copy, Debug)]
struct Protection {
    individual: bool,
    dynamic: bool,
}

impl Protection {
    fn writable(self) -> bool {
        self.individual && self.dynamic
    }
}

#[derive(Clone, Debug)]
pub struct FlashChip {
    pub data: Vec<u8>,
    command: Command,
    writes: [(u32, u8); MAX_WRITES],
    write_count: usize,
    reads: u8,
    small: [Protection; SMALL_SECTORS],
    large: [Protection; LARGE_SECTORS],
}

impl FlashChip {
    pub fn new(data: Vec<u8>) -> FlashChip {
        let mut large = [Protection {
            individual: true,
            dynamic: true,
        }; LARGE_SECTORS];
        large[1].individual = false;
        FlashChip {
            data,
            command: Command::None,
            writes: [(0, 0); MAX_WRITES],
            write_count: 0,
            reads: 0,
            small: [Protection {
                individual: false,
                dynamic: true,
            }; SMALL_SECTORS],
            large,
        }
    }

    pub fn reset(&mut self) {
        self.command = Command::None;
    }

    fn protection(&mut self, address: u32) -> &mut Protection {
        let address = address as usize;
        if address < SECTOR_64K {
            &mut self.small[address / SECTOR_8K]
        } else {
            &mut self.large[address / SECTOR_64K]
        }
    }

    fn erase_range(&mut self, start: usize, length: usize) {
        if let Some(range) = self.data.get_mut(start..start + length) {
            range.fill(0xFF);
        }
    }

    #[inline]
    pub fn idle_read(&self, address: u32) -> Option<u8> {
        let address = address & (FLASH_SIZE as u32 - 1);
        (self.command == Command::None)
            .then(|| self.data.get(address as usize).copied().unwrap_or(0xFF))
    }

    pub fn read(&mut self, address: u32) -> u8 {
        let address = address & (FLASH_SIZE as u32 - 1);
        match self.command {
            Command::None => self.data.get(address as usize).copied().unwrap_or(0xFF),
            Command::SectorErase => {
                self.reads += 1;
                if self.reads == ERASE_STATUS_READS {
                    self.reads = 0;
                    self.command = Command::None;
                }
                ERASE_STATUS
            }
            Command::ChipErase => {
                self.command = Command::None;
                0xFF
            }
            Command::ReadSectorProtection => {
                let index = address as usize;
                let protection = if index < SECTOR_8K * SMALL_SECTORS {
                    self.small[index / SECTOR_8K]
                } else {
                    self.large[index / SECTOR_64K]
                };
                u8::from(!protection.writable())
            }
            Command::ReadCfi => {
                let offset = address & 0xFF;
                if (CFI_START..CFI_END).contains(&offset) {
                    CFI_4MB
                        .get(((offset - CFI_START) / 2) as usize)
                        .copied()
                        .unwrap_or(0)
                } else {
                    0xFF
                }
            }
            Command::DeepPowerDown => 0,
            Command::IpbMode => u8::from(self.protection(address).individual),
            Command::DpbMode => u8::from(self.protection(address).dynamic),
            Command::WaitProtectionExit => 0,
        }
    }

    pub fn write(&mut self, address: u32, value: u8) {
        let address = address & (FLASH_SIZE as u32 - 1);
        if self.command != Command::None {
            let resets = if self.command == Command::DeepPowerDown {
                value == WAKE_BYTE
            } else {
                value == RESET_BYTE
            };
            if resets {
                if self.command != Command::WaitProtectionExit {
                    self.command = Command::None;
                    self.write_count = 0;
                }
                return;
            }
        }
        self.writes[self.write_count] = (address, value);
        self.write_count += 1;
        let mut partial = false;
        for (steps, action) in PATTERNS {
            let matched = self.writes[..self.write_count.min(steps.len())]
                .iter()
                .zip(steps.iter())
                .take_while(|((written_address, written_value), step)| {
                    written_address & step.address_mask == step.address
                        && written_value & step.value_mask == step.value
                })
                .count();
            if matched == steps.len() {
                self.perform(action, address, value);
                partial = false;
                break;
            } else if matched == self.write_count {
                partial = true;
            }
        }
        if !partial {
            self.write_count = 0;
        }
    }

    fn perform(&mut self, action: Action, address: u32, value: u8) {
        match action {
            Action::Program => {
                if self.protection(address).writable()
                    && let Some(byte) = self.data.get_mut(address as usize)
                {
                    *byte &= value;
                }
            }
            Action::EraseSector => {
                self.command = Command::SectorErase;
                let index = address as usize;
                if index < SECTOR_8K * SMALL_SECTORS {
                    let sector = index / SECTOR_8K;
                    if self.small[sector].writable() {
                        self.erase_range(sector * SECTOR_8K, SECTOR_8K);
                    }
                } else {
                    let sector = index / SECTOR_64K;
                    if self.large[sector].writable() {
                        self.erase_range(sector * SECTOR_64K, SECTOR_64K);
                    }
                }
            }
            Action::EraseChip => {
                self.command = Command::ChipErase;
                for sector in 0..SMALL_SECTORS {
                    if self.small[sector].writable() {
                        self.erase_range(sector * SECTOR_8K, SECTOR_8K);
                    }
                }
                for sector in 1..LARGE_SECTORS {
                    if self.large[sector].writable() {
                        self.erase_range(sector * SECTOR_64K, SECTOR_64K);
                    }
                }
            }
            Action::ReadCfi => self.command = Command::ReadCfi,
            Action::ReadProtection => self.command = Command::ReadSectorProtection,
            Action::DeepPowerDown => self.command = Command::DeepPowerDown,
            Action::EnterIpb => self.command = Command::IpbMode,
            Action::EnterDpb => self.command = Command::DpbMode,
            Action::EraseIpb => {
                if self.command == Command::IpbMode {
                    for protection in &mut self.small {
                        protection.individual = true;
                    }
                    for protection in self.large.iter_mut().skip(1) {
                        protection.individual = true;
                    }
                }
            }
            Action::ProgramIpb => {
                if self.command == Command::IpbMode {
                    self.protection(address).individual = false;
                    self.command = Command::WaitProtectionExit;
                }
            }
            Action::ProgramDpb => {
                if self.command == Command::DpbMode {
                    self.protection(address).dynamic = value & 1 != 0;
                    self.command = Command::WaitProtectionExit;
                }
            }
            Action::ExitProtection => {
                if self.command == Command::WaitProtectionExit {
                    self.command = Command::None;
                    self.write_count = 0;
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct FlashController {
    pub ports: Vec<u8>,
    pub wait_states: u32,
    pub mapped_bytes: u32,
    pub limit: u32,
}

impl FlashController {
    pub fn reset(&mut self) {
        self.ports = vec![0; 0x100];
        self.ports[usize::from(PORT_ENABLE)] = 0x01;
        self.ports[usize::from(PORT_MAP)] = 0x06;
        self.ports[usize::from(PORT_WAIT_STATES)] = 0x04;
        self.ports[0x07] = 0xFF;
        self.update_map();
    }

    fn update_map(&mut self) {
        let map = self.ports[usize::from(PORT_MAP)];
        self.mapped_bytes = if self.ports[usize::from(PORT_ENABLE)] == 0
            || self.ports[usize::from(PORT_SIZE)] > MAX_SIZE_PORT
        {
            0
        } else {
            MAPPED_UNIT << if map < 8 { map } else { 0 }
        };
        self.wait_states = u32::from(self.ports[usize::from(PORT_WAIT_STATES)]) + BASE_WAIT_STATES;
        self.limit = if self.wait_states == BASE_WAIT_STATES {
            0
        } else {
            self.mapped_bytes
        };
    }

    pub fn read(&self, port: u16) -> u8 {
        self.ports[usize::from(port as u8)]
    }

    pub fn write(&mut self, port: u16, value: u8) {
        let index = port as u8;
        let stored = match index {
            PORT_ENABLE | PORT_MODE => value & 1,
            PORT_MAP => value & 0xF,
            _ => value,
        };
        self.ports[usize::from(index)] = stored;
        if matches!(index, PORT_ENABLE | PORT_SIZE | PORT_MAP | PORT_WAIT_STATES) {
            self.update_map();
        }
    }
}

const COMMANDS: [Command; 9] = [
    Command::None,
    Command::SectorErase,
    Command::ChipErase,
    Command::ReadSectorProtection,
    Command::DeepPowerDown,
    Command::ReadCfi,
    Command::IpbMode,
    Command::DpbMode,
    Command::WaitProtectionExit,
];

impl Persist for FlashChip {
    fn save(&self, writer: &mut Writer) {
        writer.bytes(&self.data);
        writer.u8(COMMANDS
            .iter()
            .position(|command| *command == self.command)
            .unwrap_or(0) as u8);
        for (address, value) in self.writes {
            writer.u32(address);
            writer.u8(value);
        }
        writer.usize(self.write_count);
        writer.u8(self.reads);
        for protection in self.small.iter().chain(self.large.iter()) {
            writer.bool(protection.individual);
            writer.bool(protection.dynamic);
        }
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.data.resize(FLASH_SIZE, 0xFF);
        reader.bytes_into(&mut self.data, "flash image")?;
        self.command = COMMANDS[usize::from(reader.choice(COMMANDS.len() as u8, "flash command")?)];
        for write in &mut self.writes {
            *write = (reader.u32()?, reader.u8()?);
        }
        self.write_count = reader.usize(MAX_WRITES - 1, "flash write count")?;
        self.reads = reader.u8()?;
        for protection in self.small.iter_mut().chain(self.large.iter_mut()) {
            protection.individual = reader.bool()?;
            protection.dynamic = reader.bool()?;
        }
        Ok(())
    }
}

impl Persist for FlashController {
    fn save(&self, writer: &mut Writer) {
        writer.bytes(&self.ports);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.ports.resize(0x100, 0);
        reader.bytes_into(&mut self.ports, "flash ports")?;
        self.update_map();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chip() -> FlashChip {
        FlashChip::new(vec![0xFF; FLASH_SIZE])
    }

    #[test]
    fn program_sequence_clears_bits_in_unprotected_sector() {
        let mut flash = chip();
        for (address, value) in [
            (0xAAA, 0xAA),
            (0x555, 0x55),
            (0xAAA, 0xA0),
            (0x20_0000, 0x12),
        ] {
            flash.write(address, value);
        }
        assert_eq!(flash.data[0x20_0000], 0x12);
    }

    #[test]
    fn protected_boot_sector_ignores_program() {
        let mut flash = chip();
        for (address, value) in [(0xAAA, 0xAA), (0x555, 0x55), (0xAAA, 0xA0), (0x100, 0x00)] {
            flash.write(address, value);
        }
        assert_eq!(flash.data[0x100], 0xFF);
    }

    #[test]
    fn sector_erase_reports_status_then_returns_to_reads() {
        let mut flash = chip();
        flash.data[0x30_0000] = 0;
        for (address, value) in [
            (0xAAA, 0xAA),
            (0x555, 0x55),
            (0xAAA, 0x80),
            (0xAAA, 0xAA),
            (0x555, 0x55),
            (0x30_0000, 0x30),
        ] {
            flash.write(address, value);
        }
        assert_eq!(flash.read(0x30_0000), ERASE_STATUS);
        flash.read(0x30_0000);
        flash.read(0x30_0000);
        assert_eq!(flash.read(0x30_0000), 0xFF);
    }
}
