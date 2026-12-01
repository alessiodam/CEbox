use std::fmt;

const MAX_BITS: usize = 15;
const LITERAL_CODES: usize = 288;
const DISTANCE_CODES: usize = 30;
const CODE_LENGTH_CODES: usize = 19;
const END_OF_BLOCK: usize = 256;
const FIRST_LENGTH_CODE: usize = 257;
const ZLIB_METHOD_DEFLATE: u8 = 8;
const ZLIB_METHOD_MASK: u8 = 0x0F;
const ZLIB_PRESET_DICTIONARY: u8 = 0x20;
const ZLIB_CHECK_MODULUS: u16 = 31;
const STORED: u32 = 0;
const BLOCK_TYPE_BITS: u32 = 2;
const STORED_HEADER_BYTES: usize = 4;
const FIXED_LAST_SHORT_LITERAL: usize = 143;
const FIXED_FIRST_LONG_LITERAL: usize = 144;
const FIXED_LAST_LONG_LITERAL: usize = 255;
const FIXED_LAST_SHORT_LENGTH: usize = 279;
const FIXED_SHORT_LITERAL_BITS: u8 = 8;
const FIXED_LONG_LITERAL_BITS: u8 = 9;
const FIXED_SHORT_LENGTH_BITS: u8 = 7;
const FIXED_DISTANCE_BITS: u8 = 5;
const COUNT_BITS: u32 = 5;
const CODE_LENGTH_COUNT_BITS: u32 = 4;
const MIN_CODE_LENGTH_CODES: usize = 4;
const CODE_LENGTH_BITS: u32 = 3;
const REPEAT_PREVIOUS: usize = 16;
const REPEAT_ZERO: usize = 17;
const SHORT_REPEAT: u32 = 3;
const LONG_REPEAT: u32 = 11;
const REPEAT_PREVIOUS_BITS: u32 = 2;
const REPEAT_ZERO_BITS: u32 = 3;
const LONG_REPEAT_ZERO_BITS: u32 = 7;
const FIXED: u32 = 1;
const DYNAMIC: u32 = 2;
const CODE_LENGTH_ORDER: [usize; CODE_LENGTH_CODES] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_BASE: [u16; DISTANCE_CODES] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA: [u8; DISTANCE_CODES] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

#[derive(Debug, PartialEq, Eq)]
pub enum InflateError {
    Truncated,
    BadHeader,
    BadBlock,
    BadCode,
    BadDistance,
    TooLarge,
}

impl fmt::Display for InflateError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            InflateError::Truncated => write!(formatter, "compressed data ends early"),
            InflateError::BadHeader => write!(formatter, "the zlib header is invalid"),
            InflateError::BadBlock => write!(formatter, "a deflate block is invalid"),
            InflateError::BadCode => write!(formatter, "a huffman code is invalid"),
            InflateError::BadDistance => {
                write!(formatter, "a back reference points before the start")
            }
            InflateError::TooLarge => write!(formatter, "the data inflates beyond the size limit"),
        }
    }
}

impl std::error::Error for InflateError {}

struct Bits<'a> {
    data: &'a [u8],
    position: usize,
    bit: u32,
}

impl Bits<'_> {
    fn read(&mut self, count: u32) -> Result<u32, InflateError> {
        let mut value = 0;
        for index in 0..count {
            let byte = *self
                .data
                .get(self.position)
                .ok_or(InflateError::Truncated)?;
            value |= u32::from(byte >> self.bit & 1) << index;
            self.bit += 1;
            if self.bit == 8 {
                self.bit = 0;
                self.position += 1;
            }
        }
        Ok(value)
    }

    fn align(&mut self) {
        if self.bit != 0 {
            self.bit = 0;
            self.position += 1;
        }
    }
}

struct Huffman {
    counts: [u16; MAX_BITS + 1],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Huffman, InflateError> {
        let mut counts = [0u16; MAX_BITS + 1];
        for &length in lengths {
            *counts
                .get_mut(usize::from(length))
                .ok_or(InflateError::BadCode)? += 1;
        }
        counts[0] = 0;
        let mut offsets = [0u16; MAX_BITS + 2];
        for length in 1..=MAX_BITS {
            offsets[length + 1] = offsets[length] + counts[length];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (symbol, &length) in lengths.iter().enumerate() {
            if length != 0 {
                let slot = &mut offsets[usize::from(length)];
                symbols[usize::from(*slot)] = symbol as u16;
                *slot += 1;
            }
        }
        Ok(Huffman { counts, symbols })
    }

    fn decode(&self, bits: &mut Bits) -> Result<usize, InflateError> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for length in 1..=MAX_BITS {
            code |= bits.read(1)? as i32;
            let count = i32::from(self.counts[length]);
            if code - first < count {
                let symbol = self
                    .symbols
                    .get((index + code - first) as usize)
                    .ok_or(InflateError::BadCode)?;
                return Ok(usize::from(*symbol));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(InflateError::BadCode)
    }
}

fn fixed_tables() -> Result<(Huffman, Huffman), InflateError> {
    let mut lengths = [0u8; LITERAL_CODES];
    for (symbol, length) in lengths.iter_mut().enumerate() {
        *length = match symbol {
            0..=FIXED_LAST_SHORT_LITERAL => FIXED_SHORT_LITERAL_BITS,
            FIXED_FIRST_LONG_LITERAL..=FIXED_LAST_LONG_LITERAL => FIXED_LONG_LITERAL_BITS,
            END_OF_BLOCK..=FIXED_LAST_SHORT_LENGTH => FIXED_SHORT_LENGTH_BITS,
            _ => FIXED_SHORT_LITERAL_BITS,
        };
    }
    Ok((
        Huffman::new(&lengths)?,
        Huffman::new(&[FIXED_DISTANCE_BITS; DISTANCE_CODES])?,
    ))
}

fn dynamic_tables(bits: &mut Bits) -> Result<(Huffman, Huffman), InflateError> {
    let literals = bits.read(COUNT_BITS)? as usize + FIRST_LENGTH_CODE;
    let distances = bits.read(COUNT_BITS)? as usize + 1;
    let code_lengths = bits.read(CODE_LENGTH_COUNT_BITS)? as usize + MIN_CODE_LENGTH_CODES;
    let mut order_lengths = [0u8; CODE_LENGTH_CODES];
    for &symbol in CODE_LENGTH_ORDER.iter().take(code_lengths) {
        order_lengths[symbol] = bits.read(CODE_LENGTH_BITS)? as u8;
    }
    let code_table = Huffman::new(&order_lengths)?;
    let mut lengths = Vec::with_capacity(literals + distances);
    while lengths.len() < literals + distances {
        let symbol = code_table.decode(bits)?;
        let (value, repeat) = match symbol {
            0..REPEAT_PREVIOUS => (symbol as u8, 1),
            REPEAT_PREVIOUS => (
                *lengths.last().ok_or(InflateError::BadBlock)?,
                SHORT_REPEAT + bits.read(REPEAT_PREVIOUS_BITS)?,
            ),
            REPEAT_ZERO => (0, SHORT_REPEAT + bits.read(REPEAT_ZERO_BITS)?),
            _ => (0, LONG_REPEAT + bits.read(LONG_REPEAT_ZERO_BITS)?),
        };
        for _ in 0..repeat {
            lengths.push(value);
        }
    }
    if lengths.len() != literals + distances || lengths.get(END_OF_BLOCK) == Some(&0) {
        return Err(InflateError::BadBlock);
    }
    Ok((
        Huffman::new(&lengths[..literals])?,
        Huffman::new(&lengths[literals..])?,
    ))
}

fn inflate_block(
    bits: &mut Bits,
    output: &mut Vec<u8>,
    tables: &(Huffman, Huffman),
    limit: usize,
) -> Result<(), InflateError> {
    loop {
        let symbol = tables.0.decode(bits)?;
        if symbol < END_OF_BLOCK {
            output.push(symbol as u8);
        } else if symbol == END_OF_BLOCK {
            return Ok(());
        } else {
            let index = symbol - FIRST_LENGTH_CODE;
            let base = *LENGTH_BASE.get(index).ok_or(InflateError::BadCode)?;
            let length = usize::from(base) + bits.read(u32::from(LENGTH_EXTRA[index]))? as usize;
            let code = tables.1.decode(bits)?;
            let base = *DISTANCE_BASE.get(code).ok_or(InflateError::BadCode)?;
            let distance = usize::from(base) + bits.read(u32::from(DISTANCE_EXTRA[code]))? as usize;
            if distance > output.len() {
                return Err(InflateError::BadDistance);
            }
            for _ in 0..length {
                output.push(output[output.len() - distance]);
            }
        }
        if output.len() > limit {
            return Err(InflateError::TooLarge);
        }
    }
}

pub fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>, InflateError> {
    let mut bits = Bits {
        data,
        position: 0,
        bit: 0,
    };
    let mut output = Vec::new();
    loop {
        let last = bits.read(1)? == 1;
        match bits.read(BLOCK_TYPE_BITS)? {
            STORED => {
                bits.align();
                let header = data
                    .get(bits.position..bits.position + STORED_HEADER_BYTES)
                    .ok_or(InflateError::Truncated)?;
                let length = u16::from_le_bytes([header[0], header[1]]);
                if length != !u16::from_le_bytes([header[2], header[3]]) {
                    return Err(InflateError::BadBlock);
                }
                let start = bits.position + STORED_HEADER_BYTES;
                let block = data
                    .get(start..start + usize::from(length))
                    .ok_or(InflateError::Truncated)?;
                output.extend_from_slice(block);
                bits.position = start + usize::from(length);
            }
            FIXED => inflate_block(&mut bits, &mut output, &fixed_tables()?, limit)?,
            DYNAMIC => {
                let tables = dynamic_tables(&mut bits)?;
                inflate_block(&mut bits, &mut output, &tables, limit)?
            }
            _ => return Err(InflateError::BadBlock),
        }
        if output.len() > limit {
            return Err(InflateError::TooLarge);
        }
        if last {
            return Ok(output);
        }
    }
}

pub fn zlib_decompress(data: &[u8], limit: usize) -> Result<Vec<u8>, InflateError> {
    let [method, flags, ..] = *data else {
        return Err(InflateError::Truncated);
    };
    let check = u16::from(method) << 8 | u16::from(flags);
    if method & ZLIB_METHOD_MASK != ZLIB_METHOD_DEFLATE
        || flags & ZLIB_PRESET_DICTIONARY != 0
        || check % ZLIB_CHECK_MODULUS != 0
    {
        return Err(InflateError::BadHeader);
    }
    inflate(&data[2..], limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inflates_fixed_huffman_data() {
        let compressed = [
            0x78, 0x9C, 0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x07, 0x00, 0x06, 0x2C, 0x02, 0x15,
        ];
        assert_eq!(zlib_decompress(&compressed, 100).unwrap(), b"hello");
    }

    #[test]
    fn inflates_dynamic_huffman_data() {
        let compressed = [
            0x78, 0xDA, 0x35, 0x50, 0x0B, 0x16, 0xC0, 0x20, 0x08, 0x3A, 0x2B, 0xC8, 0xFD, 0xCF,
            0x30, 0x3E, 0x6B, 0xED, 0x95, 0x22, 0x90, 0x06, 0x12, 0x10, 0xE1, 0x83, 0xD0, 0xC1,
            0xBB, 0x7F, 0x5E, 0x8E, 0x66, 0x97, 0x62, 0xE3, 0x60, 0x87, 0x0B, 0x4A, 0xC9, 0x90,
            0x50, 0xA2, 0xBC, 0xF6, 0x99, 0x5D, 0xD1, 0xE1, 0x19, 0x22, 0x4C, 0xA7, 0xAC, 0x05,
            0xC5, 0x15, 0x62, 0x85, 0x39, 0xBA, 0x3A, 0xFD, 0xA1, 0xCE, 0xDD, 0x2A, 0xE3, 0x6F,
            0xCA, 0x59, 0xC7, 0x3D, 0x51, 0x9A, 0x8C, 0xD2, 0x26, 0xCF, 0x2A, 0x81, 0x4A, 0x6A,
            0x8B, 0xC4, 0xA0, 0x49, 0xA9, 0xF5, 0xB2, 0x2A, 0x1E, 0xDC, 0x0B, 0x4B, 0xCF, 0x48,
            0xA3, 0x77, 0x4C, 0xAC, 0x79, 0xFC, 0x2F, 0x90, 0x79, 0x93, 0xFB, 0x19, 0x3E, 0x66,
            0x72, 0x72, 0x8C,
        ];
        let data = zlib_decompress(&compressed, 1000).unwrap();
        assert_eq!(data.len(), 300);
        assert!(data.starts_with(b"abbaadbabbabadca"));
        assert_eq!(
            data.iter().map(|byte| u32::from(*byte)).sum::<u32>(),
            29_323
        );
        assert_eq!(
            zlib_decompress(&compressed, 100),
            Err(InflateError::TooLarge)
        );
    }

    #[test]
    fn hostile_data_is_rejected_without_panicking() {
        assert_eq!(zlib_decompress(&[0x78], 10), Err(InflateError::Truncated));
        assert_eq!(
            zlib_decompress(&[0x78, 0x00, 0x00], 10),
            Err(InflateError::BadHeader)
        );
        for seed in 0..2000u32 {
            let noise: Vec<u8> = (0..64)
                .map(|index| (seed.wrapping_mul(2_654_435_761).wrapping_add(index * 97) >> 7) as u8)
                .collect();
            let _ = inflate(&noise, 4096);
        }
        assert_eq!(inflate(&[0x07], 10), Err(InflateError::BadBlock));
    }
}
