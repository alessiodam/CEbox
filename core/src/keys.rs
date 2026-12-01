#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    pub name: &'static str,
    pub label: &'static str,
    pub row: usize,
    pub column: usize,
}

const fn key(name: &'static str, label: &'static str, row: usize, column: usize) -> Key {
    Key {
        name,
        label,
        row,
        column,
    }
}

pub const KEYS: [Key; 50] = [
    key("graph", "graph", 1, 0),
    key("trace", "trace", 1, 1),
    key("zoom", "zoom", 1, 2),
    key("window", "window", 1, 3),
    key("yequ", "y=", 1, 4),
    key("2nd", "2nd", 1, 5),
    key("mode", "mode", 1, 6),
    key("del", "del", 1, 7),
    key("on", "on", 2, 0),
    key("sto", "sto\u{2192}", 2, 1),
    key("ln", "ln", 2, 2),
    key("log", "log", 2, 3),
    key("square", "x\u{b2}", 2, 4),
    key("recip", "x\u{207b}\u{b9}", 2, 5),
    key("math", "math", 2, 6),
    key("alpha", "alpha", 2, 7),
    key("0", "0", 3, 0),
    key("1", "1", 3, 1),
    key("4", "4", 3, 2),
    key("7", "7", 3, 3),
    key("comma", ",", 3, 4),
    key("sin", "sin", 3, 5),
    key("apps", "apps", 3, 6),
    key("xton", "X,T,\u{3b8},n", 3, 7),
    key("dot", ".", 4, 0),
    key("2", "2", 4, 1),
    key("5", "5", 4, 2),
    key("8", "8", 4, 3),
    key("lparen", "(", 4, 4),
    key("cos", "cos", 4, 5),
    key("prgm", "prgm", 4, 6),
    key("stat", "stat", 4, 7),
    key("neg", "(\u{2212})", 5, 0),
    key("3", "3", 5, 1),
    key("6", "6", 5, 2),
    key("9", "9", 5, 3),
    key("rparen", ")", 5, 4),
    key("tan", "tan", 5, 5),
    key("vars", "vars", 5, 6),
    key("enter", "enter", 6, 0),
    key("add", "+", 6, 1),
    key("sub", "\u{2212}", 6, 2),
    key("mul", "\u{d7}", 6, 3),
    key("div", "\u{f7}", 6, 4),
    key("power", "^", 6, 5),
    key("clear", "clear", 6, 6),
    key("down", "\u{2193}", 7, 0),
    key("left", "\u{2190}", 7, 1),
    key("right", "\u{2192}", 7, 2),
    key("up", "\u{2191}", 7, 3),
];

pub fn find_key(name: &str) -> Option<Key> {
    KEYS.iter()
        .copied()
        .find(|key| key.name.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_a_unique_position_and_name() {
        for (index, first) in KEYS.iter().enumerate() {
            for second in &KEYS[index + 1..] {
                assert_ne!((first.row, first.column), (second.row, second.column));
                assert_ne!(first.name, second.name);
            }
        }
        assert_eq!(
            find_key("ENTER").map(|key| (key.row, key.column)),
            Some((6, 0))
        );
    }
}
