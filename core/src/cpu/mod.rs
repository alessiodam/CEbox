mod alu;
mod block;
mod dispatch;
mod execute;
mod extended;

use crate::{
    calc::Calc,
    debug::FrameKind,
    state::{Persist, Reader, StateError, Writer},
};

pub const FLAG_C: u8 = 1 << 0;
pub const FLAG_N: u8 = 1 << 1;
pub const FLAG_PV: u8 = 1 << 2;
pub const FLAG_3: u8 = 1 << 3;
pub const FLAG_H: u8 = 1 << 4;
pub const FLAG_5: u8 = 1 << 5;
pub const FLAG_Z: u8 = 1 << 6;
pub const FLAG_S: u8 = 1 << 7;
pub const FLAG_UNDOCUMENTED: u8 = FLAG_3 | FLAG_5;

pub const PREFIX_NONE: usize = 0;
pub const PREFIX_IX: usize = 2;
pub const PREFIX_IY: usize = 3;

const INDEX_HL: usize = 0;
const INDEX_ALTERNATE_HL: usize = 1;
const ADDRESS_MASK: u32 = 0xFF_FFFF;
const SHORT_MASK: u32 = 0xFFFF;
const VECTOR_NMI: u32 = 0x66;
const VECTOR_IM1: u32 = 0x38;
const RST_MASK: u8 = 0x38;
const MODE_IM1: u8 = 2;
const MODE_IM2: u8 = 3;

#[derive(Clone, Debug, Default)]
pub struct Cpu {
    pub a: u8,
    pub f: u8,
    pub bc: u32,
    pub de: u32,
    pub index: [u32; 4],
    pub alternate_af: u16,
    pub alternate_bc: u32,
    pub alternate_de: u32,
    pub sps: u16,
    pub spl: u32,
    pub pc: u32,
    pub i: u16,
    pub r: u8,
    pub mbase: u8,
    pub adl: bool,
    pub madl: bool,
    pub ief2: bool,
    pub im: u8,
    pub halted: bool,
    pub in_block: bool,
    pub prefix: usize,
    pub suffix: bool,
    pub long_data: bool,
    pub long_instruction: bool,
    pub prefetch: u8,
    pub block_opcode: u8,
}

pub fn mask_mode(value: u32, long: bool) -> u32 {
    value & if long { ADDRESS_MASK } else { SHORT_MASK }
}

fn parity_even(value: u8) -> bool {
    value.count_ones().is_multiple_of(2)
}

impl Cpu {
    pub fn hl(&self) -> u32 {
        self.index[INDEX_HL]
    }

    pub fn ix(&self) -> u32 {
        self.index[PREFIX_IX]
    }

    pub fn iy(&self) -> u32 {
        self.index[PREFIX_IY]
    }

    pub fn alternate_hl(&self) -> u32 {
        self.index[INDEX_ALTERNATE_HL]
    }

    pub fn af(&self) -> u16 {
        u16::from(self.a) << 8 | u16::from(self.f)
    }

    fn set_af(&mut self, value: u32) {
        self.a = (value >> 8) as u8;
        self.f = value as u8;
    }

    fn flag(&self, mask: u8) -> bool {
        self.f & mask != 0
    }

    fn carry(&self) -> u8 {
        self.f & FLAG_C
    }

    fn b(&self) -> u8 {
        (self.bc >> 8) as u8
    }

    fn c(&self) -> u8 {
        self.bc as u8
    }

    fn set_b(&mut self, value: u8) {
        self.bc = (self.bc & !0xFF00) | u32::from(value) << 8;
    }

    fn set_c(&mut self, value: u8) {
        self.bc = (self.bc & !0xFF) | u32::from(value);
    }

    fn condition(&self, code: u8) -> bool {
        let flag = match code >> 1 {
            0 => FLAG_Z,
            1 => FLAG_C,
            2 => FLAG_PV,
            _ => FLAG_S,
        };
        self.flag(flag) == (code & 1 != 0)
    }

    pub fn clear_context(&mut self) {
        self.prefix = PREFIX_NONE;
        self.suffix = false;
        self.long_data = self.adl;
        self.long_instruction = self.adl;
    }

    pub fn reset(&mut self) {
        *self = Cpu::default();
    }
}

impl Calc {
    pub(crate) fn address_mode(&self, address: u32, long: bool) -> u32 {
        if long {
            address & ADDRESS_MASK
        } else {
            u32::from(self.cpu.mbase) << 16 | (address & SHORT_MASK)
        }
    }

    pub(crate) fn cpu_prefetch(&mut self, address: u32, long: bool) {
        self.cpu.adl = long;
        self.cpu.pc = self.address_mode(address, long);
        self.fetch_into_prefetch(self.cpu.pc);
    }

    fn fetch_byte(&mut self) -> u8 {
        let value = self.cpu.prefetch;
        self.cpu_prefetch(self.cpu.pc.wrapping_add(1), self.cpu.adl);
        value
    }

    fn discard_prefetch(&mut self) {
        let address = self.address_mode(self.cpu.pc.wrapping_add(1), self.cpu.adl);
        self.read_memory(address, true);
    }

    fn fetch_offset(&mut self) -> i32 {
        i32::from(self.fetch_byte() as i8)
    }

    fn fetch_word(&mut self) -> u32 {
        let mut value = u32::from(self.fetch_byte());
        value |= u32::from(self.fetch_byte()) << 8;
        if self.cpu.long_instruction {
            value |= u32::from(self.fetch_byte()) << 16;
        }
        value
    }

    fn fetch_word_no_prefetch(&mut self) -> u32 {
        let mut value = u32::from(self.fetch_byte());
        value |= u32::from(self.cpu.prefetch) << 8;
        if self.cpu.long_instruction {
            self.fetch_byte();
            value |= u32::from(self.cpu.prefetch) << 16;
        }
        self.cpu.pc = self.cpu.pc.wrapping_add(1);
        value
    }

    fn read_byte(&mut self, address: u32) -> u8 {
        let address = self.address_mode(address, self.cpu.long_data);
        self.read_data(address)
    }

    fn write_byte(&mut self, address: u32, value: u8) {
        let address = self.address_mode(address, self.cpu.long_data);
        self.write_data(address, value);
    }

    fn read_word(&mut self, address: u32) -> u32 {
        let mut value = u32::from(self.read_byte(address));
        value |= u32::from(self.read_byte(address.wrapping_add(1))) << 8;
        if self.cpu.long_data {
            value |= u32::from(self.read_byte(address.wrapping_add(2))) << 16;
        }
        value
    }

    fn write_word(&mut self, address: u32, value: u32) {
        self.write_byte(address, value as u8);
        self.write_byte(address.wrapping_add(1), (value >> 8) as u8);
        if self.cpu.long_data {
            self.write_byte(address.wrapping_add(2), (value >> 16) as u8);
        }
    }

    fn stack_pointer(&self, long: bool) -> u32 {
        if long {
            self.cpu.spl
        } else {
            u32::from(self.cpu.sps)
        }
    }

    fn set_stack_pointer(&mut self, long: bool, value: u32) {
        if long {
            self.cpu.spl = value & ADDRESS_MASK;
        } else {
            self.cpu.sps = value as u16;
        }
    }

    fn pop_byte_mode(&mut self, long: bool) -> u8 {
        let pointer = self.stack_pointer(long);
        let address = self.address_mode(pointer, long);
        self.set_stack_pointer(long, pointer.wrapping_add(1));
        self.read_data(address)
    }

    fn push_byte_mode(&mut self, value: u8, long: bool) {
        let pointer = self.stack_pointer(long).wrapping_sub(1);
        self.set_stack_pointer(long, pointer);
        let address = self.address_mode(pointer, long);
        self.write_data(address, value);
    }

    fn push_word(&mut self, value: u32) {
        let long = self.cpu.long_data;
        if long {
            self.push_byte_mode((value >> 16) as u8, long);
        }
        self.push_byte_mode((value >> 8) as u8, long);
        self.push_byte_mode(value as u8, long);
    }

    fn pop_word(&mut self) -> u32 {
        let long = self.cpu.long_data;
        let mut value = u32::from(self.pop_byte_mode(long));
        value |= u32::from(self.pop_byte_mode(long)) << 8;
        if long {
            value |= u32::from(self.pop_byte_mode(long)) << 16;
        }
        value
    }

    fn read_sp(&self) -> u32 {
        self.stack_pointer(self.cpu.long_data)
    }

    fn write_sp(&mut self, value: u32) {
        self.set_stack_pointer(self.cpu.long_data, value);
    }

    fn port_in(&mut self, port: u32) -> u8 {
        if self.unprivileged_code() {
            return 0;
        }
        self.read_port(port as u16)
    }

    fn port_out(&mut self, port: u32, value: u8) {
        if self.unprivileged_code() {
            self.debug.monitor.privilege_violations += 1;
            self.control.protection_status |= 2;
            self.schedule.trigger_nmi();
        }
        self.write_port(port as u16, value);
    }

    fn index_register(&self) -> u32 {
        self.cpu.index[self.cpu.prefix]
    }

    fn set_index_register(&mut self, value: u32) {
        self.cpu.index[self.cpu.prefix] = value & ADDRESS_MASK;
    }

    fn set_index_partial(&mut self, value: u32) {
        let value = mask_mode(value, self.cpu.long_data);
        let register = &mut self.cpu.index[self.cpu.prefix];
        if self.cpu.long_data {
            *register = value;
        } else {
            *register = (*register & !SHORT_MASK) | value;
        }
    }

    fn other_index(&self) -> u32 {
        self.cpu.index[self.cpu.prefix ^ 1]
    }

    fn index_address(&mut self) -> u32 {
        let mut value = self.index_register();
        if self.cpu.prefix != PREFIX_NONE {
            value = value.wrapping_add_signed(self.fetch_offset());
        }
        mask_mode(value, self.cpu.long_data)
    }

    #[inline]
    fn read_register(&mut self, register: u8) -> u8 {
        if register == 6 {
            return self.read_indexed_memory();
        }
        self.read_register_at(register, 0)
    }

    #[inline(never)]
    fn read_indexed_memory(&mut self) -> u8 {
        let address = self.index_address();
        self.read_byte(address)
    }

    #[inline]
    fn write_register(&mut self, register: u8, value: u8) {
        if register == 6 {
            self.write_indexed_memory(value);
        } else {
            self.write_register_at(register, 0, value);
        }
    }

    #[inline(never)]
    fn write_indexed_memory(&mut self, value: u8) {
        let address = self.index_address();
        self.write_byte(address, value);
    }

    #[inline]
    fn read_register_at(&mut self, register: u8, address: u32) -> u8 {
        let index = self.cpu.index[self.cpu.prefix];
        match register {
            0 => self.cpu.b(),
            1 => self.cpu.c(),
            2 => (self.cpu.de >> 8) as u8,
            3 => self.cpu.de as u8,
            4 => (index >> 8) as u8,
            5 => index as u8,
            6 => self.read_byte(address),
            _ => self.cpu.a,
        }
    }

    #[inline]
    fn write_register_at(&mut self, register: u8, address: u32, value: u8) {
        let index = &mut self.cpu.index[self.cpu.prefix];
        match register {
            0 => self.cpu.set_b(value),
            1 => self.cpu.set_c(value),
            2 => self.cpu.de = (self.cpu.de & !0xFF00) | u32::from(value) << 8,
            3 => self.cpu.de = (self.cpu.de & !0xFF) | u32::from(value),
            4 => *index = (*index & !0xFF00) | u32::from(value) << 8,
            5 => *index = (*index & !0xFF) | u32::from(value),
            6 => self.write_byte(address, value),
            _ => self.cpu.a = value,
        }
    }

    fn read_pair(&self, pair: u8) -> u32 {
        let value = match pair {
            0 => self.cpu.bc,
            1 => self.cpu.de,
            2 => self.index_register(),
            _ => self.read_sp(),
        };
        mask_mode(value, self.cpu.long_data)
    }

    fn write_pair(&mut self, pair: u8, value: u32) {
        let value = mask_mode(value, self.cpu.long_data);
        match pair {
            0 => self.cpu.bc = value,
            1 => self.cpu.de = value,
            2 => self.set_index_register(value),
            _ => self.write_sp(value),
        }
    }

    fn read_pair_af(&self, pair: u8) -> u32 {
        if pair == 3 {
            u32::from(self.cpu.af())
        } else {
            self.read_pair(pair)
        }
    }

    fn write_pair_af(&mut self, pair: u8, value: u32) {
        if pair == 3 {
            self.cpu.set_af(value);
        } else {
            self.write_pair(pair, value);
        }
    }

    fn read_pair_hl(&self, pair: u8) -> u32 {
        let value = match pair {
            0 => self.cpu.bc,
            1 => self.cpu.de,
            2 => self.cpu.hl(),
            _ => self.index_register(),
        };
        mask_mode(value, self.cpu.long_data)
    }

    fn write_pair_hl(&mut self, pair: u8, value: u32) {
        let value = mask_mode(value, self.cpu.long_data);
        match pair {
            0 => self.cpu.bc = value,
            1 => self.cpu.de = value,
            2 => self.cpu.index[INDEX_HL] = value,
            _ => self.set_index_register(value),
        }
    }

    fn decrement_bc_partial(&mut self) -> u32 {
        let value = mask_mode(self.cpu.bc.wrapping_sub(1), self.cpu.long_data);
        if self.cpu.long_data {
            self.cpu.bc = value;
        } else {
            self.cpu.bc = (self.cpu.bc & !SHORT_MASK) | value;
        }
        value
    }

    fn push_mode_byte(&mut self) {
        let value = u8::from(self.cpu.madl) << 1 | u8::from(self.cpu.adl);
        self.push_byte_mode(value, true);
    }

    fn restart(&mut self, address: u32, stack: bool, long: bool, mixed: bool) {
        self.schedule.cycles += 1;
        if mixed {
            if self.cpu.adl {
                self.push_byte_mode((self.cpu.pc >> 16) as u8, true);
                self.push_mode_byte();
            }
            self.push_byte_mode((self.cpu.pc >> 8) as u8, stack);
            self.push_byte_mode(self.cpu.pc as u8, stack);
            if !self.cpu.adl {
                self.push_mode_byte();
            }
        } else {
            self.push_word(self.cpu.pc);
        }
        self.cpu_prefetch(address, long);
    }

    fn call(&mut self, address: u32, long: bool, mixed: bool) {
        let return_address = self.cpu.pc;
        if mixed {
            let stack = self.cpu.long_instruction || (self.cpu.long_data && !self.cpu.adl);
            self.cpu.r = self
                .cpu
                .r
                .wrapping_add(u8::from(self.cpu.long_instruction) << 1);
            if self.cpu.adl {
                self.push_byte_mode((self.cpu.pc >> 16) as u8, true);
                if !self.cpu.long_instruction {
                    self.push_mode_byte();
                }
            }
            self.push_byte_mode((self.cpu.pc >> 8) as u8, stack);
            self.push_byte_mode(self.cpu.pc as u8, stack);
            if self.cpu.long_instruction || !self.cpu.adl {
                self.push_mode_byte();
            }
        } else {
            self.push_word(self.cpu.pc);
        }
        self.cpu_prefetch(address, long);
        self.debug_call(FrameKind::Call, return_address);
    }

    fn interrupt(&mut self, address: u32) {
        let adl = self.cpu.adl;
        let madl = self.cpu.madl;
        self.restart(address, adl, adl | madl, madl);
    }

    fn trap_rewind(&mut self, rewind: u32) {
        self.debug.monitor.traps += 1;
        self.discard_prefetch();
        self.schedule.cycles += 1;
        self.cpu.pc = mask_mode(self.cpu.pc.wrapping_sub(rewind), self.cpu.adl);
        self.cpu.clear_context();
        self.interrupt(0);
    }

    fn trap(&mut self) {
        self.trap_rewind(1);
    }

    fn return_from_call(&mut self) {
        let mut long = self.cpu.adl;
        self.schedule.cycles += 1;
        let address = if self.cpu.suffix {
            long = self.pop_byte_mode(true) & 1 != 0;
            let adl = self.cpu.adl;
            let mut address = u32::from(self.pop_byte_mode(adl));
            address |= u32::from(self.pop_byte_mode(adl)) << 8;
            if long {
                let upper = u32::from(self.pop_byte_mode(true)) << 16;
                address |= mask_mode(upper, self.cpu.adl || self.cpu.long_data);
            }
            address
        } else {
            self.pop_word()
        };
        self.cpu_prefetch(address, long);
        self.debug_return();
    }

    pub(crate) fn halt(&mut self) {
        self.cpu.halted = true;
        self.schedule.restore_next();
        if self.schedule.cycles < self.schedule.next {
            self.schedule.cycles = self.schedule.next;
        }
    }

    pub(crate) fn dispatch_interrupt(&mut self) {
        if self.cpu.halted {
            self.schedule.cycles += 1;
        } else {
            self.discard_prefetch();
        }
        self.schedule.cycles += 1;
        let long = self.cpu.adl || self.cpu.madl;
        self.cpu.long_data = long;
        self.cpu.long_instruction = long;
        self.schedule.ief1 = false;
        self.cpu.halted = false;
        self.cpu.in_block = false;
        let return_address = self.cpu.pc;
        let kind = if self.schedule.nmi {
            FrameKind::NonMaskable
        } else {
            FrameKind::Interrupt
        };
        if self.schedule.nmi {
            self.schedule.nmi = false;
            self.interrupt(VECTOR_NMI);
        } else {
            self.cpu.ief2 = false;
            if self.cpu.im == MODE_IM1 {
                self.interrupt(VECTOR_IM1);
            } else if self.im2_supported() && self.cpu.im == MODE_IM2 {
                self.schedule.cycles += 1;
                let vector = u32::from(self.cpu.i) << 8 | u32::from(self.noise());
                let address = self.read_word(vector);
                self.interrupt(address);
            } else {
                let address = u32::from(self.noise() & RST_MASK);
                self.interrupt(address);
            }
        }
        self.debug_call(kind, return_address);
        self.schedule.restore_next();
        self.cpu.clear_context();
    }
}

impl Persist for Cpu {
    fn save(&self, writer: &mut Writer) {
        writer.u8(self.a);
        writer.u8(self.f);
        writer.u32(self.bc);
        writer.u32(self.de);
        writer.u32s(&self.index);
        writer.u16(self.alternate_af);
        writer.u32(self.alternate_bc);
        writer.u32(self.alternate_de);
        writer.u16(self.sps);
        writer.u32(self.spl);
        writer.u32(self.pc);
        writer.u16(self.i);
        writer.u8(self.r);
        writer.u8(self.mbase);
        for flag in [
            self.adl,
            self.madl,
            self.ief2,
            self.halted,
            self.in_block,
            self.suffix,
            self.long_data,
            self.long_instruction,
        ] {
            writer.bool(flag);
        }
        writer.u8(self.im);
        writer.usize(self.prefix);
        writer.u8(self.prefetch);
        writer.u8(self.block_opcode);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.a = reader.u8()?;
        self.f = reader.u8()?;
        self.bc = reader.u32()? & ADDRESS_MASK;
        self.de = reader.u32()? & ADDRESS_MASK;
        reader.u32s(&mut self.index)?;
        for register in &mut self.index {
            *register &= ADDRESS_MASK;
        }
        self.alternate_af = reader.u16()?;
        self.alternate_bc = reader.u32()? & ADDRESS_MASK;
        self.alternate_de = reader.u32()? & ADDRESS_MASK;
        self.sps = reader.u16()?;
        self.spl = reader.u32()? & ADDRESS_MASK;
        self.pc = reader.u32()? & ADDRESS_MASK;
        self.i = reader.u16()?;
        self.r = reader.u8()?;
        self.mbase = reader.u8()?;
        self.adl = reader.bool()?;
        self.madl = reader.bool()?;
        self.ief2 = reader.bool()?;
        self.halted = reader.bool()?;
        self.in_block = reader.bool()?;
        self.suffix = reader.bool()?;
        self.long_data = reader.bool()?;
        self.long_instruction = reader.bool()?;
        self.im = reader.choice(4, "interrupt mode")?;
        self.prefix = reader.usize(PREFIX_IY, "index prefix")?;
        if self.prefix == INDEX_ALTERNATE_HL {
            return Err(StateError::Invalid("index prefix"));
        }
        self.prefetch = reader.u8()?;
        self.block_opcode = reader.u8()?;
        if self.in_block && !block::block_valid(self.block_opcode) {
            return Err(StateError::Invalid("block opcode"));
        }
        Ok(())
    }
}
