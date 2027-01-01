use std::fmt;

use crate::coprocessor::{FLASH_BYTES, RAM_BYTES, RAM_START, bootloader::APPLICATION_START};

pub const PAYLOAD_BYTES: usize = 256;

const BLOCK_BYTES: usize = 512;
const MAGIC_FIRST: u32 = 0x0A32_4655;
const MAGIC_SECOND: u32 = 0x9E5D_5157;
const MAGIC_END: u32 = 0x0AB1_6F30;
const END_OFFSET: usize = BLOCK_BYTES - 4;
const PAYLOAD_OFFSET: usize = 32;
const FLAG_NOT_MAIN_FLASH: u32 = 1;
const VECTOR_BYTES: usize = 8;

#[derive(Debug, PartialEq, Eq)]
pub enum ImageError {
    Empty,
    TooLarge(usize),
    NotFirmware,
    BadBlock(usize),
    NoCoprocessor,
}

impl fmt::Display for ImageError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ImageError::Empty => write!(formatter, "the firmware file is empty"),
            ImageError::TooLarge(size) => write!(
                formatter,
                "the firmware is {size} bytes, more than the coprocessor's flash holds"
            ),
            ImageError::NotFirmware => write!(
                formatter,
                "the file is not coprocessor firmware: it has no valid stack and start address"
            ),
            ImageError::BadBlock(index) => {
                write!(formatter, "uf2 block {index} is damaged or out of range")
            }
            ImageError::NoCoprocessor => write!(
                formatter,
                "this calculator has no coprocessor, only the Python edition has one"
            ),
        }
    }
}

impl std::error::Error for ImageError {}

fn word(bytes: &[u8], offset: usize) -> u32 {
    bytes.get(offset..offset + 4).map_or(0, |bytes| {
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    })
}

pub struct Block<'a> {
    pub address: u32,
    pub number: u32,
    pub count: u32,
    pub payload: &'a [u8],
}

pub fn parse_block(bytes: &[u8]) -> Option<Block<'_>> {
    let valid = bytes.len() == BLOCK_BYTES
        && word(bytes, 0) == MAGIC_FIRST
        && word(bytes, 4) == MAGIC_SECOND
        && word(bytes, END_OFFSET) == MAGIC_END
        && word(bytes, 8) & FLAG_NOT_MAIN_FLASH == 0
        && word(bytes, 16) as usize == PAYLOAD_BYTES;
    valid.then(|| Block {
        address: word(bytes, 12),
        number: word(bytes, 20),
        count: word(bytes, 24),
        payload: &bytes[PAYLOAD_OFFSET..PAYLOAD_OFFSET + PAYLOAD_BYTES],
    })
}

pub fn block(start: u32, number: u32, count: u32, payload: &[u8; PAYLOAD_BYTES]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(BLOCK_BYTES);
    for value in [
        MAGIC_FIRST,
        MAGIC_SECOND,
        0,
        start + number * PAYLOAD_BYTES as u32,
        PAYLOAD_BYTES as u32,
        number,
        count,
        0,
    ] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(payload);
    bytes.resize(END_OFFSET, 0);
    bytes.extend_from_slice(&MAGIC_END.to_le_bytes());
    bytes
}

pub fn valid_vectors(vectors: &[u8], lowest_entry: u32) -> bool {
    let stack = word(vectors, 0);
    let entry = word(vectors, 4);
    vectors.len() >= VECTOR_BYTES
        && (RAM_START..=RAM_START + RAM_BYTES as u32).contains(&stack)
        && entry & 1 != 0
        && (lowest_entry..FLASH_BYTES as u32).contains(&entry)
}

fn install_blocks(image: &[u8], flash: &mut [u8]) -> Result<(), ImageError> {
    for (index, bytes) in image.chunks(BLOCK_BYTES).enumerate() {
        let block = parse_block(bytes).ok_or(ImageError::BadBlock(index))?;
        let start = block.address as usize;
        let target = flash
            .get_mut(start..start.saturating_add(PAYLOAD_BYTES))
            .ok_or(ImageError::BadBlock(index))?;
        target.copy_from_slice(block.payload);
    }
    Ok(())
}

pub fn install(image: &[u8], current: &[u8]) -> Result<Vec<u8>, ImageError> {
    if image.is_empty() {
        return Err(ImageError::Empty);
    }
    let start = APPLICATION_START as usize;
    let mut flash = current.to_vec();
    flash[start..].fill(0xFF);
    if word(image, 0) == MAGIC_FIRST {
        install_blocks(image, &mut flash)?;
    } else if image.len() == FLASH_BYTES {
        flash.copy_from_slice(image);
    } else if image.len() > FLASH_BYTES - start {
        return Err(ImageError::TooLarge(image.len()));
    } else {
        flash[start..start + image.len()].copy_from_slice(image);
    }
    if !valid_vectors(&flash[start..], APPLICATION_START)
        && !valid_vectors(&flash, VECTOR_BYTES as u32)
    {
        return Err(ImageError::NotFirmware);
    }
    Ok(flash)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn firmware() -> Vec<u8> {
        let mut image = vec![0x11; 600];
        image[..4].copy_from_slice(&0x2000_8000u32.to_le_bytes());
        image[4..8].copy_from_slice(&0x2101u32.to_le_bytes());
        image
    }

    #[test]
    fn raw_and_uf2_images_give_the_same_flash() {
        let blank = vec![0xFF; FLASH_BYTES];
        let raw = firmware();
        let mut padded = raw.clone();
        padded.resize(3 * PAYLOAD_BYTES, 0xFF);
        let blocks: Vec<u8> = padded
            .as_chunks::<PAYLOAD_BYTES>()
            .0
            .iter()
            .enumerate()
            .flat_map(|(number, payload)| block(APPLICATION_START, number as u32, 3, payload))
            .collect();
        let flash = install(&raw, &blank).unwrap();
        assert_eq!(install(&blocks, &blank).unwrap(), flash);
        assert_eq!(install(&flash, &blank).unwrap(), flash);
        assert_eq!(flash[APPLICATION_START as usize + 599], 0x11);
    }

    #[test]
    fn hostile_images_are_rejected() {
        let blank = vec![0xFF; FLASH_BYTES];
        assert_eq!(install(&[], &blank), Err(ImageError::Empty));
        assert_eq!(install(&[1, 2, 3], &blank), Err(ImageError::NotFirmware));
        assert_eq!(
            install(&vec![0; FLASH_BYTES - 1], &blank),
            Err(ImageError::TooLarge(FLASH_BYTES - 1))
        );
        let mut outside = block(u32::MAX - 255, 0, 1, &[0; PAYLOAD_BYTES]);
        assert_eq!(install(&outside, &blank), Err(ImageError::BadBlock(0)));
        outside.truncate(100);
        assert_eq!(install(&outside, &blank), Err(ImageError::BadBlock(0)));
    }
}
