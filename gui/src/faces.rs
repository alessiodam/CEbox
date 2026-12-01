#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Function,
    Dark,
    Light,
    Second,
    Alpha,
}

#[derive(Clone, Copy)]
pub struct Face {
    pub name: &'static str,
    pub label: &'static str,
    pub second: &'static str,
    pub alpha: &'static str,
    pub tone: Tone,
}

const fn face(
    name: &'static str,
    label: &'static str,
    second: &'static str,
    alpha: &'static str,
    tone: Tone,
) -> Face {
    Face {
        name,
        label,
        second,
        alpha,
        tone,
    }
}

pub const FUNCTION_ROW: [Face; 5] = [
    face("yequ", "y=", "stat plot", "f1", Tone::Function),
    face("window", "window", "tblset", "f2", Tone::Function),
    face("zoom", "zoom", "format", "f3", Tone::Function),
    face("trace", "trace", "calc", "f4", Tone::Function),
    face("graph", "graph", "table", "f5", Tone::Function),
];

pub const CONTROL_ROWS: [[Face; 3]; 2] = [
    [
        face("2nd", "2nd", "", "", Tone::Second),
        face("mode", "mode", "quit", "", Tone::Dark),
        face("del", "del", "ins", "", Tone::Dark),
    ],
    [
        face("alpha", "alpha", "A-lock", "", Tone::Alpha),
        face("xton", "X,T,\u{3b8},n", "link", "", Tone::Dark),
        face("stat", "stat", "list", "", Tone::Dark),
    ],
];

pub const MAIN_ROWS: [[Face; 5]; 7] = [
    [
        face("math", "math", "test", "A", Tone::Dark),
        face("apps", "apps", "angle", "B", Tone::Dark),
        face("prgm", "prgm", "draw", "C", Tone::Dark),
        face("vars", "vars", "distr", "", Tone::Dark),
        face("clear", "clear", "", "", Tone::Dark),
    ],
    [
        face("recip", "x\u{207b}\u{b9}", "matrix", "D", Tone::Dark),
        face("sin", "sin", "sin\u{207b}\u{b9}", "E", Tone::Dark),
        face("cos", "cos", "cos\u{207b}\u{b9}", "F", Tone::Dark),
        face("tan", "tan", "tan\u{207b}\u{b9}", "G", Tone::Dark),
        face("power", "^", "\u{3c0}", "H", Tone::Dark),
    ],
    [
        face("square", "x\u{b2}", "\u{221a}", "I", Tone::Dark),
        face("comma", ",", "EE", "J", Tone::Dark),
        face("lparen", "(", "{", "K", Tone::Dark),
        face("rparen", ")", "}", "L", Tone::Dark),
        face("div", "\u{f7}", "e", "M", Tone::Dark),
    ],
    [
        face("log", "log", "10^x", "N", Tone::Dark),
        face("7", "7", "u", "O", Tone::Light),
        face("8", "8", "v", "P", Tone::Light),
        face("9", "9", "w", "Q", Tone::Light),
        face("mul", "\u{d7}", "[", "R", Tone::Dark),
    ],
    [
        face("ln", "ln", "e^x", "S", Tone::Dark),
        face("4", "4", "L4", "T", Tone::Light),
        face("5", "5", "L5", "U", Tone::Light),
        face("6", "6", "L6", "V", Tone::Light),
        face("sub", "\u{2212}", "]", "W", Tone::Dark),
    ],
    [
        face("sto", "sto\u{2192}", "rcl", "X", Tone::Dark),
        face("1", "1", "L1", "Y", Tone::Light),
        face("2", "2", "L2", "Z", Tone::Light),
        face("3", "3", "L3", "\u{3b8}", Tone::Light),
        face("add", "+", "mem", "\"", Tone::Dark),
    ],
    [
        face("on", "on", "off", "", Tone::Dark),
        face("0", "0", "catalog", "\u{2423}", Tone::Light),
        face("dot", ".", "i", ":", Tone::Light),
        face("neg", "(\u{2212})", "ans", "?", Tone::Light),
        face("enter", "enter", "entry", "solve", Tone::Dark),
    ],
];
