use crate::state::{Persist, Reader, StateError, Writer};

const INITIAL_STATE: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];
const ROUND_CONSTANTS: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];
const REGISTER_LAST_STATE: u16 = 0x0C >> 2;
const REGISTER_BLOCK_START: u16 = 0x10 >> 2;
const REGISTER_BLOCK_END: u16 = 0x50 >> 2;
const REGISTER_STATE_START: u16 = 0x60 >> 2;
const REGISTER_STATE_END: u16 = 0x80 >> 2;
const COMMAND_CLEAR: u8 = 0x10;

#[derive(Clone, Debug, Default)]
pub struct Sha256 {
    pub block: [u32; 16],
    pub state: [u32; 8],
    last: u16,
}

impl Sha256 {
    pub fn reset(&mut self) {
        *self = Sha256::default();
    }

    fn process_block(&mut self) {
        let mut schedule = [0u32; 64];
        schedule[..16].copy_from_slice(&self.block);
        for index in 16..64 {
            let s0 = schedule[index - 15].rotate_right(7)
                ^ schedule[index - 15].rotate_right(18)
                ^ (schedule[index - 15] >> 3);
            let s1 = schedule[index - 2].rotate_right(17)
                ^ schedule[index - 2].rotate_right(19)
                ^ (schedule[index - 2] >> 10);
            schedule[index] = schedule[index - 16]
                .wrapping_add(s0)
                .wrapping_add(schedule[index - 7])
                .wrapping_add(s1);
        }
        let mut working = self.state;
        for (constant, word) in ROUND_CONSTANTS.iter().zip(schedule) {
            let [a, b, c, d, e, f, g, h] = working;
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(*constant)
                .wrapping_add(word);
            let t2 = s0.wrapping_add(majority);
            working = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
        }
        for (state, value) in self.state.iter_mut().zip(working) {
            *state = state.wrapping_add(value);
        }
    }

    pub fn read(&mut self, port: u16, unlocked: bool) -> u8 {
        let mut index = port >> 2;
        let shift = u32::from(port & 3) << 3;
        if unlocked {
            self.last = index;
        } else {
            index = self.last;
        }
        let value = if index == REGISTER_LAST_STATE {
            self.state[7]
        } else if (REGISTER_BLOCK_START..REGISTER_BLOCK_END).contains(&index) {
            self.block[usize::from(index - REGISTER_BLOCK_START)]
        } else if (REGISTER_STATE_START..REGISTER_STATE_END).contains(&index) {
            self.state[usize::from(index - REGISTER_STATE_START)]
        } else {
            0
        };
        (value >> shift) as u8
    }

    pub fn write(&mut self, port: u16, value: u8, unlocked: bool, flash_unlocked: bool) {
        let index = port >> 2;
        let shift = u32::from(port & 3) << 3;
        if !unlocked {
            return;
        }
        self.last = index;
        if port == 0 && flash_unlocked {
            if value & COMMAND_CLEAR != 0 {
                self.state = [0; 8];
            } else {
                if value & 0xE == 0xA {
                    self.state = INITIAL_STATE;
                }
                if value & 0xA == 0xA {
                    self.process_block();
                }
            }
        } else if (REGISTER_BLOCK_START..REGISTER_BLOCK_END).contains(&index) {
            let word = &mut self.block[usize::from(index - REGISTER_BLOCK_START)];
            *word = (*word & !(0xFF << shift)) | u32::from(value) << shift;
        }
    }
}

impl Persist for Sha256 {
    fn save(&self, writer: &mut Writer) {
        writer.u32s(&self.block);
        writer.u32s(&self.state);
        writer.u16(self.last);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.u32s(&mut self.block)?;
        reader.u32s(&mut self.state)?;
        self.last = reader.u16()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_empty_message() {
        let mut sha = Sha256::default();
        sha.block[0] = 0x8000_0000;
        sha.write(0, 0x0A, true, true);
        assert_eq!(sha.state[0], 0xe3b0_c442);
        assert_eq!(sha.state[7], 0x7852_b855);
    }
}
