use crate::coprocessor::{
    Coprocessor, Fault, FaultKind,
    cpu::{EXCEPTION_SUPERVISOR_CALL, PROGRAM_COUNTER, SLEEP_DEEP, STACK_POINTER},
};

pub(super) type Step = Result<(), FaultKind>;

const WORD: u32 = 4;
const HALF: u32 = 2;
const BYTE: u32 = 1;
const SIGN_BIT: u32 = 1 << 31;
const LINK_MASK: u32 = 0xD000;
const SPECIAL_STACKS: [u32; 2] = [8, 9];
const SPECIAL_INTERRUPT_MASK: u32 = 16;
const SPECIAL_CONTROL: u32 = 20;
const SPECIAL_COMBINED_LIMIT: u32 = 7;
const SPECIAL_EXCEPTION_BITS: u32 = 1;
const SPECIAL_NO_FLAGS: u32 = 4;

fn low(opcode: u32, shift: u32) -> usize {
    (opcode >> shift & 7) as usize
}

fn sign_extend(value: u32, bits: u32) -> u32 {
    let shift = 32 - bits;
    ((value << shift) as i32 >> shift) as u32
}

impl Coprocessor {
    pub(super) fn step(&mut self) {
        let address = self.cpu.pc;
        let started = self.cycles;
        if let Err(kind) = self.execute_next() {
            self.cpu.pc = address;
            self.raise_fault(Fault { address, kind });
        }
        self.debug.record(address, self.cycles - started);
        self.instructions += 1;
    }

    fn execute_next(&mut self) -> Step {
        let opcode = u32::from(self.fetch(self.cpu.pc)?);
        self.cpu.pc = self.cpu.pc.wrapping_add(2);
        self.cycles += 1;
        match opcode >> 12 {
            0x0 | 0x1 => self.shift_or_add(opcode),
            0x2 | 0x3 => self.immediate(opcode),
            0x4 => return self.register_group(opcode),
            0x5 => return self.load_store_register(opcode),
            0x6..=0x8 => return self.load_store_immediate(opcode),
            0x9 => return self.load_store_stack(opcode),
            0xA => {
                let base = if opcode & 0x800 == 0 {
                    self.cpu.pc.wrapping_add(2) & !3
                } else {
                    self.cpu.sp()
                };
                self.cpu.r[low(opcode, 8)] = base.wrapping_add((opcode & 0xFF) << 2);
            }
            0xB => return self.miscellaneous(opcode),
            0xC => return self.multiple(opcode),
            0xD => return self.conditional(opcode),
            0xE if opcode & 0x800 == 0 => {
                let offset = sign_extend((opcode & 0x7FF) << 1, 12);
                self.branch(self.cpu.pc.wrapping_add(2).wrapping_add(offset));
            }
            0xF if opcode & 0x800 == 0 => return self.wide(opcode),
            _ => return Err(FaultKind::Undefined(opcode as u16)),
        }
        Ok(())
    }

    fn branch(&mut self, target: u32) {
        self.cpu.pc = target & !1;
        self.cycles += 1;
    }

    fn set_result(&mut self, value: u32) -> u32 {
        self.cpu.zero = value == 0;
        self.cpu.negative = value & SIGN_BIT != 0;
        value
    }

    fn add(&mut self, left: u32, right: u32, carry: bool) -> u32 {
        let (partial, first) = left.overflowing_add(right);
        let (value, second) = partial.overflowing_add(u32::from(carry));
        self.cpu.carry = first || second;
        self.cpu.overflow = (left ^ value) & (right ^ value) & SIGN_BIT != 0;
        self.set_result(value)
    }

    fn subtract(&mut self, left: u32, right: u32) -> u32 {
        self.add(left, !right, true)
    }

    fn shift_left(&mut self, value: u32, amount: u32) -> u32 {
        let result = match amount {
            0 => value,
            1..=31 => {
                self.cpu.carry = value >> (32 - amount) & 1 != 0;
                value << amount
            }
            _ => {
                self.cpu.carry = amount == 32 && value & 1 != 0;
                0
            }
        };
        self.set_result(result)
    }

    fn shift_right(&mut self, value: u32, amount: u32) -> u32 {
        let result = match amount {
            0 => value,
            1..=31 => {
                self.cpu.carry = value >> (amount - 1) & 1 != 0;
                value >> amount
            }
            _ => {
                self.cpu.carry = amount == 32 && value & SIGN_BIT != 0;
                0
            }
        };
        self.set_result(result)
    }

    fn shift_right_signed(&mut self, value: u32, amount: u32) -> u32 {
        let signed = value as i32;
        let result = match amount {
            0 => signed,
            1..=31 => {
                self.cpu.carry = signed >> (amount - 1) & 1 != 0;
                signed >> amount
            }
            _ => {
                self.cpu.carry = signed < 0;
                signed >> 31
            }
        };
        self.set_result(result as u32)
    }

    fn rotate_right(&mut self, value: u32, amount: u32) -> u32 {
        let result = value.rotate_right(amount & 31);
        if amount != 0 {
            self.cpu.carry = result & SIGN_BIT != 0;
        }
        self.set_result(result)
    }

    fn shift_or_add(&mut self, opcode: u32) {
        let source = self.cpu.r[low(opcode, 3)];
        let amount = opcode >> 6 & 0x1F;
        let right_amount = if amount == 0 { 32 } else { amount };
        let value = match opcode >> 11 {
            0 => self.shift_left(source, amount),
            1 => self.shift_right(source, right_amount),
            2 => self.shift_right_signed(source, right_amount),
            _ => {
                let operand = if opcode & 0x400 == 0 {
                    self.cpu.r[low(opcode, 6)]
                } else {
                    opcode >> 6 & 7
                };
                if opcode & 0x200 == 0 {
                    self.add(source, operand, false)
                } else {
                    self.subtract(source, operand)
                }
            }
        };
        self.cpu.r[low(opcode, 0)] = value;
    }

    fn immediate(&mut self, opcode: u32) {
        let target = low(opcode, 8);
        let operand = opcode & 0xFF;
        let current = self.cpu.r[target];
        let value = match opcode >> 11 & 3 {
            0 => self.set_result(operand),
            1 => {
                self.subtract(current, operand);
                return;
            }
            2 => self.add(current, operand, false),
            _ => self.subtract(current, operand),
        };
        self.cpu.r[target] = value;
    }

    fn register_group(&mut self, opcode: u32) -> Step {
        if opcode & 0x800 != 0 {
            let address = (self.cpu.pc.wrapping_add(2) & !3).wrapping_add((opcode & 0xFF) << 2);
            self.cpu.r[low(opcode, 8)] = self.read(address, WORD)?;
            return Ok(());
        }
        if opcode & 0x400 != 0 {
            return self.high_registers(opcode);
        }
        let target = low(opcode, 0);
        let left = self.cpu.r[target];
        let right = self.cpu.r[low(opcode, 3)];
        let amount = right & 0xFF;
        let value = match opcode >> 6 & 0xF {
            0x0 => self.set_result(left & right),
            0x1 => self.set_result(left ^ right),
            0x2 => self.shift_left(left, amount),
            0x3 => self.shift_right(left, amount),
            0x4 => self.shift_right_signed(left, amount),
            0x5 => self.add(left, right, self.cpu.carry),
            0x6 => self.add(left, !right, self.cpu.carry),
            0x7 => self.rotate_right(left, amount),
            0x8 => {
                self.set_result(left & right);
                return Ok(());
            }
            0x9 => self.subtract(0, right),
            0xA => {
                self.subtract(left, right);
                return Ok(());
            }
            0xB => {
                self.add(left, right, false);
                return Ok(());
            }
            0xC => self.set_result(left | right),
            0xD => self.set_result(left.wrapping_mul(right)),
            0xE => self.set_result(left & !right),
            _ => self.set_result(!right),
        };
        self.cpu.r[target] = value;
        Ok(())
    }

    fn read_register(&self, index: usize) -> u32 {
        if index == PROGRAM_COUNTER {
            self.cpu.pc.wrapping_add(2)
        } else {
            self.cpu.register(index)
        }
    }

    fn high_registers(&mut self, opcode: u32) -> Step {
        let source = (opcode >> 3 & 0xF) as usize;
        let target = (opcode & 7 | opcode >> 4 & 8) as usize;
        let right = self.read_register(source);
        let left = self.read_register(target);
        let value = match opcode >> 8 & 3 {
            0 => left.wrapping_add(right),
            1 => {
                self.subtract(left, right);
                return Ok(());
            }
            2 => right,
            _ => {
                let from = self.cpu.pc;
                if opcode & 0x80 != 0 {
                    self.cpu.lr = from | 1;
                    self.debug_call(right & !1, from);
                }
                return self.branch_exchange(right);
            }
        };
        if target == PROGRAM_COUNTER {
            self.branch(value);
        } else {
            self.cpu.set_register(target, value);
        }
        Ok(())
    }

    fn branch_exchange(&mut self, target: u32) -> Step {
        if self.cpu.exception != 0 && target >> 28 == 0xF {
            return self.return_from_exception(target);
        }
        if target & 1 == 0 {
            return Err(FaultKind::ArmState);
        }
        self.branch(target);
        self.debug_return(target & !1);
        Ok(())
    }

    fn load_store_register(&mut self, opcode: u32) -> Step {
        let address = self.cpu.r[low(opcode, 3)].wrapping_add(self.cpu.r[low(opcode, 6)]);
        let target = low(opcode, 0);
        let value = self.cpu.r[target];
        self.cpu.r[target] = match opcode >> 9 & 7 {
            0 => return self.write(address, WORD, value),
            1 => return self.write(address, HALF, value & 0xFFFF),
            2 => return self.write(address, BYTE, value & 0xFF),
            3 => sign_extend(self.read(address, BYTE)?, 8),
            4 => self.read(address, WORD)?,
            5 => self.read(address, HALF)?,
            6 => self.read(address, BYTE)?,
            _ => sign_extend(self.read(address, HALF)?, 16),
        };
        Ok(())
    }

    fn load_store_immediate(&mut self, opcode: u32) -> Step {
        let size = match opcode >> 12 {
            0x6 => WORD,
            0x7 => BYTE,
            _ => HALF,
        };
        let address = self.cpu.r[low(opcode, 3)].wrapping_add((opcode >> 6 & 0x1F) * size);
        let target = low(opcode, 0);
        if opcode & 0x800 == 0 {
            let value = self.cpu.r[target] & u32::MAX >> (32 - 8 * size);
            return self.write(address, size, value);
        }
        self.cpu.r[target] = self.read(address, size)?;
        Ok(())
    }

    fn load_store_stack(&mut self, opcode: u32) -> Step {
        let address = self.cpu.sp().wrapping_add((opcode & 0xFF) << 2);
        let target = low(opcode, 8);
        if opcode & 0x800 == 0 {
            return self.write(address, WORD, self.cpu.r[target]);
        }
        self.cpu.r[target] = self.read(address, WORD)?;
        Ok(())
    }

    fn miscellaneous(&mut self, opcode: u32) -> Step {
        let source = self.cpu.r[low(opcode, 3)];
        let target = low(opcode, 0);
        match opcode >> 6 & 0x3F {
            0x00..=0x01 => {
                let sp = self.cpu.sp().wrapping_add((opcode & 0x7F) << 2);
                self.cpu.set_sp(sp);
            }
            0x02..=0x03 => {
                let sp = self.cpu.sp().wrapping_sub((opcode & 0x7F) << 2);
                self.cpu.set_sp(sp);
            }
            0x08 => self.cpu.r[target] = sign_extend(source & 0xFFFF, 16),
            0x09 => self.cpu.r[target] = sign_extend(source & 0xFF, 8),
            0x0A => self.cpu.r[target] = source & 0xFFFF,
            0x0B => self.cpu.r[target] = source & 0xFF,
            0x10..=0x17 => return self.push(opcode),
            0x19 if opcode & 0xFFEF == 0xB662 => {
                self.cpu.interrupts_masked = opcode & 0x10 != 0;
                self.cpu.attention = true;
            }
            0x28 => self.cpu.r[target] = source.swap_bytes(),
            0x29 => self.cpu.r[target] = source.swap_bytes().rotate_right(16),
            0x2B => self.cpu.r[target] = sign_extend(u32::from((source as u16).swap_bytes()), 16),
            0x30..=0x37 => return self.pop(opcode),
            0x38..=0x3B => return Err(FaultKind::Breakpoint(opcode as u8)),
            0x3C..=0x3F if opcode & 0xF == 0 => self.hint(opcode >> 4 & 0xF),
            _ => return Err(FaultKind::Undefined(opcode as u16)),
        }
        Ok(())
    }

    fn hint(&mut self, hint: u32) {
        match hint {
            2 => {
                if self.cpu.event {
                    self.cpu.event = false;
                } else {
                    self.cpu.sleeping = true;
                }
                self.cycles += 1;
            }
            3 => {
                self.cpu.sleeping = true;
                self.cycles += 1;
            }
            4 => self.cpu.event = true,
            _ => {}
        }
    }

    pub(super) fn deep_sleep(&self) -> bool {
        self.cpu.sleeping && self.cpu.system_control & SLEEP_DEEP != 0
    }

    fn push(&mut self, opcode: u32) -> Step {
        let list = opcode & 0xFF;
        let with_link = opcode & 0x100 != 0;
        let count = list.count_ones() + u32::from(with_link);
        let start = self.cpu.sp().wrapping_sub(count * WORD);
        let mut address = start;
        for index in 0..8 {
            if list >> index & 1 != 0 {
                self.write(address, WORD, self.cpu.r[index])?;
                address = address.wrapping_add(WORD);
            }
        }
        if with_link {
            self.write(address, WORD, self.cpu.lr)?;
        }
        self.cpu.set_sp(start);
        Ok(())
    }

    fn pop(&mut self, opcode: u32) -> Step {
        let list = opcode & 0xFF;
        let mut address = self.cpu.sp();
        for index in 0..8 {
            if list >> index & 1 != 0 {
                self.cpu.r[index] = self.read(address, WORD)?;
                address = address.wrapping_add(WORD);
            }
        }
        if opcode & 0x100 == 0 {
            self.cpu.set_sp(address);
            return Ok(());
        }
        let target = self.read(address, WORD)?;
        self.cpu.set_sp(address.wrapping_add(WORD));
        self.cycles += 1;
        self.branch_exchange(target)
    }

    fn multiple(&mut self, opcode: u32) -> Step {
        let base = low(opcode, 8);
        let list = opcode & 0xFF;
        let mut address = self.cpu.r[base];
        let loading = opcode & 0x800 != 0;
        for index in 0..8 {
            if list >> index & 1 == 0 {
                continue;
            }
            if loading {
                self.cpu.r[index] = self.read(address, WORD)?;
            } else {
                self.write(address, WORD, self.cpu.r[index])?;
            }
            address = address.wrapping_add(WORD);
        }
        if !loading || list >> base & 1 == 0 {
            self.cpu.r[base] = address;
        }
        Ok(())
    }

    fn condition(&self, condition: u32) -> bool {
        let cpu = &self.cpu;
        let holds = match condition >> 1 {
            0 => cpu.zero,
            1 => cpu.carry,
            2 => cpu.negative,
            3 => cpu.overflow,
            4 => cpu.carry && !cpu.zero,
            5 => cpu.negative == cpu.overflow,
            _ => !cpu.zero && cpu.negative == cpu.overflow,
        };
        holds != (condition & 1 != 0)
    }

    fn conditional(&mut self, opcode: u32) -> Step {
        match opcode >> 8 & 0xF {
            0xE => Err(FaultKind::Undefined(opcode as u16)),
            0xF => self.supervisor_call(),
            condition => {
                if self.condition(condition) {
                    let offset = sign_extend((opcode & 0xFF) << 1, 9);
                    self.branch(self.cpu.pc.wrapping_add(2).wrapping_add(offset));
                }
                Ok(())
            }
        }
    }

    fn supervisor_call(&mut self) -> Step {
        if self.cpu.priority(EXCEPTION_SUPERVISOR_CALL) >= self.cpu.execution_priority() {
            return Err(FaultKind::SupervisorCall);
        }
        self.enter_exception(EXCEPTION_SUPERVISOR_CALL)
    }

    fn wide(&mut self, first: u32) -> Step {
        let second = u32::from(self.fetch(self.cpu.pc)?);
        self.cpu.pc = self.cpu.pc.wrapping_add(2);
        self.cycles += 1;
        if second & LINK_MASK == LINK_MASK {
            let sign = first >> 10 & 1;
            let high = !(second >> 13 ^ sign) & 1;
            let middle = !(second >> 11 ^ sign) & 1;
            let offset = sign_extend(
                sign << 24
                    | high << 23
                    | middle << 22
                    | (first & 0x3FF) << 12
                    | (second & 0x7FF) << 1,
                25,
            );
            let from = self.cpu.pc;
            self.cpu.lr = from | 1;
            let target = from.wrapping_add(offset);
            self.branch(target);
            self.debug_call(target, from);
            return Ok(());
        }
        let special = second & 0xFF;
        self.cycles += 1;
        match (first, second >> 12) {
            (0xF380..=0xF38F, 0x8) => self.write_special(special, (first & 0xF) as usize),
            (0xF3EF, 0x8) => {
                let value = self.read_special(special);
                let target = (second >> 8 & 0xF) as usize;
                if target == STACK_POINTER || target == PROGRAM_COUNTER {
                    return Err(FaultKind::Undefined(first as u16));
                }
                self.cpu.set_register(target, value);
            }
            (0xF3BF, 0x8) if matches!(second >> 4 & 0xF, 4..=6) => {}
            _ => return Err(FaultKind::Undefined(first as u16)),
        }
        Ok(())
    }

    fn read_special(&self, special: u32) -> u32 {
        let cpu = &self.cpu;
        match special {
            0..=SPECIAL_COMBINED_LIMIT => {
                let exception = if special & SPECIAL_EXCEPTION_BITS != 0 {
                    u32::from(cpu.exception)
                } else {
                    0
                };
                let flags = if special & SPECIAL_NO_FLAGS == 0 {
                    cpu.flags()
                } else {
                    0
                };
                flags | exception
            }
            _ if special == SPECIAL_STACKS[0] => cpu.main_stack,
            _ if special == SPECIAL_STACKS[1] => cpu.process_stack,
            SPECIAL_INTERRUPT_MASK => u32::from(cpu.interrupts_masked),
            SPECIAL_CONTROL => u32::from(cpu.control),
            _ => 0,
        }
    }

    fn write_special(&mut self, special: u32, source: usize) {
        let value = self.read_register(source);
        let cpu = &mut self.cpu;
        match special {
            0..SPECIAL_NO_FLAGS => cpu.set_flags(value),
            _ if special == SPECIAL_STACKS[0] => cpu.main_stack = value & !3,
            _ if special == SPECIAL_STACKS[1] => cpu.process_stack = value & !3,
            SPECIAL_INTERRUPT_MASK => {
                cpu.interrupts_masked = value & 1 != 0;
                cpu.attention = true;
            }
            SPECIAL_CONTROL if cpu.exception == 0 => cpu.control = value as u8 & 3,
            _ => {}
        }
    }
}
