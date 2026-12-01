use crate::disassembler::{
    ARITHMETIC, CONDITIONS, Decoded, Decoder, Fields, Kind, LONG_DIGITS, PAIR_INDEX, REGISTER_A,
    REGISTER_H, REGISTER_L, REGISTER_MEMORY, REGISTERS, SHORT_DIGITS, mask_mode, pair_with,
};

const ACCUMULATOR: [&str; 8] = ["rlca", "rrca", "rla", "rra", "daa", "cpl", "scf", "ccf"];
const RELATIVE_CONDITION_BASE: usize = 4;

fn untouched(code: usize) -> bool {
    code < REGISTER_H || code == REGISTER_A
}

impl Decoder<'_> {
    pub(super) fn base(&mut self, opcode: u8) -> Decoded {
        let op = Fields::new(opcode);
        let prefixed = self.index.is_some();
        match op.x {
            0 => self.base_x0(&op, prefixed),
            1 => self.load_registers(&op, prefixed),
            2 => {
                if prefixed && untouched(op.z) {
                    return Decoded::trap();
                }
                let source = self.register(op.z);
                Decoded::normal(ARITHMETIC[op.y], format!("a, {source}"))
            }
            _ => self.base_x3(opcode, &op, prefixed),
        }
    }

    fn load_registers(&mut self, op: &Fields, prefixed: bool) -> Decoded {
        if op.z == op.y {
            if prefixed && op.z != REGISTER_H && op.z != REGISTER_L {
                return Decoded::trap();
            }
            if op.z == REGISTER_MEMORY {
                return Decoded::new("halt", String::new(), Kind::Halt);
            }
        } else if prefixed && untouched(op.z) && untouched(op.y) {
            return Decoded::trap();
        }
        let (destination, source) = if op.y == REGISTER_MEMORY {
            (self.register(op.y), REGISTERS[op.z].to_string())
        } else if op.z == REGISTER_MEMORY {
            (REGISTERS[op.y].to_string(), self.register(op.z))
        } else {
            (self.register(op.y), self.register(op.z))
        };
        Decoded::normal("ld", format!("{destination}, {source}"))
    }

    fn relative(&mut self, mnemonic: &'static str, condition: Option<&str>) -> Decoded {
        let offset = i32::from(self.byte() as i8);
        let value = mask_mode(
            self.next_address().wrapping_add_signed(offset),
            self.long_data,
        );
        let target = self.resolve(value, self.adl);
        let digits = if self.adl { LONG_DIGITS } else { SHORT_DIGITS };
        let text = self.target_text(value, digits, target);
        let operands = match condition {
            Some(condition) => format!("{condition}, {text}"),
            None => text,
        };
        Decoded::new(mnemonic, operands, Kind::Jump(target))
    }

    fn base_x0(&mut self, op: &Fields, prefixed: bool) -> Decoded {
        match op.z {
            0 => {
                if prefixed {
                    return Decoded::trap();
                }
                match op.y {
                    0 => Decoded::normal("nop", ""),
                    1 => Decoded::normal("ex", "af, af'"),
                    2 => self.relative("djnz", None),
                    3 => self.relative("jr", None),
                    _ => self.relative("jr", Some(CONDITIONS[op.y - RELATIVE_CONDITION_BASE])),
                }
            }
            1 => {
                if op.q != 0 {
                    let operands = format!("{}, {}", self.index_name(), self.pair(op.p));
                    return Decoded::normal("add", operands);
                }
                if prefixed && op.p != PAIR_INDEX {
                    if op.y != REGISTER_MEMORY {
                        return Decoded::trap();
                    }
                    let other = self.other_index();
                    let source = self.indexed();
                    return Decoded::normal("ld", format!("{other}, {source}"));
                }
                let pair = self.pair(op.p);
                let value = self.word_operand();
                Decoded::normal("ld", format!("{pair}, {value}"))
            }
            2 => {
                if prefixed && op.p != PAIR_INDEX {
                    return Decoded::trap();
                }
                let index = self.index_name();
                let operands = match (op.q, op.p) {
                    (0, 0) => "(bc), a".to_string(),
                    (0, 1) => "(de), a".to_string(),
                    (0, PAIR_INDEX) => format!("{}, {index}", self.memory_operand()),
                    (0, _) => format!("{}, a", self.memory_operand()),
                    (_, 0) => "a, (bc)".to_string(),
                    (_, 1) => "a, (de)".to_string(),
                    (_, PAIR_INDEX) => format!("{index}, {}", self.memory_operand()),
                    _ => format!("a, {}", self.memory_operand()),
                };
                Decoded::normal("ld", operands)
            }
            3 => {
                if prefixed && op.p != PAIR_INDEX {
                    return Decoded::trap();
                }
                let mnemonic = if op.q == 0 { "inc" } else { "dec" };
                Decoded::normal(mnemonic, self.pair(op.p))
            }
            4 | 5 => {
                if prefixed && untouched(op.y) {
                    return Decoded::trap();
                }
                let mnemonic = if op.z == 4 { "inc" } else { "dec" };
                Decoded::normal(mnemonic, self.register(op.y))
            }
            6 => {
                if prefixed && op.y < REGISTER_H {
                    return Decoded::trap();
                }
                if prefixed && op.y == REGISTER_A {
                    let destination = self.indexed();
                    let source = self.other_index();
                    return Decoded::normal("ld", format!("{destination}, {source}"));
                }
                let destination = self.register(op.y);
                let value = self.immediate();
                Decoded::normal("ld", format!("{destination}, {value}"))
            }
            _ => {
                if !prefixed {
                    return Decoded::normal(ACCUMULATOR[op.y], "");
                }
                let memory = self.indexed();
                let pair = pair_with(op.p, self.index_name());
                if op.q != 0 {
                    Decoded::normal("ld", format!("{memory}, {pair}"))
                } else {
                    Decoded::normal("ld", format!("{pair}, {memory}"))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::disassembler::tests::assert_table;

    #[test]
    fn main_page_instructions_render_in_both_modes() {
        assert_table(&[
            (&[0x00], true, "nop"),
            (&[0x08], true, "ex af, af'"),
            (&[0x21, 0x00, 0x00, 0xD0], true, "ld hl, $D00000"),
            (&[0x21, 0x34, 0x12], false, "ld hl, $1234"),
            (&[0x5B, 0x21, 0x56, 0x34, 0x12], false, "ld.lil hl, $123456"),
            (&[0x49, 0x21, 0x34, 0x12], true, "ld.lis hl, $1234"),
            (&[0x40, 0xF9], true, "ld.sis sp, hl"),
            (&[0x52, 0x21, 0x56, 0x34, 0x12], false, "ld.sil hl, $123456"),
            (&[0x32, 0x00, 0x00, 0xD0], true, "ld ($D00000), a"),
            (&[0x2A, 0x34, 0x12], false, "ld hl, ($1234)"),
            (&[0x77], true, "ld (hl), a"),
            (&[0x76], true, "halt"),
            (&[0x7F], true, "ld a, a"),
            (&[0x36, 0x12], true, "ld (hl), $12"),
            (&[0x80], true, "add a, b"),
            (&[0x96], false, "sub a, (hl)"),
            (&[0xFE, 0x0A], true, "cp a, $0A"),
            (&[0x27], true, "daa"),
            (&[0x0B], true, "dec bc"),
            (&[0xF5], true, "push af"),
            (&[0xC1], true, "pop bc"),
            (&[0xD9], true, "exx"),
            (&[0xEB], true, "ex de, hl"),
            (&[0xE3], true, "ex (sp), hl"),
            (&[0xD3, 0x10], true, "out ($10), a"),
            (&[0xDB, 0x10], true, "in a, ($10)"),
            (&[0xF3], true, "di"),
            (&[0xC9], true, "ret"),
            (&[0xC0], true, "ret nz"),
            (&[0xCF], true, "rst $08"),
            (&[0xE9], true, "jp (hl)"),
            (&[0xC3, 0x56, 0x34, 0x12], true, "jp $123456"),
            (&[0xDA, 0x34, 0x12], false, "jp c, $1234"),
            (&[0xCD, 0xF8, 0x20, 0x00], true, "call $0020F8"),
            (&[0xEC, 0x34, 0x12], false, "call pe, $1234"),
            (&[0x5B, 0xCD, 0x56, 0x34, 0x12], false, "call.lil $123456"),
        ]);
    }

    #[test]
    fn index_prefixes_render_halves_and_signed_displacements() {
        assert_table(&[
            (&[0xDD, 0x21, 0x00, 0x00, 0xD0], true, "ld ix, $D00000"),
            (&[0x40, 0xFD, 0x21, 0x34, 0x12], true, "ld.sis iy, $1234"),
            (&[0xDD, 0x7E, 0x05], true, "ld a, (ix + 5)"),
            (&[0xFD, 0x77, 0xFD], true, "ld (iy - 3), a"),
            (&[0xDD, 0x66, 0x80], true, "ld h, (ix - 128)"),
            (&[0xDD, 0x74, 0x7F], true, "ld (ix + 127), h"),
            (&[0xDD, 0x44], true, "ld b, ixh"),
            (&[0xFD, 0x6C], true, "ld iyl, iyh"),
            (&[0xDD, 0x64], true, "ld ixh, ixh"),
            (&[0xDD, 0x36, 0xFE, 0x42], true, "ld (ix - 2), $42"),
            (&[0xDD, 0x86, 0x00], true, "add a, (ix + 0)"),
            (&[0xFD, 0xAD], true, "xor a, iyl"),
            (&[0xDD, 0x34, 0x01], true, "inc (ix + 1)"),
            (&[0xDD, 0x25], true, "dec ixh"),
            (&[0xDD, 0x09], true, "add ix, bc"),
            (&[0xFD, 0x29], true, "add iy, iy"),
            (&[0xDD, 0x31, 0x03], true, "ld iy, (ix + 3)"),
            (&[0xFD, 0x31, 0x03], true, "ld ix, (iy + 3)"),
            (&[0xDD, 0x3E, 0x06], true, "ld (ix + 6), iy"),
            (&[0xFD, 0x07, 0x09], true, "ld bc, (iy + 9)"),
            (&[0xDD, 0x2F, 0xF7], true, "ld (ix - 9), hl"),
            (&[0xDD, 0x37, 0x00], true, "ld ix, (ix + 0)"),
            (&[0xFD, 0x3F, 0x00], true, "ld (iy + 0), iy"),
            (&[0xDD, 0xE9], true, "jp (ix)"),
            (&[0xFD, 0xF9], true, "ld sp, iy"),
            (&[0xDD, 0xE5], true, "push ix"),
            (&[0xFD, 0xE1], true, "pop iy"),
            (&[0xDD, 0xE3], true, "ex (sp), ix"),
            (&[0xDD, 0x22, 0x00, 0x00, 0xD0], true, "ld ($D00000), ix"),
        ]);
    }

    #[test]
    fn rejected_opcodes_trap_after_the_bytes_the_cpu_consumed() {
        assert_table(&[
            (&[0xCB, 0x30], true, "trap"),
            (&[0xDD, 0xCB, 0x00, 0x36], true, "trap"),
            (&[0xDD, 0xCB, 0x00, 0x47], true, "trap"),
            (&[0xDD, 0x00], true, "trap"),
            (&[0xDD, 0xDD], true, "trap"),
            (&[0xFD, 0xED], true, "trap"),
            (&[0xDD, 0x76], true, "trap"),
            (&[0xDD, 0x40], true, "trap"),
            (&[0xDD, 0x41], true, "trap"),
            (&[0xDD, 0x80], true, "trap"),
            (&[0xDD, 0x01], true, "trap"),
            (&[0xDD, 0x06], true, "trap"),
            (&[0xDD, 0xC3], true, "trap"),
            (&[0xDD, 0xEB], true, "trap"),
            (&[0xDD, 0xFF], true, "trap"),
            (&[0xDD, 0xCD], true, "trap"),
        ]);
    }
}
