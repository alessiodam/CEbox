use crate::{
    calc::Calc,
    cpu::{
        FLAG_C, FLAG_H, FLAG_N, FLAG_PV, FLAG_UNDOCUMENTED, FLAG_Z,
        alu::{half_sub, sign_zero},
        execute::{Flow, Opcode},
        mask_mode,
    },
};

const TRAP_RESUME_OFFSET: u32 = 2;
const SHORT_REPEAT_OPCODES: [u8; 5] = [0x92, 0x9A, 0x9C, 0xBA, 0xCA];
const OPCODE_LDI: u8 = 0xA0;
const OPCODE_LDD: u8 = 0xA8;
const OPCODE_LDIR: u8 = 0xB0;
const OPCODE_LDDR: u8 = 0xB8;

pub(super) fn block_valid(opcode: u8) -> bool {
    let op = Opcode::new(opcode);
    let group = op.x << 2 | op.p;
    match op.z {
        0 | 1 => group == 0xA || group == 0xB,
        2 | 3 => (0x8..=0xC).contains(&group),
        4 => true,
        _ => false,
    }
}

impl Calc {
    pub(super) fn start_block(&mut self, opcode: u8) -> Flow {
        if !block_valid(opcode) {
            let rewind = 2 + u32::from(self.cpu.suffix);
            self.cpu.pc = self.address_mode(self.cpu.pc.wrapping_sub(rewind), self.cpu.adl);
            self.trap();
            self.cpu.pc =
                self.address_mode(self.cpu.pc.wrapping_add(TRAP_RESUME_OFFSET), self.cpu.adl);
            return Flow::Done;
        }
        let rewind = 2 + u32::from(self.cpu.suffix);
        self.cpu.pc = self.address_mode(self.cpu.pc.wrapping_sub(rewind), self.cpu.adl);
        self.cpu.block_opcode = opcode;
        self.continue_block()
    }

    pub(super) fn continue_block(&mut self) -> Flow {
        if !self.run_block() {
            return Flow::Done;
        }
        if self.cpu.in_block {
            return Flow::Block;
        }
        let forward = 2 + u32::from(self.cpu.suffix);
        self.cpu.pc = self.address_mode(self.cpu.pc.wrapping_add(forward), self.cpu.adl);
        Flow::Done
    }

    fn set_flag(&mut self, mask: u8, set: bool) {
        if set {
            self.cpu.f |= mask;
        } else {
            self.cpu.f &= !mask;
        }
    }

    fn step_de(&mut self, delta: i32) {
        self.cpu.de = mask_mode(self.cpu.de.wrapping_add_signed(delta), self.cpu.long_data);
    }

    fn step_c(&mut self, delta: i32) {
        self.cpu
            .set_c(self.cpu.c().wrapping_add_signed(delta as i8));
    }

    fn decrement_b(&mut self) -> u8 {
        let old = self.cpu.b();
        self.cpu.set_b(old.wrapping_sub(1));
        old
    }

    fn multiple_flags(&mut self, old_b: u8, value: u8) {
        self.cpu.f = sign_zero(self.cpu.b())
            | half_sub(u32::from(old_b), 0, 1)
            | if value & 0x80 != 0 { FLAG_N } else { 0 }
            | (self.cpu.f & FLAG_UNDOCUMENTED);
    }

    fn input_to_memory(&mut self, port: u32) -> u8 {
        let value = self.port_in(port);
        self.write_byte(self.cpu.hl(), value);
        value
    }

    fn memory_to_output(&mut self, port: u32) -> u8 {
        let value = self.read_byte(self.cpu.hl());
        self.port_out(port, value);
        value
    }

    fn run_block(&mut self) -> bool {
        match self.cpu.block_opcode {
            OPCODE_LDI => self.run_block_for(OPCODE_LDI),
            OPCODE_LDD => self.run_block_for(OPCODE_LDD),
            OPCODE_LDIR => self.run_block_for(OPCODE_LDIR),
            OPCODE_LDDR => self.run_block_for(OPCODE_LDDR),
            opcode => self.run_block_for(opcode),
        }
    }

    #[inline(always)]
    fn run_block_for(&mut self, opcode: u8) -> bool {
        let op = Opcode::new(opcode);
        let group = op.x << 2 | op.p;
        let delta: i32 = if op.q != 0 { -1 } else { 1 };
        let mut internal_cycles = 1;
        let mut repeat = (op.x | op.p) & 1 != 0;
        loop {
            let value;
            match op.z {
                0 => {
                    if group != 0xA && group != 0xB {
                        return false;
                    }
                    let byte = self.read_byte(self.cpu.hl());
                    self.write_byte(self.cpu.de, byte);
                    self.step_de(delta);
                    self.cpu.f &= !(FLAG_H | FLAG_N);
                    let remaining = self.decrement_bc_partial() != 0;
                    self.set_flag(FLAG_PV, remaining);
                    repeat &= remaining;
                }
                1 => {
                    match group {
                        0xA => {}
                        0xB => internal_cycles = 2,
                        _ => {
                            return false;
                        }
                    }
                    let old = self.read_byte(self.cpu.hl());
                    let result = self.cpu.a.wrapping_sub(old);
                    let remaining = self.decrement_bc_partial() != 0;
                    self.cpu.f = sign_zero(result)
                        | half_sub(u32::from(self.cpu.a), u32::from(old), 0)
                        | if remaining { FLAG_PV } else { 0 }
                        | FLAG_N
                        | (self.cpu.f & (FLAG_C | FLAG_UNDOCUMENTED));
                    repeat &= result != 0 && remaining;
                    if !repeat {
                        internal_cycles -= 1;
                    }
                }
                2 => {
                    match group {
                        0x8 => {
                            value = self.input_to_memory(u32::from(self.cpu.c()));
                            self.step_c(delta);
                            let old = self.decrement_b();
                            self.multiple_flags(old, value);
                        }
                        0x9 => {
                            value = self.input_to_memory(u32::from(self.cpu.c()));
                            self.step_c(delta);
                            self.decrement_b();
                            self.set_flag(FLAG_Z, self.cpu.b() == 0);
                            self.set_flag(FLAG_N, value & 0x80 != 0);
                        }
                        0xA | 0xB => {
                            value = self.input_to_memory(self.cpu.bc);
                            self.decrement_b();
                            self.set_flag(FLAG_Z, self.cpu.b() == 0);
                            self.set_flag(FLAG_N, value & 0x80 != 0);
                        }
                        0xC => {
                            value = self.input_to_memory(self.cpu.de);
                            let done = self.decrement_bc_partial() == 0;
                            self.set_flag(FLAG_Z, done);
                            self.set_flag(FLAG_N, value & 0x80 != 0);
                        }
                        _ => {
                            return false;
                        }
                    }
                    repeat &= !self.cpu.flag(FLAG_Z);
                }
                3 => {
                    match group {
                        0x8 | 0x9 => {
                            value = self.memory_to_output(u32::from(self.cpu.c()));
                            self.step_c(delta);
                            let old = self.decrement_b();
                            self.multiple_flags(old, value);
                        }
                        0xA | 0xB => {
                            value = self.memory_to_output(self.cpu.bc);
                            self.decrement_b();
                            self.set_flag(FLAG_Z, self.cpu.b() == 0);
                            self.set_flag(FLAG_N, value & 0x80 != 0);
                        }
                        0xC => {
                            value = self.memory_to_output(self.cpu.de);
                            let done = self.decrement_bc_partial() == 0;
                            self.set_flag(FLAG_Z, done);
                            self.set_flag(FLAG_N, value & 0x80 != 0);
                        }
                        _ => {
                            return false;
                        }
                    }
                    repeat &= !self.cpu.flag(FLAG_Z);
                }
                4 => {
                    if group & 1 != 0 {
                        value = if group & 2 != 0 {
                            self.memory_to_output(self.cpu.de)
                        } else {
                            self.input_to_memory(self.cpu.de)
                        };
                        self.step_de(delta);
                        let done = self.decrement_bc_partial() == 0;
                        self.set_flag(FLAG_Z, done);
                        repeat &= !done;
                    } else {
                        value = if group & 2 != 0 {
                            self.memory_to_output(self.cpu.bc)
                        } else {
                            self.input_to_memory(self.cpu.bc)
                        };
                        self.step_c(delta);
                        self.decrement_b();
                        self.set_flag(FLAG_Z, self.cpu.b() == 0);
                    }
                    self.set_flag(FLAG_N, value & 0x80 != 0);
                }
                _ => {
                    return false;
                }
            }
            self.cpu.index[0] =
                mask_mode(self.cpu.hl().wrapping_add_signed(delta), self.cpu.long_data);
            self.schedule.cycles += internal_cycles;
            if repeat {
                let step = if SHORT_REPEAT_OPCODES.contains(&opcode) {
                    2
                } else {
                    4
                };
                self.cpu.r = self.cpu.r.wrapping_add(step);
            }
            self.cpu.in_block = repeat;
            if !(repeat && self.schedule.cycles < self.schedule.next) {
                return true;
            }
        }
    }
}
