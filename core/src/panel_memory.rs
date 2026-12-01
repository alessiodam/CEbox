use crate::state::{Persist, Reader, StateError, Writer};

pub const COLUMNS: usize = 240;
pub const ROWS: usize = 320;
const PIXELS: usize = COLUMNS * ROWS;
const ROW_REVERSE: u8 = 1 << 7;
const COLUMN_REVERSE: u8 = 1 << 6;
const EXCHANGE: u8 = 1 << 5;
const MODULE_COLUMN_REVERSE: u8 = COLUMN_REVERSE;
const FORMAT_MASK: u8 = 7;
const FORMAT_16_BIT: u8 = 5;
const FORMAT_12_BIT: u8 = 3;
const LAST_COLUMN: u16 = COLUMNS as u16 - 1;
const LAST_ROW: u16 = ROWS as u16 - 1;

#[derive(Clone, Debug)]
pub struct FrameMemory {
    pub pixels: Vec<u32>,
    pub columns: [u16; 2],
    pub rows: [u16; 2],
    x: u16,
    y: u16,
    partial: [u8; 3],
    filled: u8,
    pub scroll: [u16; 4],
}

impl Default for FrameMemory {
    fn default() -> FrameMemory {
        FrameMemory {
            pixels: vec![0; PIXELS],
            columns: [0, LAST_COLUMN],
            rows: [0, LAST_ROW],
            x: 0,
            y: 0,
            partial: [0; 3],
            filled: 0,
            scroll: [0, ROWS as u16, 0, 0],
        }
    }
}

pub fn physical_address(madctl: u8, x: usize, y: usize) -> Option<(usize, usize)> {
    let effective = madctl ^ MODULE_COLUMN_REVERSE;
    let (column, row) = if effective & EXCHANGE == 0 {
        (x, y)
    } else {
        (y, x)
    };
    if column >= COLUMNS || row >= ROWS {
        return None;
    }
    let column = if effective & COLUMN_REVERSE != 0 {
        COLUMNS - 1 - column
    } else {
        column
    };
    let row = if effective & ROW_REVERSE != 0 {
        ROWS - 1 - row
    } else {
        row
    };
    Some((column, row))
}

fn expand(value: u8, bits: u32) -> u32 {
    let value = u32::from(value) & ((1 << bits) - 1);
    (value << (8 - bits)) | (value >> (2 * bits - 8))
}

impl FrameMemory {
    pub fn begin_write(&mut self, restart: bool) {
        if restart {
            self.x = self.columns[0];
            self.y = self.rows[0];
        }
        self.filled = 0;
    }

    pub fn write_byte(&mut self, value: u8, colmod: u8, madctl: u8) {
        self.partial[usize::from(self.filled)] = value;
        self.filled += 1;
        let format = colmod & FORMAT_MASK;
        let needed = if format == FORMAT_16_BIT { 2 } else { 3 };
        if self.filled < needed {
            return;
        }
        self.filled = 0;
        let [first, second, third] = self.partial;
        if format == FORMAT_12_BIT {
            let nibble = |value: u8| expand(value, 4);
            self.store(
                nibble(first >> 4) << 16 | nibble(first) << 8 | nibble(second >> 4),
                madctl,
            );
            self.store(
                nibble(second) << 16 | nibble(third >> 4) << 8 | nibble(third),
                madctl,
            );
            return;
        }
        let pixel = if needed == 2 {
            expand(first >> 3, 5) << 16
                | expand((first << 3) | (second >> 5), 6) << 8
                | expand(second, 5)
        } else {
            expand(first >> 2, 6) << 16 | expand(second >> 2, 6) << 8 | expand(third >> 2, 6)
        };
        self.store(pixel, madctl);
    }

    fn store(&mut self, pixel: u32, madctl: u8) {
        if let Some((column, row)) =
            physical_address(madctl, usize::from(self.x), usize::from(self.y))
        {
            self.pixels[row * COLUMNS + column] = pixel;
        }
        if self.x >= self.columns[1] {
            self.x = self.columns[0];
            self.y = if self.y >= self.rows[1] {
                self.rows[0]
            } else {
                self.y + 1
            };
        } else {
            self.x += 1;
        }
    }

    pub fn capture(&mut self, frame: &[u32], madctl: u8) {
        for (index, pixel) in frame.iter().take(PIXELS).enumerate() {
            let (x, y) = if (madctl ^ MODULE_COLUMN_REVERSE) & EXCHANGE == 0 {
                (index % COLUMNS, index / COLUMNS)
            } else {
                (index % ROWS, index / ROWS)
            };
            if let Some((column, row)) = physical_address(madctl, x, y) {
                self.pixels[row * COLUMNS + column] = *pixel;
            }
        }
    }

    pub fn shown_row(&self, row: usize, scrolling: bool) -> usize {
        let [top, area, _, start] = self.scroll.map(usize::from);
        if !scrolling || area == 0 || row < top || row >= top + area || top + area > ROWS {
            return row;
        }
        top + (row - top + start.saturating_sub(top)) % area
    }
}

impl Persist for FrameMemory {
    fn save(&self, writer: &mut Writer) {
        for pixel in &self.pixels {
            writer.u32(*pixel);
        }
        for value in self.columns.iter().chain(&self.rows).chain(&self.scroll) {
            writer.u32(u32::from(*value));
        }
        writer.u32(u32::from(self.x));
        writer.u32(u32::from(self.y));
        writer.bytes(&self.partial);
        writer.u8(self.filled);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        for pixel in self.pixels.iter_mut() {
            *pixel = reader.u32()? & 0xFF_FFFF;
        }
        let mut word = |limit: u16| -> Result<u16, StateError> {
            Ok(reader.u32()?.min(u32::from(limit)) as u16)
        };
        self.columns = [word(u16::MAX)?, word(u16::MAX)?];
        self.rows = [word(u16::MAX)?, word(u16::MAX)?];
        self.scroll = [
            word(ROWS as u16)?,
            word(ROWS as u16)?,
            word(ROWS as u16)?,
            word(u16::MAX)?,
        ];
        self.x = word(u16::MAX)?;
        self.y = word(u16::MAX)?;
        reader.bytes_into(&mut self.partial, "panel pixel bytes")?;
        self.filled = reader.u8()?.min(2);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT_MADCTL: u8 = 0x08;

    #[test]
    fn rgb565_writes_fill_the_window_and_wrap() {
        let mut memory = FrameMemory {
            columns: [10, 11],
            rows: [5, 6],
            ..FrameMemory::default()
        };
        memory.begin_write(true);
        for _ in 0..5 {
            memory.write_byte(0xF8, FORMAT_16_BIT, DEFAULT_MADCTL);
            memory.write_byte(0x00, FORMAT_16_BIT, DEFAULT_MADCTL);
        }
        let red: Vec<usize> = memory
            .pixels
            .iter()
            .enumerate()
            .filter(|(_, pixel)| **pixel == 0xFF_0000)
            .map(|(index, _)| index)
            .collect();
        let at = |x: usize, y: usize| {
            let (column, row) = physical_address(DEFAULT_MADCTL, x, y).unwrap();
            row * COLUMNS + column
        };
        let mut expected = vec![at(10, 5), at(11, 5), at(10, 6), at(11, 6)];
        expected.sort_unstable();
        assert_eq!(red, expected);
    }

    #[test]
    fn twelve_bit_pixels_pack_two_in_three_bytes() {
        let mut memory = FrameMemory::default();
        memory.begin_write(true);
        for byte in [0xF0, 0x00, 0x0F] {
            memory.write_byte(byte, 0x63, DEFAULT_MADCTL);
        }
        let at = |x: usize| {
            let (column, row) = physical_address(DEFAULT_MADCTL, x, 0).unwrap();
            memory.pixels[row * COLUMNS + column]
        };
        assert_eq!(at(0), 0xFF_0000);
        assert_eq!(at(1), 0x00_00FF);
    }

    #[test]
    fn eighteen_bit_pixels_take_three_bytes() {
        let mut memory = FrameMemory::default();
        memory.begin_write(true);
        for byte in [0x00, 0xFC, 0x00] {
            memory.write_byte(byte, 0x66, DEFAULT_MADCTL);
        }
        let (column, row) = physical_address(DEFAULT_MADCTL, 0, 0).unwrap();
        assert_eq!(memory.pixels[row * COLUMNS + column], 0x00_FF00);
    }

    #[test]
    fn scrolling_rotates_only_the_scroll_area() {
        let memory = FrameMemory {
            scroll: [10, 100, 210, 30],
            ..FrameMemory::default()
        };
        assert_eq!(memory.shown_row(5, true), 5);
        assert_eq!(memory.shown_row(10, true), 30);
        assert_eq!(memory.shown_row(100, true), 20);
        assert_eq!(memory.shown_row(109, true), 29);
        assert_eq!(memory.shown_row(250, true), 250);
        assert_eq!(memory.shown_row(10, false), 10);
    }
}
