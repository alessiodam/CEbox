mod base;
mod decoder;
mod extended;
mod flow;
mod symbols;

pub use symbols::{Symbols, parse_include};

use crate::disassembler::decoder::Decoder;

const ADDRESS_MASK: u32 = 0xFF_FFFF;
const SHORT_MASK: u32 = 0xFFFF;
const BANK_MASK: u32 = 0xFF_0000;
const SUFFIXES: [(u8, &str); 4] = [(0x40, "sis"), (0x49, "lis"), (0x52, "sil"), (0x5B, "lil")];
const SUFFIX_LONG_DATA: u8 = 1;
const SUFFIX_LONG_INSTRUCTION: u8 = 2;
const PREFIX_IX: u8 = 0xDD;
const PREFIX_IY: u8 = 0xFD;
const SYMBOL_IMMEDIATE_MINIMUM: u32 = 0x1_0000;
const SYMBOL_TARGET_MINIMUM: u32 = 0x100;
const BYTE_DIGITS: usize = 2;
const SHORT_DIGITS: usize = 4;
const LONG_DIGITS: usize = 6;
const TRAP: &str = "trap";

const REGISTERS: [&str; 8] = ["b", "c", "d", "e", "h", "l", "(hl)", "a"];
const PAIRS: [&str; 4] = ["bc", "de", "hl", "sp"];
const CONDITIONS: [&str; 8] = ["nz", "z", "nc", "c", "po", "pe", "p", "m"];
const ARITHMETIC: [&str; 8] = ["add", "adc", "sub", "sbc", "and", "xor", "or", "cp"];
const REGISTER_H: usize = 4;
const REGISTER_L: usize = 5;
const REGISTER_MEMORY: usize = 6;
const REGISTER_A: usize = 7;
const PAIR_INDEX: usize = 2;
const PAIR_LAST: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Normal,
    Jump(Option<u32>),
    Call(Option<u32>),
    Return,
    Restart(u32),
    Halt,
    Trap,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instruction {
    pub address: u32,
    pub length: u8,
    pub text: String,
    pub kind: Kind,
}

pub fn disassemble(
    read: &mut dyn FnMut(u32) -> u8,
    address: u32,
    adl: bool,
    symbols: &Symbols,
) -> Instruction {
    let mut decoder = Decoder {
        read,
        symbols,
        address,
        adl,
        length: 0,
        long_data: adl,
        long_instruction: adl,
        suffix: None,
        index: None,
    };
    let decoded = decoder.decode();
    let text = if decoded.kind == Kind::Trap {
        TRAP.to_string()
    } else {
        decoded.render(decoder.suffix)
    };
    Instruction {
        address,
        length: decoder.length,
        text,
        kind: decoded.kind,
    }
}

struct Fields {
    x: usize,
    y: usize,
    z: usize,
    p: usize,
    q: usize,
}

impl Fields {
    fn new(opcode: u8) -> Fields {
        let opcode = usize::from(opcode);
        let y = opcode >> 3 & 7;
        Fields {
            x: opcode >> 6,
            y,
            z: opcode & 7,
            p: y >> 1,
            q: y & 1,
        }
    }
}

struct Decoded {
    mnemonic: &'static str,
    operands: String,
    kind: Kind,
}

impl Decoded {
    fn new(mnemonic: &'static str, operands: impl Into<String>, kind: Kind) -> Decoded {
        Decoded {
            mnemonic,
            operands: operands.into(),
            kind,
        }
    }

    fn normal(mnemonic: &'static str, operands: impl Into<String>) -> Decoded {
        Decoded::new(mnemonic, operands, Kind::Normal)
    }

    fn trap() -> Decoded {
        Decoded::new(TRAP, String::new(), Kind::Trap)
    }

    fn render(&self, suffix: Option<&str>) -> String {
        let mut text = self.mnemonic.to_string();
        if let Some(suffix) = suffix {
            text.push('.');
            text.push_str(suffix);
        }
        if !self.operands.is_empty() {
            text.push(' ');
            text.push_str(&self.operands);
        }
        text
    }
}

fn suffix_name(opcode: u8) -> Option<&'static str> {
    SUFFIXES
        .iter()
        .find(|(byte, _)| *byte == opcode)
        .map(|(_, name)| *name)
}

fn hex(value: u32, digits: usize) -> String {
    format!("${value:0digits$X}")
}

fn pair_with(pair: usize, last: &'static str) -> &'static str {
    if pair == PAIR_LAST {
        last
    } else {
        PAIRS[pair & PAIR_LAST]
    }
}

fn mask_mode(value: u32, long: bool) -> u32 {
    value & if long { ADDRESS_MASK } else { SHORT_MASK }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn decode_at(
        bytes: &[u8],
        address: u32,
        adl: bool,
        symbols: &Symbols,
    ) -> Instruction {
        let mut read = |at: u32| {
            at.checked_sub(address)
                .and_then(|offset| bytes.get(offset as usize))
                .copied()
                .unwrap_or(0)
        };
        disassemble(&mut read, address, adl, symbols)
    }

    pub(super) fn assert_table(cases: &[(&[u8], bool, &str)]) {
        for (bytes, adl, expected) in cases {
            let instruction = decode_at(bytes, 0, *adl, &Symbols::new());
            assert_eq!(instruction.text, *expected, "bytes {bytes:02X?} adl {adl}");
            assert_eq!(
                usize::from(instruction.length),
                bytes.len(),
                "length of {expected}"
            );
        }
    }

    fn text_at(bytes: &[u8], address: u32, adl: bool, symbols: &Symbols) -> String {
        decode_at(bytes, address, adl, symbols).text
    }

    #[test]
    fn relative_jumps_resolve_against_the_instruction_address() {
        let none = Symbols::new();
        assert_eq!(
            text_at(&[0x20, 0x10], 0x1234, true, &none),
            "jr nz, $001246"
        );
        assert_eq!(text_at(&[0x18, 0xFE], 0xD0_1234, false, &none), "jr $1234");
        assert_eq!(text_at(&[0x10, 0xFE], 0x1234, true, &none), "djnz $001234");
        assert_eq!(text_at(&[0x38, 0x80], 0x10, true, &none), "jr c, $FFFF92");
    }

    #[test]
    fn control_flow_kinds_carry_static_targets() {
        let cases: [(&[u8], u32, bool, Kind); 18] = [
            (&[0x18, 0xFE], 0x1234, true, Kind::Jump(Some(0x1234))),
            (&[0x20, 0x10], 0x1234, true, Kind::Jump(Some(0x1246))),
            (&[0x10, 0x80], 0xD0_0010, false, Kind::Jump(Some(0xD0_FF92))),
            (
                &[0xC3, 0x56, 0x34, 0x12],
                0,
                true,
                Kind::Jump(Some(0x12_3456)),
            ),
            (
                &[0xC3, 0x34, 0x12],
                0xD0_0000,
                false,
                Kind::Jump(Some(0xD0_1234)),
            ),
            (&[0x40, 0xC3, 0x34, 0x12], 0, true, Kind::Jump(None)),
            (
                &[0x5B, 0xC3, 0x56, 0x34, 0x12],
                0xD0_0000,
                false,
                Kind::Jump(Some(0x12_3456)),
            ),
            (&[0xDD, 0xE9], 0, true, Kind::Jump(None)),
            (&[0xCD, 0xF8, 0x20, 0x00], 0, true, Kind::Call(Some(0x20F8))),
            (
                &[0xC4, 0x34, 0x12],
                0xD0_0000,
                false,
                Kind::Call(Some(0xD0_1234)),
            ),
            (&[0xC9], 0, true, Kind::Return),
            (&[0xD8], 0, true, Kind::Return),
            (&[0xED, 0x4D], 0, true, Kind::Return),
            (&[0xEF], 0, true, Kind::Restart(0x28)),
            (&[0xEF], 0xD0_1000, false, Kind::Restart(0xD0_0028)),
            (&[0x76], 0, true, Kind::Halt),
            (&[0xED, 0x76], 0, true, Kind::Halt),
            (&[0xED, 0xFF], 0, true, Kind::Trap),
        ];
        for (bytes, address, adl, kind) in cases {
            let instruction = decode_at(bytes, address, adl, &Symbols::new());
            assert_eq!(instruction.kind, kind, "bytes {bytes:02X?}");
            assert_eq!(usize::from(instruction.length), bytes.len());
            assert_eq!(instruction.address, address);
        }
    }

    #[test]
    fn suffix_chains_and_prefixed_traps_report_consumed_lengths() {
        let none = Symbols::new();
        let lone = decode_at(&[0x40, 0x5B, 0x00], 0, true, &none);
        assert_eq!((lone.text.as_str(), lone.length), (".sis", 1));
        let trap = decode_at(&[0x5B, 0xDD, 0x00], 0, true, &none);
        assert_eq!((trap.kind, trap.length), (Kind::Trap, 3));
        let longest = decode_at(&[0x5B, 0xFD, 0x21, 0x56, 0x34, 0x12], 0, false, &none);
        assert_eq!(
            (longest.text.as_str(), longest.length),
            ("ld.lil iy, $123456", 6)
        );
    }

    #[test]
    fn known_addresses_print_as_symbols() {
        let mut symbols = Symbols::new();
        symbols.insert("_ClrScrn", 0x02_0814);
        symbols.insert("flags", 0xD0_0080);
        symbols.insert("small", 5);
        symbols.insert("loop", 0x1240);
        assert_eq!(
            text_at(&[0xCD, 0x14, 0x08, 0x02], 0, true, &symbols),
            "call _ClrScrn"
        );
        assert_eq!(
            text_at(&[0x21, 0x80, 0x00, 0xD0], 0, true, &symbols),
            "ld hl, flags"
        );
        assert_eq!(
            text_at(&[0xFD, 0x21, 0x80, 0x00, 0xD0], 0, true, &symbols),
            "ld iy, flags"
        );
        assert_eq!(
            text_at(&[0x3A, 0x80, 0x00, 0xD0], 0, true, &symbols),
            "ld a, (flags)"
        );
        assert_eq!(
            text_at(&[0x21, 0x05, 0x00, 0x00], 0, true, &symbols),
            "ld hl, $000005"
        );
        assert_eq!(text_at(&[0x18, 0x0A], 0x1234, true, &symbols), "jr loop");
        assert_eq!(text_at(&[0xC3, 0x40, 0x12], 0, false, &symbols), "jp loop");
        assert_eq!(
            text_at(&[0x21, 0x40, 0x12], 0, false, &symbols),
            "ld hl, $1240"
        );
    }
}
