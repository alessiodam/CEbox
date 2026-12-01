pub const NAME_SIZE: usize = 8;

const TYPE_REAL: u8 = 0x00;
const TYPE_REAL_LIST: u8 = 0x01;
const TYPE_MATRIX: u8 = 0x02;
const TYPE_EQUATION: u8 = 0x03;
const TYPE_STRING: u8 = 0x04;
const TYPE_PROGRAM: u8 = 0x05;
const TYPE_PROTECTED_PROGRAM: u8 = 0x06;
const TYPE_PICTURE: u8 = 0x07;
const TYPE_GRAPH_DATABASE: u8 = 0x08;
const TYPE_COMPLEX: u8 = 0x0C;
const TYPE_COMPLEX_LIST: u8 = 0x0D;
const TYPE_WINDOW: u8 = 0x0F;
const TYPE_RECALL_WINDOW: u8 = 0x10;
const TYPE_TABLE_RANGE: u8 = 0x11;
const TYPE_TEMPORARY_PROGRAM: u8 = 0x16;
const TYPE_IMAGE: u8 = 0x1A;

const TOKEN_MATRIX: u8 = 0x5C;
const TOKEN_LIST: u8 = 0x5D;
const TOKEN_EQUATION: u8 = 0x5E;
const TOKEN_PICTURE: u8 = 0x60;
const TOKEN_GRAPH_DATABASE: u8 = 0x61;
const TOKEN_STRING: u8 = 0xAA;
const TOKEN_IMAGE: u8 = 0x3C;
const THETA: u8 = 0x5B;
const THETA_CHARACTER: char = '\u{03B8}';
const SUBSCRIPT_ZERO: u32 = 0x2080;
const PARAMETRIC_T: char = '\u{F038}';
const STANDARD_LIST_COUNT: u8 = 6;
const IDENTITY_LIST: u8 = 0x40;
const NUMBERED_COUNT: u8 = 10;
const LAST_NUMBERED: u8 = 9;
const CUSTOM_LIST_LENGTH: usize = 5;
const FUNCTIONS: (u8, u8) = (0x10, 0x19);
const PARAMETRICS: (u8, u8) = (0x20, 0x2B);
const POLARS: (u8, u8) = (0x40, 0x45);
const SEQUENCES: (u8, u8) = (0x80, 0x82);

fn subscript(digit: u8) -> char {
    char::from_u32(SUBSCRIPT_ZERO + u32::from(digit)).unwrap_or('?')
}

fn numbered_digit(index: u8) -> u8 {
    if index == LAST_NUMBERED { 0 } else { index + 1 }
}

fn letter(byte: u8) -> bool {
    byte.is_ascii_uppercase() || byte == THETA
}

fn plain(name: &[u8]) -> Option<String> {
    name.iter()
        .map(|&byte| match byte {
            THETA => Some(THETA_CHARACTER),
            0x20..=0x7E => Some(char::from(byte)),
            _ => None,
        })
        .collect()
}

fn equation(index: u8) -> Option<String> {
    let mut text = String::new();
    if (FUNCTIONS.0..=FUNCTIONS.1).contains(&index) {
        text.push('Y');
        text.push(subscript(if index == FUNCTIONS.1 {
            0
        } else {
            index - FUNCTIONS.0 + 1
        }));
    } else if (PARAMETRICS.0..=PARAMETRICS.1).contains(&index) {
        let offset = index - PARAMETRICS.0;
        text.push(if offset & 1 == 0 { 'X' } else { 'Y' });
        text.push(subscript((offset >> 1) + 1));
        text.push(PARAMETRIC_T);
    } else if (POLARS.0..=POLARS.1).contains(&index) {
        text.push('r');
        text.push(subscript(index - POLARS.0 + 1));
    } else if (SEQUENCES.0..=SEQUENCES.1).contains(&index) {
        text.push(char::from(b'u' + index - SEQUENCES.0));
    } else {
        return None;
    }
    Some(text)
}

fn numbered(prefix: &str, token: u8, name: &[u8]) -> Option<String> {
    match name {
        [first, index] if *first == token && *index < NUMBERED_COUNT => {
            Some(format!("{prefix}{}", numbered_digit(*index)))
        }
        _ => None,
    }
}

fn custom_list(body: &[u8]) -> bool {
    !body.is_empty()
        && body.len() <= CUSTOM_LIST_LENGTH
        && !body[0].is_ascii_digit()
        && body
            .iter()
            .all(|&byte| letter(byte) || byte.is_ascii_digit())
}

const TOKENIZED_NAME_SIZE: usize = 2;

fn type_token(type_id: u8) -> Option<u8> {
    match type_id {
        TYPE_MATRIX => Some(TOKEN_MATRIX),
        TYPE_EQUATION => Some(TOKEN_EQUATION),
        TYPE_STRING => Some(TOKEN_STRING),
        TYPE_PICTURE => Some(TOKEN_PICTURE),
        TYPE_GRAPH_DATABASE => Some(TOKEN_GRAPH_DATABASE),
        TYPE_IMAGE => Some(TOKEN_IMAGE),
        _ => None,
    }
}

fn significant(type_id: u8, name: &[u8]) -> &[u8] {
    let name = &name[..name.len().min(NAME_SIZE)];
    let tokenized = match name {
        [TOKEN_LIST, index, ..] if matches!(type_id, TYPE_REAL_LIST | TYPE_COMPLEX_LIST) => {
            *index < STANDARD_LIST_COUNT || *index == IDENTITY_LIST
        }
        [first, _, ..] => type_token(type_id) == Some(*first),
        _ => false,
    };
    if tokenized {
        return &name[..TOKENIZED_NAME_SIZE];
    }
    let end = name
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(name.len());
    &name[..end]
}

pub fn to_utf8(type_id: u8, name: &[u8]) -> Option<String> {
    let name = significant(type_id, name);
    match type_id {
        TYPE_REAL | TYPE_COMPLEX if name.len() == 1 && letter(name[0]) => plain(name),
        TYPE_REAL | TYPE_COMPLEX => None,
        TYPE_PROGRAM | TYPE_PROTECTED_PROGRAM | TYPE_TEMPORARY_PROGRAM => {
            if name.first().is_some_and(|&byte| letter(byte)) {
                plain(name)
            } else {
                None
            }
        }
        TYPE_REAL_LIST | TYPE_COMPLEX_LIST => match name {
            [TOKEN_LIST, index] if *index < STANDARD_LIST_COUNT => {
                Some(format!("L{}", subscript(index + 1)))
            }
            [TOKEN_LIST, IDENTITY_LIST] => Some("IDList".to_string()),
            [TOKEN_LIST, body @ ..] | body if custom_list(body) => plain(body),
            _ => None,
        },
        TYPE_MATRIX => match name {
            [TOKEN_MATRIX, index] if *index < NUMBERED_COUNT => {
                Some(format!("[{}]", char::from(b'A' + index)))
            }
            _ => None,
        },
        TYPE_EQUATION => match name {
            [TOKEN_EQUATION, index] => equation(*index),
            _ => None,
        },
        TYPE_STRING => numbered("Str", TOKEN_STRING, name),
        TYPE_PICTURE => numbered("Pic", TOKEN_PICTURE, name),
        TYPE_GRAPH_DATABASE => numbered("GDB", TOKEN_GRAPH_DATABASE, name),
        TYPE_IMAGE => numbered("Image", TOKEN_IMAGE, name),
        TYPE_WINDOW => Some("Window".to_string()),
        TYPE_RECALL_WINDOW => Some("RclWin".to_string()),
        TYPE_TABLE_RANGE => Some("TblSet".to_string()),
        _ => match name.first() {
            Some(&byte) if letter(byte) || byte.is_ascii_lowercase() => plain(name),
            _ => None,
        },
    }
}

fn token_candidates(type_id: u8) -> Vec<[u8; 2]> {
    let pairs = |token: u8, range: std::ops::RangeInclusive<u8>| -> Vec<[u8; 2]> {
        range.map(|index| [token, index]).collect()
    };
    match type_id {
        TYPE_REAL_LIST | TYPE_COMPLEX_LIST => {
            let mut lists = pairs(TOKEN_LIST, 0..=STANDARD_LIST_COUNT - 1);
            lists.push([TOKEN_LIST, IDENTITY_LIST]);
            lists
        }
        TYPE_MATRIX => pairs(TOKEN_MATRIX, 0..=LAST_NUMBERED),
        TYPE_EQUATION => [FUNCTIONS, PARAMETRICS, POLARS, SEQUENCES]
            .into_iter()
            .flat_map(|(first, last)| pairs(TOKEN_EQUATION, first..=last))
            .collect(),
        TYPE_STRING => pairs(TOKEN_STRING, 0..=LAST_NUMBERED),
        TYPE_PICTURE => pairs(TOKEN_PICTURE, 0..=LAST_NUMBERED),
        TYPE_GRAPH_DATABASE => pairs(TOKEN_GRAPH_DATABASE, 0..=LAST_NUMBERED),
        TYPE_IMAGE => pairs(TOKEN_IMAGE, 0..=LAST_NUMBERED),
        _ => Vec::new(),
    }
}

pub fn from_utf8(type_id: u8, text: &str) -> Option<[u8; NAME_SIZE]> {
    let mut name = [0; NAME_SIZE];
    if matches!(type_id, TYPE_WINDOW | TYPE_RECALL_WINDOW | TYPE_TABLE_RANGE) {
        return (to_utf8(type_id, &[]).as_deref() == Some(text)).then_some(name);
    }
    for candidate in token_candidates(type_id) {
        if to_utf8(type_id, &candidate).as_deref() == Some(text) {
            name[..2].copy_from_slice(&candidate);
            return Some(name);
        }
    }
    let mut length = 0;
    if matches!(type_id, TYPE_REAL_LIST | TYPE_COMPLEX_LIST) {
        name[0] = TOKEN_LIST;
        length = 1;
    }
    for character in text.chars() {
        let byte = match character {
            THETA_CHARACTER => THETA,
            ' '..='~' => character as u8,
            _ => return None,
        };
        *name.get_mut(length)? = byte;
        length += 1;
    }
    if to_utf8(type_id, &name[..length]).as_deref() == Some(text) {
        Some(name)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_stay_ascii() {
        assert_eq!(to_utf8(0x05, b"HELLO\0\0\0").as_deref(), Some("HELLO"));
        assert_eq!(to_utf8(0x15, b"appv").as_deref(), Some("appv"));
        assert_eq!(to_utf8(0x05, b"1BAD"), None);
    }

    #[test]
    fn tokenized_names_use_calculator_spelling() {
        assert_eq!(to_utf8(0x01, &[0x5D, 0]).as_deref(), Some("L\u{2081}"));
        assert_eq!(to_utf8(0x02, &[0x5C, 2]).as_deref(), Some("[C]"));
        assert_eq!(to_utf8(0x04, &[0xAA, 9]).as_deref(), Some("Str0"));
        assert_eq!(to_utf8(0x03, &[0x5E, 0x10]).as_deref(), Some("Y\u{2081}"));
    }

    #[test]
    fn names_round_trip_through_utf8() {
        for (type_id, name) in [
            (0x05, &b"HELLO"[..]),
            (0x01, &[0x5D, 3][..]),
            (0x01, &[0x5D, b'A', b'B'][..]),
            (0x02, &[0x5C, 0][..]),
            (0x00, &[0x5B][..]),
            (0x0F, &[][..]),
        ] {
            let text = to_utf8(type_id, name).unwrap();
            let mut padded = [0; NAME_SIZE];
            padded[..name.len()].copy_from_slice(name);
            assert_eq!(from_utf8(type_id, &text), Some(padded), "{text}");
        }
        assert_eq!(from_utf8(0x05, "TOOLONGNAME"), None);
    }
}
