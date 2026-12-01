use crate::calc::Calc;

pub const OP1: u32 = 0xD0_05F8;
pub const OP_SIZE: u32 = 11;
pub const OP_COUNT: u32 = 7;

const SYMBOL_TABLE_END: u32 = 0xD3_FFFF;
const PROGRAM_POINTER: u32 = 0xD0_259D;
const TEMPORARY_POINTER: u32 = 0xD0_259A;
const FLOATING_STACK_BASE: u32 = 0xD0_258A;
const FLOATING_STACK_POINTER: u32 = 0xD0_258D;
const OPERATOR_STACK_BASE: u32 = 0xD0_2590;
const OPERATOR_STACK_POINTER: u32 = 0xD0_2593;
const RAM_START: u32 = 0xD0_0000;
const RAM_END: u32 = 0xD6_5800;
const MAX_VAT_ENTRIES: usize = 4096;
const MAX_VARIABLE_BYTES: u32 = 0x1_0000;
const FIXED_NAME_LENGTH: u32 = 3;
const HEADER_LENGTH: u32 = 6;
const ARCHIVE_HEADER_LENGTH: u32 = 3;
const TYPE_MASK: u8 = 0x3F;
const NAMED_TYPES: [u8; 5] = [0x05, 0x06, 0x15, 0x17, 0x16];
const REAL_TYPES: [u8; 2] = [0x00, 0x1C];
const FLOAT_BYTES: usize = 9;
const EXPONENT_BIAS: i32 = 0x80;
const MANTISSA_DIGITS: usize = 14;
const NEGATIVE_FLAG: u8 = 0x80;
const NEW_DISPLAY_FLAGS: u32 = 0xD0_0088;
const PROGRAM_EXECUTING: u8 = 1 << 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramKind {
    Basic,
    Assembly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VatEntry {
    pub type_id: u8,
    pub name: Vec<u8>,
    pub version: u8,
    pub data_address: u32,
    pub archived: bool,
    pub entry_address: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stacks {
    pub floating_base: u32,
    pub floating_top: u32,
    pub operator_base: u32,
    pub operator_top: u32,
}

pub fn format_float(bytes: &[u8]) -> Option<String> {
    let bytes = bytes.get(..FLOAT_BYTES)?;
    let negative = bytes[0] & NEGATIVE_FLAG != 0;
    let exponent = i32::from(bytes[1]) - EXPONENT_BIAS;
    let mut digits = String::with_capacity(MANTISSA_DIGITS);
    for byte in &bytes[2..] {
        for nibble in [byte >> 4, byte & 0xF] {
            if nibble > 9 {
                return None;
            }
            digits.push(char::from(b'0' + nibble));
        }
    }
    let trimmed = digits.trim_end_matches('0');
    if trimmed.is_empty() {
        return Some("0".to_string());
    }
    let sign = if negative { "-" } else { "" };
    let text = if (0..MANTISSA_DIGITS as i32).contains(&exponent) {
        let split = exponent as usize + 1;
        if trimmed.len() <= split {
            format!("{trimmed}{}", "0".repeat(split - trimmed.len()))
        } else {
            format!("{}.{}", &trimmed[..split], &trimmed[split..])
        }
    } else if (-4..0).contains(&exponent) {
        format!("0.{}{trimmed}", "0".repeat((-exponent - 1) as usize))
    } else {
        let mantissa = if trimmed.len() > 1 {
            format!("{}.{}", &trimmed[..1], &trimmed[1..])
        } else {
            trimmed.to_string()
        };
        format!("{mantissa}e{exponent}")
    };
    Some(format!("{sign}{text}"))
}

impl Calc {
    pub fn peek(&self, address: u32) -> u8 {
        let address = address & 0xFF_FFFF;
        if address < RAM_START {
            self.flash
                .data
                .get(address as usize)
                .copied()
                .unwrap_or(0xFF)
        } else if address < 0xE0_0000 {
            self.ram
                .get((address & 0x7_FFFF) as usize)
                .copied()
                .unwrap_or(0)
        } else {
            0
        }
    }

    pub fn peek_long(&self, address: u32) -> u32 {
        u32::from(self.peek(address))
            | u32::from(self.peek(address + 1)) << 8
            | u32::from(self.peek(address + 2)) << 16
    }

    pub fn peek_range(&self, address: u32, length: usize) -> Vec<u8> {
        (0..length as u32)
            .map(|offset| self.peek(address.wrapping_add(offset)))
            .collect()
    }

    pub fn poke(&mut self, address: u32, value: u8) {
        let address = address & 0xFF_FFFF;
        if address < RAM_START {
            if let Some(byte) = self.flash.data.get_mut(address as usize) {
                *byte = value;
            }
        } else if address < 0xE0_0000
            && let Some(byte) = self.ram.get_mut((address & 0x7_FFFF) as usize)
        {
            *byte = value;
        }
    }

    pub fn program_running(&self) -> Option<ProgramKind> {
        if self.peek(NEW_DISPLAY_FLAGS) & PROGRAM_EXECUTING != 0 {
            return Some(ProgramKind::Basic);
        }
        self.debug
            .frames
            .iter()
            .any(|frame| frame.return_address >= RAM_START && frame.return_address < RAM_END)
            .then_some(ProgramKind::Assembly)
    }

    pub fn op_register(&self, index: u32) -> Vec<u8> {
        self.peek_range(OP1 + index.min(OP_COUNT - 1) * OP_SIZE, OP_SIZE as usize)
    }

    pub fn stacks(&self) -> Stacks {
        Stacks {
            floating_base: self.peek_long(FLOATING_STACK_BASE),
            floating_top: self.peek_long(FLOATING_STACK_POINTER),
            operator_base: self.peek_long(OPERATOR_STACK_BASE),
            operator_top: self.peek_long(OPERATOR_STACK_POINTER),
        }
    }

    pub fn vat(&self) -> Vec<VatEntry> {
        let program_end = self.peek_long(PROGRAM_POINTER);
        let temporary_end = self.peek_long(TEMPORARY_POINTER);
        let mut entries = Vec::new();
        let mut cursor = SYMBOL_TABLE_END;
        let valid = |pointer: u32| (RAM_START..RAM_END).contains(&pointer);
        if !valid(program_end) || !valid(temporary_end) || temporary_end > program_end {
            return entries;
        }
        while cursor > temporary_end && entries.len() < MAX_VAT_ENTRIES {
            let named_region = cursor <= program_end;
            let type_id = self.peek(cursor) & TYPE_MASK;
            let version = self.peek(cursor - 2);
            let data_address = u32::from(self.peek(cursor - 3))
                | u32::from(self.peek(cursor - 4)) << 8
                | u32::from(self.peek(cursor - 5)) << 16;
            let name_start = cursor - HEADER_LENGTH;
            let (name, length) = if named_region || NAMED_TYPES.contains(&type_id) {
                let length = u32::from(self.peek(name_start)).min(8);
                let name = (1..=length)
                    .map(|offset| self.peek(name_start - offset))
                    .collect();
                (name, length + 1)
            } else {
                let name = (0..FIXED_NAME_LENGTH)
                    .map(|offset| self.peek(name_start - offset))
                    .collect();
                (name, FIXED_NAME_LENGTH)
            };
            entries.push(VatEntry {
                type_id,
                name,
                version,
                data_address,
                archived: data_address < RAM_START,
                entry_address: cursor,
            });
            cursor = name_start.saturating_sub(length);
        }
        entries
    }

    pub fn variable_data_address(&self, entry: &VatEntry) -> u32 {
        if !entry.archived {
            return entry.data_address;
        }
        let name_length =
            u32::from(self.peek(entry.data_address + ARCHIVE_HEADER_LENGTH + HEADER_LENGTH));
        let named = NAMED_TYPES.contains(&entry.type_id);
        let header = ARCHIVE_HEADER_LENGTH
            + HEADER_LENGTH
            + if named {
                name_length + 1
            } else {
                FIXED_NAME_LENGTH
            };
        entry.data_address + header
    }

    pub fn variable_bytes(&self, entry: &VatEntry) -> Vec<u8> {
        let address = self.variable_data_address(entry);
        let word = u32::from(self.peek(address)) | u32::from(self.peek(address + 1)) << 8;
        let length = match entry.type_id {
            0x00 | 0x1C | 0x1D | 0x1E | 0x1F | 0x20 | 0x21 => FLOAT_BYTES as u32,
            0x0C => 2 * FLOAT_BYTES as u32,
            0x01 => 2 + word * FLOAT_BYTES as u32,
            0x0D => 2 + word * 2 * FLOAT_BYTES as u32,
            0x02 => {
                2 + u32::from(self.peek(address))
                    * u32::from(self.peek(address + 1))
                    * FLOAT_BYTES as u32
            }
            _ => 2 + word,
        };
        self.peek_range(address, length.min(MAX_VARIABLE_BYTES) as usize)
    }

    pub fn variable_summary(&self, entry: &VatEntry) -> String {
        let address = self.variable_data_address(entry);
        if REAL_TYPES.contains(&entry.type_id) {
            return format_float(&self.peek_range(address, FLOAT_BYTES)).unwrap_or_default();
        }
        let size = u32::from(self.peek(address)) | u32::from(self.peek(address + 1)) << 8;
        format!("{size} bytes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_ti_floats() {
        assert_eq!(
            format_float(&[0x00, 0x80, 0x10, 0, 0, 0, 0, 0, 0]).as_deref(),
            Some("1")
        );
        assert_eq!(
            format_float(&[0x80, 0x82, 0x12, 0x35, 0, 0, 0, 0, 0]).as_deref(),
            Some("-123.5")
        );
        assert_eq!(
            format_float(&[0x00, 0x7F, 0x25, 0, 0, 0, 0, 0, 0]).as_deref(),
            Some("0.25")
        );
        assert_eq!(
            format_float(&[0x00, 0x94, 0x31, 0x40, 0, 0, 0, 0, 0]).as_deref(),
            Some("3.14e20")
        );
        assert_eq!(format_float(&[0x00, 0x80, 0xFA, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(format_float(&[0x00]), None);
    }
}
