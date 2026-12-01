mod format;
pub(crate) mod tokens;

use std::fmt;

use crate::basic::tokens::{ALIASES, ONE_BYTE, PREFIXED};

pub use format::reformat;

const QUOTE: u8 = 0x2A;
const STORE: u8 = 0x04;
const NEWLINE: u8 = 0x3F;
const PLACEHOLDER_OPEN: &str = "[?";
const PLACEHOLDER_CLOSE: &str = "]";
const HEX_RADIX: u32 = 16;
const TWO_BYTE_DIGITS: usize = 4;
const ONE_BYTE_DIGITS: usize = 2;
const THETA: char = 'θ';
const COMPILED_HEADERS: [[u8; 2]; 3] = [[0xEF, 0x7B], [0xEF, 0x68], [0xBB, 0x6D]];

#[derive(Debug, PartialEq, Eq)]
pub enum TokenizeError {
    Unrecognized {
        line: usize,
        column: usize,
        character: char,
    },
}

impl fmt::Display for TokenizeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenizeError::Unrecognized {
                line,
                column,
                character,
            } => write!(
                formatter,
                "no token matches {character:?} at line {line} column {column}"
            ),
        }
    }
}

impl std::error::Error for TokenizeError {}

fn find(table: &[(u8, &'static str)], byte: u8) -> Option<&'static str> {
    table
        .iter()
        .find(|(value, _)| *value == byte)
        .map(|(_, name)| *name)
}

fn group(prefix: u8) -> Option<&'static [(u8, &'static str)]> {
    PREFIXED
        .iter()
        .find(|(value, _)| *value == prefix)
        .map(|(_, table)| *table)
}

pub fn is_compiled(program: &[u8]) -> bool {
    program
        .get(..2)
        .is_some_and(|header| COMPILED_HEADERS.iter().any(|known| known == header))
}

pub fn detokenize(bytes: &[u8]) -> String {
    let mut text = String::new();
    let mut index = 0;
    while let Some(&first) = bytes.get(index) {
        match (group(first), bytes.get(index + 1)) {
            (Some(table), Some(&second)) => {
                match find(table, second) {
                    Some(name) => text.push_str(name),
                    None => text.push_str(&format!("[?{first:02X}{second:02X}]")),
                }
                index += 2;
            }
            (Some(_), None) => {
                text.push_str(&format!("[?{first:02X}]"));
                index += 1;
            }
            (None, _) => {
                match find(ONE_BYTE, first) {
                    Some(name) => text.push_str(name),
                    None => text.push_str(&format!("[?{first:02X}]")),
                }
                index += 1;
            }
        }
    }
    text
}

fn entries() -> impl Iterator<Item = (&'static str, [u8; 2], usize)> {
    let one_byte = ONE_BYTE.iter().map(|&(byte, name)| (name, [byte, 0], 1));
    let two_byte = PREFIXED.iter().flat_map(|&(prefix, table)| {
        table
            .iter()
            .map(move |&(second, name)| (name, [prefix, second], 2))
    });
    let aliases = ALIASES.iter().map(|&(name, bytes)| {
        let first = bytes.first().copied().unwrap_or_default();
        let second = bytes.get(1).copied().unwrap_or_default();
        (name, [first, second], bytes.len())
    });
    one_byte.chain(two_byte).chain(aliases)
}

fn is_letter(character: char) -> bool {
    character.is_ascii_alphabetic() || character == THETA
}

fn allowed_in_string(name: &str) -> bool {
    name.chars().count() == 1 || !name.chars().any(is_letter)
}

fn placeholder(rest: &str) -> Option<(Vec<u8>, usize)> {
    let digits_start = PLACEHOLDER_OPEN.len();
    if !rest.starts_with(PLACEHOLDER_OPEN) {
        return None;
    }
    [TWO_BYTE_DIGITS, ONE_BYTE_DIGITS]
        .into_iter()
        .find_map(|digits| {
            let hex = rest.get(digits_start..digits_start + digits)?;
            let after = rest.get(digits_start + digits..)?;
            if !after.starts_with(PLACEHOLDER_CLOSE)
                || !hex.chars().all(|character| character.is_ascii_hexdigit())
            {
                return None;
            }
            let value = u16::from_str_radix(hex, HEX_RADIX).ok()?;
            let bytes = if digits == TWO_BYTE_DIGITS {
                value.to_be_bytes().to_vec()
            } else {
                vec![value.to_be_bytes()[1]]
            };
            Some((bytes, digits_start + digits + PLACEHOLDER_CLOSE.len()))
        })
}

fn longest_match(rest: &str, in_string: bool) -> Option<(Vec<u8>, usize)> {
    let mut best: Option<([u8; 2], usize, usize)> = None;
    for (name, bytes, count) in entries() {
        if !rest.starts_with(name) || (in_string && !allowed_in_string(name)) {
            continue;
        }
        if best.is_none_or(|(_, _, length)| name.len() > length) {
            best = Some((bytes, count, name.len()));
        }
    }
    best.map(|(bytes, count, length)| (bytes.get(..count).unwrap_or_default().to_vec(), length))
}

fn unrecognized(text: &str, offset: usize) -> TokenizeError {
    let before = text.get(..offset).unwrap_or_default();
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    TokenizeError::Unrecognized {
        line: before.matches('\n').count() + 1,
        column: before.get(line_start..).unwrap_or_default().chars().count() + 1,
        character: text
            .get(offset..)
            .and_then(|rest| rest.chars().next())
            .unwrap_or_default(),
    }
}

pub fn tokenize(text: &str) -> Result<Vec<u8>, TokenizeError> {
    let mut output = Vec::new();
    let mut offset = 0;
    let mut in_string = false;
    while let Some(rest) = text.get(offset..).filter(|rest| !rest.is_empty()) {
        let (bytes, length) = placeholder(rest)
            .or_else(|| longest_match(rest, in_string))
            .ok_or_else(|| unrecognized(text, offset))?;
        match bytes.as_slice() {
            [QUOTE] => in_string = !in_string,
            [STORE] | [NEWLINE] => in_string = false,
            _ => {}
        }
        output.extend_from_slice(&bytes);
        offset += length;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO_PROGRAM: &[u8] = &[
        0xE1, 0x3F, 0xDE, 0x2A, 0x48, 0x45, 0x4C, 0x4C, 0x4F, 0x2A, 0x3F, 0xD3, 0x49, 0x2B, 0x31,
        0x2B, 0x31, 0x30, 0x11, 0x3F, 0x49, 0x04, 0x41, 0x3F, 0xD4,
    ];
    const HELLO_TEXT: &str = "ClrHome\nDisp \"HELLO\"\nFor(I,1,10)\nI→A\nEnd";

    fn every_token() -> Vec<Vec<u8>> {
        let mut all: Vec<Vec<u8>> = ONE_BYTE.iter().map(|&(byte, _)| vec![byte]).collect();
        for &(prefix, table) in PREFIXED {
            all.extend(table.iter().map(|&(second, _)| vec![prefix, second]));
        }
        all
    }

    #[test]
    fn tells_compiled_programs_from_basic() {
        assert!(is_compiled(&[0xEF, 0x7B, 0x00, 0x00]));
        assert!(is_compiled(&[0xBB, 0x6D, 0xC9]));
        assert!(!is_compiled(HELLO_PROGRAM));
        assert!(!is_compiled(&[0xEF]));
        assert!(!is_compiled(&[]));
    }

    #[test]
    fn detokenizes_a_small_program() {
        assert_eq!(detokenize(HELLO_PROGRAM), HELLO_TEXT);
    }

    #[test]
    fn tokenizes_a_small_program() {
        assert_eq!(tokenize(HELLO_TEXT).unwrap(), HELLO_PROGRAM);
    }

    #[test]
    fn every_token_round_trips_alone() {
        for bytes in every_token() {
            let text = detokenize(&bytes);
            assert_eq!(tokenize(&text).unwrap(), bytes, "{text:?}");
        }
    }

    #[test]
    fn a_mixed_program_round_trips() {
        let program = [
            0xCE, 0xAD, 0x6A, 0x31, 0x30, 0x35, 0x3F, 0xCF, 0x3F, 0xE0, 0x31, 0x2B, 0x31, 0x2B,
            0xAA, 0x00, 0x11, 0x3F, 0xD0, 0x3F, 0x5C, 0x00, 0x04, 0x5C, 0x01, 0x3F, 0x5D, 0x00,
            0x04, 0x5D, 0x01, 0x3F, 0xC2, 0xAC, 0x11, 0x6E, 0x72, 0x3F, 0xEF, 0x96, 0x31, 0x3F,
            0xEF, 0x97, 0x58, 0x11, 0x3F, 0xBB, 0x0A, 0x31, 0x2B, 0x36, 0x11, 0x3F, 0xD4,
        ];
        let text = detokenize(&program);
        assert_eq!(tokenize(&text).unwrap(), program, "{text}");
    }

    #[test]
    fn accepts_ascii_aliases() {
        assert_eq!(tokenize("1->A").unwrap(), [0x31, 0x04, 0x41]);
        assert_eq!(tokenize("X>=2").unwrap(), [0x58, 0x6E, 0x32]);
        assert_eq!(tokenize("X<=2").unwrap(), [0x58, 0x6D, 0x32]);
        assert_eq!(tokenize("X!=2").unwrap(), [0x58, 0x6F, 0x32]);
        assert_eq!(tokenize("L1").unwrap(), [0x5D, 0x00]);
        assert_eq!(tokenize("2pi").unwrap(), [0x32, 0xAC]);
        assert_eq!(tokenize("theta").unwrap(), [0x5B]);
        assert_eq!(tokenize("sqrt(X^2").unwrap(), [0xBC, 0x58, 0x0D]);
        assert_eq!(tokenize("[A]^-1").unwrap(), [0x5C, 0x00, 0x0C]);
    }

    #[test]
    fn letters_inside_strings_stay_letters() {
        assert_eq!(tokenize("sin(").unwrap(), [0xC2]);
        assert_eq!(
            tokenize("\"sin(\"").unwrap(),
            [0x2A, 0xBB, 0xC3, 0xBB, 0xB8, 0xBB, 0xBE, 0x10, 0x2A]
        );
        assert_eq!(
            tokenize("\"A or B\"→Str1").unwrap(),
            [
                0x2A, 0x41, 0x29, 0xBB, 0xBF, 0xBB, 0xC2, 0x29, 0x42, 0x2A, 0x04, 0xAA, 0x00
            ]
        );
    }

    #[test]
    fn unknown_tokens_become_placeholders_and_round_trip() {
        let bytes = [0x00, 0xEF, 0xFF, 0x26, 0xBB];
        let text = detokenize(&bytes);
        assert_eq!(text, "[?00][?EFFF][?26][?BB]");
        assert_eq!(tokenize(&text).unwrap(), bytes);
    }

    #[test]
    fn reports_unrecognized_text_with_position() {
        assert_eq!(
            tokenize("Disp 1\nA€"),
            Err(TokenizeError::Unrecognized {
                line: 2,
                column: 2,
                character: '€'
            })
        );
    }

    #[test]
    fn random_input_never_panics() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..2_000 {
            let bytes: Vec<u8> = (0..next() % 40).map(|_| next() as u8).collect();
            let text = detokenize(&bytes);
            let _ = tokenize(&text);
            let noise: String = (0..next() % 20)
                .filter_map(|_| char::from_u32((next() % 0x2200) as u32))
                .collect();
            let _ = tokenize(&noise);
        }
    }
}
