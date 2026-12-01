use crate::disassembler::{
    Decoded, Decoder, Fields, Kind, PAIRS, REGISTER_MEMORY, REGISTERS, pair_with,
};

const OPCODE_LD_I_HL: u8 = 0xC7;
const OPCODE_LD_HL_I: u8 = 0xD7;
const STORE_IY: usize = 7;
const LEA_IX: usize = 2;
const BLOCK_INSTRUCTIONS: [(u8, &str); 36] = [
    (0x82, "inim"),
    (0x83, "otim"),
    (0x84, "ini2"),
    (0x8A, "indm"),
    (0x8B, "otdm"),
    (0x8C, "ind2"),
    (0x92, "inimr"),
    (0x93, "otimr"),
    (0x94, "ini2r"),
    (0x9A, "indmr"),
    (0x9B, "otdmr"),
    (0x9C, "ind2r"),
    (0xA0, "ldi"),
    (0xA1, "cpi"),
    (0xA2, "ini"),
    (0xA3, "outi"),
    (0xA4, "outi2"),
    (0xA8, "ldd"),
    (0xA9, "cpd"),
    (0xAA, "ind"),
    (0xAB, "outd"),
    (0xAC, "outd2"),
    (0xB0, "ldir"),
    (0xB1, "cpir"),
    (0xB2, "inir"),
    (0xB3, "otir"),
    (0xB4, "oti2r"),
    (0xB8, "lddr"),
    (0xB9, "cpdr"),
    (0xBA, "indr"),
    (0xBB, "otdr"),
    (0xBC, "otd2r"),
    (0xC2, "inirx"),
    (0xC3, "otirx"),
    (0xCA, "indrx"),
    (0xCB, "otdrx"),
];

fn block(opcode: u8) -> Decoded {
    BLOCK_INSTRUCTIONS
        .iter()
        .find(|(byte, _)| *byte == opcode)
        .map_or_else(Decoded::trap, |(_, name)| Decoded::normal(name, ""))
}

impl Decoder<'_> {
    pub(super) fn extended(&mut self) -> Decoded {
        self.index = None;
        let opcode = self.byte();
        let op = Fields::new(opcode);
        match op.x {
            0 => self.extended_x0(&op),
            1 => self.extended_x1(&op),
            _ => match opcode {
                OPCODE_LD_I_HL => Decoded::normal("ld", "i, hl"),
                OPCODE_LD_HL_I => Decoded::normal("ld", "hl, i"),
                _ => block(opcode),
            },
        }
    }

    fn lea(&mut self, mnemonic: &'static str, destination: &str, source: &str) -> Decoded {
        let operand = self.offset_from(source);
        if destination.is_empty() {
            Decoded::normal(mnemonic, operand)
        } else {
            Decoded::normal(mnemonic, format!("{destination}, {operand}"))
        }
    }

    fn extended_x0(&mut self, op: &Fields) -> Decoded {
        match op.z {
            0 => {
                let port = self.immediate();
                if op.y == REGISTER_MEMORY {
                    Decoded::normal("in0", format!("({port})"))
                } else {
                    Decoded::normal("in0", format!("{}, ({port})", REGISTERS[op.y]))
                }
            }
            1 => {
                if op.y == REGISTER_MEMORY {
                    return Decoded::normal("ld", "iy, (hl)");
                }
                let port = self.immediate();
                Decoded::normal("out0", format!("({port}), {}", REGISTERS[op.y]))
            }
            2 | 3 => {
                if op.q != 0 {
                    return Decoded::trap();
                }
                let source = if op.z == LEA_IX { "ix" } else { "iy" };
                self.lea("lea", pair_with(op.p, source), source)
            }
            4 => Decoded::normal("tst", format!("a, {}", REGISTERS[op.y])),
            6 if op.y == STORE_IY => Decoded::normal("ld", "(hl), iy"),
            5 | 6 => Decoded::trap(),
            _ => {
                let pair = pair_with(op.p, "ix");
                if op.q != 0 {
                    Decoded::normal("ld", format!("(hl), {pair}"))
                } else {
                    Decoded::normal("ld", format!("{pair}, (hl)"))
                }
            }
        }
    }

    fn extended_x1(&mut self, op: &Fields) -> Decoded {
        match op.z {
            0 if op.y == REGISTER_MEMORY => Decoded::normal("in", "(c)"),
            0 => Decoded::normal("in", format!("{}, (c)", REGISTERS[op.y])),
            1 if op.y == REGISTER_MEMORY => Decoded::trap(),
            1 => Decoded::normal("out", format!("(c), {}", REGISTERS[op.y])),
            2 => {
                let mnemonic = if op.q == 0 { "sbc" } else { "adc" };
                Decoded::normal(mnemonic, format!("hl, {}", PAIRS[op.p]))
            }
            3 => {
                let memory = self.memory_operand();
                let pair = PAIRS[op.p];
                if op.q == 0 {
                    Decoded::normal("ld", format!("{memory}, {pair}"))
                } else {
                    Decoded::normal("ld", format!("{pair}, {memory}"))
                }
            }
            4 if op.q != 0 => Decoded::normal("mlt", PAIRS[op.p]),
            4 => match op.p {
                0 => Decoded::normal("neg", ""),
                1 => self.lea("lea", "ix", "iy"),
                2 => Decoded::normal("tst", format!("a, {}", self.immediate())),
                _ => Decoded::normal("tstio", self.immediate()),
            },
            5 => match op.y {
                0 => Decoded::new("retn", "", Kind::Return),
                1 => Decoded::new("reti", "", Kind::Return),
                2 => self.lea("lea", "iy", "ix"),
                4 => self.lea("pea", "", "ix"),
                5 => Decoded::normal("ld", "mb, a"),
                7 => Decoded::normal("stmix", ""),
                _ => Decoded::trap(),
            },
            6 => match op.y {
                0 => Decoded::normal("im", "0"),
                2 => Decoded::normal("im", "1"),
                3 => Decoded::normal("im", "2"),
                4 => self.lea("pea", "", "iy"),
                5 => Decoded::normal("ld", "a, mb"),
                6 => Decoded::new("slp", "", Kind::Halt),
                7 => Decoded::normal("rsmix", ""),
                _ => Decoded::trap(),
            },
            _ => match op.y {
                0 => Decoded::normal("ld", "i, a"),
                1 => Decoded::normal("ld", "r, a"),
                2 => Decoded::normal("ld", "a, i"),
                3 => Decoded::normal("ld", "a, r"),
                4 => Decoded::normal("rrd", ""),
                5 => Decoded::normal("rld", ""),
                _ => Decoded::trap(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disassembler::tests::assert_table;

    #[test]
    fn block_table_has_unique_opcodes() {
        for (index, (opcode, _)) in BLOCK_INSTRUCTIONS.iter().enumerate() {
            assert!(
                BLOCK_INSTRUCTIONS[index + 1..]
                    .iter()
                    .all(|(other, _)| other != opcode)
            );
        }
    }

    #[test]
    fn extended_page_covers_ez80_additions() {
        assert_table(&[
            (&[0xED, 0x22, 0xFD], true, "lea hl, ix - 3"),
            (&[0xED, 0x13, 0x10], true, "lea de, iy + 16"),
            (&[0xED, 0x32, 0x01], true, "lea ix, ix + 1"),
            (&[0xED, 0x33, 0x01], true, "lea iy, iy + 1"),
            (&[0xED, 0x54, 0x02], true, "lea ix, iy + 2"),
            (&[0xED, 0x55, 0x80], true, "lea iy, ix - 128"),
            (&[0xED, 0x65, 0x04], true, "pea ix + 4"),
            (&[0xED, 0x66, 0xFC], true, "pea iy - 4"),
            (&[0xED, 0x4C], true, "mlt bc"),
            (&[0xED, 0x7C], true, "mlt sp"),
            (&[0xED, 0x04], true, "tst a, b"),
            (&[0xED, 0x34], true, "tst a, (hl)"),
            (&[0xED, 0x64, 0x0F], true, "tst a, $0F"),
            (&[0xED, 0x74, 0x0F], true, "tstio $0F"),
            (&[0xED, 0x38, 0x21], true, "in0 a, ($21)"),
            (&[0xED, 0x01, 0x21], true, "out0 ($21), b"),
            (&[0xED, 0x6D], true, "ld mb, a"),
            (&[0xED, 0x6E], true, "ld a, mb"),
            (&[0xED, 0x7D], true, "stmix"),
            (&[0xED, 0x7E], true, "rsmix"),
            (&[0xED, 0x76], true, "slp"),
            (&[0xED, 0xC7], true, "ld i, hl"),
            (&[0xED, 0xD7], true, "ld hl, i"),
            (&[0xED, 0x31], true, "ld iy, (hl)"),
            (&[0xED, 0x3E], true, "ld (hl), iy"),
            (&[0xED, 0x37], true, "ld ix, (hl)"),
            (&[0xED, 0x3F], true, "ld (hl), ix"),
            (&[0xED, 0x27], true, "ld hl, (hl)"),
            (&[0xED, 0x0F], true, "ld (hl), bc"),
            (&[0xED, 0x17], true, "ld de, (hl)"),
        ]);
    }

    #[test]
    fn extended_page_covers_classic_instructions() {
        assert_table(&[
            (&[0xED, 0x44], true, "neg"),
            (&[0xED, 0x4D], true, "reti"),
            (&[0xED, 0x45], true, "retn"),
            (&[0xED, 0x46], true, "im 0"),
            (&[0xED, 0x56], true, "im 1"),
            (&[0xED, 0x5E], true, "im 2"),
            (&[0xED, 0x47], true, "ld i, a"),
            (&[0xED, 0x5F], true, "ld a, r"),
            (&[0xED, 0x67], true, "rrd"),
            (&[0xED, 0x6F], true, "rld"),
            (&[0xED, 0x78], true, "in a, (c)"),
            (&[0xED, 0x70], true, "in (c)"),
            (&[0xED, 0x79], true, "out (c), a"),
            (&[0xED, 0x52], true, "sbc hl, de"),
            (&[0xED, 0x7A], true, "adc hl, sp"),
            (&[0xED, 0x43, 0x00, 0x00, 0xD0], true, "ld ($D00000), bc"),
            (&[0xED, 0x7B, 0x34, 0x12], false, "ld sp, ($1234)"),
            (
                &[0x5B, 0xED, 0x5B, 0x56, 0x34, 0x12],
                false,
                "ld.lil de, ($123456)",
            ),
        ]);
    }

    #[test]
    fn block_instructions_and_invalid_extended_opcodes() {
        assert_table(&[
            (&[0xED, 0xB0], true, "ldir"),
            (&[0xED, 0xA9], true, "cpd"),
            (&[0xED, 0x82], true, "inim"),
            (&[0xED, 0x9B], true, "otdmr"),
            (&[0xED, 0x84], true, "ini2"),
            (&[0xED, 0xBC], true, "otd2r"),
            (&[0xED, 0xC2], true, "inirx"),
            (&[0xED, 0xCB], true, "otdrx"),
            (&[0x40, 0xED, 0xB0], true, "ldir.sis"),
            (&[0xED, 0x80], true, "trap"),
            (&[0xED, 0x85], true, "trap"),
            (&[0xED, 0xBF], true, "trap"),
            (&[0xED, 0xD2], true, "trap"),
            (&[0xED, 0xFF], true, "trap"),
            (&[0xED, 0x0A], true, "trap"),
            (&[0xED, 0x4E], true, "trap"),
            (&[0xED, 0x5D], true, "trap"),
            (&[0xED, 0x75], true, "trap"),
            (&[0xED, 0x71], true, "trap"),
            (&[0xED, 0x77], true, "trap"),
            (&[0xED, 0x05], true, "trap"),
            (&[0xED, 0x36], true, "trap"),
        ]);
    }
}
