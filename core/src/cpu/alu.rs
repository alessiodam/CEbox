use crate::{
    calc::Calc,
    cpu::{FLAG_C, FLAG_H, FLAG_N, FLAG_PV, FLAG_S, FLAG_UNDOCUMENTED, FLAG_Z, parity_even},
};

pub fn sign_zero(value: u8) -> u8 {
    (value & FLAG_S) | if value == 0 { FLAG_Z } else { 0 }
}

pub fn sign_zero_parity(value: u8) -> u8 {
    sign_zero(value) | if parity_even(value) { FLAG_PV } else { 0 }
}

fn bit(condition: bool, flag: u8) -> u8 {
    if condition { flag } else { 0 }
}

pub fn half_add(left: u32, right: u32, carry: u32) -> u8 {
    bit(((left & 0xF) + (right & 0xF) + carry) & 0x10 != 0, FLAG_H)
}

pub fn half_sub(left: u32, right: u32, carry: u32) -> u8 {
    bit(
        (left & 0xF).wrapping_sub(right & 0xF).wrapping_sub(carry) & 0x10 != 0,
        FLAG_H,
    )
}

pub fn half_add_word(left: u32, right: u32, carry: u32) -> u8 {
    bit(
        ((left & 0xFFF) + (right & 0xFFF) + carry) & 0x1000 != 0,
        FLAG_H,
    )
}

pub fn half_sub_word(left: u32, right: u32, carry: u32) -> u8 {
    bit(
        (left & 0xFFF)
            .wrapping_sub(right & 0xFFF)
            .wrapping_sub(carry)
            & 0x1000
            != 0,
        FLAG_H,
    )
}

pub fn word_top_bit(long: bool) -> u32 {
    0x8000 << if long { 8 } else { 0 }
}

impl Calc {
    fn undocumented(&self) -> u8 {
        self.cpu.f & FLAG_UNDOCUMENTED
    }

    pub(super) fn alu(&mut self, operation: u8, value: u8) {
        let old = self.cpu.a;
        let left = u32::from(old);
        let right = u32::from(value);
        let carry = u32::from(self.cpu.carry());
        let undocumented = self.undocumented();
        match operation {
            0 | 1 => {
                let carry = if operation == 1 { carry } else { 0 };
                let sum = left + right + carry;
                let result = sum as u8;
                self.cpu.a = result;
                self.cpu.f = sign_zero(result)
                    | undocumented
                    | bit((old ^ result) & (value ^ result) & 0x80 != 0, FLAG_PV)
                    | bit(sum & 0x100 != 0, FLAG_C)
                    | half_add(left, right, carry);
            }
            2 | 3 | 7 => {
                let carry = if operation == 3 { carry } else { 0 };
                let difference = left.wrapping_sub(right).wrapping_sub(carry);
                let result = difference as u8;
                if operation != 7 {
                    self.cpu.a = result;
                }
                self.cpu.f = sign_zero(result)
                    | undocumented
                    | FLAG_N
                    | bit((old ^ value) & (old ^ result) & 0x80 != 0, FLAG_PV)
                    | bit(difference & 0x100 != 0, FLAG_C)
                    | half_sub(left, right, carry);
            }
            4 => {
                self.cpu.a &= value;
                self.cpu.f = sign_zero_parity(self.cpu.a) | undocumented | FLAG_H;
            }
            5 => {
                self.cpu.a ^= value;
                self.cpu.f = sign_zero_parity(self.cpu.a) | undocumented;
            }
            _ => {
                self.cpu.a |= value;
                self.cpu.f = sign_zero_parity(self.cpu.a) | undocumented;
            }
        }
    }

    #[inline(always)]
    pub(super) fn rotate(&mut self, operation: u8, register: u8, address: u32, value: u8) {
        let high = value >> 7;
        let low = value & 1;
        let carry = self.cpu.carry();
        self.schedule.cycles += u64::from(register == 6);
        let (result, new_carry) = match operation {
            0 => (value << 1 | high, high),
            1 => (value >> 1 | low << 7, low),
            2 => (value << 1 | carry, high),
            3 => (value >> 1 | carry << 7, low),
            4 => (value << 1, high),
            5 => (value >> 1 | high << 7, low),
            _ => (value >> 1, low),
        };
        self.write_register_at(register, address, result);
        self.cpu.f = bit(new_carry != 0, FLAG_C) | sign_zero_parity(result) | self.undocumented();
    }

    pub(super) fn rotate_accumulator(&mut self, operation: u8) {
        let a = self.cpu.a;
        let carry = self.cpu.carry();
        let keep = self.cpu.f & (FLAG_S | FLAG_Z | FLAG_PV | FLAG_UNDOCUMENTED);
        match operation {
            0 => {
                self.cpu.a = a.rotate_left(1);
                self.cpu.f = keep | (a >> 7);
            }
            1 => {
                self.cpu.a = a.rotate_right(1);
                self.cpu.f = keep | (a & 1);
            }
            2 => {
                self.cpu.a = a << 1 | carry;
                self.cpu.f = keep | (a >> 7);
            }
            3 => {
                self.cpu.a = a >> 1 | carry << 7;
                self.cpu.f = keep | (a & 1);
            }
            4 => self.decimal_adjust(),
            5 => {
                self.cpu.a = !a;
                self.cpu.f |= FLAG_N | FLAG_H;
            }
            6 => self.cpu.f = keep | FLAG_C,
            _ => {
                let half = if carry != 0 { FLAG_H } else { 0 };
                self.cpu.f = keep | half | (carry ^ FLAG_C);
            }
        }
    }

    fn decimal_adjust(&mut self) {
        let old = self.cpu.a;
        let mut adjust: u8 = 0;
        if old & 0xF > 9 || self.cpu.flag(FLAG_H) {
            adjust += 6;
        }
        let partial = u32::from(old) + u32::from(adjust);
        if (partial >> 4) & 0xF > 9 || partial & 0x100 != 0 || self.cpu.flag(FLAG_C) {
            adjust += 0x60;
        }
        let subtract = self.cpu.flag(FLAG_N);
        let (result, half) = if subtract {
            let result = old.wrapping_sub(adjust);
            (result, half_sub(u32::from(old), u32::from(adjust), 0))
        } else {
            let result = old.wrapping_add(adjust);
            (result, half_add(u32::from(old), u32::from(adjust), 0))
        };
        self.cpu.a = result;
        self.cpu.f = sign_zero_parity(result)
            | self.undocumented()
            | bit(subtract, FLAG_N)
            | bit(adjust >= 0x60, FLAG_C)
            | half;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_carry_detects_nibble_overflow() {
        assert_eq!(half_add(0x0F, 0x01, 0), FLAG_H);
        assert_eq!(half_sub(0x10, 0x01, 0), FLAG_H);
        assert_eq!(half_add(0x01, 0x01, 0), 0);
    }

    #[test]
    fn sign_zero_parity_of_zero() {
        assert_eq!(sign_zero_parity(0), FLAG_Z | FLAG_PV);
    }
}
