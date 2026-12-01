use std::collections::HashMap;

const COMMENT: char = ';';
const HEX_RADIX: u32 = 16;
const DECIMAL_RADIX: u32 = 10;

#[derive(Clone, Debug, Default)]
pub struct Symbols {
    names: HashMap<u32, String>,
    addresses: HashMap<String, u32>,
}

impl Symbols {
    pub fn new() -> Symbols {
        Symbols::default()
    }

    pub fn insert(&mut self, name: &str, address: u32) {
        self.names
            .entry(address)
            .or_insert_with(|| name.to_string());
        self.addresses.insert(name.to_string(), address);
    }

    pub fn name(&self, address: u32) -> Option<&str> {
        self.names.get(&address).map(String::as_str)
    }

    pub fn address(&self, name: &str) -> Option<u32> {
        self.addresses.get(name).copied()
    }

    pub fn len(&self) -> usize {
        self.addresses.len()
    }

    pub fn is_empty(&self) -> bool {
        self.addresses.is_empty()
    }

    pub fn extend(&mut self, other: Symbols) {
        for (name, address) in other.addresses {
            self.insert(&name, address);
        }
    }
}

pub fn parse_include(text: &str) -> Symbols {
    let mut symbols = Symbols::new();
    for line in text.lines() {
        let code = line.split(COMMENT).next().unwrap_or_default();
        if let Some((name, value)) = equate(code) {
            symbols.insert(name, value);
        }
    }
    symbols
}

fn equate(code: &str) -> Option<(&str, u32)> {
    let (name, value) = match code.split_once(":=").or_else(|| code.split_once('=')) {
        Some((name, value)) => (name.trim(), value.trim()),
        None => {
            let words: Vec<&str> = code.split_whitespace().collect();
            match words.as_slice() {
                [define, name, value] if define.eq_ignore_ascii_case("#define") => (*name, *value),
                [name, keyword, value]
                    if keyword.eq_ignore_ascii_case("equ")
                        || keyword.eq_ignore_ascii_case(".equ") =>
                {
                    (*name, *value)
                }
                _ => return None,
            }
        }
    };
    let name = name.trim_start_matches('?').trim_end_matches(':');
    let valid = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
    if !valid {
        return None;
    }
    Some((name, number(value)?))
}

fn number(text: &str) -> Option<u32> {
    let lower = text.to_ascii_lowercase();
    let (digits, radix) =
        if let Some(digits) = lower.strip_prefix('$').or_else(|| lower.strip_prefix("0x")) {
            (digits, HEX_RADIX)
        } else if let Some(digits) = lower.strip_suffix('h') {
            if !digits.starts_with(|c: char| c.is_ascii_digit()) {
                return None;
            }
            (digits, HEX_RADIX)
        } else {
            (lower.as_str(), DECIMAL_RADIX)
        };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    u32::from_str_radix(digits, radix).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const INCLUDE: &str = "\
;TI-84 Plus CE Include File
#define equ .equ
lcdWidth\t\tequ 320
_ClrScrn\t\tequ 0020814h
_PutS\t\t\tequ 00207C0h ; display a string
pixelShadow\t\tequ 0D031F6h
?userMem := $D1A881
flags EQU $D00080
plotSScreen = 0xD09466
ramCode: .equ 0D18C7Ch
expression equ _ClrScrn+4
#define LCD_BASE $E30200
";

    #[test]
    fn include_equates_parse_in_every_supported_syntax() {
        let symbols = parse_include(INCLUDE);
        assert_eq!(symbols.address("lcdWidth"), Some(320));
        assert_eq!(symbols.address("_ClrScrn"), Some(0x02_0814));
        assert_eq!(symbols.address("_PutS"), Some(0x02_07C0));
        assert_eq!(symbols.address("pixelShadow"), Some(0xD0_31F6));
        assert_eq!(symbols.address("userMem"), Some(0xD1_A881));
        assert_eq!(symbols.address("flags"), Some(0xD0_0080));
        assert_eq!(symbols.address("plotSScreen"), Some(0xD0_9466));
        assert_eq!(symbols.address("ramCode"), Some(0xD1_8C7C));
        assert_eq!(symbols.address("LCD_BASE"), Some(0xE3_0200));
        assert_eq!(symbols.address("expression"), None);
        assert_eq!(symbols.address("equ"), None);
        assert_eq!(symbols.name(0x02_0814), Some("_ClrScrn"));
    }

    #[test]
    fn first_name_for_an_address_wins() {
        let mut symbols = Symbols::new();
        symbols.insert("first", 0x1234);
        symbols.insert("second", 0x1234);
        assert_eq!(symbols.name(0x1234), Some("first"));
        assert_eq!(symbols.address("second"), Some(0x1234));
        assert_eq!(symbols.name(0x1235), None);
    }

    #[test]
    fn malformed_numbers_are_ignored() {
        for value in ["", "$", "h", "abh", "0x", "+5", "12z", "$fffffffff"] {
            assert_eq!(number(value), None, "{value}");
        }
    }

    #[test]
    fn reference_include_parses_when_present() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../networking/CEmu-lwIP-CE/tests/ti84pce.inc"
        );
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let symbols = parse_include(&text);
        assert_eq!(symbols.address("_ClrScrn"), Some(0x02_0814));
        assert_eq!(symbols.name(0x02_07C0), Some("_PutS"));
    }
}
