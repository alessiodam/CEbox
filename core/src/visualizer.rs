use crate::lcd::Lcd;

const WORD_BYTES: usize = 4;
const CONTROL_POWER: u32 = 1 << 11;
const CONTROL_MODE_SHIFT: u32 = 1;
const CONTROL_MODE_MASK: u32 = 7 << CONTROL_MODE_SHIFT;
pub const BITS_PER_PIXEL: [usize; 8] = [1, 2, 4, 8, 16, 32, 16, 16];

pub fn control_with_mode(control: u32, mode: u8) -> u32 {
    (control & !CONTROL_MODE_MASK) | (u32::from(mode & 7) << CONTROL_MODE_SHIFT)
}

pub fn bytes_needed(mode: u8, width: usize, height: usize) -> usize {
    (width * height * BITS_PER_PIXEL[usize::from(mode & 7)])
        .div_ceil(8)
        .next_multiple_of(WORD_BYTES)
}

pub fn render_memory(data: &[u8], control: u32, palette: &[u8], output: &mut [u32]) {
    let mut lcd = Lcd::new();
    lcd.control = control | CONTROL_POWER;
    for (slot, byte) in lcd.palette.iter_mut().zip(palette) {
        *slot = *byte;
    }
    lcd.render(data, output);
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTROL_BGR: u32 = 1 << 8;

    #[test]
    fn renders_rgb565_memory_at_any_width() {
        let control = control_with_mode(CONTROL_BGR, 6);
        let data = [0x00, 0x00, 0xFF, 0xFF, 0x1F, 0x00, 0x00, 0x00];
        let mut output = vec![7u32; 3];
        render_memory(&data, control, &[], &mut output);
        assert_eq!(output, [0, 0xFF_FFFF, 0x00_00FF]);
        assert_eq!(bytes_needed(6, 3, 1), 8);
    }

    #[test]
    fn renders_one_bit_memory_through_the_palette() {
        let control = control_with_mode(CONTROL_BGR, 0);
        let palette = [0x00, 0x00, 0xFF, 0xFF];
        let mut output = vec![0u32; 8];
        render_memory(&[0b1000_0001, 0, 0, 0], control, &palette, &mut output);
        let white: Vec<bool> = output.iter().map(|pixel| *pixel == 0xFF_FFFF).collect();
        assert_eq!(white.iter().filter(|set| **set).count(), 2);
        assert_eq!(bytes_needed(0, 8, 2), 4);
    }
}
