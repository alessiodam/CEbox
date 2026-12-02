use crate::{
    lcd::{Lcd, Stage},
    schedule::{Clock, Event, Schedule},
};

const PREFILL_DELAY: u64 = 34;
const PREFILL_BYTES: u8 = 64;
const PREFILL_LENGTH: usize = PREFILL_BYTES as usize;
const PREFILL_HALF: u8 = 128;
const PREFILL_WAIT_HALF: u64 = 22;
const PREFILL_WAIT: u64 = 19;
const PREFILL_BUSY_ODD: u64 = 18;
const PREFILL_BUSY: u64 = 19;
const WORDS_LOW: u64 = 8;
const WORDS_HIGH: u64 = 16;
const BYTES_LOW: usize = 32;
const BYTES_HIGH: usize = 64;
const BUSY_LOW: u64 = 11;
const BUSY_HIGH: u64 = 19;
const CONTROL_WATERMARK: u32 = 1 << 16;
const MODE_SHIFT: u32 = 1;
const MODE_MASK: u32 = 7;
const LARGEST_DEPTH: u32 = 5;
const DIRECT_DEPTH: u32 = 4;
const TICKS_PER_CLOCK: u64 = 2;
const SCAN_BYTES: usize = 320 * 240 * 4;
const RAM_ADDRESS_MASK: u32 = 0x7_FFFF;
const RAM_SELECT: u32 = 0xD0_0000;
const REGION_MASK: u32 = 0xF0_0000;

impl Lcd {
    pub(crate) fn latch_dma_format(&mut self) {
        let mode = self.control >> MODE_SHIFT & MODE_MASK;
        let depth = if mode <= LARGEST_DEPTH {
            mode
        } else {
            DIRECT_DEPTH
        };
        self.pixels_per_word = 1 << (LARGEST_DEPTH - depth);
        self.watermark = self.control & CONTROL_WATERMARK != 0;
    }

    pub(crate) fn start_dma_frame(&mut self, schedule: &mut Schedule, duration: u64) {
        if self.dma {
            if self.scan_offset > 0 {
                self.scan_ready = true;
            }
            self.scan_offset = 0;
            self.fifo_position = 0;
            self.dma_row = 0;
            self.dma_column = 0;
            schedule.dma_repeat_relative(Event::Lcd, duration, PREFILL_DELAY);
        }
    }

    pub(crate) fn start_dma_lines(&mut self, schedule: &mut Schedule) {
        if !self.prefill {
            let timing = self.frame_timing;
            schedule.dma_repeat_relative(Event::Lcd, (timing.hsw + timing.hbp) * timing.pcd, 0);
        }
    }

    fn fill<const LENGTH: usize>(&mut self, ram: &[u8]) {
        if self.scanned.len() != SCAN_BYTES {
            self.scanned = vec![0; SCAN_BYTES];
        }
        if let Some(target) = self
            .scanned
            .get_mut(self.scan_offset..self.scan_offset + LENGTH)
        {
            let source = (self.upcurr & RAM_ADDRESS_MASK) as usize;
            let in_ram = self.upcurr & REGION_MASK == RAM_SELECT;
            match ram.get(source..source + LENGTH).filter(|_| in_ram) {
                Some(bytes) => target.copy_from_slice(bytes),
                None => target.fill(0),
            }
        }
        self.scan_offset += LENGTH;
        self.fifo_position = self.fifo_position.wrapping_add(LENGTH as u8);
        self.upcurr = self.upcurr.wrapping_add(LENGTH as u32);
    }

    fn scan_ticks(&mut self, words: u64) -> u64 {
        let timing = self.frame_timing;
        let pixels = words * self.pixels_per_word;
        let porch = (timing.hfp + timing.hsw + timing.hbp) * timing.pcd * TICKS_PER_CLOCK;
        let mut ticks = pixels * timing.pcd * TICKS_PER_CLOCK;
        let mut remaining = pixels;
        while remaining > 0 && self.dma_row < timing.lpp {
            let until_wrap = timing.cpl.saturating_sub(self.dma_column).max(1);
            if remaining < until_wrap {
                self.dma_column += remaining;
                break;
            }
            remaining -= until_wrap;
            self.dma_column = 0;
            self.dma_row += 1;
            ticks += porch;
        }
        ticks
    }

    #[inline(never)]
    fn prefill_fired(&mut self, schedule: &mut Schedule, ram: &[u8]) -> u64 {
        if self.fifo_position == 0 {
            self.upcurr = self.upbase;
            self.scan_offset = 0;
        }
        self.fill::<PREFILL_LENGTH>(ram);
        self.prefill = self.fifo_position != 0;
        if self.prefill {
            schedule.dma_repeat(if self.fifo_position == PREFILL_HALF {
                PREFILL_WAIT_HALF
            } else {
                PREFILL_WAIT
            });
        } else if self.stage == Stage::FrontPorch {
            self.start_dma_lines(schedule);
        }
        if self.fifo_position & PREFILL_BYTES != 0 {
            PREFILL_BUSY_ODD
        } else {
            PREFILL_BUSY
        }
    }

    fn dma_fired(&mut self, schedule: &mut Schedule, ram: &[u8]) -> u64 {
        if self.prefill {
            return self.prefill_fired(schedule, ram);
        }
        let (ticks, busy) = if self.watermark {
            let ticks = self.scan_ticks(WORDS_HIGH);
            self.fill::<BYTES_HIGH>(ram);
            (ticks, BUSY_HIGH)
        } else {
            let ticks = self.scan_ticks(WORDS_LOW);
            self.fill::<BYTES_LOW>(ram);
            (ticks, BUSY_LOW)
        };
        if self.dma_row < self.frame_timing.lpp {
            schedule.dma_repeat(ticks);
        }
        busy
    }

    #[inline]
    pub fn process_dma(&mut self, schedule: &mut Schedule, ram: &[u8], duration: u64) {
        if !schedule.memory_access_quiet() {
            self.process_due_dma(schedule, ram, duration);
        } else if duration != 0 {
            schedule.quiet_memory_access(duration);
        }
    }

    #[inline(never)]
    fn process_due_dma(&mut self, schedule: &mut Schedule, ram: &[u8], duration: u64) {
        let now = schedule.now_timestamp();
        let mut last = schedule.last_memory;
        loop {
            if now < last {
                if duration != 0 {
                    schedule.cycles = last.div_ceil(schedule.unit(Clock::Cpu));
                }
                break;
            }
            let Some(timestamp) = schedule.dma_timestamp() else {
                break;
            };
            if now < timestamp {
                break;
            }
            last = last.max(timestamp);
            schedule.dma_take();
            let busy = self.dma_fired(schedule, ram);
            last += busy * schedule.unit(Clock::Mhz48);
        }
        if duration != 0 {
            schedule.cycles += duration;
            last = schedule.now_timestamp();
        }
        schedule.last_memory = last;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lcd::Timing;

    fn pixel_by_pixel(lcd: &mut Lcd, words: u64) -> u64 {
        let timing = lcd.frame_timing;
        let mut ticks = 0;
        for _ in 0..words * lcd.pixels_per_word {
            ticks += timing.pcd * TICKS_PER_CLOCK;
            if lcd.dma_row < timing.lpp {
                lcd.dma_column += 1;
                if lcd.dma_column >= timing.cpl {
                    lcd.dma_column = 0;
                    lcd.dma_row += 1;
                    ticks += (timing.hfp + timing.hsw + timing.hbp) * timing.pcd * TICKS_PER_CLOCK;
                }
            }
        }
        ticks
    }

    #[test]
    fn scan_ticks_match_pixel_by_pixel_scanning() {
        for cpl in [1, 3, 16, 17, 320] {
            for lpp in [0, 1, 2, 240] {
                for start_column in [0, 5, 15, 319, 400] {
                    for start_row in [0, 1, 239, 240] {
                        for pixels_per_word in [1, 2, 32] {
                            let mut lcd = Lcd::new();
                            lcd.frame_timing = Timing {
                                hsw: 3,
                                hfp: 5,
                                hbp: 7,
                                lpp,
                                pcd: 2,
                                cpl,
                                ..Timing::default()
                            };
                            lcd.pixels_per_word = pixels_per_word;
                            lcd.dma_column = start_column;
                            lcd.dma_row = start_row;
                            let mut reference = lcd.clone();
                            let ticks = lcd.scan_ticks(WORDS_HIGH);
                            let expected = pixel_by_pixel(&mut reference, WORDS_HIGH);
                            assert_eq!(ticks, expected);
                            assert_eq!(lcd.dma_column, reference.dma_column);
                            assert_eq!(lcd.dma_row, reference.dma_row);
                        }
                    }
                }
            }
        }
    }
}
