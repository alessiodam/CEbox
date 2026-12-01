use crate::disassembler::{
    ADDRESS_MASK, BANK_MASK, BYTE_DIGITS, Decoded, LONG_DIGITS, PAIR_INDEX, PAIR_LAST, PAIRS,
    PREFIX_IX, PREFIX_IY, REGISTER_A, REGISTER_H, REGISTER_L, REGISTER_MEMORY, REGISTERS,
    SHORT_DIGITS, SHORT_MASK, SUFFIX_LONG_DATA, SUFFIX_LONG_INSTRUCTION, SYMBOL_IMMEDIATE_MINIMUM,
    SYMBOL_TARGET_MINIMUM, Symbols, hex, suffix_name,
};

pub(super) struct Decoder<'a> {
    pub(super) read: &'a mut dyn FnMut(u32) -> u8,
    pub(super) symbols: &'a Symbols,
    pub(super) address: u32,
    pub(super) adl: bool,
    pub(super) length: u8,
    pub(super) long_data: bool,
    pub(super) long_instruction: bool,
    pub(super) suffix: Option<&'static str>,
    pub(super) index: Option<&'static str>,
}

impl Decoder<'_> {
    pub(super) fn decode(&mut self) -> Decoded {
        let mut opcode = self.byte();
        if let Some(suffix) = suffix_name(opcode) {
            self.suffix = Some(suffix);
            self.long_data = opcode & SUFFIX_LONG_DATA != 0;
            self.long_instruction = opcode & SUFFIX_LONG_INSTRUCTION != 0;
            if suffix_name(self.peek()).is_some() {
                return Decoded::normal("", String::new());
            }
            opcode = self.byte();
        }
        if opcode == PREFIX_IX || opcode == PREFIX_IY {
            self.index = Some(if opcode == PREFIX_IX { "ix" } else { "iy" });
            opcode = self.byte();
        }
        self.base(opcode)
    }

    pub(super) fn next_address(&self) -> u32 {
        let offset = self.address.wrapping_add(u32::from(self.length));
        if self.adl {
            offset & ADDRESS_MASK
        } else {
            (self.address & BANK_MASK) | (offset & SHORT_MASK)
        }
    }

    pub(super) fn peek(&mut self) -> u8 {
        let address = self.next_address();
        (self.read)(address)
    }

    pub(super) fn byte(&mut self) -> u8 {
        let value = self.peek();
        self.length += 1;
        value
    }

    pub(super) fn immediate(&mut self) -> String {
        hex(u32::from(self.byte()), BYTE_DIGITS)
    }

    pub(super) fn word(&mut self) -> u32 {
        let mut value = u32::from(self.byte());
        value |= u32::from(self.byte()) << 8;
        if self.long_instruction {
            value |= u32::from(self.byte()) << 16;
        }
        value
    }

    pub(super) fn word_digits(&self) -> usize {
        if self.long_instruction {
            LONG_DIGITS
        } else {
            SHORT_DIGITS
        }
    }

    pub(super) fn word_operand(&mut self) -> String {
        let value = self.word();
        let symbol = if self.long_instruction && value >= SYMBOL_IMMEDIATE_MINIMUM {
            self.symbols.name(value)
        } else {
            None
        };
        symbol.map_or_else(|| hex(value, self.word_digits()), str::to_string)
    }

    pub(super) fn memory_operand(&mut self) -> String {
        format!("({})", self.word_operand())
    }

    pub(super) fn resolve(&self, value: u32, long: bool) -> Option<u32> {
        if long {
            Some(value & ADDRESS_MASK)
        } else if self.adl {
            None
        } else {
            Some((self.address & BANK_MASK) | (value & SHORT_MASK))
        }
    }

    pub(super) fn target_text(&self, value: u32, digits: usize, target: Option<u32>) -> String {
        target
            .filter(|address| *address >= SYMBOL_TARGET_MINIMUM)
            .and_then(|address| self.symbols.name(address))
            .map_or_else(|| hex(value, digits), str::to_string)
    }

    pub(super) fn absolute(&mut self, long: bool) -> (String, Option<u32>) {
        let value = self.word();
        let target = self.resolve(value, long);
        (self.target_text(value, self.word_digits(), target), target)
    }

    pub(super) fn offset_from(&mut self, register: &str) -> String {
        let offset = self.byte() as i8;
        let sign = if offset < 0 { '-' } else { '+' };
        format!("{register} {sign} {}", offset.unsigned_abs())
    }

    pub(super) fn index_name(&self) -> &'static str {
        self.index.unwrap_or("hl")
    }

    pub(super) fn indexed(&mut self) -> String {
        let register = self.index_name();
        format!("({})", self.offset_from(register))
    }

    pub(super) fn register(&mut self, code: usize) -> String {
        match (code, self.index) {
            (REGISTER_MEMORY, Some(_)) => self.indexed(),
            (REGISTER_H, Some(index)) => format!("{index}h"),
            (REGISTER_L, Some(index)) => format!("{index}l"),
            _ => REGISTERS[code & REGISTER_A].to_string(),
        }
    }

    pub(super) fn pair(&self, pair: usize) -> &'static str {
        if pair == PAIR_INDEX {
            self.index_name()
        } else {
            PAIRS[pair & PAIR_LAST]
        }
    }

    pub(super) fn pair_af(&self, pair: usize) -> &'static str {
        if pair == PAIR_LAST {
            "af"
        } else {
            self.pair(pair)
        }
    }

    pub(super) fn other_index(&self) -> &'static str {
        if self.index == Some("ix") { "iy" } else { "ix" }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        calc::Calc,
        cpu::Cpu,
        disassembler::{ADDRESS_MASK, Kind, SHORT_MASK, Symbols, tests::decode_at},
    };

    const RAM_BASE: u32 = 0xD0_0000;
    const CODE_OFFSET: usize = 0x8000;
    const BANK: u8 = 0xD0;
    const OPERAND: u8 = 0x12;
    const COUNTER_AND_PORT: u32 = 0xC0C0;
    const MAXIMUM_LENGTH: u8 = 6;
    const RANDOM_SAMPLES: u32 = 200_000;
    const RANDOM_MULTIPLIER: u32 = 1_103_515_245;
    const RANDOM_INCREMENT: u32 = 12_345;

    #[test]
    fn every_opcode_pair_after_each_prefix_decodes_without_panicking() {
        let heads: [&[u8]; 7] = [
            &[],
            &[0x5B],
            &[0xDD],
            &[0x40, 0xFD],
            &[0xDD, 0xCB, 0x80],
            &[0xED],
            &[0x52, 0xED],
        ];
        let symbols = Symbols::new();
        for adl in [true, false] {
            for head in heads {
                for first in 0..=u8::MAX {
                    for second in 0..=u8::MAX {
                        let mut bytes = head.to_vec();
                        bytes.extend([first, second, first ^ second, !first, second, first]);
                        let instruction = decode_at(&bytes, ADDRESS_MASK - 1, adl, &symbols);
                        assert!((1..=MAXIMUM_LENGTH).contains(&instruction.length));
                    }
                }
            }
        }
    }

    #[test]
    fn random_byte_streams_decode_without_panicking() {
        let symbols = Symbols::new();
        let mut state = 1u32;
        for sample in 0..RANDOM_SAMPLES {
            let bytes: Vec<u8> = (0..MAXIMUM_LENGTH)
                .map(|_| {
                    state = state
                        .wrapping_mul(RANDOM_MULTIPLIER)
                        .wrapping_add(RANDOM_INCREMENT);
                    (state >> 16) as u8
                })
                .collect();
            let instruction = decode_at(&bytes, sample, sample & 1 == 0, &symbols);
            assert!((1..=MAXIMUM_LENGTH).contains(&instruction.length));
        }
    }

    #[test]
    fn lengths_targets_and_traps_agree_with_the_cpu() {
        let heads: [&[u8]; 13] = [
            &[],
            &[0xDD],
            &[0xFD],
            &[0xED],
            &[0xCB],
            &[0xDD, 0xCB, OPERAND],
            &[0xFD, 0xCB, OPERAND],
            &[0x5B],
            &[0x40],
            &[0x49, 0xDD],
            &[0x52, 0xED],
            &[0x5B, 0xED],
            &[0x40, 0xFD, 0xCB, OPERAND],
        ];
        const BLOCK_TRAP_RESUME: u32 = 2;
        let mut calc = Calc::new(&[0x18, 0xFE]).unwrap();
        let start = RAM_BASE + CODE_OFFSET as u32;
        let signals = calc.schedule.signals;
        for adl in [true, false] {
            for head in heads {
                for opcode in 0..=u8::MAX {
                    let mut bytes = head.to_vec();
                    bytes.push(opcode);
                    bytes.extend([OPERAND; 4]);
                    calc.ram[CODE_OFFSET..CODE_OFFSET + bytes.len()].copy_from_slice(&bytes);
                    let instruction = decode_at(&bytes, start, adl, &Symbols::new());
                    calc.cpu = Cpu {
                        adl,
                        mbase: BANK,
                        bc: COUNTER_AND_PORT,
                        ..Cpu::default()
                    };
                    calc.cpu.clear_context();
                    calc.schedule.signals = signals;
                    calc.cpu_prefetch(start, adl);
                    calc.execute_instruction();
                    let pc = calc.cpu.pc;
                    let next = start + u32::from(instruction.length);
                    let context = format!("bytes {bytes:02X?} adl {adl} {}", instruction.text);
                    match instruction.kind {
                        Kind::Trap => {
                            let vector = if adl { 0 } else { RAM_BASE };
                            assert!(
                                pc == vector || pc == vector + BLOCK_TRAP_RESUME,
                                "{context} pc {pc:06X}"
                            );
                        }
                        Kind::Normal | Kind::Halt => {
                            if !calc.cpu.in_block && !instruction.text.starts_with('.') {
                                assert_eq!(pc, next, "{context}");
                            }
                        }
                        Kind::Jump(Some(target)) | Kind::Call(Some(target)) => {
                            assert!(pc == target || pc == next, "{context} pc {pc:06X}");
                        }
                        Kind::Restart(target) => {
                            assert_eq!(pc & SHORT_MASK, target & SHORT_MASK, "{context}");
                        }
                        Kind::Jump(None) | Kind::Call(None) | Kind::Return => {}
                    }
                }
            }
        }
    }
}
