use crate::panel::Panel;

const COLUMNS: usize = 240;
const ROWS: usize = 320;
const PIXELS: usize = COLUMNS * ROWS;
const ROW_REVERSE: u8 = 1 << 7;
const COLUMN_REVERSE: u8 = 1 << 6;
const EXCHANGE: u8 = 1 << 5;
const BGR: u8 = 1 << 3;
const MODULE_COLUMN_REVERSE: u8 = COLUMN_REVERSE;
const MODULE_BGR: u8 = BGR;
const ADDRESSING_BITS: u8 = ROW_REVERSE | COLUMN_REVERSE | EXCHANGE;
const DEFAULT_MADCTL: u8 = BGR;
const MODE_SLEEP: u8 = 1 << 0;
const MODE_OFF: u8 = 1 << 1;
const WHITE: u32 = 0xFF_FFFF;
const BLACK: u32 = 0;
const RED_SHIFT: u32 = 16;
const BLUE_MASK: u32 = 0xFF;
const GREEN_MASK: u32 = 0xFF00;
const LEVEL_SHIFT: u32 = 2;
const LEVEL_MASK: u32 = 0x3F;
const CHANNEL_SHIFTS: [u32; 3] = [0, 8, 16];
const CHANNEL_TOP_BIT: u32 = 0x80;
const CHANNEL_MASK: u32 = 0xFF;

fn swap_red_blue(pixel: u32) -> u32 {
    (pixel & GREEN_MASK) | (pixel >> RED_SHIFT & BLUE_MASK) | ((pixel & BLUE_MASK) << RED_SHIFT)
}

fn stored_address(madctl: u8, index: usize) -> (usize, usize) {
    let effective = madctl ^ MODULE_COLUMN_REVERSE;
    let (column, row) = if effective & EXCHANGE == 0 {
        (index % COLUMNS, index / COLUMNS)
    } else {
        (index / ROWS, index % ROWS)
    };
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
    (column, row)
}

fn shown_index(column: usize, row: usize) -> usize {
    row * COLUMNS + (COLUMNS - 1 - column)
}

impl Panel {
    pub fn present(&self, frame: &mut [u32]) {
        if frame.len() != PIXELS {
            return;
        }
        if self.pending_mode & (MODE_SLEEP | MODE_OFF) != 0 {
            frame.fill(if self.inverted { BLACK } else { WHITE });
            return;
        }
        if self.shows_memory() {
            let scrolling = self.scrolling();
            for row in 0..ROWS {
                let source = self.memory.shown_row(row, scrolling) * COLUMNS;
                for column in 0..COLUMNS {
                    frame[shown_index(column, row)] = self.memory.pixels[source + column];
                }
            }
        } else if self.madctl & ADDRESSING_BITS != DEFAULT_MADCTL & ADDRESSING_BITS {
            let source = frame.to_vec();
            for (index, pixel) in source.iter().enumerate() {
                let (column, row) = stored_address(self.madctl, index);
                frame[shown_index(column, row)] = *pixel;
            }
        }
        if self.partial_mode() {
            let level = if self.non_display_level { BLACK } else { WHITE };
            for (row, line) in frame.chunks_mut(COLUMNS).enumerate() {
                if !self.in_partial_area(row) {
                    line.fill(level);
                }
            }
        }
        if self.idle_mode() {
            for pixel in frame.iter_mut() {
                *pixel = eight_colours(*pixel);
            }
        } else if self.digital_gamma {
            for pixel in frame.iter_mut() {
                *pixel = self.apply_digital_gamma(*pixel);
            }
        }
        let swap = (self.madctl ^ MODULE_BGR) & BGR != (DEFAULT_MADCTL ^ MODULE_BGR) & BGR;
        if swap || self.inverted {
            for pixel in frame.iter_mut() {
                let mut value = if swap { swap_red_blue(*pixel) } else { *pixel };
                if self.inverted {
                    value ^= WHITE;
                }
                *pixel = value;
            }
        }
    }

    fn in_partial_area(&self, row: usize) -> bool {
        let [start, end] = self.partial.map(usize::from);
        if start > end {
            !(start > row && row > end)
        } else {
            (start..=end).contains(&row)
        }
    }

    fn apply_digital_gamma(&self, pixel: u32) -> u32 {
        let level = |table: &[u8; 64], channel: u32| {
            let index = (channel >> LEVEL_SHIFT) as usize & !1;
            expand_level(table[index] >> LEVEL_SHIFT)
        };
        let red = level(&self.gamma_blue, pixel >> RED_SHIFT & BLUE_MASK);
        let blue = level(&self.gamma_red, pixel & BLUE_MASK);
        red << RED_SHIFT | (pixel & GREEN_MASK) | blue
    }
}

fn eight_colours(pixel: u32) -> u32 {
    CHANNEL_SHIFTS.iter().fold(0, |result, shift| {
        if pixel >> shift & CHANNEL_TOP_BIT != 0 {
            result | CHANNEL_MASK << shift
        } else {
            result
        }
    })
}

fn expand_level(level: u8) -> u32 {
    let level = u32::from(level) & LEVEL_MASK;
    level << LEVEL_SHIFT | level >> 4
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Schedule;

    const PARAMETER: u32 = 1 << 8;
    const RAM_CONTROL: u32 = 0xB0;
    const RGB_INTERFACE: u32 = 0x11;

    fn panel(madctl: u8) -> Panel {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut panel = Panel::default();
        panel.transfer(RAM_CONTROL, &mut schedule);
        panel.transfer(PARAMETER | RGB_INTERFACE, &mut schedule);
        panel.madctl = madctl;
        panel.pending_mode = 0;
        panel
    }

    #[test]
    fn partial_idle_and_digital_gamma_change_the_picture() {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut partial = panel(DEFAULT_MADCTL);
        for byte in [
            0x30,
            PARAMETER,
            PARAMETER | 10,
            PARAMETER,
            PARAMETER | 19,
            0x12,
        ] {
            partial.transfer(byte, &mut schedule);
        }
        let mut frame = vec![0x12_3456; PIXELS];
        partial.present(&mut frame);
        assert_eq!(frame[9 * COLUMNS], WHITE);
        assert_eq!(frame[10 * COLUMNS], 0x12_3456);
        assert_eq!(frame[20 * COLUMNS], WHITE);
        let mut idle = panel(DEFAULT_MADCTL);
        idle.transfer(0x39, &mut schedule);
        let mut frame = vec![0x80_7FFF; PIXELS];
        idle.present(&mut frame);
        assert_eq!(frame[0], 0xFF_00FF);
        let mut gamma = panel(DEFAULT_MADCTL);
        gamma.transfer(0xBA, &mut schedule);
        gamma.transfer(PARAMETER | 0x04, &mut schedule);
        gamma.transfer(0xE3, &mut schedule);
        for _ in 0..64 {
            gamma.transfer(PARAMETER | 0xFC, &mut schedule);
        }
        let mut frame = vec![0x00_4000; PIXELS];
        gamma.present(&mut frame);
        assert_eq!(frame[0], 0xFF_4000);
    }

    #[test]
    fn memory_mode_shows_pixels_written_over_spi() {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut panel = Panel::default();
        panel.madctl = DEFAULT_MADCTL;
        panel.pending_mode = 0;
        for byte in [
            0x3A,
            PARAMETER | 0x55,
            0x2C,
            PARAMETER | 0x07,
            PARAMETER | 0xE0,
        ] {
            panel.transfer(byte, &mut schedule);
        }
        let mut frame = vec![0; PIXELS];
        panel.present(&mut frame);
        assert_eq!(frame[0], 0x00_FF00);
        assert_eq!(frame[1], 0);
    }

    fn numbered() -> Vec<u32> {
        (0..PIXELS as u32).collect()
    }

    #[test]
    fn the_ti_os_setting_shows_the_frame_unchanged() {
        let mut frame = numbered();
        panel(DEFAULT_MADCTL).present(&mut frame);
        assert_eq!(frame, numbered());
    }

    #[test]
    fn row_reverse_flips_the_picture_upside_down() {
        let mut frame = numbered();
        panel(DEFAULT_MADCTL | ROW_REVERSE).present(&mut frame);
        assert_eq!(frame[0], (PIXELS - COLUMNS) as u32);
        assert_eq!(frame[PIXELS - 1], (COLUMNS - 1) as u32);
    }

    #[test]
    fn every_addressing_mode_moves_each_pixel_once() {
        for madctl in [0x00, 0x20, 0x40, 0x60, 0x80, 0xA0, 0xC0, 0xE0] {
            let mut frame = numbered();
            panel(madctl | BGR).present(&mut frame);
            let mut sorted = frame.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, numbered(), "madctl {madctl:02X}");
        }
    }

    #[test]
    fn inversion_colour_order_and_sleep_change_the_output() {
        let mut frame = vec![0x12_3456; PIXELS];
        let mut inverted = panel(DEFAULT_MADCTL);
        inverted.inverted = true;
        inverted.present(&mut frame);
        assert_eq!(frame[0], 0xED_CBA9);
        let mut frame = vec![0x12_3456; PIXELS];
        panel(0).present(&mut frame);
        assert_eq!(frame[0], 0x56_3412);
        let mut asleep = panel(DEFAULT_MADCTL);
        asleep.pending_mode = MODE_SLEEP;
        asleep.present(&mut frame);
        assert_eq!(frame[0], WHITE);
    }
}
