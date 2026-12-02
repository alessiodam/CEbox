use crate::{
    calc::Calc,
    cpu::{
        FLAG_C, FLAG_H, FLAG_N, FLAG_PV, FLAG_UNDOCUMENTED, PREFIX_IX, PREFIX_IY, PREFIX_NONE,
        alu::{half_add_word, half_sub, half_sub_word, sign_zero, sign_zero_parity, word_top_bit},
        dispatch,
        execute::{Flow, Opcode},
        mask_mode,
    },
};

const OPCODE_INIMR: u8 = 0x92;
const OPCODE_INDMR: u8 = 0x9A;
const OPCODE_INIRX: u8 = 0xC2;
const OPCODE_OTIRX: u8 = 0xC3;
const OPCODE_INDRX: u8 = 0xCA;
const OPCODE_OTDRX: u8 = 0xCB;
const OPCODE_LD_I_HL: u8 = 0xC7;
const OPCODE_LD_HL_I: u8 = 0xD7;

impl Calc {
    pub(super) fn execute_extended(&mut self) -> Flow {
        self.cpu.prefix = PREFIX_NONE;
        let opcode = self.fetch_byte();
        self.cpu.r = self.cpu.r.wrapping_add(2);
        dispatch::execute_extended(self, opcode)
    }

    #[inline(always)]
    pub(super) fn execute_extended_opcode(&mut self, opcode: u8) -> Flow {
        let op = Opcode::new(opcode);
        match op.x {
            0 => self.extended_x0(&op),
            1 => self.extended_x1(&op),
            2 => {
                if opcode == OPCODE_INIMR || opcode == OPCODE_INDMR {
                    self.cpu.r = self.cpu.r.wrapping_sub(2);
                }
                return self.start_block(opcode);
            }
            3 => match opcode {
                OPCODE_INIRX | OPCODE_OTIRX | OPCODE_INDRX | OPCODE_OTDRX => {
                    return self.start_block(opcode);
                }
                OPCODE_LD_I_HL => self.cpu.i = self.cpu.hl() as u16,
                OPCODE_LD_HL_I => {
                    let value = u32::from(self.cpu.i) | u32::from(self.cpu.mbase) << 16;
                    self.cpu.index[0] = mask_mode(value, self.cpu.long_data);
                    self.cpu.f &= FLAG_UNDOCUMENTED;
                }
                _ => self.trap(),
            },
            _ => self.trap(),
        }
        Flow::Done
    }

    fn input_flags(&mut self, value: u8) {
        self.cpu.f = sign_zero_parity(value) | (self.cpu.f & (FLAG_UNDOCUMENTED | FLAG_C));
    }

    fn test_flags(&mut self, value: u8) {
        self.cpu.f = sign_zero_parity(value) | (self.cpu.f & FLAG_UNDOCUMENTED) | FLAG_H;
    }

    #[inline(always)]
    fn extended_x0(&mut self, op: &Opcode) {
        match op.z {
            0 => {
                let port = u32::from(self.fetch_byte());
                let value = self.port_in(port);
                if op.y != 6 {
                    self.write_register(op.y, value);
                }
                self.input_flags(value);
            }
            1 => {
                if op.y == 6 {
                    self.cpu.index[PREFIX_IY] = self.read_word(self.cpu.hl());
                } else {
                    let port = u32::from(self.fetch_byte());
                    let value = self.read_register(op.y);
                    self.port_out(port, value);
                }
            }
            2 | 3 => {
                if op.q != 0 {
                    self.trap();
                    return;
                }
                self.cpu.prefix = usize::from(op.z);
                let address = self.index_address();
                self.write_pair_hl(op.p, address);
            }
            4 => {
                let value = self.cpu.a & self.read_register(op.y);
                self.test_flags(value);
            }
            6 if op.y == 7 => {
                let value = self.cpu.iy();
                self.write_word(self.cpu.hl(), value);
            }
            5 | 6 => self.trap(),
            _ => {
                self.cpu.prefix = PREFIX_IX;
                if op.q != 0 {
                    let value = self.read_pair_hl(op.p);
                    self.write_word(self.cpu.hl(), value);
                } else {
                    let value = self.read_word(self.cpu.hl());
                    self.write_pair_hl(op.p, value);
                }
            }
        }
    }

    #[inline(always)]
    fn extended_x1(&mut self, op: &Opcode) {
        match op.z {
            0 => {
                let value = self.port_in(self.cpu.bc);
                if op.y != 6 {
                    self.write_register(op.y, value);
                }
                self.input_flags(value);
            }
            1 => {
                if op.y == 6 {
                    self.trap();
                    return;
                }
                let value = self.read_register(op.y);
                self.port_out(self.cpu.bc, value);
            }
            2 => self.add_subtract_hl(op),
            3 => {
                let address = self.fetch_word();
                if op.q == 0 {
                    let value = self.read_pair(op.p);
                    self.write_word(address, value);
                } else {
                    let value = self.read_word(address);
                    self.write_pair(op.p, value);
                }
            }
            4 => self.extended_x1_z4(op),
            5 => self.extended_x1_z5(op),
            6 => match op.y {
                0 | 2 | 3 => self.cpu.im = op.y,
                1 => self.trap(),
                4 => {
                    let offset = self.fetch_offset();
                    self.push_word(self.cpu.iy().wrapping_add_signed(offset));
                }
                5 => self.cpu.a = self.cpu.mbase,
                6 => {
                    self.schedule.cycles += 1;
                    self.halt();
                }
                _ => self.cpu.madl = false,
            },
            _ => self.extended_x1_z7(op),
        }
    }

    fn add_subtract_hl(&mut self, op: &Opcode) {
        let long = self.cpu.long_data;
        let left = mask_mode(self.cpu.hl(), long);
        let right = mask_mode(self.read_pair(op.p), long);
        let carry = u32::from(self.cpu.f & FLAG_C);
        let top = word_top_bit(long);
        let (raw, overflow, half, subtract) = if op.q == 0 {
            let raw = left.wrapping_sub(right).wrapping_sub(carry);
            let result = mask_mode(raw, long);
            let overflow = (left ^ right) & (left ^ result) & top != 0;
            (raw, overflow, half_sub_word(left, right, carry), FLAG_N)
        } else {
            let raw = left + right + carry;
            let result = mask_mode(raw, long);
            let overflow = (left ^ result) & (right ^ result) & top != 0;
            (raw, overflow, half_add_word(left, right, carry), 0)
        };
        let result = mask_mode(raw, long);
        self.cpu.index[0] = result;
        self.cpu.f = if result & top != 0 {
            crate::cpu::FLAG_S
        } else {
            0
        } | if result == 0 { crate::cpu::FLAG_Z } else { 0 }
            | (self.cpu.f & FLAG_UNDOCUMENTED)
            | if overflow { FLAG_PV } else { 0 }
            | subtract
            | if raw & (top << 1) != 0 { FLAG_C } else { 0 }
            | half;
    }

    #[inline(always)]
    fn extended_x1_z4(&mut self, op: &Opcode) {
        if op.q != 0 {
            self.schedule.cycles += 4;
            let value = self.read_pair(op.p);
            self.write_pair(op.p, (value & 0xFF) * (value >> 8 & 0xFF));
            return;
        }
        match op.p {
            0 => {
                let old = self.cpu.a;
                let result = old.wrapping_neg();
                self.cpu.a = result;
                self.cpu.f = sign_zero(result)
                    | (self.cpu.f & FLAG_UNDOCUMENTED)
                    | if old == 0x80 { FLAG_PV } else { 0 }
                    | FLAG_N
                    | if old != 0 { FLAG_C } else { 0 }
                    | half_sub(0, u32::from(old), 0);
            }
            1 => {
                self.cpu.prefix = PREFIX_IY;
                self.cpu.index[PREFIX_IX] = self.index_address();
            }
            2 => {
                let value = self.cpu.a & self.fetch_byte();
                self.test_flags(value);
            }
            _ => {
                let port = u32::from(self.cpu.c());
                let value = self.port_in(port) & self.fetch_byte();
                self.test_flags(value);
            }
        }
    }

    #[inline(always)]
    fn extended_x1_z5(&mut self, op: &Opcode) {
        match op.y {
            0 | 1 => {
                self.schedule.ief1 = self.cpu.ief2;
                self.return_from_call();
            }
            2 => {
                self.cpu.prefix = PREFIX_IX;
                self.cpu.index[PREFIX_IY] = self.index_address();
            }
            3 | 6 => self.trap(),
            4 => {
                let offset = self.fetch_offset();
                self.push_word(self.cpu.ix().wrapping_add_signed(offset));
            }
            5 => {
                if self.cpu.adl {
                    self.cpu.mbase = self.cpu.a;
                }
            }
            _ => self.cpu.madl = true,
        }
    }

    #[inline(always)]
    fn extended_x1_z7(&mut self, op: &Opcode) {
        match op.y {
            0 => self.cpu.i = u16::from(self.cpu.a),
            1 => self.cpu.r = self.cpu.a.rotate_left(1),
            2 | 3 => {
                self.cpu.a = if op.y == 2 {
                    self.cpu.i as u8
                } else {
                    self.cpu.r.rotate_right(1)
                };
                self.cpu.f = sign_zero(self.cpu.a)
                    | (self.cpu.f & (FLAG_UNDOCUMENTED | FLAG_C))
                    | if self.schedule.ief1 { FLAG_PV } else { 0 };
            }
            4 | 5 => {
                let old = self.cpu.a;
                let memory = self.read_byte(self.cpu.hl());
                self.schedule.cycles += 1;
                let written = if op.y == 4 {
                    self.cpu.a = (old & 0xF0) | (memory & 0x0F);
                    memory >> 4 | old << 4
                } else {
                    self.cpu.a = (old & 0xF0) | memory >> 4;
                    memory << 4 | (old & 0x0F)
                };
                self.write_byte(self.cpu.hl(), written);
                self.cpu.f =
                    (self.cpu.f & (FLAG_C | FLAG_UNDOCUMENTED)) | sign_zero_parity(self.cpu.a);
            }
            _ => self.trap(),
        }
    }
}
