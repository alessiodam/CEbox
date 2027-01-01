use std::fmt;

use crate::{calc::Calc, disassembler::Symbols};

const MAX_LENGTH: usize = 512;
const MAX_NODES: usize = 256;
const MAX_DEPTH: usize = 32;
const ADDRESS_MASK: i64 = 0xFF_FFFF;
const ARM_ADDRESS_MASK: i64 = 0xFFFF_FFFF;
const BYTE_BITS: u32 = 8;
const MAX_SHIFT: i64 = 63;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Register {
    A,
    F,
    B,
    C,
    D,
    E,
    H,
    L,
    I,
    R,
    Af,
    Bc,
    De,
    Hl,
    Ix,
    Iy,
    Ixh,
    Ixl,
    Iyh,
    Iyl,
    Sp,
    Spl,
    Sps,
    Pc,
    Mbase,
    AlternateAf,
    AlternateBc,
    AlternateDe,
    AlternateHl,
    Arm(u8),
    ArmStatus,
}

const REGISTERS: [(&str, Register); 46] = [
    ("a", Register::A),
    ("f", Register::F),
    ("b", Register::B),
    ("c", Register::C),
    ("d", Register::D),
    ("e", Register::E),
    ("h", Register::H),
    ("l", Register::L),
    ("i", Register::I),
    ("r", Register::R),
    ("af", Register::Af),
    ("bc", Register::Bc),
    ("de", Register::De),
    ("hl", Register::Hl),
    ("ix", Register::Ix),
    ("iy", Register::Iy),
    ("ixh", Register::Ixh),
    ("ixl", Register::Ixl),
    ("iyh", Register::Iyh),
    ("iyl", Register::Iyl),
    ("sp", Register::Sp),
    ("spl", Register::Spl),
    ("sps", Register::Sps),
    ("pc", Register::Pc),
    ("mb", Register::Mbase),
    ("af'", Register::AlternateAf),
    ("bc'", Register::AlternateBc),
    ("de'", Register::AlternateDe),
    ("hl'", Register::AlternateHl),
    ("arm_r0", Register::Arm(0)),
    ("arm_r1", Register::Arm(1)),
    ("arm_r2", Register::Arm(2)),
    ("arm_r3", Register::Arm(3)),
    ("arm_r4", Register::Arm(4)),
    ("arm_r5", Register::Arm(5)),
    ("arm_r6", Register::Arm(6)),
    ("arm_r7", Register::Arm(7)),
    ("arm_r8", Register::Arm(8)),
    ("arm_r9", Register::Arm(9)),
    ("arm_r10", Register::Arm(10)),
    ("arm_r11", Register::Arm(11)),
    ("arm_r12", Register::Arm(12)),
    ("arm_sp", Register::Arm(13)),
    ("arm_lr", Register::Arm(14)),
    ("arm_pc", Register::Arm(15)),
    ("arm_psr", Register::ArmStatus),
];

const FLAGS: [(&str, u8); 6] = [
    ("f.s", 0x80),
    ("f.z", 0x40),
    ("f.h", 0x10),
    ("f.pv", 0x04),
    ("f.n", 0x02),
    ("f.c", 0x01),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Special {
    Hits,
    Cycles,
    Instructions,
    Frames,
    Adl,
    Halted,
    Value,
    Address,
    ArmCycles,
}

const SPECIALS: [(&str, Special); 9] = [
    ("hits", Special::Hits),
    ("cycles", Special::Cycles),
    ("instructions", Special::Instructions),
    ("frames", Special::Frames),
    ("adl", Special::Adl),
    ("halted", Special::Halted),
    ("value", Special::Value),
    ("address", Special::Address),
    ("arm_cycles", Special::ArmCycles),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unary {
    Negate,
    Not,
    Invert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Binary {
    Or,
    And,
    BitOr,
    BitXor,
    BitAnd,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    ShiftLeft,
    ShiftRight,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

const BINARY: [(&str, Binary, u8); 18] = [
    ("||", Binary::Or, 1),
    ("&&", Binary::And, 2),
    ("==", Binary::Equal, 6),
    ("!=", Binary::NotEqual, 6),
    ("<=", Binary::LessEqual, 7),
    (">=", Binary::GreaterEqual, 7),
    ("<<", Binary::ShiftLeft, 8),
    (">>", Binary::ShiftRight, 8),
    ("|", Binary::BitOr, 3),
    ("^", Binary::BitXor, 4),
    ("&", Binary::BitAnd, 5),
    ("<", Binary::Less, 7),
    (">", Binary::Greater, 7),
    ("+", Binary::Add, 9),
    ("-", Binary::Subtract, 9),
    ("*", Binary::Multiply, 10),
    ("/", Binary::Divide, 10),
    ("%", Binary::Remainder, 10),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Node {
    Number(i64),
    Register(Register),
    Flag(u8),
    Special(Special),
    Memory(u8),
    ArmMemory(u8),
    Unary(Unary),
    Binary(Binary),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expression {
    text: String,
    nodes: Vec<Node>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub hits: u64,
    pub value: u32,
    pub address: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ExpressionError {
    pub position: usize,
    pub message: String,
}

impl fmt::Display for ExpressionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} at column {}",
            self.message,
            self.position + 1
        )
    }
}

impl std::error::Error for ExpressionError {}

struct Parser<'a> {
    text: &'a [u8],
    position: usize,
    symbols: &'a Symbols,
    nodes: Vec<Node>,
    depth: usize,
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' || byte == b'\''
}

impl Parser<'_> {
    fn error(&self, message: impl Into<String>) -> ExpressionError {
        ExpressionError {
            position: self.position,
            message: message.into(),
        }
    }

    fn skip_space(&mut self) {
        while self
            .text
            .get(self.position)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.position += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_space();
        self.text.get(self.position).copied()
    }

    fn push(&mut self, node: Node) -> Result<(), ExpressionError> {
        if self.nodes.len() == MAX_NODES {
            return Err(self.error("the expression is too long"));
        }
        self.nodes.push(node);
        Ok(())
    }

    fn word(&mut self) -> String {
        let start = self.position;
        while self.text.get(self.position).copied().is_some_and(is_word) {
            self.position += 1;
        }
        String::from_utf8_lossy(&self.text[start..self.position]).into_owned()
    }

    fn number(&mut self, radix: u32, digits: &str) -> Result<i64, ExpressionError> {
        i64::from_str_radix(digits, radix)
            .ok()
            .filter(|value| *value >= 0)
            .ok_or_else(|| self.error(format!("{digits:?} is not a number")))
    }

    fn expect(&mut self, wanted: u8) -> Result<(), ExpressionError> {
        if self.peek() == Some(wanted) {
            self.position += 1;
            Ok(())
        } else {
            Err(self.error(format!("expected '{}'", char::from(wanted))))
        }
    }

    fn memory(&mut self, node: Node) -> Result<(), ExpressionError> {
        self.expect(b'[')?;
        self.expression(0)?;
        self.expect(b']')?;
        self.push(node)
    }

    fn name(&mut self) -> Result<(), ExpressionError> {
        let start = self.position;
        let word = self.word();
        let lower = word.to_ascii_lowercase();
        if (lower == "w" || lower == "l") && self.peek() == Some(b'[') {
            return self.memory(Node::Memory(if lower == "w" { 2 } else { 3 }));
        }
        let arm_width = match lower.as_str() {
            "arm" => Some(1),
            "armw" => Some(2),
            "arml" => Some(4),
            _ => None,
        };
        if let Some(width) = arm_width
            && self.peek() == Some(b'[')
        {
            return self.memory(Node::ArmMemory(width));
        }
        if let Some((_, register)) = REGISTERS.iter().find(|(name, _)| *name == lower) {
            return self.push(Node::Register(*register));
        }
        if let Some((_, mask)) = FLAGS.iter().find(|(name, _)| *name == lower) {
            return self.push(Node::Flag(*mask));
        }
        if let Some((_, special)) = SPECIALS.iter().find(|(name, _)| *name == lower) {
            return self.push(Node::Special(*special));
        }
        match self.symbols.address(&word) {
            Some(address) => self.push(Node::Number(i64::from(address))),
            None => {
                self.position = start;
                Err(self.error(format!("unknown name {word:?}")))
            }
        }
    }

    fn primary(&mut self) -> Result<(), ExpressionError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error("the expression nests too deeply"));
        }
        let result = match self.peek() {
            None => Err(self.error("expected a value")),
            Some(b'(') => {
                self.position += 1;
                self.expression(0)?;
                self.expect(b')')
            }
            Some(b'[') => self.memory(Node::Memory(1)),
            Some(operator @ (b'-' | b'!' | b'~')) => {
                self.position += 1;
                self.primary()?;
                self.push(Node::Unary(match operator {
                    b'-' => Unary::Negate,
                    b'!' => Unary::Not,
                    _ => Unary::Invert,
                }))
            }
            Some(b'$') => {
                self.position += 1;
                let digits = self.word();
                let value = self.number(16, &digits)?;
                self.push(Node::Number(value))
            }
            Some(b'%') => {
                self.position += 1;
                let digits = self.word();
                let value = self.number(2, &digits)?;
                self.push(Node::Number(value))
            }
            Some(digit) if digit.is_ascii_digit() => {
                let word = self.word();
                let value = match word.strip_prefix("0x").or(word.strip_prefix("0X")) {
                    Some(hex) => self.number(16, hex)?,
                    None => self.number(10, &word)?,
                };
                self.push(Node::Number(value))
            }
            Some(byte) if is_word(byte) => self.name(),
            Some(byte) => Err(self.error(format!("unexpected '{}'", char::from(byte)))),
        };
        self.depth -= 1;
        result
    }

    fn operator(&mut self) -> Option<(Binary, u8, usize)> {
        self.skip_space();
        let rest = &self.text[self.position..];
        BINARY
            .iter()
            .find(|(symbol, _, _)| rest.starts_with(symbol.as_bytes()))
            .map(|(symbol, binary, precedence)| (*binary, *precedence, symbol.len()))
    }

    fn expression(&mut self, minimum: u8) -> Result<(), ExpressionError> {
        self.primary()?;
        while let Some((binary, precedence, length)) = self.operator() {
            if precedence <= minimum {
                break;
            }
            self.position += length;
            self.expression(precedence)?;
            self.push(Node::Binary(binary))?;
        }
        Ok(())
    }
}

fn truth(value: bool) -> i64 {
    i64::from(value)
}

fn apply(binary: Binary, left: i64, right: i64) -> i64 {
    match binary {
        Binary::Or => truth(left != 0 || right != 0),
        Binary::And => truth(left != 0 && right != 0),
        Binary::BitOr => left | right,
        Binary::BitXor => left ^ right,
        Binary::BitAnd => left & right,
        Binary::Equal => truth(left == right),
        Binary::NotEqual => truth(left != right),
        Binary::Less => truth(left < right),
        Binary::LessEqual => truth(left <= right),
        Binary::Greater => truth(left > right),
        Binary::GreaterEqual => truth(left >= right),
        Binary::ShiftLeft => left.wrapping_shl(right.clamp(0, MAX_SHIFT) as u32),
        Binary::ShiftRight => left.wrapping_shr(right.clamp(0, MAX_SHIFT) as u32),
        Binary::Add => left.wrapping_add(right),
        Binary::Subtract => left.wrapping_sub(right),
        Binary::Multiply => left.wrapping_mul(right),
        Binary::Divide => left.checked_div(right).unwrap_or(0),
        Binary::Remainder => left.checked_rem(right).unwrap_or(0),
    }
}

fn register(calc: &Calc, register: Register) -> i64 {
    let cpu = &calc.cpu;
    let value = match register {
        Register::A => u32::from(cpu.a),
        Register::F => u32::from(cpu.f),
        Register::B => cpu.bc >> BYTE_BITS & 0xFF,
        Register::C => cpu.bc & 0xFF,
        Register::D => cpu.de >> BYTE_BITS & 0xFF,
        Register::E => cpu.de & 0xFF,
        Register::H => cpu.hl() >> BYTE_BITS & 0xFF,
        Register::L => cpu.hl() & 0xFF,
        Register::I => u32::from(cpu.i),
        Register::R => u32::from(cpu.r),
        Register::Af => u32::from(cpu.af()),
        Register::Bc => cpu.bc,
        Register::De => cpu.de,
        Register::Hl => cpu.hl(),
        Register::Ix => cpu.ix(),
        Register::Iy => cpu.iy(),
        Register::Ixh => cpu.ix() >> BYTE_BITS & 0xFF,
        Register::Ixl => cpu.ix() & 0xFF,
        Register::Iyh => cpu.iy() >> BYTE_BITS & 0xFF,
        Register::Iyl => cpu.iy() & 0xFF,
        Register::Sp if cpu.adl => cpu.spl,
        Register::Sp => u32::from(cpu.sps),
        Register::Spl => cpu.spl,
        Register::Sps => u32::from(cpu.sps),
        Register::Pc => cpu.pc,
        Register::Mbase => u32::from(cpu.mbase),
        Register::AlternateAf => u32::from(cpu.alternate_af),
        Register::AlternateBc => cpu.alternate_bc,
        Register::AlternateDe => cpu.alternate_de,
        Register::AlternateHl => cpu.alternate_hl(),
        Register::Arm(index) => calc
            .coprocessor
            .as_ref()
            .map_or(0, |chip| chip.cpu.register(usize::from(index))),
        Register::ArmStatus => calc
            .coprocessor
            .as_ref()
            .map_or(0, |chip| chip.cpu.status()),
    };
    i64::from(value)
}

fn special(calc: &Calc, special: Special, context: Context) -> i64 {
    match special {
        Special::Hits => context.hits as i64,
        Special::Cycles => calc.schedule.total_cycles() as i64,
        Special::Instructions => calc.instructions as i64,
        Special::Frames => calc.frames as i64,
        Special::Adl => truth(calc.cpu.adl),
        Special::Halted => truth(calc.cpu.halted),
        Special::Value => i64::from(context.value),
        Special::Address => i64::from(context.address),
        Special::ArmCycles => calc
            .coprocessor
            .as_ref()
            .map_or(0, |chip| chip.cycles as i64),
    }
}

impl Expression {
    pub fn parse(text: &str, symbols: &Symbols) -> Result<Expression, ExpressionError> {
        if text.len() > MAX_LENGTH {
            return Err(ExpressionError {
                position: MAX_LENGTH,
                message: format!("the expression is longer than {MAX_LENGTH} characters"),
            });
        }
        let mut parser = Parser {
            text: text.as_bytes(),
            position: 0,
            symbols,
            nodes: Vec::new(),
            depth: 0,
        };
        parser.expression(0)?;
        if parser.peek().is_some() {
            return Err(parser.error("unexpected text after the expression"));
        }
        Ok(Expression {
            text: text.trim().to_string(),
            nodes: parser.nodes,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn evaluate(&self, calc: &Calc, context: Context) -> i64 {
        let mut stack = [0i64; MAX_NODES];
        let mut top = 0usize;
        for node in &self.nodes {
            let value = match *node {
                Node::Number(value) => value,
                Node::Register(name) => register(calc, name),
                Node::Flag(mask) => truth(calc.cpu.f & mask != 0),
                Node::Special(name) => special(calc, name, context),
                Node::Memory(width) => {
                    top -= 1;
                    let address = (stack[top] & ADDRESS_MASK) as u32;
                    (0..u32::from(width)).fold(0, |value, offset| {
                        value
                            | i64::from(calc.peek(address.wrapping_add(offset)))
                                << (offset * BYTE_BITS)
                    })
                }
                Node::ArmMemory(width) => {
                    top -= 1;
                    let address = (stack[top] & ARM_ADDRESS_MASK) as u32;
                    (0..u32::from(width)).fold(0, |value, offset| {
                        let byte = calc
                            .coprocessor
                            .as_ref()
                            .and_then(|chip| chip.peek(address.wrapping_add(offset)))
                            .unwrap_or(0);
                        value | i64::from(byte) << (offset * BYTE_BITS)
                    })
                }
                Node::Unary(operator) => {
                    top -= 1;
                    let operand = stack[top];
                    match operator {
                        Unary::Negate => operand.wrapping_neg(),
                        Unary::Not => truth(operand == 0),
                        Unary::Invert => !operand,
                    }
                }
                Node::Binary(operator) => {
                    top -= 2;
                    apply(operator, stack[top], stack[top + 1])
                }
            };
            stack[top] = value;
            top += 1;
        }
        if top == 0 { 0 } else { stack[top - 1] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calc() -> Calc {
        let mut calc = Calc::new(&[0xFF; 0x100]).unwrap();
        calc.cpu.a = 5;
        calc.cpu.bc = 0x12_3456;
        calc.cpu.index[0] = 0xD0_0000;
        calc.cpu.f = 0x41;
        calc.poke(0xD0_0000, 0x34);
        calc.poke(0xD0_0001, 0x12);
        calc.poke(0xD0_0002, 0xAB);
        calc
    }

    fn value(text: &str) -> i64 {
        let mut symbols = Symbols::new();
        symbols.insert("userMem", 0xD1_A881);
        Expression::parse(text, &symbols)
            .unwrap()
            .evaluate(&calc(), Context::default())
    }

    #[test]
    fn registers_memory_and_flags_evaluate() {
        assert_eq!(value("a"), 5);
        assert_eq!(value("b"), 0x34);
        assert_eq!(value("C"), 0x56);
        assert_eq!(value("[hl]"), 0x34);
        assert_eq!(value("w[hl]"), 0x1234);
        assert_eq!(value("l[hl]"), 0xAB_1234);
        assert_eq!(value("f.z && f.c && !f.s"), 1);
        assert_eq!(value("userMem"), 0xD1_A881);
    }

    #[test]
    fn operators_follow_c_precedence() {
        assert_eq!(value("1 + 2 * 3"), 7);
        assert_eq!(value("(1 + 2) * 3"), 9);
        assert_eq!(value("$10 | 1 == 1"), 0x11);
        assert_eq!(value("a == 5 && bc > 0x123455 || 0"), 1);
        assert_eq!(value("-1 + %101"), 4);
        assert_eq!(value("1 << 4 >> 2"), 4);
        assert_eq!(value("7 / 0 + 7 % 0"), 0);
        assert_eq!(value("~0 & $FF"), 0xFF);
    }

    #[test]
    fn mistakes_name_the_column() {
        let symbols = Symbols::new();
        let error = Expression::parse("a == nosuch", &symbols).unwrap_err();
        assert_eq!(error.to_string(), "unknown name \"nosuch\" at column 6");
        assert!(Expression::parse("(a", &symbols).is_err());
        assert!(Expression::parse("a b", &symbols).is_err());
        assert!(Expression::parse("[hl", &symbols).is_err());
        assert!(Expression::parse(&"(".repeat(100), &symbols).is_err());
        assert!(Expression::parse(&"1+".repeat(300), &symbols).is_err());
        assert!(Expression::parse("", &symbols).is_err());
    }

    #[test]
    fn hostile_expressions_never_panic() {
        let symbols = Symbols::new();
        let calc = calc();
        let mut texts = vec![
            "-".repeat(MAX_LENGTH - 1) + "1",
            "!~".repeat(MAX_LENGTH / 2),
            "[".repeat(MAX_DEPTH) + &"]".repeat(MAX_DEPTH),
            "l[".repeat(MAX_DEPTH + 1) + "0" + &"]".repeat(MAX_DEPTH + 1),
            "1<<99999999999999999999".to_string(),
            "0x".to_string(),
            "1/0 + 1%0 + (-9223372036854775807-1)/-1".to_string(),
            "\u{0}\u{FFFF}é€".to_string(),
        ];
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        for _ in 0..2000 {
            let length = (seed % 40) as usize;
            let text: String = (0..length)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    b"ab()[]+-*/%<>=!&|^~ 0123456789xhlspcl,."[(seed % 39) as usize] as char
                })
                .collect();
            texts.push(text);
        }
        for text in texts {
            if let Ok(expression) = Expression::parse(&text, &symbols) {
                let _ = expression.evaluate(&calc, Context::default());
            }
        }
    }
}
