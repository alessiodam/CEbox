use crate::{
    calc::Calc,
    debug::{Debugger, RunLimit, StopReason},
};

const VPUT_MAP: u32 = 0x02_0830;
const JUMP_OPCODE: u8 = 0xC3;
const FLAGS: u32 = 0xD0_0080;
const FONT_FLAGS: u32 = FLAGS + 0x32;
const HOOK_FLAGS: u32 = FLAGS + 0x35;
const PUT_MAP_FLAGS: u32 = FLAGS + 0x4A;
const LARGE_FONT_BIT: u8 = 1 << 2;
const TALL_FONT_BIT: u8 = 1 << 3;
const CUSTOM_FONT_BIT: u8 = 1 << 7;
const FONT_HOOK_BIT: u8 = 1 << 5;
const CUSTOM_COLOR_BIT: u8 = 1 << 4;
const PEN_COLUMN: u32 = 0xD0_08D2;
const PEN_ROW: u32 = 0xD0_08D5;
const TEXT_FOREGROUND: u32 = 0xD0_2688;
const TEXT_BACKGROUND: u32 = 0xD0_268A;
const DRAW_BACKGROUND: u32 = 0xD0_26AA;
const DRAW_FOREGROUND: u32 = 0xD0_26AC;
const VRAM: u32 = 0xD4_0000;
const SCREEN_WIDTH: u32 = 320;
const SENTINEL: u32 = 0xD0_0000;
const FOREGROUND: u16 = 0x0000;
const BACKGROUND: u16 = 0xFFFF;
const UNTOUCHED: u16 = 0x5AA5;
const CANVAS_WIDTH: usize = 40;
const CANVAS_HEIGHT: usize = 32;
const CALL_INSTRUCTIONS: u64 = 200_000;
const FIRST_CODE: u8 = 0x01;
const INDEX_IY: usize = 3;
const LONG_BYTES: usize = 3;
const PIXEL_BYTES: u32 = 2;
const ADDRESS_MASK: u32 = 0xFF_FFFF;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FontKind {
    Large,
    Small,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub code: u8,
    pub width: usize,
    pub mask: Vec<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font {
    pub kind: FontKind,
    pub height: usize,
    pub glyphs: Vec<Glyph>,
}

fn write_word(calc: &mut Calc, address: u32, value: u16) {
    let [low, high] = value.to_le_bytes();
    calc.poke(address, low);
    calc.poke(address + 1, high);
}

fn read_word(calc: &Calc, address: u32) -> u16 {
    u16::from_le_bytes([calc.peek(address), calc.peek(address + 1)])
}

fn pixel_address(x: usize, y: usize) -> u32 {
    VRAM + (y as u32 * SCREEN_WIDTH + x as u32) * PIXEL_BYTES
}

fn call(calc: &mut Calc, address: u32, a: u8) -> bool {
    let stack = calc.cpu.spl.wrapping_sub(LONG_BYTES as u32) & ADDRESS_MASK;
    for (offset, byte) in SENTINEL.to_le_bytes()[..LONG_BYTES].iter().enumerate() {
        calc.poke(stack + offset as u32, *byte);
    }
    calc.cpu.spl = stack;
    calc.cpu.a = a;
    calc.cpu.index[INDEX_IY] = FLAGS;
    calc.schedule.ief1 = false;
    calc.schedule.ei_pending = false;
    calc.jump(address, true);
    let limit = RunLimit {
        instructions: Some(CALL_INSTRUCTIONS),
        ..RunLimit::default()
    };
    calc.run_to(SENTINEL, limit) == StopReason::Step
}

fn draw(calc: &mut Calc, code: u8) -> Option<Glyph> {
    for y in 0..CANVAS_HEIGHT {
        for x in 0..CANVAS_WIDTH {
            write_word(calc, pixel_address(x, y), UNTOUCHED);
        }
    }
    for offset in 0..LONG_BYTES as u32 {
        calc.poke(PEN_COLUMN + offset, 0);
    }
    calc.poke(PEN_ROW, 0);
    if !call(calc, VPUT_MAP, code) {
        return None;
    }
    let width = (calc.peek_long(PEN_COLUMN) as usize).min(CANVAS_WIDTH);
    let mut mask = Vec::with_capacity(width * CANVAS_HEIGHT);
    for y in 0..CANVAS_HEIGHT {
        let row: Vec<u16> = (0..width)
            .map(|x| read_word(calc, pixel_address(x, y)))
            .collect();
        if row.iter().all(|pixel| *pixel == UNTOUCHED) {
            break;
        }
        mask.extend(row.iter().map(|pixel| *pixel == FOREGROUND));
    }
    Some(Glyph { code, width, mask })
}

pub fn has_os(calc: &Calc) -> bool {
    calc.peek(VPUT_MAP) == JUMP_OPCODE
}

pub fn extract(calc: &Calc, kind: FontKind) -> Option<Font> {
    if !has_os(calc) {
        return None;
    }
    let mut work = calc.clone();
    work.debug = Debugger::new();
    let font_flags = work.peek(FONT_FLAGS) & !(TALL_FONT_BIT | CUSTOM_FONT_BIT);
    let font_flags = match kind {
        FontKind::Large => font_flags | LARGE_FONT_BIT,
        FontKind::Small => font_flags & !LARGE_FONT_BIT,
    };
    work.poke(FONT_FLAGS, font_flags);
    let hooks = work.peek(HOOK_FLAGS) & !FONT_HOOK_BIT;
    work.poke(HOOK_FLAGS, hooks);
    let put_map = work.peek(PUT_MAP_FLAGS) & !CUSTOM_COLOR_BIT;
    work.poke(PUT_MAP_FLAGS, put_map);
    for (address, value) in [
        (TEXT_FOREGROUND, FOREGROUND),
        (TEXT_BACKGROUND, BACKGROUND),
        (DRAW_FOREGROUND, FOREGROUND),
        (DRAW_BACKGROUND, BACKGROUND),
    ] {
        write_word(&mut work, address, value);
    }
    let mut glyphs = Vec::new();
    let mut height = 0;
    for code in FIRST_CODE..=u8::MAX {
        let glyph = draw(&mut work, code)?;
        let rows = glyph.mask.len().checked_div(glyph.width).unwrap_or(0);
        if rows == 0 {
            continue;
        }
        if height == 0 {
            height = rows;
        }
        if rows == height {
            glyphs.push(glyph);
        }
    }
    Some(Font {
        kind,
        height,
        glyphs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_os_gives_no_font() {
        let calc = Calc::new(&[0x18, 0xFE]).unwrap();
        assert!(extract(&calc, FontKind::Large).is_none());
    }
}
