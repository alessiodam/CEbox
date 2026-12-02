use crate::{
    calc::Calc,
    cpu::{
        FLAG_C, FLAG_H, FLAG_PV, FLAG_S, FLAG_UNDOCUMENTED, FLAG_Z, PREFIX_IX, PREFIX_IY,
        PREFIX_NONE,
        alu::{half_add, half_add_word, half_sub, sign_zero, sign_zero_parity, word_top_bit},
        dispatch, mask_mode,
    },
    debug::FrameKind,
    schedule::SIGNAL_RESET,
};

const MAX_CHAINED_SUFFIXES: u32 = 0x10000;

pub struct Opcode {
    pub x: u8,
    pub y: u8,
    pub z: u8,
    pub p: u8,
    pub q: u8,
}

impl Opcode {
    pub fn new(opcode: u8) -> Opcode {
        let y = opcode >> 3 & 7;
        Opcode {
            x: opcode >> 6,
            y,
            z: opcode & 7,
            p: y >> 1,
            q: y & 1,
        }
    }
}

pub enum Flow {
    Done,
    Prefix,
    Block,
}

impl Calc {
    pub(crate) fn execute_instruction(&mut self) -> bool {
        let mut suffixes = 0;
        loop {
            let flow = if self.cpu.in_block {
                self.continue_block()
            } else {
                let opcode = self.fetch_byte();
                self.cpu.r = self.cpu.r.wrapping_add(2);
                dispatch::execute(self, opcode)
            };
            match flow {
                Flow::Done => {
                    self.cpu.clear_context();
                    return true;
                }
                Flow::Block => return false,
                Flow::Prefix => {
                    if self.cpu.suffix {
                        suffixes += 1;
                        if suffixes > MAX_CHAINED_SUFFIXES
                            || self.schedule.signals & SIGNAL_RESET != 0
                        {
                            return false;
                        }
                    }
                }
            }
        }
    }

    fn continue_prefixed(&mut self) -> Flow {
        if self.cpu.suffix {
            return Flow::Prefix;
        }
        let opcode = self.fetch_byte();
        self.cpu.r = self.cpu.r.wrapping_add(2);
        dispatch::execute(self, opcode)
    }

    fn prefixed_trap(&mut self) -> Flow {
        self.trap();
        Flow::Done
    }

    #[inline(always)]
    pub(super) fn execute_opcode(&mut self, opcode: u8) -> Flow {
        let op = Opcode::new(opcode);
        let prefixed = self.cpu.prefix != PREFIX_NONE;
        match op.x {
            0 => self.execute_x0(&op, prefixed),
            1 => {
                if op.z == op.y {
                    if prefixed && op.z != 4 && op.z != 5 {
                        return self.prefixed_trap();
                    }
                    if op.z < 4 {
                        self.cpu.long_data = opcode & 1 != 0;
                        self.cpu.long_instruction = opcode & 2 != 0;
                        self.cpu.suffix = true;
                        return Flow::Prefix;
                    }
                    if op.z == 6 {
                        self.schedule.cycles += 1;
                        self.halt();
                    }
                } else {
                    if prefixed && (op.z < 4 || op.z == 7) && (op.y < 4 || op.y == 7) {
                        return self.prefixed_trap();
                    }
                    self.move_register(op.z, op.y);
                }
                Flow::Done
            }
            2 => {
                if prefixed && (op.z < 4 || op.z == 7) {
                    return self.prefixed_trap();
                }
                let value = self.read_register(op.z);
                self.alu(op.y, value);
                Flow::Done
            }
            _ => self.execute_x3(opcode, &op, prefixed),
        }
    }

    #[inline(always)]
    fn move_register(&mut self, source: u8, destination: u8) {
        let prefix = self.cpu.prefix;
        self.cpu.prefix = if destination != 6 {
            prefix
        } else {
            PREFIX_NONE
        };
        let value = self.read_register(source);
        self.cpu.prefix = if source != 6 { prefix } else { PREFIX_NONE };
        self.write_register(destination, value);
    }

    fn relative_jump(&mut self) {
        let offset = self.fetch_offset();
        let target = mask_mode(self.cpu.pc.wrapping_add_signed(offset), self.cpu.long_data);
        self.cpu_prefetch(target, self.cpu.adl);
    }

    #[inline(always)]
    fn execute_x0(&mut self, op: &Opcode, prefixed: bool) -> Flow {
        match op.z {
            0 => {
                if prefixed {
                    return self.prefixed_trap();
                }
                match op.y {
                    0 => {}
                    1 => {
                        let af = self.cpu.af();
                        self.cpu.set_af(u32::from(self.cpu.alternate_af));
                        self.cpu.alternate_af = af;
                    }
                    2 => {
                        let b = self.cpu.b().wrapping_sub(1);
                        self.cpu.set_b(b);
                        if b != 0 {
                            self.schedule.cycles += 1;
                            self.relative_jump();
                        } else {
                            self.fetch_offset();
                        }
                    }
                    3 => self.relative_jump(),
                    _ => {
                        if self.cpu.condition(op.y - 4) {
                            self.schedule.cycles += 1;
                            self.relative_jump();
                        } else {
                            self.fetch_offset();
                        }
                    }
                }
            }
            1 => {
                if op.q == 0 {
                    if prefixed && op.p != 2 {
                        if op.y == 6 {
                            let address = self.index_address();
                            let value = self.read_word(address);
                            self.cpu.index[self.cpu.prefix ^ 1] = value;
                        } else {
                            self.trap();
                        }
                        return Flow::Done;
                    }
                    let value = self.fetch_word();
                    self.write_pair(op.p, value);
                } else {
                    let long = self.cpu.long_data;
                    let left = mask_mode(self.index_register(), long);
                    let right = mask_mode(self.read_pair(op.p), long);
                    let sum = left + right;
                    self.set_index_register(mask_mode(sum, long));
                    let carry_bit = word_top_bit(long) << 1;
                    self.cpu.f = (self.cpu.f & (FLAG_S | FLAG_Z | FLAG_PV | FLAG_UNDOCUMENTED))
                        | if sum & carry_bit != 0 { FLAG_C } else { 0 }
                        | half_add_word(left, right, 0);
                }
            }
            2 => {
                if prefixed && op.p != 2 {
                    return self.prefixed_trap();
                }
                match (op.q, op.p) {
                    (0, 0) => self.write_byte(self.cpu.bc, self.cpu.a),
                    (0, 1) => self.write_byte(self.cpu.de, self.cpu.a),
                    (0, 2) => {
                        let address = self.fetch_word();
                        let value = self.index_register();
                        self.write_word(address, value);
                    }
                    (0, _) => {
                        let address = self.fetch_word();
                        self.write_byte(address, self.cpu.a);
                    }
                    (_, 0) => self.cpu.a = self.read_byte(self.cpu.bc),
                    (_, 1) => self.cpu.a = self.read_byte(self.cpu.de),
                    (_, 2) => {
                        let address = self.fetch_word();
                        let value = self.read_word(address);
                        self.set_index_register(value);
                    }
                    _ => {
                        let address = self.fetch_word();
                        self.cpu.a = self.read_byte(address);
                    }
                }
            }
            3 => {
                if prefixed && op.p != 2 {
                    return self.prefixed_trap();
                }
                let value = self.read_pair(op.p);
                let value = if op.q == 0 {
                    value.wrapping_add(1)
                } else {
                    value.wrapping_sub(1)
                };
                self.write_pair(op.p, value);
            }
            4 | 5 => {
                if prefixed && (op.y < 4 || op.y == 7) {
                    return self.prefixed_trap();
                }
                let address = if op.y == 6 { self.index_address() } else { 0 };
                let old = self.read_register_at(op.y, address);
                self.schedule.cycles += u64::from(op.y == 6);
                let carry = self.cpu.f & FLAG_C;
                let undocumented = self.cpu.f & FLAG_UNDOCUMENTED;
                if op.z == 4 {
                    let new = old.wrapping_add(1);
                    self.write_register_at(op.y, address, new);
                    self.cpu.f = carry
                        | sign_zero(new)
                        | half_add(u32::from(old), 0, 1)
                        | if new == 0x80 { FLAG_PV } else { 0 }
                        | undocumented;
                } else {
                    let new = old.wrapping_sub(1);
                    self.write_register_at(op.y, address, new);
                    self.cpu.f = carry
                        | sign_zero(new)
                        | half_sub(u32::from(old), 0, 1)
                        | if old == 0x80 { FLAG_PV } else { 0 }
                        | crate::cpu::FLAG_N
                        | undocumented;
                }
            }
            6 => {
                if prefixed {
                    if op.y < 4 {
                        return self.prefixed_trap();
                    }
                    if op.y == 7 {
                        let address = self.index_address();
                        let value = self.other_index();
                        self.write_word(address, value);
                        return Flow::Done;
                    }
                }
                let address = if op.y == 6 { self.index_address() } else { 0 };
                let value = self.fetch_byte();
                self.write_register_at(op.y, address, value);
            }
            _ => {
                if prefixed {
                    let address = self.index_address();
                    if op.q != 0 {
                        let value = self.read_pair_hl(op.p);
                        self.write_word(address, value);
                    } else {
                        let value = self.read_word(address);
                        self.write_pair_hl(op.p, value);
                    }
                } else {
                    self.rotate_accumulator(op.y);
                }
            }
        }
        Flow::Done
    }

    #[inline(always)]
    fn execute_x3(&mut self, opcode: u8, op: &Opcode, prefixed: bool) -> Flow {
        if prefixed && opcode & 1 == 0 {
            return self.prefixed_trap();
        }
        match op.z {
            0 => {
                self.schedule.cycles += 1;
                if self.cpu.condition(op.y) {
                    self.cpu.r = self.cpu.r.wrapping_add(2);
                    self.return_from_call();
                }
            }
            1 => {
                if op.q == 0 {
                    if prefixed && op.p != 2 {
                        return self.prefixed_trap();
                    }
                    let value = self.pop_word();
                    self.write_pair_af(op.p, value);
                } else {
                    if prefixed && op.p < 2 {
                        return self.prefixed_trap();
                    }
                    match op.p {
                        0 => self.return_from_call(),
                        1 => {
                            std::mem::swap(&mut self.cpu.bc, &mut self.cpu.alternate_bc);
                            std::mem::swap(&mut self.cpu.de, &mut self.cpu.alternate_de);
                            self.cpu.index.swap(0, 1);
                        }
                        2 => {
                            self.discard_prefetch();
                            let target = self.index_register();
                            self.cpu_prefetch(target, self.cpu.long_data);
                        }
                        _ => {
                            let value = self.index_register();
                            self.write_sp(value);
                        }
                    }
                }
            }
            2 => {
                if self.cpu.condition(op.y) {
                    self.schedule.cycles += 1;
                    let target = self.fetch_word_no_prefetch();
                    self.cpu_prefetch(target, self.cpu.long_data);
                } else {
                    self.fetch_word();
                }
            }
            3 => return self.execute_x3_z3(op, prefixed),
            4 => {
                if self.cpu.condition(op.y) {
                    let target = self.fetch_word_no_prefetch();
                    self.schedule.cycles += u64::from(!self.cpu.suffix && !self.cpu.adl);
                    self.call(target, self.cpu.long_instruction, self.cpu.suffix);
                } else {
                    self.fetch_word();
                }
            }
            5 => {
                if prefixed && op.y != 4 {
                    return self.prefixed_trap();
                }
                if op.q == 0 {
                    self.cpu.r = self
                        .cpu
                        .r
                        .wrapping_add(u8::from(!prefixed && self.cpu.long_data) << 1);
                    let value = self.read_pair_af(op.p);
                    self.push_word(value);
                } else {
                    match op.p {
                        0 => {
                            let target = self.fetch_word_no_prefetch();
                            self.call(target, self.cpu.long_instruction, self.cpu.suffix);
                        }
                        1 => {
                            if prefixed {
                                return self.prefixed_trap();
                            }
                            self.cpu.prefix = PREFIX_IX;
                            return self.continue_prefixed();
                        }
                        2 => return self.execute_extended(),
                        _ => {
                            if prefixed {
                                return self.prefixed_trap();
                            }
                            self.cpu.prefix = PREFIX_IY;
                            return self.continue_prefixed();
                        }
                    }
                }
            }
            6 => {
                let value = self.fetch_byte();
                self.alu(op.y, value);
            }
            _ => {
                if prefixed {
                    return self.prefixed_trap();
                }
                let long = self.cpu.long_data;
                let return_address = self.cpu.pc;
                self.restart(u32::from(op.y) << 3, long, long, self.cpu.suffix);
                self.debug_call(FrameKind::Restart, return_address);
            }
        }
        Flow::Done
    }

    #[inline(always)]
    fn execute_x3_z3(&mut self, op: &Opcode, prefixed: bool) -> Flow {
        if prefixed && op.y != 1 && op.y != 4 {
            return self.prefixed_trap();
        }
        match op.y {
            0 => {
                self.schedule.cycles += 1;
                let target = self.fetch_word_no_prefetch();
                self.cpu_prefetch(target, self.cpu.long_data);
            }
            1 => self.execute_bit_group(prefixed),
            2 => {
                let port = u32::from(self.cpu.a) << 8 | u32::from(self.fetch_byte());
                self.port_out(port, self.cpu.a);
            }
            3 => {
                let port = u32::from(self.cpu.a) << 8 | u32::from(self.fetch_byte());
                self.cpu.a = self.port_in(port);
            }
            4 => {
                let pointer = self.read_sp();
                let old = self.read_word(pointer);
                let new = self.index_register();
                self.set_index_partial(old);
                self.write_word(pointer, new);
            }
            5 => {
                let long = self.cpu.long_data;
                let de = mask_mode(self.cpu.de, long);
                self.cpu.de = mask_mode(self.cpu.hl(), long);
                self.cpu.index[0] = de;
            }
            6 => {
                self.schedule.ei_pending = false;
                self.schedule.ief1 = false;
                self.cpu.ief2 = false;
                self.schedule.restore_next();
            }
            _ => {
                self.schedule.ei_pending = true;
                self.schedule.ei_cycle = self.schedule.cycles + 1;
                self.schedule.restore_next();
            }
        }
        Flow::Done
    }

    fn execute_bit_group(&mut self, prefixed: bool) {
        let address = self.index_address();
        let opcode = self.fetch_byte();
        dispatch::execute_bit(self, opcode, prefixed, address);
    }

    #[inline(always)]
    pub(super) fn execute_bit_opcode(&mut self, opcode: u8, prefixed: bool, address: u32) {
        let op = Opcode::new(opcode);
        if !prefixed {
            self.cpu.r = self.cpu.r.wrapping_add(2);
        }
        if prefixed && op.z != 6 {
            self.trap_rewind(2);
            return;
        }
        if op.x == 0 && op.y == 6 {
            self.trap_rewind(1 + u32::from(prefixed));
            return;
        }
        let old = self.read_register_at(op.z, address);
        match op.x {
            0 => self.rotate(op.y, op.z, address, old),
            1 => {
                let tested = old & (1 << op.y);
                self.cpu.f =
                    sign_zero_parity(tested) | (self.cpu.f & (FLAG_UNDOCUMENTED | FLAG_C)) | FLAG_H;
            }
            2 => {
                self.schedule.cycles += u64::from(op.z == 6);
                self.write_register_at(op.z, address, old & !(1 << op.y));
            }
            _ => {
                self.schedule.cycles += u64::from(op.z == 6);
                self.write_register_at(op.z, address, old | 1 << op.y);
            }
        }
    }
}
