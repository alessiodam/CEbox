use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, RgbaImage};

const OPAQUE: u8 = 0xFF;

pub fn image(
    pixels: &[u32],
    width: usize,
    height: usize,
    scale: usize,
) -> Option<Arc<RenderImage>> {
    let scale = scale.max(1);
    let scaled_width = width * scale;
    let mut bytes = Vec::with_capacity(scaled_width * height * scale * 4);
    let mut line = Vec::with_capacity(scaled_width * 4);
    for row in pixels.chunks_exact(width.max(1)).take(height) {
        line.clear();
        for pixel in row {
            let bgra = [
                *pixel as u8,
                (pixel >> 8) as u8,
                (pixel >> 16) as u8,
                OPAQUE,
            ];
            for _ in 0..scale {
                line.extend_from_slice(&bgra);
            }
        }
        for _ in 0..scale {
            bytes.extend_from_slice(&line);
        }
    }
    let rows = bytes.len() / (scaled_width * 4).max(1);
    let buffer = RgbaImage::from_raw(scaled_width as u32, rows as u32, bytes)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}
