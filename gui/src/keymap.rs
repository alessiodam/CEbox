use gpui::Keystroke;

type Bindings = [(&'static str, &'static [&'static str])];

const SHIFT_PREFIX: &str = "shift-";
const CONTROL_PREFIX: &str = "ctrl-";
const PLAIN_PREFIX: &str = "plain-";

const CEMU: [(&str, &[&str]); 50] = [
    ("enter", &["enter"]),
    ("2nd", &["tab", ";"]),
    ("alpha", &["'"]),
    ("sto", &[">", "x"]),
    ("clear", &["escape"]),
    ("del", &["delete", "insert"]),
    ("math", &["=", "a"]),
    ("apps", &["pageup", "b"]),
    ("prgm", &["pagedown", "c"]),
    ("vars", &["<", "|"]),
    ("stat", &["end"]),
    ("mode", &["home", "backspace"]),
    ("xton", &["_"]),
    ("neg", &["~", "?"]),
    ("add", &["+", "\"", "add"]),
    ("sub", &["-", "]", "w", "subtract"]),
    ("mul", &["*", "[", "r", "multiply"]),
    ("div", &["/", "m", "divide"]),
    ("power", &["^", "h"]),
    ("square", &["@", "i"]),
    ("recip", &["\\", "d"]),
    ("ln", &["`", "s"]),
    ("log", &["!", "n"]),
    ("sin", &["$", "e"]),
    ("cos", &["%", "f"]),
    ("tan", &["&", "g"]),
    ("down", &["down"]),
    ("left", &["left"]),
    ("right", &["right"]),
    ("up", &["up"]),
    ("0", &["0", "space", " "]),
    ("1", &["1", "y"]),
    ("2", &["2", "z"]),
    ("3", &["3", "#"]),
    ("4", &["4", "t"]),
    ("5", &["5", "u"]),
    ("6", &["6", "v"]),
    ("7", &["7", "o"]),
    ("8", &["8", "p"]),
    ("9", &["9", "q"]),
    ("dot", &[".", ":", "decimal"]),
    ("comma", &[",", "j"]),
    ("lparen", &["(", "{", "k"]),
    ("rparen", &[")", "}", "l"]),
    ("yequ", &["f1"]),
    ("window", &["f2"]),
    ("zoom", &["f3"]),
    ("trace", &["f4"]),
    ("graph", &["f5"]),
    ("on", &["f12"]),
];

const TILEM: [(&str, &[&str]); 50] = [
    ("enter", &["enter"]),
    ("2nd", &["tab"]),
    ("alpha", &["'"]),
    ("sto", &[">", "<", "shift-x"]),
    ("clear", &["escape"]),
    ("del", &["delete", "backspace", "insert"]),
    ("math", &["f6", "plain-m", "shift-a"]),
    ("apps", &["f7", "plain-a", "shift-b"]),
    ("prgm", &["f8", "plain-p", "shift-c"]),
    ("vars", &["f9", "plain-r", "|"]),
    ("stat", &["f10", "plain-q"]),
    ("mode", &["f11", "plain-d"]),
    ("xton", &["plain-x"]),
    ("neg", &["~", "$", "?"]),
    ("add", &["+", "\"", "add"]),
    ("sub", &["-", "]", "shift-w", "subtract"]),
    ("mul", &["*", "[", "shift-r", "multiply"]),
    ("div", &["/", "plain-e", "shift-m", "divide"]),
    ("power", &["^", "#", "shift-h"]),
    ("square", &["ctrl-2", "shift-i"]),
    ("recip", &["ctrl-1", "\\", "shift-d"]),
    ("ln", &["plain-l", "shift-s"]),
    ("log", &["plain-o", "shift-n"]),
    ("sin", &["plain-s", "shift-e"]),
    ("cos", &["plain-c", "shift-f"]),
    ("tan", &["plain-t", "shift-g"]),
    ("down", &["down", "pagedown"]),
    ("left", &["left", "home"]),
    ("right", &["right", "end"]),
    ("up", &["up", "pageup"]),
    ("0", &["plain-0", "space", " "]),
    ("1", &["plain-1", "shift-y"]),
    ("2", &["plain-2", "shift-z"]),
    ("3", &["plain-3", "@"]),
    ("4", &["plain-4", "shift-t"]),
    ("5", &["plain-5", "shift-u"]),
    ("6", &["plain-6", "shift-v"]),
    ("7", &["plain-7", "plain-u", "shift-o"]),
    ("8", &["plain-8", "plain-v", "shift-p"]),
    ("9", &["plain-9", "plain-w", "shift-q"]),
    ("dot", &[".", "plain-i", ":", "decimal"]),
    ("comma", &[",", "&", "shift-j"]),
    ("lparen", &["(", "{", "shift-k"]),
    ("rparen", &[")", "}", "shift-l"]),
    ("yequ", &["f1", "plain-y"]),
    ("window", &["f2", "plain-n"]),
    ("zoom", &["f3", "plain-z"]),
    ("trace", &["f4", "plain-h"]),
    ("graph", &["f5", "plain-g"]),
    ("on", &["f12", "plain-f"]),
];

const WABBITEMU: [(&str, &[&str]); 48] = [
    ("enter", &["enter"]),
    ("sto", &["x"]),
    ("clear", &["backspace"]),
    ("del", &["delete"]),
    ("math", &["home", "a"]),
    ("apps", &["pageup", "b"]),
    ("prgm", &["pagedown", "c"]),
    ("vars", &["insert"]),
    ("stat", &["end"]),
    ("mode", &["escape"]),
    ("xton", &["="]),
    ("neg", &["-", "/"]),
    ("add", &["add"]),
    ("sub", &["subtract", "w"]),
    ("mul", &["multiply", "r"]),
    ("div", &["divide", "m"]),
    ("power", &["h"]),
    ("square", &["i"]),
    ("recip", &["d"]),
    ("ln", &["s"]),
    ("log", &["n"]),
    ("sin", &["e"]),
    ("cos", &["f"]),
    ("tan", &["g"]),
    ("down", &["down"]),
    ("left", &["left"]),
    ("right", &["right"]),
    ("up", &["up"]),
    ("0", &["0", "space"]),
    ("1", &["1", "y"]),
    ("2", &["2", "z"]),
    ("3", &["3"]),
    ("4", &["4", "t"]),
    ("5", &["5", "u"]),
    ("6", &["6", "v"]),
    ("7", &["7", "o"]),
    ("8", &["8", "p"]),
    ("9", &["9", "q"]),
    ("dot", &[".", "decimal"]),
    ("comma", &[",", "j"]),
    ("lparen", &["[", "k"]),
    ("rparen", &["]", "l"]),
    ("yequ", &["f1"]),
    ("window", &["f2"]),
    ("zoom", &["f3"]),
    ("trace", &["f4"]),
    ("graph", &["f5"]),
    ("on", &["f12"]),
];

const UNSHIFTED: [(&str, &str); 19] = [
    ("!", "1"),
    ("@", "2"),
    ("#", "3"),
    ("$", "4"),
    ("%", "5"),
    ("^", "6"),
    ("&", "7"),
    ("*", "8"),
    ("(", "9"),
    (")", "0"),
    ("_", "-"),
    ("+", "="),
    ("{", "["),
    ("}", "]"),
    ("<", ","),
    (">", "."),
    ("?", "/"),
    (":", ";"),
    ("\"", "'"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Preset {
    #[default]
    Cemu,
    Tilem,
    Wabbitemu,
}

pub const PRESETS: [Preset; 3] = [Preset::Cemu, Preset::Tilem, Preset::Wabbitemu];

impl Preset {
    pub fn name(self) -> &'static str {
        match self {
            Preset::Cemu => "CEmu",
            Preset::Tilem => "TilEm",
            Preset::Wabbitemu => "Wabbitemu",
        }
    }

    pub fn from_name(name: &str) -> Option<Preset> {
        PRESETS
            .into_iter()
            .find(|preset| preset.name().eq_ignore_ascii_case(name))
    }

    fn bindings(self) -> &'static Bindings {
        match self {
            Preset::Cemu => &CEMU,
            Preset::Tilem => &TILEM,
            Preset::Wabbitemu => &WABBITEMU,
        }
    }

    pub fn shift_key(self) -> Option<&'static str> {
        (self == Preset::Wabbitemu).then_some("2nd")
    }

    pub fn control_key(self) -> Option<&'static str> {
        (self == Preset::Wabbitemu).then_some("alpha")
    }
}

fn find(bindings: &'static Bindings, wanted: impl Fn(&str) -> bool) -> Option<&'static str> {
    bindings
        .iter()
        .find(|(_, hosts)| hosts.iter().any(|host| wanted(host)))
        .map(|(name, _)| *name)
}

fn modified(keystroke: &Keystroke, host: &str) -> bool {
    let modifiers = keystroke.modifiers;
    let key = keystroke.key.as_str();
    if let Some(rest) = host.strip_prefix(SHIFT_PREFIX) {
        rest == key && modifiers.shift
    } else if let Some(rest) = host.strip_prefix(CONTROL_PREFIX) {
        rest == key && modifiers.control
    } else if let Some(rest) = host.strip_prefix(PLAIN_PREFIX) {
        rest == key && !modifiers.shift && !modifiers.control
    } else {
        false
    }
}

pub fn calculator_key(preset: Preset, keystroke: &Keystroke) -> Option<&'static str> {
    let bindings = preset.bindings();
    let key = keystroke.key.to_lowercase();
    if preset.shift_key().is_some() {
        let unshifted = UNSHIFTED
            .iter()
            .find(|(shifted, _)| *shifted == key)
            .map_or(key.as_str(), |(_, plain)| *plain);
        return find(bindings, |host| host == key)
            .or_else(|| find(bindings, |host| host == unshifted));
    }
    let character = keystroke
        .key_char
        .as_deref()
        .filter(|character| character.chars().count() == 1)
        .map(str::to_lowercase);
    find(bindings, |host| modified(keystroke, host))
        .or_else(|| character.and_then(|character| find(bindings, |host| host == character)))
        .or_else(|| find(bindings, |host| host == key))
}

#[cfg(test)]
mod tests {
    use gpui::Modifiers;

    use super::*;

    fn stroke(key: &str, character: Option<&str>, shift: bool, control: bool) -> Keystroke {
        Keystroke {
            modifiers: Modifiers {
                shift,
                control,
                ..Modifiers::default()
            },
            key: key.to_string(),
            key_char: character.map(str::to_string),
        }
    }

    #[test]
    fn maps_named_and_shifted_keys() {
        let cemu = Preset::Cemu;
        assert_eq!(
            calculator_key(cemu, &stroke("enter", None, false, false)),
            Some("enter")
        );
        assert_eq!(
            calculator_key(cemu, &stroke("@", Some("@"), false, false)),
            Some("square")
        );
        assert_eq!(
            calculator_key(cemu, &stroke("a", Some("A"), true, false)),
            Some("math")
        );
        assert_eq!(
            calculator_key(cemu, &stroke("f12", None, false, false)),
            Some("on")
        );
        assert_eq!(
            calculator_key(cemu, &stroke("f9", None, false, false)),
            None
        );
    }

    #[test]
    fn tilem_tells_shifted_letters_and_control_digits_apart() {
        let tilem = Preset::Tilem;
        assert_eq!(
            calculator_key(tilem, &stroke("a", Some("a"), false, false)),
            Some("apps")
        );
        assert_eq!(
            calculator_key(tilem, &stroke("a", Some("A"), true, false)),
            Some("math")
        );
        assert_eq!(
            calculator_key(tilem, &stroke("2", None, false, true)),
            Some("square")
        );
        assert_eq!(
            calculator_key(tilem, &stroke("2", Some("2"), false, false)),
            Some("2")
        );
        assert_eq!(
            calculator_key(tilem, &stroke("@", Some("@"), false, false)),
            Some("3")
        );
        assert_eq!(
            calculator_key(tilem, &stroke("f6", None, false, false)),
            Some("math")
        );
    }

    #[test]
    fn wabbitemu_reads_digits_under_shift_and_keypad_operators() {
        let wabbitemu = Preset::Wabbitemu;
        assert_eq!(
            calculator_key(wabbitemu, &stroke("!", Some("!"), false, false)),
            Some("1")
        );
        assert_eq!(
            calculator_key(wabbitemu, &stroke("add", None, false, false)),
            Some("add")
        );
        assert_eq!(
            calculator_key(wabbitemu, &stroke("-", Some("-"), false, false)),
            Some("neg")
        );
        assert_eq!(wabbitemu.shift_key(), Some("2nd"));
        assert_eq!(Preset::from_name("tilem"), Some(Preset::Tilem));
    }
}
