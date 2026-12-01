use std::fmt;

const ALPHA_KEYS: [(char, &str); 30] = [
    ('A', "math"),
    ('B', "apps"),
    ('C', "prgm"),
    ('D', "recip"),
    ('E', "sin"),
    ('F', "cos"),
    ('G', "tan"),
    ('H', "power"),
    ('I', "square"),
    ('J', "comma"),
    ('K', "lparen"),
    ('L', "rparen"),
    ('M', "div"),
    ('N', "log"),
    ('O', "7"),
    ('P', "8"),
    ('Q', "9"),
    ('R', "mul"),
    ('S', "ln"),
    ('T', "4"),
    ('U', "5"),
    ('V', "6"),
    ('W', "sub"),
    ('X', "sto"),
    ('Y', "1"),
    ('Z', "2"),
    ('θ', "3"),
    (' ', "0"),
    (':', "dot"),
    ('"', "add"),
];

const PLAIN_KEYS: [(char, &str); 12] = [
    ('+', "add"),
    ('-', "sub"),
    ('*', "mul"),
    ('/', "div"),
    ('^', "power"),
    ('(', "lparen"),
    (')', "rparen"),
    ('.', "dot"),
    (',', "comma"),
    ('\n', "enter"),
    ('→', "sto"),
    ('~', "neg"),
];

#[derive(Debug, PartialEq, Eq)]
pub struct UntypableCharacter(pub char);

impl fmt::Display for UntypableCharacter {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "{:?} cannot be typed, use digits, uppercase letters, space, + - * / ^ ( ) . , : \" ~ \u{2192} and newline",
            self.0
        )
    }
}

impl std::error::Error for UntypableCharacter {}

pub fn keys_for(text: &str) -> Result<Vec<String>, UntypableCharacter> {
    let mut keys = Vec::new();
    for character in text.chars() {
        if character.is_ascii_digit() {
            keys.push(character.to_string());
        } else if let Some((_, key)) = PLAIN_KEYS.iter().find(|(plain, _)| *plain == character) {
            keys.push((*key).to_string());
        } else if let Some((_, key)) = ALPHA_KEYS.iter().find(|(letter, _)| *letter == character) {
            keys.push("alpha".to_string());
            keys.push((*key).to_string());
        } else {
            return Err(UntypableCharacter(character));
        }
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use cebox_core::find_key;

    use super::*;

    #[test]
    fn text_becomes_key_presses() {
        assert_eq!(keys_for("2+2\n").unwrap(), ["2", "add", "2", "enter"]);
        assert_eq!(keys_for("5→A").unwrap(), ["5", "sto", "alpha", "math"]);
        assert_eq!(keys_for("a"), Err(UntypableCharacter('a')));
    }

    #[test]
    fn every_mapped_key_exists() {
        for (_, key) in ALPHA_KEYS.iter().chain(PLAIN_KEYS.iter()) {
            assert!(find_key(key).is_some(), "{key}");
        }
    }
}
