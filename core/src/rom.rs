use std::fmt;

use crate::flash::FLASH_SIZE;

const ENTRY_MAJOR_MINOR: usize = 0x80;
const ENTRY_REVISION: usize = 0x8C;
const ENTRY_BUILD: usize = 0x90;
const BOOT_CODE_SIZE: usize = 0x2_0000;
const OPCODE_JP: u8 = 0xC3;
const OPCODE_LD_A: u8 = 0x3E;
const OPCODE_LD_B: u8 = 0x06;
const OPCODE_RET: u8 = 0xC9;
const FIRST_SERIAL_FLASH_BOOT: BootVersion = BootVersion {
    major: 5,
    minor: 3,
    revision: 6,
    build: 0,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct BootVersion {
    pub major: u8,
    pub minor: u8,
    pub revision: u8,
    pub build: u16,
}

impl fmt::Display for BootVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "{}.{}.{}.{:04}",
            self.major, self.minor, self.revision, self.build
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Revision {
    PreA,
    I,
}

impl Revision {
    pub fn from_name(name: &str) -> Option<Revision> {
        match name.to_ascii_lowercase().as_str() {
            "pre-a" | "prea" => Some(Revision::PreA),
            "i" => Some(Revision::I),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub enum RomError {
    TooLarge(usize),
    Empty,
    SerialFlash(BootVersion),
    InvalidSramSeed,
    Randomness(getrandom::Error),
}

impl fmt::Display for RomError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            RomError::TooLarge(size) => write!(
                formatter,
                "the rom is {size} bytes, but a TI-84 Plus CE rom is at most {FLASH_SIZE} bytes"
            ),
            RomError::Empty => write!(formatter, "the rom file is empty"),
            RomError::SerialFlash(version) => write!(
                formatter,
                "boot code {version} needs revision M serial flash, which CEbox does not emulate yet"
            ),
            RomError::InvalidSramSeed => {
                write!(
                    formatter,
                    "the SRAM seed must be exactly 248 hexadecimal characters"
                )
            }
            RomError::Randomness(error) => {
                write!(
                    formatter,
                    "could not get an SRAM seed from the OS CSPRNG: {error}"
                )
            }
        }
    }
}

impl std::error::Error for RomError {}

fn entry_target(rom: &[u8], entry: usize) -> Option<usize> {
    let bytes = rom.get(entry..entry + 4)?;
    if bytes[0] != OPCODE_JP {
        return None;
    }
    let target = usize::from(bytes[1]) | usize::from(bytes[2]) << 8 | usize::from(bytes[3]) << 16;
    (target + 5 < BOOT_CODE_SIZE).then_some(target)
}

pub fn boot_version(rom: &[u8]) -> Option<BootVersion> {
    let major_minor = rom.get(entry_target(rom, ENTRY_MAJOR_MINOR)?..)?.get(..5)?;
    if major_minor[0] != OPCODE_LD_A
        || major_minor[2] != OPCODE_LD_B
        || major_minor[4] != OPCODE_RET
    {
        return None;
    }
    let revision = rom.get(entry_target(rom, ENTRY_REVISION)?..)?.get(..3)?;
    if revision[0] != OPCODE_LD_A || revision[2] != OPCODE_RET {
        return None;
    }
    let build = rom.get(entry_target(rom, ENTRY_BUILD)?..)?.get(..5)?;
    if build[0] != OPCODE_LD_A || build[2] != OPCODE_LD_B || build[4] != OPCODE_RET {
        return None;
    }
    Some(BootVersion {
        major: major_minor[1],
        minor: major_minor[3],
        revision: revision[1],
        build: u16::from(build[1]) << 8 | u16::from(build[3]),
    })
}

pub fn prepare(rom: &[u8]) -> Result<(Vec<u8>, Revision), RomError> {
    if rom.is_empty() {
        return Err(RomError::Empty);
    }
    if rom.len() > FLASH_SIZE {
        return Err(RomError::TooLarge(rom.len()));
    }
    let revision = match boot_version(rom) {
        Some(version) if version >= FIRST_SERIAL_FLASH_BOOT => {
            return Err(RomError::SerialFlash(version));
        }
        Some(_) => Revision::I,
        None => Revision::PreA,
    };
    let mut flash = vec![0xFF; FLASH_SIZE];
    flash[..rom.len()].copy_from_slice(rom);
    Ok((flash, revision))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rom_with_version(major: u8, minor: u8, revision: u8, build: u16) -> Vec<u8> {
        let mut rom = vec![0xFF; 0x1000];
        for (entry, target) in [
            (ENTRY_MAJOR_MINOR, 0x200),
            (ENTRY_REVISION, 0x210),
            (ENTRY_BUILD, 0x220),
        ] {
            rom[entry..entry + 4].copy_from_slice(&[
                OPCODE_JP,
                target as u8,
                (target >> 8) as u8,
                0,
            ]);
        }
        rom[0x200..0x205].copy_from_slice(&[OPCODE_LD_A, major, OPCODE_LD_B, minor, OPCODE_RET]);
        rom[0x210..0x213].copy_from_slice(&[OPCODE_LD_A, revision, OPCODE_RET]);
        rom[0x220..0x225].copy_from_slice(&[
            OPCODE_LD_A,
            (build >> 8) as u8,
            OPCODE_LD_B,
            build as u8,
            OPCODE_RET,
        ]);
        rom
    }

    #[test]
    fn parses_boot_version() {
        let rom = rom_with_version(5, 0, 0, 89);
        assert_eq!(
            boot_version(&rom).map(|version| version.to_string()),
            Some("5.0.0.0089".to_string())
        );
        assert_eq!(
            prepare(&rom).map(|(_, revision)| revision).ok(),
            Some(Revision::I)
        );
    }

    #[test]
    fn rejects_serial_flash_and_oversized_roms() {
        assert!(matches!(
            prepare(&rom_with_version(5, 3, 6, 0)),
            Err(RomError::SerialFlash(_))
        ));
        assert!(matches!(
            prepare(&vec![0; FLASH_SIZE + 1]),
            Err(RomError::TooLarge(_))
        ));
        assert!(matches!(prepare(&[]), Err(RomError::Empty)));
    }

    #[test]
    fn truncated_rom_has_no_version() {
        assert_eq!(boot_version(&[OPCODE_JP; 0x84]), None);
    }
}
