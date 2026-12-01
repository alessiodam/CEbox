use crate::disassembler::{
    ARITHMETIC, BYTE_DIGITS, CONDITIONS, Decoded, Decoder, Fields, Kind, PAIR_INDEX,
    REGISTER_MEMORY, REGISTERS, hex,
};

const ROTATIONS: [&str; 8] = ["rlc", "rrc", "rl", "rr", "sla", "sra", "sll", "srl"];
const ROTATION_SLL: usize = 6;
const RESTART_SHIFT: usize = 3;
const BIT_GROUP: usize = 1;
const EXCHANGE_STACK: usize = 4;
const PUSH_INDEX: usize = 4;
const EXTENDED_PAIR: usize = 2;

impl Decoder<'_> {
    pub(super) fn base_x3(&mut self, opcode: u8, op: &Fields, prefixed: bool) -> Decoded {
        if prefixed && opcode & 1 == 0 {
            return Decoded::trap();
        }
        match op.z {
            0 => Decoded::new("ret", CONDITIONS[op.y], Kind::Return),
            1 => {
                if op.q == 0 {
                    if prefixed && op.p != PAIR_INDEX {
                        return Decoded::trap();
                    }
                    return Decoded::normal("pop", self.pair_af(op.p));
                }
                if prefixed && op.p < PAIR_INDEX {
                    return Decoded::trap();
                }
                let index = self.index_name();
                match op.p {
                    0 => Decoded::new("ret", "", Kind::Return),
                    1 => Decoded::normal("exx", ""),
                    PAIR_INDEX => Decoded::new("jp", format!("({index})"), Kind::Jump(None)),
                    _ => Decoded::normal("ld", format!("sp, {index}")),
                }
            }
            2 => {
                let (text, target) = self.absolute(self.long_data);
                let operands = format!("{}, {text}", CONDITIONS[op.y]);
                Decoded::new("jp", operands, Kind::Jump(target))
            }
            3 => self.base_x3_z3(op, prefixed),
            4 => {
                let (text, target) = self.absolute(self.long_instruction);
                let operands = format!("{}, {text}", CONDITIONS[op.y]);
                Decoded::new("call", operands, Kind::Call(target))
            }
            5 => {
                if prefixed && op.y != PUSH_INDEX {
                    return Decoded::trap();
                }
                if op.q == 0 {
                    return Decoded::normal("push", self.pair_af(op.p));
                }
                match op.p {
                    0 => {
                        let (text, target) = self.absolute(self.long_instruction);
                        Decoded::new("call", text, Kind::Call(target))
                    }
                    EXTENDED_PAIR => self.extended(),
                    _ => Decoded::trap(),
                }
            }
            6 => {
                let value = self.immediate();
                Decoded::normal(ARITHMETIC[op.y], format!("a, {value}"))
            }
            _ => {
                if prefixed {
                    return Decoded::trap();
                }
                let vector = (op.y << RESTART_SHIFT) as u32;
                let target = self.resolve(vector, self.long_data).unwrap_or(vector);
                Decoded::new("rst", hex(vector, BYTE_DIGITS), Kind::Restart(target))
            }
        }
    }

    fn base_x3_z3(&mut self, op: &Fields, prefixed: bool) -> Decoded {
        if prefixed && op.y != BIT_GROUP && op.y != EXCHANGE_STACK {
            return Decoded::trap();
        }
        match op.y {
            0 => {
                let (text, target) = self.absolute(self.long_data);
                Decoded::new("jp", text, Kind::Jump(target))
            }
            BIT_GROUP => self.bit_group(prefixed),
            2 => Decoded::normal("out", format!("({}), a", self.immediate())),
            3 => Decoded::normal("in", format!("a, ({})", self.immediate())),
            EXCHANGE_STACK => Decoded::normal("ex", format!("(sp), {}", self.index_name())),
            5 => Decoded::normal("ex", "de, hl"),
            6 => Decoded::normal("di", ""),
            _ => Decoded::normal("ei", ""),
        }
    }

    fn bit_group(&mut self, prefixed: bool) -> Decoded {
        let memory = if prefixed { Some(self.indexed()) } else { None };
        let op = Fields::new(self.byte());
        if prefixed && op.z != REGISTER_MEMORY {
            return Decoded::trap();
        }
        if op.x == 0 && op.y == ROTATION_SLL {
            return Decoded::trap();
        }
        let operand = memory.unwrap_or_else(|| REGISTERS[op.z].to_string());
        match op.x {
            0 => Decoded::normal(ROTATIONS[op.y], operand),
            1 => Decoded::normal("bit", format!("{}, {operand}", op.y)),
            2 => Decoded::normal("res", format!("{}, {operand}", op.y)),
            _ => Decoded::normal("set", format!("{}, {operand}", op.y)),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::disassembler::tests::assert_table;

    #[test]
    fn bit_operations_cover_plain_and_indexed_forms() {
        assert_table(&[
            (&[0xCB, 0x00], true, "rlc b"),
            (&[0xCB, 0x3F], true, "srl a"),
            (&[0xCB, 0x7E], true, "bit 7, (hl)"),
            (&[0xCB, 0x87], true, "res 0, a"),
            (&[0xCB, 0xDA], true, "set 3, d"),
            (&[0xDD, 0xCB, 0x05, 0x46], true, "bit 0, (ix + 5)"),
            (&[0xFD, 0xCB, 0xFB, 0xFE], true, "set 7, (iy - 5)"),
            (&[0xDD, 0xCB, 0x02, 0x16], true, "rl (ix + 2)"),
            (
                &[0x5B, 0xFD, 0xCB, 0x01, 0x8E],
                false,
                "res.lil 1, (iy + 1)",
            ),
        ]);
    }
}
