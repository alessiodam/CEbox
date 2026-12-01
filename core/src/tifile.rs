mod kind;

use std::fmt;

pub use crate::tifile::kind::{
    TYPE_APPLICATION, TYPE_APPVAR, TYPE_BACKUP, TYPE_COMPLEX, TYPE_COMPLEX_FRACTION,
    TYPE_COMPLEX_LIST, TYPE_COMPLEX_PI, TYPE_COMPLEX_PI_FRACTION, TYPE_COMPLEX_RADICAL,
    TYPE_EQUATION, TYPE_GRAPH_DATABASE, TYPE_GROUP, TYPE_IMAGE, TYPE_LIST, TYPE_MATRIX,
    TYPE_NEW_EQUATION, TYPE_OPERATING_SYSTEM, TYPE_PICTURE, TYPE_PROGRAM, TYPE_PROTECTED_PROGRAM,
    TYPE_REAL, TYPE_REAL_FRACTION, TYPE_REAL_PI, TYPE_REAL_PI_FRACTION, TYPE_REAL_RADICAL,
    TYPE_STRING, TYPE_TABLE, TYPE_TEMPORARY_PROGRAM, TYPE_WINDOW, TYPE_ZOOM, display_name,
    file_extension, type_name,
};

const SIGNATURE: &[u8] = b"**TI83F*\x1a\x0a\x00";
const COMMENT_SIZE: usize = 42;
const SECTION_LENGTH_AT: usize = 53;
const HEADER_SIZE: usize = 55;
const CHECKSUM_SIZE: usize = 2;
const WORD_SIZE: usize = 2;
const NAME_SIZE: usize = 8;
const SHORT_ENTRY: usize = 11;
const LONG_ENTRY: usize = 13;
const ENTRY_TYPE_AT: usize = 2;
const ENTRY_NAME_AT: usize = 3;
const ENTRY_VERSION_AT: usize = 11;
const ENTRY_FLAG_AT: usize = 12;
const ARCHIVED_FLAG: u8 = 0x80;
const MAX_SECTION: usize = u16::MAX as usize;
const ENTRY_OVERHEAD: usize = WORD_SIZE + LONG_ENTRY + WORD_SIZE;

pub const MAX_VARIABLES: usize = 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum TiFileError {
    TooShort,
    Signature,
    SectionPastEnd,
    TrailingBytes,
    Checksum { stored: u16, computed: u16 },
    EntryTruncated,
    EntryHeaderLength(u16),
    LengthMismatch,
    EntryPastEnd,
    TooManyVariables,
    NoVariables,
}

impl fmt::Display for TiFileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TiFileError::TooShort => write!(formatter, "the file is truncated inside its header"),
            TiFileError::Signature => {
                write!(
                    formatter,
                    "the file does not start with the **TI83F* signature"
                )
            }
            TiFileError::SectionPastEnd => {
                write!(
                    formatter,
                    "the data section length points past the end of the file"
                )
            }
            TiFileError::TrailingBytes => {
                write!(formatter, "the file has bytes after the checksum")
            }
            TiFileError::Checksum { stored, computed } => write!(
                formatter,
                "the checksum is 0x{stored:04X} but the data section sums to 0x{computed:04X}"
            ),
            TiFileError::EntryTruncated => {
                write!(formatter, "a variable header is truncated")
            }
            TiFileError::EntryHeaderLength(length) => {
                write!(
                    formatter,
                    "a variable header length is {length}, not 11 or 13"
                )
            }
            TiFileError::LengthMismatch => {
                write!(formatter, "the two length fields of a variable disagree")
            }
            TiFileError::EntryPastEnd => {
                write!(
                    formatter,
                    "a variable length points past the end of the data section"
                )
            }
            TiFileError::TooManyVariables => {
                write!(
                    formatter,
                    "the file holds more than {MAX_VARIABLES} variables"
                )
            }
            TiFileError::NoVariables => write!(formatter, "the file holds no variables"),
        }
    }
}

impl std::error::Error for TiFileError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    pub type_id: u8,
    pub name: [u8; 8],
    pub version: u8,
    pub archived: bool,
    pub data: Vec<u8>,
}

fn word(bytes: &[u8], at: usize) -> Option<u16> {
    let pair = bytes.get(at..at.checked_add(WORD_SIZE)?)?;
    Some(u16::from_le_bytes([*pair.first()?, *pair.get(1)?]))
}

fn checksum(section: &[u8]) -> u16 {
    section
        .iter()
        .fold(0u16, |sum, &value| sum.wrapping_add(u16::from(value)))
}

pub fn parse(file: &[u8]) -> Result<Vec<Variable>, TiFileError> {
    if file.len() < HEADER_SIZE + CHECKSUM_SIZE {
        return Err(TiFileError::TooShort);
    }
    if !file.starts_with(SIGNATURE) {
        return Err(TiFileError::Signature);
    }
    let length = usize::from(word(file, SECTION_LENGTH_AT).ok_or(TiFileError::TooShort)?);
    let section_end = HEADER_SIZE + length;
    let file_end = section_end + CHECKSUM_SIZE;
    if file_end > file.len() {
        return Err(TiFileError::SectionPastEnd);
    }
    if file_end < file.len() {
        return Err(TiFileError::TrailingBytes);
    }
    let section = file
        .get(HEADER_SIZE..section_end)
        .ok_or(TiFileError::SectionPastEnd)?;
    let stored = word(file, section_end).ok_or(TiFileError::SectionPastEnd)?;
    let computed = checksum(section);
    if stored != computed {
        return Err(TiFileError::Checksum { stored, computed });
    }
    let mut variables = Vec::new();
    let mut rest = section;
    while !rest.is_empty() {
        if variables.len() == MAX_VARIABLES {
            return Err(TiFileError::TooManyVariables);
        }
        let (variable, used) = parse_entry(rest)?;
        variables.push(variable);
        rest = rest.get(used..).ok_or(TiFileError::EntryPastEnd)?;
    }
    if variables.is_empty() {
        return Err(TiFileError::NoVariables);
    }
    Ok(variables)
}

fn parse_entry(bytes: &[u8]) -> Result<(Variable, usize), TiFileError> {
    let header_length = word(bytes, 0).ok_or(TiFileError::EntryTruncated)?;
    let long = match usize::from(header_length) {
        SHORT_ENTRY => false,
        LONG_ENTRY => true,
        _ => return Err(TiFileError::EntryHeaderLength(header_length)),
    };
    let header_end = WORD_SIZE + usize::from(header_length);
    let header = bytes
        .get(WORD_SIZE..header_end)
        .ok_or(TiFileError::EntryTruncated)?;
    let size = word(header, 0).ok_or(TiFileError::EntryTruncated)?;
    let repeated = word(bytes, header_end).ok_or(TiFileError::EntryTruncated)?;
    if size != repeated {
        return Err(TiFileError::LengthMismatch);
    }
    let data_start = header_end + WORD_SIZE;
    let data_end = data_start + usize::from(size);
    let data = bytes
        .get(data_start..data_end)
        .ok_or(TiFileError::EntryPastEnd)?;
    let name = header
        .get(ENTRY_NAME_AT..ENTRY_NAME_AT + NAME_SIZE)
        .and_then(|field| <[u8; NAME_SIZE]>::try_from(field).ok())
        .ok_or(TiFileError::EntryTruncated)?;
    let byte_at = |at: usize| header.get(at).copied().filter(|_| long).unwrap_or(0);
    let variable = Variable {
        type_id: *header
            .get(ENTRY_TYPE_AT)
            .ok_or(TiFileError::EntryTruncated)?,
        name,
        version: byte_at(ENTRY_VERSION_AT),
        archived: byte_at(ENTRY_FLAG_AT) & ARCHIVED_FLAG != 0,
        data: data.to_vec(),
    };
    Ok((variable, data_end))
}

fn word_bytes(value: usize) -> [u8; 2] {
    u16::try_from(value).unwrap_or(u16::MAX).to_le_bytes()
}

pub fn write(variables: &[Variable], comment: &str) -> Vec<u8> {
    let mut section = Vec::new();
    for variable in variables {
        let data = variable.data.get(..MAX_SECTION).unwrap_or(&variable.data);
        if section.len() + ENTRY_OVERHEAD + data.len() > MAX_SECTION {
            break;
        }
        section.extend_from_slice(&word_bytes(LONG_ENTRY));
        section.extend_from_slice(&word_bytes(data.len()));
        section.push(variable.type_id);
        section.extend_from_slice(&variable.name);
        section.push(variable.version);
        section.push(if variable.archived { ARCHIVED_FLAG } else { 0 });
        section.extend_from_slice(&word_bytes(data.len()));
        section.extend_from_slice(data);
    }
    let mut comment_field = [0u8; COMMENT_SIZE];
    for (slot, byte) in comment_field.iter_mut().zip(comment.bytes()) {
        *slot = byte;
    }
    let mut file = SIGNATURE.to_vec();
    file.extend_from_slice(&comment_field);
    file.extend_from_slice(&word_bytes(section.len()));
    file.extend_from_slice(&section);
    file.extend_from_slice(&checksum(&section).to_le_bytes());
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::{
        detokenize,
        tokens::{LIST_PREFIX, STRING_PREFIX},
    };

    const PROGRAM_BODY: &[u8] = &[0x04, 0x00, 0xDE, 0x2A, 0x48, 0x2A];

    fn hand_built_program() -> Vec<u8> {
        let mut file = b"**TI83F*\x1a\x0a\x00".to_vec();
        file.extend_from_slice(&[0; 42]);
        let entry_length = 2 + 13 + 2 + PROGRAM_BODY.len();
        file.extend_from_slice(&(entry_length as u16).to_le_bytes());
        file.extend_from_slice(&[13, 0, 6, 0, 0x05]);
        file.extend_from_slice(b"HELLO\0\0\0");
        file.extend_from_slice(&[0, 0x80, 6, 0]);
        file.extend_from_slice(PROGRAM_BODY);
        let sum: u32 = file[55..].iter().map(|&byte| u32::from(byte)).sum();
        file.extend_from_slice(&(sum as u16).to_le_bytes());
        file
    }

    fn reseal(file: &mut [u8]) {
        let end = file.len() - CHECKSUM_SIZE;
        let sum = checksum(&file[HEADER_SIZE..end]);
        file[end..].copy_from_slice(&sum.to_le_bytes());
    }

    fn variable(type_id: u8, name: &[u8], data: &[u8]) -> Variable {
        let mut field = [0; NAME_SIZE];
        field[..name.len()].copy_from_slice(name);
        Variable {
            type_id,
            name: field,
            version: 0,
            archived: false,
            data: data.to_vec(),
        }
    }

    #[test]
    fn parses_a_hand_built_program() {
        let variables = parse(&hand_built_program()).unwrap();
        assert_eq!(variables.len(), 1);
        let program = &variables[0];
        assert_eq!(program.type_id, TYPE_PROGRAM);
        assert_eq!(&program.name, b"HELLO\0\0\0");
        assert!(program.archived);
        assert_eq!(program.data, PROGRAM_BODY);
        assert_eq!(display_name(program), "HELLO");
        assert_eq!(detokenize(&program.data[2..]), "Disp \"H\"");
    }

    #[test]
    fn parses_a_short_entry() {
        let mut file = hand_built_program();
        file.remove(HEADER_SIZE + 2 + 12);
        file.remove(HEADER_SIZE + 2 + 11);
        file[HEADER_SIZE] = 11;
        file[SECTION_LENGTH_AT] -= 2;
        reseal(&mut file);
        let variables = parse(&file).unwrap();
        assert_eq!((variables[0].version, variables[0].archived), (0, false));
    }

    #[test]
    fn reports_each_kind_of_damage() {
        let good = hand_built_program();
        assert_eq!(parse(&good[..20]), Err(TiFileError::TooShort));
        let mut bad = good.clone();
        bad[0] = b'X';
        assert_eq!(parse(&bad), Err(TiFileError::Signature));
        let mut bad = good.clone();
        bad.push(0);
        assert_eq!(parse(&bad), Err(TiFileError::TrailingBytes));
        let mut bad = good.clone();
        bad[SECTION_LENGTH_AT] += 1;
        assert_eq!(parse(&bad), Err(TiFileError::SectionPastEnd));
        let mut bad = good.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(matches!(parse(&bad), Err(TiFileError::Checksum { .. })));
        let mut bad = good.clone();
        bad[HEADER_SIZE] = 12;
        reseal(&mut bad);
        assert_eq!(parse(&bad), Err(TiFileError::EntryHeaderLength(12)));
        let mut bad = good.clone();
        bad[HEADER_SIZE + 2] = 5;
        reseal(&mut bad);
        assert_eq!(parse(&bad), Err(TiFileError::LengthMismatch));
        let mut bad = good.clone();
        bad[HEADER_SIZE + 2] = 0xFF;
        bad[HEADER_SIZE + 2 + LONG_ENTRY] = 0xFF;
        reseal(&mut bad);
        assert_eq!(parse(&bad), Err(TiFileError::EntryPastEnd));
        assert_eq!(parse(&write(&[], "")), Err(TiFileError::NoVariables));
    }

    #[test]
    fn rejects_too_many_variables() {
        let many = vec![variable(TYPE_REAL, b"A", &[]); MAX_VARIABLES + 1];
        assert_eq!(parse(&write(&many, "")), Err(TiFileError::TooManyVariables));
    }

    #[test]
    fn rejects_every_truncation() {
        let file = hand_built_program();
        for length in 0..file.len() {
            assert!(parse(&file[..length]).is_err());
        }
    }

    #[test]
    fn write_and_parse_round_trip_a_group() {
        let mut list = variable(TYPE_LIST, &[LIST_PREFIX, 0], &[1, 0, 0, 0x80, 0x10]);
        list.version = 6;
        list.archived = true;
        let group = vec![
            variable(TYPE_PROGRAM, b"PRGM", PROGRAM_BODY),
            list,
            variable(TYPE_APPVAR, b"Data", &[0, 0]),
        ];
        let file = write(&group, "made by cebox");
        assert_eq!(&file[11..24], b"made by cebox");
        assert_eq!(parse(&file).unwrap(), group);
    }

    #[test]
    fn random_bytes_never_panic() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let template = write(
            &[
                variable(TYPE_PROGRAM, b"A", PROGRAM_BODY),
                variable(TYPE_STRING, &[STRING_PREFIX, 0], &[1, 0, 0x41]),
            ],
            "",
        );
        for _ in 0..20_000 {
            let mut file = if next() % 2 == 0 {
                template.clone()
            } else {
                let mut header = SIGNATURE.to_vec();
                header.resize((next() % 200) as usize, next() as u8);
                header
            };
            for _ in 0..next() % 8 {
                if !file.is_empty() {
                    let at = (next() as usize) % file.len();
                    file[at] = next() as u8;
                }
            }
            if next() % 3 == 0 {
                file.truncate((next() as usize) % (file.len() + 1));
            }
            if next() % 2 == 0 && file.len() >= HEADER_SIZE + CHECKSUM_SIZE {
                reseal(&mut file);
            }
            if let Ok(variables) = parse(&file) {
                for variable in &variables {
                    let _ = (display_name(variable), detokenize(&variable.data));
                }
            }
        }
    }
}
