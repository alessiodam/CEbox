use crate::{
    interrupt::INTERRUPT_LCD,
    schedule::{Event, Schedule},
    state::{Persist, Reader, StateError, Writer},
};

pub const LCD_WIDTH: usize = 320;
pub const LCD_HEIGHT: usize = 240;
pub const LCD_PIXELS: usize = LCD_WIDTH * LCD_HEIGHT;

const PALETTE_BYTES: usize = 0x200;
const CURSOR_BYTES: usize = 0x400;
const RAM_ADDRESS_MASK: u32 = 0x7_FFFF;
const CONTROL_ENABLE: u32 = 1 << 0;
const CONTROL_BGR: u32 = 1 << 8;
const CONTROL_BEBO: u32 = 1 << 9;
const CONTROL_BEPO: u32 = 1 << 10;
const CONTROL_POWER: u32 = 1 << 11;
const INTERRUPT_BITS: u8 = 0x1E;
const STATUS_BASE_UPDATE: u8 = 1 << 2;
const STATUS_COMPARE: u8 = 1 << 3;
const MAX_TIMING_VALUE: u64 = 0x1_0000;
const CURSOR_SYNC_LIMIT: u16 = 0xC18;
const PERIPHERAL_ID: [u8; 8] = [0x11, 0x11, 0x14, 0x00, 0x0D, 0xF0, 0x05, 0xB1];

struct Delays {
    parallel_flash: [u64; 4],
    serial_flash: [u64; 4],
}

const CONTROL_DELAYS: Delays = Delays {
    parallel_flash: [8, 10, 14, 19],
    serial_flash: [8, 10, 12, 21],
};
const CURSOR_DELAYS: Delays = Delays {
    parallel_flash: [7, 9, 11, 14],
    serial_flash: [7, 7, 9, 12],
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Stage {
    #[default]
    Sync,
    BackPorch,
    ActiveVideo,
    FrontPorch,
    BaseUpdate,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Timing {
    pub(crate) hsw: u64,
    pub(crate) hfp: u64,
    pub(crate) hbp: u64,
    pub(crate) lpp: u64,
    pub(crate) vsw: u64,
    pub(crate) vfp: u64,
    pub(crate) vbp: u64,
    pub(crate) pcd: u64,
    pub(crate) cpl: u64,
}

impl Timing {
    fn line(&self) -> u64 {
        self.hsw + self.hbp + self.cpl + self.hfp
    }
}

#[derive(Clone, Debug)]
pub struct Lcd {
    pub timing: [u32; 4],
    pub control: u32,
    pub mask: u8,
    pub raw_status: u8,
    pub upbase: u32,
    pub lpbase: u32,
    pub upcurr: u32,
    pub lpcurr: u32,
    pub palette: [u8; PALETTE_BYTES],
    pub cursor_image: [u8; CURSOR_BYTES],
    pub cursor_control: u8,
    pub cursor_config: u8,
    pub cursor_palette: [u32; 2],
    pub cursor_position: u32,
    pub cursor_clip: u32,
    pub cursor_index: u8,
    pub frames: u64,
    pub(crate) stage: Stage,
    pub(crate) prefill: bool,
    cursor_interrupted: bool,
    pub(crate) frame_timing: Timing,
    pub dma: bool,
    pub(crate) fifo_position: u8,
    pub(crate) dma_row: u64,
    pub(crate) dma_column: u64,
    pub(crate) pixels_per_word: u64,
    pub(crate) watermark: bool,
    pub(crate) scanned: Vec<u8>,
    pub(crate) scan_offset: usize,
    pub scan_ready: bool,
}

fn byte_of(value: u32, shift: u32) -> u8 {
    (value >> shift) as u8
}

fn with_byte(value: u32, shift: u32, byte: u8) -> u32 {
    (value & !(0xFF << shift)) | (u32::from(byte) << shift)
}

fn swap_red_blue(color: u32, mask: u32) -> u32 {
    let difference = (color ^ (color >> 11)) & mask;
    color ^ difference ^ (difference << 11)
}

fn swap_red_blue_888(color: u32, mask: u32) -> u32 {
    let difference = (color ^ (color >> 16)) & mask;
    color ^ difference ^ (difference << 16)
}

fn expand_565(color: u32) -> u32 {
    let rgb = (color << 8 & 0xF8_0000) | (color << 5 & 0xFC00) | (color << 3 & 0xF8);
    rgb | (rgb >> 5 & 0x04_0004) | (rgb >> 6 & 0x03_0303)
}

fn expand_888(color: u32) -> u32 {
    let rgb = color & 0xF8_FCF8;
    rgb | (rgb >> 5 & 0x04_0004) | (rgb >> 6 & 0x03_0303)
}

fn from_1555(word: u32) -> u32 {
    (word & !0x8000) + (word & 0xFFE0_7FE0) + (word >> 10 & 0x0020_0020)
}

fn from_444(word: u32) -> u32 {
    (word << 4 & 0xF000_F000) | (word << 3 & 0x0780_0780) | (word << 1 & 0x001E_001E)
}

impl Lcd {
    pub fn new() -> Lcd {
        Lcd {
            timing: [0; 4],
            control: 0,
            mask: 0,
            raw_status: 0,
            upbase: 0,
            lpbase: 0,
            upcurr: 0,
            lpcurr: 0,
            palette: [0; PALETTE_BYTES],
            cursor_image: [0; CURSOR_BYTES],
            cursor_control: 0,
            cursor_config: 0,
            cursor_palette: [0; 2],
            cursor_position: 0,
            cursor_clip: 0,
            cursor_index: 0,
            frames: 0,
            stage: Stage::Sync,
            prefill: false,
            cursor_interrupted: false,
            frame_timing: Timing::default(),
            dma: true,
            fifo_position: 0,
            dma_row: 0,
            dma_column: 0,
            pixels_per_word: 1,
            watermark: false,
            scanned: Vec::new(),
            scan_offset: 0,
            scan_ready: false,
        }
    }

    pub fn reset(&mut self) {
        let frames = self.frames;
        let dma = self.dma;
        *self = Lcd::new();
        self.frames = frames;
        self.dma = dma;
    }

    fn update_interrupt(&self, schedule: &mut Schedule) {
        schedule.set_interrupt(INTERRUPT_LCD, self.raw_status & self.mask != 0);
    }

    fn latch_timing(&mut self) {
        let [timing0, timing1, timing2, _] = self.timing;
        let mut pcd = u64::from((timing2 & 0x1F) | (timing2 >> 27 & 0x1F) << 5) + 2;
        if timing2 >> 26 & 1 != 0 {
            pcd = 1;
        }
        self.frame_timing = Timing {
            hsw: u64::from(timing0 >> 8 & 0xFF) + 1,
            hfp: u64::from(timing0 >> 16 & 0xFF) + 1,
            hbp: u64::from(timing0 >> 24 & 0xFF) + 1,
            lpp: u64::from(timing1 & 0x3FF) + 1,
            vsw: u64::from(timing1 >> 10 & 0x3F) + 1,
            vfp: u64::from(timing1 >> 16 & 0xFF),
            vbp: u64::from(timing1 >> 24 & 0xFF),
            pcd,
            cpl: u64::from(timing2 >> 16 & 0x3FF) + 1,
        };
    }

    pub fn fired(&mut self, schedule: &mut Schedule) {
        let compare = (self.control >> 12 & 3) as u8;
        let mut stage = self.stage;
        let duration;
        loop {
            let timing = self.frame_timing;
            match stage {
                Stage::FrontPorch => {
                    if !self.cursor_interrupted {
                        self.raw_status |= 1;
                    }
                    if timing.vfp != 0 {
                        if compare == 3 {
                            self.raw_status |= STATUS_COMPARE;
                        }
                        duration = timing.vfp * timing.line() * timing.pcd;
                        self.stage = Stage::Sync;
                        break;
                    }
                    stage = Stage::Sync;
                }
                Stage::Sync => {
                    self.upcurr = 0;
                    if compare == 0 {
                        self.raw_status |= STATUS_COMPARE;
                    }
                    self.latch_timing();
                    self.latch_dma_format();
                    let timing = self.frame_timing;
                    duration = ((timing.vsw - 1) * timing.line() + timing.hsw) * timing.pcd + 1;
                    self.prefill = true;
                    self.cursor_interrupted = false;
                    self.frames += 1;
                    self.start_dma_frame(schedule, duration);
                    self.stage = Stage::BaseUpdate;
                    break;
                }
                Stage::BaseUpdate => {
                    if self.prefill && self.fifo_position == 0 {
                        self.upcurr = self.upbase;
                    }
                    self.raw_status |= STATUS_BASE_UPDATE;
                    duration = (timing.hbp + timing.cpl + timing.hfp) * timing.pcd - 1;
                    self.stage = Stage::BackPorch;
                    break;
                }
                Stage::BackPorch => {
                    if timing.vbp != 0 {
                        if compare == 1 {
                            self.raw_status |= STATUS_COMPARE;
                        }
                        duration = timing.vbp * timing.line() * timing.pcd;
                        self.stage = Stage::ActiveVideo;
                        break;
                    }
                    stage = Stage::ActiveVideo;
                }
                Stage::ActiveVideo => {
                    if compare == 2 {
                        self.raw_status |= STATUS_COMPARE;
                    }
                    duration = timing.lpp * timing.line() * timing.pcd;
                    self.start_dma_lines(schedule);
                    self.stage = Stage::FrontPorch;
                    break;
                }
            }
        }
        self.update_interrupt(schedule);
        schedule.repeat(Event::Lcd, duration);
    }

    fn control_delay(cpu_speed: u8, serial_flash: bool, schedule: &mut Schedule, delays: Delays) {
        let base = if serial_flash {
            delays.serial_flash
        } else {
            delays.parallel_flash
        };
        schedule.cycles += base[usize::from(cpu_speed & 3)];
        if cpu_speed & 3 == 3 && !serial_flash {
            schedule.cycles |= 1;
        }
    }

    fn update_cursor(&mut self, schedule: &mut Schedule) {
        if self.stage != Stage::FrontPorch {
            return;
        }
        let size = (u32::from(self.cursor_config & 1) + 1) * 32;
        let clip_y = self.cursor_clip >> 8;
        let row = self.cursor_position >> 16;
        let unclipped = ((row.wrapping_sub(clip_y) << 20) as i32) >> 20;
        let offset = 0i32.wrapping_sub(unclipped);
        if offset >= size as i32 && !self.cursor_interrupted {
            self.cursor_interrupted = true;
            self.raw_status |= 1;
            self.update_interrupt(schedule);
        }
    }

    pub fn read(&self, port: u16, schedule: &mut Schedule) -> u8 {
        let index = port;
        let shift = u32::from(index & 3) << 3;
        match index {
            0x000..=0x00F => byte_of(self.timing[usize::from(index >> 2)], shift),
            0x010..=0x013 => byte_of(self.upbase, shift),
            0x014..=0x017 => byte_of(self.lpbase, shift),
            0x018..=0x01B => byte_of(self.control, shift),
            0x01C => self.mask & !1,
            0x020 => self.raw_status & !1,
            0x024 => self.mask & self.raw_status & !1,
            0x02C..=0x02F => byte_of(self.upcurr, shift),
            0x030..=0x033 => byte_of(self.lpcurr, shift),
            0x200..=0x3FF => {
                schedule.cycles += 1;
                self.palette[usize::from(index - 0x200)]
            }
            0x800..=0xBFF => self.cursor_image[usize::from(index - 0x800)],
            0xC00..=0xDFF => {
                schedule.cycles -= 1;
                match index {
                    0xC00 => self.cursor_control | self.cursor_index << 4,
                    0xC04 => self.cursor_config,
                    0xC08..=0xC0B => byte_of(self.cursor_palette[0], shift),
                    0xC0C..=0xC0F => byte_of(self.cursor_palette[1], shift),
                    0xC10..=0xC13 => byte_of(self.cursor_position, shift),
                    0xC14 | 0xC15 => byte_of(self.cursor_clip, shift),
                    0xC20 => self.mask & 1,
                    0xC28 => self.raw_status & 1,
                    0xC2C => self.raw_status & self.mask & 1,
                    _ => 0,
                }
            }
            0xFE0..=0xFFF => PERIPHERAL_ID[usize::from((index - 0xFE0) >> 2)]
                .checked_shr(shift)
                .unwrap_or(0),
            _ => 0,
        }
    }

    pub fn write(
        &mut self,
        port: u16,
        value: u8,
        cpu_speed: u8,
        serial_flash: bool,
        schedule: &mut Schedule,
        ram: &[u8],
    ) {
        let index = port & 0xFFC;
        let shift = u32::from(port & 3) << 3;
        match index {
            0x000..=0x00C => {
                let register = usize::from(index >> 2);
                self.timing[register] = with_byte(self.timing[register], shift, value);
                Lcd::control_delay(cpu_speed, serial_flash, schedule, CONTROL_DELAYS);
            }
            0x010 => self.upbase = with_byte(self.upbase, shift, value) & !7,
            0x014 => self.lpbase = with_byte(self.lpbase, shift, value) & !7,
            0x018 => {
                Lcd::control_delay(cpu_speed, serial_flash, schedule, CONTROL_DELAYS);
                self.process_dma(schedule, ram, 0);
                let old = self.control;
                self.control = with_byte(self.control, shift, value);
                if (self.control ^ old) & CONTROL_ENABLE != 0 {
                    if self.control & CONTROL_ENABLE != 0 {
                        self.stage = Stage::Sync;
                        schedule.set(Event::Lcd, 0);
                    } else {
                        schedule.clear(Event::Lcd);
                    }
                }
            }
            0x01C if shift == 0 => {
                self.mask = (self.mask & !INTERRUPT_BITS) | (value & INTERRUPT_BITS);
                self.update_interrupt(schedule);
            }
            0x028 if shift == 0 => {
                self.raw_status &= !(value & INTERRUPT_BITS);
                self.update_interrupt(schedule);
            }
            0x200..=0x3FC => {
                schedule.cycles += 2;
                self.process_dma(schedule, ram, 0);
                self.palette[usize::from(port - 0x200)] = value;
            }
            0x800..=0xBFC => {
                if self.cursor_control != 0 {
                    self.process_dma(schedule, ram, 0);
                }
                self.cursor_image[usize::from(port - 0x800)] = value
            }
            0xC00..=0xDFC => {
                Lcd::control_delay(cpu_speed, serial_flash, schedule, CURSOR_DELAYS);
                if index < CURSOR_SYNC_LIMIT {
                    self.process_dma(schedule, ram, 0);
                }
                match index {
                    0xC00 if shift == 0 => {
                        self.cursor_control = value & 1;
                        self.cursor_index = value >> 4 & 3;
                        self.update_cursor(schedule);
                    }
                    0xC04 if shift == 0 => {
                        self.cursor_config = value & 3;
                        self.update_cursor(schedule);
                    }
                    0xC08 if shift < 24 => {
                        self.cursor_palette[0] = with_byte(self.cursor_palette[0], shift, value)
                    }
                    0xC0C if shift < 24 => {
                        self.cursor_palette[1] = with_byte(self.cursor_palette[1], shift, value)
                    }
                    0xC10 => {
                        self.cursor_position =
                            with_byte(self.cursor_position, shift, value) & 0x0FFF_0FFF;
                        self.update_cursor(schedule);
                    }
                    0xC14 => {
                        self.cursor_clip = with_byte(self.cursor_clip, shift, value) & 0x3F3F;
                        self.update_cursor(schedule);
                    }
                    0xC20 if shift == 0 => {
                        self.mask = (self.mask & !1) | (value & 1);
                        self.update_interrupt(schedule);
                    }
                    0xC24 if shift == 0 => {
                        self.raw_status &= !(value & 1);
                        self.update_interrupt(schedule);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn palette_color(&self, index: usize, swap: bool) -> u32 {
        let low = self.palette.get(index * 2).copied().unwrap_or(0);
        let high = self.palette.get(index * 2 + 1).copied().unwrap_or(0);
        let color = u32::from(low) | u32::from(high) << 8;
        let bgr565 = color + (color & 0xFFE0) + (color >> 10 & 0x0020);
        let bgr565 = bgr565 & 0xFFFF;
        if swap {
            swap_red_blue(bgr565, 0x1F)
        } else {
            bgr565
        }
    }

    pub fn powered(&self) -> bool {
        self.control & CONTROL_POWER != 0
    }

    pub fn render(&self, ram: &[u8], output: &mut [u32]) {
        let start = (self.upbase & RAM_ADDRESS_MASK) as usize;
        self.render_data(ram.get(start..).unwrap_or(&[]), output);
    }

    pub fn render_scanned(&self, output: &mut [u32]) {
        self.render_data(&self.scanned, output);
    }

    fn render_data(&self, data: &[u8], output: &mut [u32]) {
        output.fill(0);
        if !self.powered() {
            return;
        }
        let swap = self.control & CONTROL_BGR == 0;
        let swap_mask = if swap { 0x001F_001F } else { 0 };
        let big_endian_bytes = self.control & CONTROL_BEBO != 0;
        let mode = self.control >> 1 & 7;
        let words = data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|chunk| u32::from_le_bytes(*chunk));
        let mut pixels = output.iter_mut();
        if mode < 4 {
            let bits = 1u32 << mode;
            let mask = (1u32 << bits) - 1;
            let mut flip = if big_endian_bytes { 0 } else { 24 };
            if self.control & CONTROL_BEPO == 0 {
                flip ^= 8 - bits;
            }
            for word in words {
                let mut position = 32;
                while position != 0 {
                    position -= bits;
                    let Some(pixel) = pixels.next() else { return };
                    let index = (word >> (position ^ flip) & mask) as usize;
                    *pixel = expand_565(self.palette_color(index, swap));
                }
            }
        } else if mode == 5 {
            let mask = if swap { 0xFF } else { 0 };
            for word in words {
                let Some(pixel) = pixels.next() else { return };
                *pixel = expand_888(swap_red_blue_888(word, mask));
            }
        } else {
            let rotate = if big_endian_bytes { 16 } else { 0 };
            for word in words {
                let word = word.rotate_right(rotate);
                let word = match mode {
                    4 => from_1555(word),
                    7 => from_444(word),
                    _ => word,
                };
                let word = swap_red_blue(word, swap_mask);
                for half in [word, word >> 16] {
                    let Some(pixel) = pixels.next() else { return };
                    *pixel = expand_565(half & 0xFFFF);
                }
            }
        }
    }
}

impl Default for Lcd {
    fn default() -> Lcd {
        Lcd::new()
    }
}

const STAGES: [Stage; 5] = [
    Stage::Sync,
    Stage::BackPorch,
    Stage::ActiveVideo,
    Stage::FrontPorch,
    Stage::BaseUpdate,
];

impl Persist for Lcd {
    fn save(&self, writer: &mut Writer) {
        writer.u32s(&self.timing);
        writer.u32s(&[
            self.control,
            self.upbase,
            self.lpbase,
            self.upcurr,
            self.lpcurr,
            self.cursor_palette[0],
            self.cursor_palette[1],
            self.cursor_position,
            self.cursor_clip,
        ]);
        for value in [
            self.mask,
            self.raw_status,
            self.cursor_control,
            self.cursor_config,
            self.cursor_index,
        ] {
            writer.u8(value);
        }
        writer.bytes(&self.palette);
        writer.bytes(&self.cursor_image);
        writer.u64(self.frames);
        writer.u8(STAGES
            .iter()
            .position(|stage| *stage == self.stage)
            .unwrap_or(0) as u8);
        writer.bool(self.prefill);
        writer.bool(self.cursor_interrupted);
        writer.bool(self.dma);
        writer.u8(self.fifo_position);
        writer.u64(self.dma_row);
        writer.u64(self.dma_column);
        writer.u64(self.pixels_per_word);
        writer.bool(self.watermark);
        let timing = self.frame_timing;
        for value in [
            timing.hsw, timing.hfp, timing.hbp, timing.lpp, timing.vsw, timing.vfp, timing.vbp,
            timing.pcd, timing.cpl,
        ] {
            writer.u64(value);
        }
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        reader.u32s(&mut self.timing)?;
        self.control = reader.u32()?;
        self.upbase = reader.u32()?;
        self.lpbase = reader.u32()?;
        self.upcurr = reader.u32()?;
        self.lpcurr = reader.u32()?;
        self.cursor_palette = [reader.u32()?, reader.u32()?];
        self.cursor_position = reader.u32()?;
        self.cursor_clip = reader.u32()?;
        self.mask = reader.u8()?;
        self.raw_status = reader.u8()?;
        self.cursor_control = reader.u8()?;
        self.cursor_config = reader.u8()?;
        self.cursor_index = reader.u8()?;
        reader.bytes_into(&mut self.palette, "palette")?;
        reader.bytes_into(&mut self.cursor_image, "cursor image")?;
        self.frames = reader.u64()?;
        self.stage = STAGES[usize::from(reader.choice(STAGES.len() as u8, "lcd stage")?)];
        self.prefill = reader.bool()?;
        self.cursor_interrupted = reader.bool()?;
        self.dma = reader.bool()?;
        self.fifo_position = reader.u8()?;
        self.dma_row = reader.u64()?.min(MAX_TIMING_VALUE);
        self.dma_column = reader.u64()?.min(MAX_TIMING_VALUE);
        self.pixels_per_word = reader.u64()?.clamp(1, 32);
        self.watermark = reader.bool()?;
        let mut values = [0u64; 9];
        for value in &mut values {
            *value = reader.u64()?;
        }
        let [hsw, hfp, hbp, lpp, vsw, vfp, vbp, pcd, cpl] = values;
        let in_range = values.iter().all(|value| *value <= MAX_TIMING_VALUE);
        if !in_range || (self.stage != Stage::Sync && (hsw == 0 || vsw == 0 || pcd == 0)) {
            return Err(StateError::Invalid("lcd timing"));
        }
        self.frame_timing = Timing {
            hsw,
            hfp,
            hbp,
            lpp,
            vsw,
            vfp,
            vbp,
            pcd,
            cpl,
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_rgb565_white_pixel() {
        let mut lcd = Lcd::new();
        lcd.control = CONTROL_POWER | 6 << 1 | CONTROL_BGR;
        lcd.upbase = 0xD4_0000;
        let mut ram = vec![0u8; 0x65800];
        ram[0x4_0000] = 0xFF;
        ram[0x4_0001] = 0xFF;
        let mut output = vec![0u32; LCD_PIXELS];
        lcd.render(&ram, &mut output);
        assert_eq!(output[0], 0xFF_FFFF);
        assert_eq!(output[1], 0);
    }

    #[test]
    fn frame_cycle_raises_base_update_status() {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut lcd = Lcd::new();
        lcd.fired(&mut schedule);
        lcd.fired(&mut schedule);
        assert_ne!(lcd.raw_status & STATUS_BASE_UPDATE, 0);
        assert_eq!(lcd.frames, 1);
    }
}
