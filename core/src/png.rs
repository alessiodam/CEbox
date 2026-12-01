pub(crate) const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
const BIT_DEPTH: u8 = 8;
const COLOR_TYPE_RGB: u8 = 2;
const FILTER_NONE: u8 = 0;
const STORED_BLOCK_LIMIT: usize = 0xFFFF;
const ZLIB_HEADER: [u8; 2] = [0x78, 0x01];
const ADLER_MODULUS: u32 = 65_521;
const CRC_POLYNOMIAL: u32 = 0xEDB8_8320;

pub(crate) fn crc32(chunks: &[&[u8]]) -> u32 {
    let mut crc = !0u32;
    for chunk in chunks {
        for byte in *chunk {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ CRC_POLYNOMIAL
                } else {
                    crc >> 1
                };
            }
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut low, mut high) = (1u32, 0u32);
    for byte in data {
        low = (low + u32::from(*byte)) % ADLER_MODULUS;
        high = (high + low) % ADLER_MODULUS;
    }
    high << 16 | low
}

pub(crate) fn chunk(output: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    output.extend_from_slice(&(data.len() as u32).to_be_bytes());
    output.extend_from_slice(kind);
    output.extend_from_slice(data);
    output.extend_from_slice(&crc32(&[kind, data]).to_be_bytes());
}

pub(crate) fn compress_rows<'a>(rows: impl Iterator<Item = &'a [u32]>) -> Vec<u8> {
    let mut raw = Vec::new();
    for row in rows {
        raw.push(FILTER_NONE);
        for pixel in row {
            raw.extend_from_slice(&[(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]);
        }
    }
    let mut compressed = ZLIB_HEADER.to_vec();
    let mut blocks = raw.chunks(STORED_BLOCK_LIMIT).peekable();
    while let Some(block) = blocks.next() {
        compressed.push(u8::from(blocks.peek().is_none()));
        let length = block.len() as u16;
        compressed.extend_from_slice(&length.to_le_bytes());
        compressed.extend_from_slice(&(!length).to_le_bytes());
        compressed.extend_from_slice(block);
    }
    compressed.extend_from_slice(&adler32(&raw).to_be_bytes());
    compressed
}

pub(crate) fn image_header(width: usize, height: usize) -> Vec<u8> {
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&(width as u32).to_be_bytes());
    header.extend_from_slice(&(height as u32).to_be_bytes());
    header.extend_from_slice(&[BIT_DEPTH, COLOR_TYPE_RGB, 0, 0, 0]);
    header
}

pub fn encode(pixels: &[u32], width: usize, height: usize) -> Vec<u8> {
    let compressed = compress_rows(pixels.chunks_exact(width).take(height));
    let mut output = SIGNATURE.to_vec();
    chunk(&mut output, b"IHDR", &image_header(width, height));
    chunk(&mut output, b"IDAT", &compressed);
    chunk(&mut output, b"IEND", &[]);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_known_values() {
        assert_eq!(crc32(&[b"IEND"]), 0xAE42_6082);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn encodes_signature_and_end_chunk() {
        let png = encode(&[0xFF_0000; 4], 2, 2);
        assert_eq!(&png[..8], &SIGNATURE);
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }
}
