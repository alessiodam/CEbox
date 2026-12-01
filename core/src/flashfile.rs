use std::fmt;

use crate::tifile::{TYPE_APPLICATION, TYPE_OPERATING_SYSTEM};

const SIGNATURE: &[u8] = b"**TIFL**";
const REVISION_MAJOR_AT: usize = 8;
const REVISION_MINOR_AT: usize = 9;
const NAME_LENGTH_AT: usize = 16;
const NAME_AT: usize = 17;
const DEVICE_AT: usize = 48;
const DATA_TYPE_AT: usize = 49;
const SIZE_AT: usize = 74;
const HEADER_SIZE: usize = 78;
const SIZE_BYTES: usize = 4;
const DEVICE_CE: u8 = 0x73;

pub const NAME_LIMIT: usize = 8;
pub const OS_HEADER_SIZE: usize = 0x100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashKind {
    Application,
    OperatingSystem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlashFile {
    pub kind: FlashKind,
    pub name: Vec<u8>,
    pub revision: (u8, u8),
    pub data: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum FlashFileError {
    TooShort,
    Signature,
    NameLength(u8),
    Device(u8),
    DataType(u8),
    SizePastEnd,
    TrailingBytes,
    Empty,
}

impl fmt::Display for FlashFileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FlashFileError::TooShort => {
                write!(formatter, "the flash file is truncated inside its header")
            }
            FlashFileError::Signature => {
                write!(
                    formatter,
                    "the file does not start with the **TIFL** signature"
                )
            }
            FlashFileError::NameLength(length) => {
                write!(
                    formatter,
                    "the flash file name length is {length}, not 1 to 8"
                )
            }
            FlashFileError::Device(device) => write!(
                formatter,
                "the flash file targets device 0x{device:02X}, not the ti-84 plus ce"
            ),
            FlashFileError::DataType(kind) => write!(
                formatter,
                "the flash file holds data type 0x{kind:02X}, not an application or an os"
            ),
            FlashFileError::SizePastEnd => {
                write!(
                    formatter,
                    "the flash data size points past the end of the file"
                )
            }
            FlashFileError::TrailingBytes => {
                write!(formatter, "the flash file has bytes after its data")
            }
            FlashFileError::Empty => write!(formatter, "the flash file data is too short"),
        }
    }
}

impl std::error::Error for FlashFileError {}

pub fn is_flash_file(file: &[u8]) -> bool {
    file.starts_with(SIGNATURE)
}

fn byte(file: &[u8], at: usize) -> Result<u8, FlashFileError> {
    file.get(at).copied().ok_or(FlashFileError::TooShort)
}

pub fn parse(file: &[u8]) -> Result<FlashFile, FlashFileError> {
    if !is_flash_file(file) {
        return Err(FlashFileError::Signature);
    }
    if file.len() < HEADER_SIZE {
        return Err(FlashFileError::TooShort);
    }
    let name_length = byte(file, NAME_LENGTH_AT)?;
    if name_length == 0 || usize::from(name_length) > NAME_LIMIT {
        return Err(FlashFileError::NameLength(name_length));
    }
    let name = file
        .get(NAME_AT..NAME_AT + usize::from(name_length))
        .ok_or(FlashFileError::TooShort)?
        .to_vec();
    let device = byte(file, DEVICE_AT)?;
    if device != DEVICE_CE {
        return Err(FlashFileError::Device(device));
    }
    let kind = match byte(file, DATA_TYPE_AT)? {
        TYPE_APPLICATION => FlashKind::Application,
        TYPE_OPERATING_SYSTEM => FlashKind::OperatingSystem,
        other => return Err(FlashFileError::DataType(other)),
    };
    let size_bytes = file
        .get(SIZE_AT..SIZE_AT + SIZE_BYTES)
        .and_then(|field| <[u8; SIZE_BYTES]>::try_from(field).ok())
        .ok_or(FlashFileError::TooShort)?;
    let size =
        usize::try_from(u32::from_le_bytes(size_bytes)).map_err(|_| FlashFileError::SizePastEnd)?;
    let end = HEADER_SIZE
        .checked_add(size)
        .ok_or(FlashFileError::SizePastEnd)?;
    if end > file.len() {
        return Err(FlashFileError::SizePastEnd);
    }
    if end < file.len() {
        return Err(FlashFileError::TrailingBytes);
    }
    let minimum = match kind {
        FlashKind::Application => 1,
        FlashKind::OperatingSystem => OS_HEADER_SIZE,
    };
    if size < minimum {
        return Err(FlashFileError::Empty);
    }
    Ok(FlashFile {
        kind,
        name,
        revision: (
            byte(file, REVISION_MAJOR_AT)?,
            byte(file, REVISION_MINOR_AT)?,
        ),
        data: file[HEADER_SIZE..end].to_vec(),
    })
}

pub fn write(flash: &FlashFile) -> Vec<u8> {
    let mut file = vec![0; HEADER_SIZE];
    file[..SIGNATURE.len()].copy_from_slice(SIGNATURE);
    file[REVISION_MAJOR_AT] = flash.revision.0;
    file[REVISION_MINOR_AT] = flash.revision.1;
    let name = flash.name.get(..NAME_LIMIT).unwrap_or(&flash.name);
    file[NAME_LENGTH_AT] = name.len() as u8;
    file[NAME_AT..NAME_AT + name.len()].copy_from_slice(name);
    file[DEVICE_AT] = DEVICE_CE;
    file[DATA_TYPE_AT] = match flash.kind {
        FlashKind::Application => TYPE_APPLICATION,
        FlashKind::OperatingSystem => TYPE_OPERATING_SYSTEM,
    };
    let size = u32::try_from(flash.data.len()).unwrap_or(u32::MAX);
    file[SIZE_AT..HEADER_SIZE].copy_from_slice(&size.to_le_bytes());
    file.extend_from_slice(&flash.data);
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn application() -> FlashFile {
        FlashFile {
            kind: FlashKind::Application,
            name: b"DemoApp".to_vec(),
            revision: (5, 0),
            data: vec![0x81, 0x0F, 0, 0, 0, 2, 0xAA, 0xBB],
        }
    }

    #[test]
    fn written_files_parse_back() {
        let flash = application();
        let file = write(&flash);
        assert!(is_flash_file(&file));
        assert_eq!(parse(&file).unwrap(), flash);
    }

    #[test]
    fn header_fields_are_checked() {
        let file = write(&application());
        let mut wrong_device = file.clone();
        wrong_device[DEVICE_AT] = 0x74;
        assert_eq!(parse(&wrong_device), Err(FlashFileError::Device(0x74)));
        let mut wrong_type = file.clone();
        wrong_type[DATA_TYPE_AT] = 0x25;
        assert_eq!(parse(&wrong_type), Err(FlashFileError::DataType(0x25)));
        let mut long_name = file.clone();
        long_name[NAME_LENGTH_AT] = 9;
        assert_eq!(parse(&long_name), Err(FlashFileError::NameLength(9)));
        let mut trailing = file.clone();
        trailing.push(0);
        assert_eq!(parse(&trailing), Err(FlashFileError::TrailingBytes));
        assert_eq!(
            parse(&file[..file.len() - 1]),
            Err(FlashFileError::SizePastEnd)
        );
        let mut short_os = file.clone();
        short_os[DATA_TYPE_AT] = TYPE_OPERATING_SYSTEM;
        assert_eq!(parse(&short_os), Err(FlashFileError::Empty));
        assert_eq!(parse(b"**TI83F*"), Err(FlashFileError::Signature));
    }

    #[test]
    fn hostile_files_never_panic() {
        let template = write(&application());
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..4000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let mut file = template.clone();
            let at = (state as usize) % file.len();
            file[at] = (state >> 32) as u8;
            file.truncate((state >> 40) as usize % (template.len() + 1));
            let _ = parse(&file);
        }
        for length in 0..template.len() {
            assert!(parse(&template[..length]).is_err());
        }
    }
}
