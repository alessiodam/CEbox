pub const NAME_SIZE: usize = 11;
pub const ENTRY_SIZE: usize = 32;
pub const ATTRIBUTE_DIRECTORY: u8 = 0x10;
pub const ATTRIBUTE_VOLUME: u8 = 0x08;
pub const ATTRIBUTE_LONG: u8 = 0x0F;
pub const DELETED: u8 = 0xE5;
const BASE_SIZE: usize = 8;
const EXTENSION_SIZE: usize = 3;
const TAIL_BASE: usize = 6;
const LONG_CHARACTERS: usize = 13;
const LONG_LAST: u8 = 0x40;
const LONG_ORDER_MASK: u8 = 0x1F;
const MAX_LONG_ENTRIES: usize = 20;
const LONG_SLOTS: [usize; LONG_CHARACTERS] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
const FORBIDDEN: &[u8] = b"\"*+,./:;<=>?[\\]|";

fn allowed(byte: u8) -> bool {
    byte > b' ' && byte < 0x7F && !FORBIDDEN.contains(&byte)
}

pub fn short_name(base: &str, extension: &str) -> [u8; NAME_SIZE] {
    let mut name = [b' '; NAME_SIZE];
    for (slot, byte) in name.iter_mut().zip(base.bytes().take(BASE_SIZE)) {
        *slot = byte;
    }
    for (slot, byte) in name[BASE_SIZE..]
        .iter_mut()
        .zip(extension.bytes().take(EXTENSION_SIZE))
    {
        *slot = byte;
    }
    name
}

pub fn exact_short(name: &str) -> Option<[u8; NAME_SIZE]> {
    let upper = name.to_ascii_uppercase();
    if upper != name {
        return None;
    }
    let (base, extension) = upper.split_once('.').unwrap_or((&upper, ""));
    let valid = !base.is_empty()
        && base.len() <= BASE_SIZE
        && extension.len() <= EXTENSION_SIZE
        && base.bytes().chain(extension.bytes()).all(allowed);
    valid.then(|| short_name(base, extension))
}

pub fn unique_short(
    name: &str,
    taken: &dyn Fn(&[u8; NAME_SIZE]) -> bool,
) -> Option<[u8; NAME_SIZE]> {
    if let Some(exact) = exact_short(name)
        && !taken(&exact)
    {
        return Some(exact);
    }
    let trimmed = name.trim_start_matches('.');
    let (base, extension) = trimmed.rsplit_once('.').unwrap_or((trimmed, ""));
    let clean = |text: &str, limit: usize| -> String {
        text.bytes()
            .map(|byte| byte.to_ascii_uppercase())
            .filter(|byte| allowed(*byte))
            .take(limit)
            .map(char::from)
            .collect()
    };
    let mut basis = clean(base, TAIL_BASE);
    if basis.is_empty() {
        basis.push('_');
    }
    let extension = clean(extension, EXTENSION_SIZE);
    for number in 1..1_000_000u32 {
        let tail = format!("~{number}");
        let keep = BASE_SIZE.saturating_sub(tail.len()).min(basis.len());
        let candidate = short_name(&format!("{}{tail}", &basis[..keep]), &extension);
        if !taken(&candidate) {
            return Some(candidate);
        }
    }
    None
}

pub fn checksum(name: &[u8; NAME_SIZE]) -> u8 {
    name.iter().fold(0u8, |sum, byte| {
        (sum >> 1 | (sum & 1) << 7).wrapping_add(*byte)
    })
}

pub fn long_entries(name: &str, short: &[u8; NAME_SIZE]) -> Vec<[u8; ENTRY_SIZE]> {
    let mut units: Vec<u16> = name.encode_utf16().collect();
    let count = units.len().div_ceil(LONG_CHARACTERS);
    if !units.len().is_multiple_of(LONG_CHARACTERS) {
        units.push(0);
        units.resize(count * LONG_CHARACTERS, 0xFFFF);
    }
    let sum = checksum(short);
    (0..count)
        .rev()
        .map(|index| {
            let mut entry = [0; ENTRY_SIZE];
            entry[0] = (index + 1) as u8 | if index + 1 == count { LONG_LAST } else { 0 };
            entry[11] = ATTRIBUTE_LONG;
            entry[13] = sum;
            for (slot, unit) in LONG_SLOTS
                .iter()
                .zip(&units[index * LONG_CHARACTERS..(index + 1) * LONG_CHARACTERS])
            {
                entry[*slot..*slot + 2].copy_from_slice(&unit.to_le_bytes());
            }
            entry
        })
        .collect()
}

#[derive(Default)]
pub struct LongName {
    parts: Vec<(u8, Vec<u16>)>,
    sum: Option<u8>,
}

impl LongName {
    pub fn push(&mut self, entry: &[u8]) {
        let order = entry[0] & LONG_ORDER_MASK;
        if entry[0] & LONG_LAST != 0 {
            self.parts.clear();
            self.sum = Some(entry[13]);
        }
        if self.sum != Some(entry[13]) || self.parts.len() >= MAX_LONG_ENTRIES || order == 0 {
            self.parts.clear();
            self.sum = None;
            return;
        }
        let units = LONG_SLOTS
            .iter()
            .map(|slot| u16::from_le_bytes([entry[*slot], entry[*slot + 1]]))
            .collect();
        self.parts.push((order, units));
    }

    pub fn take(&mut self, short: &[u8; NAME_SIZE]) -> Option<String> {
        let parts = std::mem::take(&mut self.parts);
        let sum = self.sum.take()?;
        if sum != checksum(short) || parts.is_empty() {
            return None;
        }
        let mut ordered = parts;
        ordered.sort_by_key(|(order, _)| *order);
        if ordered
            .iter()
            .enumerate()
            .any(|(index, (order, _))| usize::from(*order) != index + 1)
        {
            return None;
        }
        let units: Vec<u16> = ordered
            .into_iter()
            .flat_map(|(_, units)| units)
            .take_while(|unit| *unit != 0 && *unit != 0xFFFF)
            .collect();
        String::from_utf16(&units).ok()
    }

    pub fn clear(&mut self) {
        self.parts.clear();
        self.sum = None;
    }
}

pub fn display_short(short: &[u8; NAME_SIZE]) -> Option<String> {
    let base = String::from_utf8_lossy(&short[..BASE_SIZE])
        .trim_end()
        .to_string();
    let extension = String::from_utf8_lossy(&short[BASE_SIZE..])
        .trim_end()
        .to_string();
    let joined = if extension.is_empty() {
        base
    } else {
        format!("{base}.{extension}")
    };
    safe_name(&joined).then_some(joined)
}

pub fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= 255
        && !name
            .chars()
            .any(|character| character.is_control() || matches!(character, '/' | '\\' | '\0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_short_names_are_kept_and_others_get_a_tail() {
        assert_eq!(&exact_short("HELLO.TXT").unwrap(), b"HELLO   TXT");
        assert!(exact_short("hello.txt").is_none());
        let none = |_: &[u8; NAME_SIZE]| false;
        assert_eq!(
            &unique_short("My Program.8xp", &none).unwrap(),
            b"MYPROG~18XP"
        );
        let first = unique_short("long name.txt", &none).unwrap();
        let taken = move |candidate: &[u8; NAME_SIZE]| *candidate == first;
        assert_eq!(
            &unique_short("long name.txt", &taken).unwrap(),
            b"LONGNA~2TXT"
        );
        assert_eq!(&unique_short(".hidden", &none).unwrap(), b"HIDDEN~1   ");
    }

    #[test]
    fn long_names_round_trip_through_their_entries() {
        let short = *b"MYPROG~18XP";
        let entries = long_entries("My Program with a long name.8xp", &short);
        let mut collected = LongName::default();
        for entry in &entries {
            collected.push(entry);
        }
        assert_eq!(
            collected.take(&short).as_deref(),
            Some("My Program with a long name.8xp")
        );
        let mut wrong = LongName::default();
        for entry in &entries {
            wrong.push(entry);
        }
        assert_eq!(wrong.take(b"OTHER   TXT"), None);
    }

    #[test]
    fn unsafe_names_are_refused() {
        for name in ["", ".", "..", "a/b", "a\\b", "bad\u{1}"] {
            assert!(!safe_name(name), "{name:?}");
        }
        assert!(display_short(b"..         ").is_none());
        assert_eq!(display_short(b"FILE    TXT").as_deref(), Some("FILE.TXT"));
    }
}
