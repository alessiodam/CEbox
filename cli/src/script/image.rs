use std::fmt;

use crate::script::inflate::{InflateError, zlib_decompress};

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
const HEADER_LENGTH: usize = 13;
const BIT_DEPTH: u8 = 8;
const COLOR_RGB: u8 = 2;
const COLOR_RGBA: u8 = 6;
const MAX_DIMENSION: u32 = 4096;
const CHUNK_OVERHEAD: usize = 12;
const FILTER_NONE: u8 = 0;
const FILTER_SUB: u8 = 1;
const FILTER_UP: u8 = 2;
const FILTER_AVERAGE: u8 = 3;
const FILTER_PAETH: u8 = 4;
const RGB_MASK: u32 = 0xFF_FFFF;
const DIFF_COLOR: u32 = 0xFF_0000;
const DIFF_DIM_SHIFT: u32 = 2;
const DIFF_DIM_BASE: u32 = 0x30;
const RGB_CHANNELS: u32 = 3;
const RGBA_CHANNELS: usize = 4;
const FIELD_BYTES: usize = 4;
const CHUNK_DATA_START: usize = 8;
const WIDTH_OFFSET: usize = 0;
const HEIGHT_OFFSET: usize = 4;
const DEPTH_OFFSET: usize = 8;
const COLOR_OFFSET: usize = 9;
const METHODS_OFFSET: usize = 10;

#[derive(Debug, PartialEq, Eq)]
pub enum ImageError {
    NotPng,
    Truncated,
    Unsupported(String),
    MissingHeader,
    Inflate(InflateError),
    WrongSize,
}

impl fmt::Display for ImageError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ImageError::NotPng => write!(formatter, "the file is not a png"),
            ImageError::Truncated => write!(formatter, "the png ends early"),
            ImageError::Unsupported(what) => write!(formatter, "unsupported png: {what}"),
            ImageError::MissingHeader => write!(formatter, "the png has no IHDR chunk first"),
            ImageError::Inflate(error) => {
                write!(formatter, "the png image data is corrupt: {error}")
            }
            ImageError::WrongSize => write!(formatter, "the png image data has the wrong size"),
        }
    }
}

impl std::error::Error for ImageError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

fn big_endian(bytes: &[u8], at: usize) -> Result<u32, ImageError> {
    let slice = bytes
        .get(at..at + FIELD_BYTES)
        .ok_or(ImageError::Truncated)?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn paeth(left: u8, up: u8, corner: u8) -> u8 {
    let estimate = i16::from(left) + i16::from(up) - i16::from(corner);
    let distance_left = (estimate - i16::from(left)).abs();
    let distance_up = (estimate - i16::from(up)).abs();
    let distance_corner = (estimate - i16::from(corner)).abs();
    if distance_left <= distance_up && distance_left <= distance_corner {
        left
    } else if distance_up <= distance_corner {
        up
    } else {
        corner
    }
}

fn unfilter(
    raw: &[u8],
    width: usize,
    height: usize,
    channels: usize,
) -> Result<Vec<u8>, ImageError> {
    let stride = width * channels;
    let mut output = vec![0u8; stride * height];
    for row in 0..height {
        let line = raw
            .get(row * (stride + 1)..(row + 1) * (stride + 1))
            .ok_or(ImageError::WrongSize)?;
        let (filter, line) = (line[0], &line[1..]);
        for column in 0..stride {
            let left = if column >= channels {
                output[row * stride + column - channels]
            } else {
                0
            };
            let up = if row > 0 {
                output[(row - 1) * stride + column]
            } else {
                0
            };
            let corner = if row > 0 && column >= channels {
                output[(row - 1) * stride + column - channels]
            } else {
                0
            };
            let predicted = match filter {
                FILTER_NONE => 0,
                FILTER_SUB => left,
                FILTER_UP => up,
                FILTER_AVERAGE => ((u16::from(left) + u16::from(up)) / 2) as u8,
                FILTER_PAETH => paeth(left, up, corner),
                other => return Err(ImageError::Unsupported(format!("filter type {other}"))),
            };
            output[row * stride + column] = line[column].wrapping_add(predicted);
        }
    }
    Ok(output)
}

pub fn decode(bytes: &[u8]) -> Result<Image, ImageError> {
    if !bytes.starts_with(&SIGNATURE) {
        return Err(ImageError::NotPng);
    }
    let mut position = SIGNATURE.len();
    let mut header: Option<(usize, usize, usize)> = None;
    let mut compressed = Vec::new();
    loop {
        let length = big_endian(bytes, position)? as usize;
        let kind = bytes
            .get(position + FIELD_BYTES..position + CHUNK_DATA_START)
            .ok_or(ImageError::Truncated)?;
        let end = position
            .checked_add(CHUNK_OVERHEAD)
            .and_then(|value| value.checked_add(length))
            .ok_or(ImageError::Truncated)?;
        let chunk = bytes.get(position..end).ok_or(ImageError::Truncated)?;
        let data = &chunk[CHUNK_DATA_START..chunk.len() - FIELD_BYTES];
        match kind {
            b"IHDR" => {
                if data.len() != HEADER_LENGTH {
                    return Err(ImageError::MissingHeader);
                }
                let (width, height) = (
                    big_endian(data, WIDTH_OFFSET)?,
                    big_endian(data, HEIGHT_OFFSET)?,
                );
                if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
                    return Err(ImageError::Unsupported(format!("{width}x{height} pixels")));
                }
                let channels = match (data[DEPTH_OFFSET], data[COLOR_OFFSET]) {
                    (BIT_DEPTH, COLOR_RGB) => RGB_CHANNELS as usize,
                    (BIT_DEPTH, COLOR_RGBA) => RGBA_CHANNELS,
                    (depth, color) => {
                        return Err(ImageError::Unsupported(format!(
                            "bit depth {depth} with color type {color}, only 8 bit rgb and rgba are read"
                        )));
                    }
                };
                if data[METHODS_OFFSET..].iter().any(|method| *method != 0) {
                    return Err(ImageError::Unsupported(
                        "interlaced or unknown compression".to_string(),
                    ));
                }
                header = Some((width as usize, height as usize, channels));
            }
            b"IDAT" if header.is_some() => compressed.extend_from_slice(data),
            b"IEND" => break,
            _ if header.is_none() => return Err(ImageError::MissingHeader),
            _ => {}
        }
        position = end;
    }
    let (width, height, channels) = header.ok_or(ImageError::MissingHeader)?;
    let expected = height * (width * channels + 1);
    let raw = zlib_decompress(&compressed, expected).map_err(ImageError::Inflate)?;
    if raw.len() != expected {
        return Err(ImageError::WrongSize);
    }
    let samples = unfilter(&raw, width, height, channels)?;
    let pixels = samples
        .chunks_exact(channels)
        .map(|pixel| u32::from(pixel[0]) << 16 | u32::from(pixel[1]) << 8 | u32::from(pixel[2]))
        .collect();
    Ok(Image {
        width,
        height,
        pixels,
    })
}

pub fn differing_fraction(expected: &Image, actual: &[u32]) -> Option<f64> {
    if expected.pixels.len() != actual.len() {
        return None;
    }
    let differing = expected
        .pixels
        .iter()
        .zip(actual)
        .filter(|(left, right)| (*left ^ *right) & RGB_MASK != 0)
        .count();
    Some(differing as f64 / actual.len().max(1) as f64)
}

pub fn difference_pixels(expected: &Image, actual: &[u32]) -> Vec<u32> {
    expected
        .pixels
        .iter()
        .zip(actual)
        .map(|(left, right)| {
            if (left ^ right) & RGB_MASK != 0 {
                DIFF_COLOR
            } else {
                let sum = (right >> 16 & 0xFF) + (right >> 8 & 0xFF) + (right & 0xFF);
                let gray = DIFF_DIM_BASE + ((sum / RGB_CHANNELS) >> DIFF_DIM_SHIFT);
                gray << 16 | gray << 8 | gray
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use cebox_core::png;

    use super::*;

    #[test]
    fn decodes_what_core_encodes() {
        let pixels: Vec<u32> = (0..320u32 * 240)
            .map(|index: u32| index.wrapping_mul(2_654_435_761u32) & RGB_MASK)
            .collect();
        let image = decode(&png::encode(&pixels, 320, 240)).unwrap();
        assert_eq!((image.width, image.height), (320, 240));
        assert_eq!(image.pixels, pixels);
        assert_eq!(differing_fraction(&image, &pixels), Some(0.0));
    }

    #[test]
    fn reads_filtered_rgba_rows() {
        let raw = [
            FILTER_SUB,
            10,
            20,
            30,
            255,
            1,
            1,
            1,
            0,
            FILTER_PAETH,
            1,
            1,
            1,
            0,
            0,
            0,
            0,
            0,
        ];
        let samples = unfilter(&raw, 2, 2, 4).unwrap();
        assert_eq!(&samples[..8], &[10, 20, 30, 255, 11, 21, 31, 255]);
        assert_eq!(&samples[8..], &[11, 21, 31, 255, 11, 21, 31, 255]);
    }

    #[test]
    fn counts_and_marks_differences() {
        let expected = Image {
            width: 2,
            height: 1,
            pixels: vec![0, 0xFFFFFF],
        };
        assert_eq!(differing_fraction(&expected, &[0, 0]), Some(0.5));
        assert_eq!(differing_fraction(&expected, &[0]), None);
        assert_eq!(difference_pixels(&expected, &[0, 0])[1], DIFF_COLOR);
    }

    #[test]
    fn hostile_files_are_rejected() {
        let good = png::encode(&[0; 4], 2, 2);
        for cut in 0..good.len() {
            assert!(decode(&good[..cut]).is_err());
        }
        let mut huge = good.clone();
        huge[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(matches!(decode(&huge), Err(ImageError::Unsupported(_))));
        assert_eq!(decode(b"GIF89a"), Err(ImageError::NotPng));
    }
}
