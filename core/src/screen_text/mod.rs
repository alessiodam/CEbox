mod charset;
mod glyphs;
mod matcher;
mod template;

use std::sync::{Arc, Mutex};

use crate::{
    calc::Calc,
    lcd::{LCD_HEIGHT, LCD_WIDTH},
    screen_text::{
        charset::character,
        glyphs::{FontKind, extract, has_os},
        matcher::{Hit, recognize},
        template::Templates,
    },
};

const OS_END: usize = 0x0C_0000;
const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;
const MAX_CACHED_ROMS: usize = 8;
const REQUIRED_CODES: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const SMALL_WORD_GAP: usize = 8;

static FONT_CACHE: Mutex<Vec<(u64, Arc<[Templates; 2]>)>> = Mutex::new(Vec::new());

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextLine {
    pub text: String,
    pub x: usize,
    pub y: usize,
    pub large: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScreenText {
    pub lines: Vec<TextLine>,
}

impl ScreenText {
    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn contains(&self, needle: &str) -> bool {
        self.lines.iter().any(|line| line.text.contains(needle))
    }

    pub fn strings(&self) -> Vec<String> {
        self.lines.iter().map(|line| line.text.clone()).collect()
    }
}

fn os_hash(calc: &Calc) -> u64 {
    let end = OS_END.min(calc.flash.data.len());
    calc.flash.data[..end]
        .iter()
        .fold(FNV_OFFSET, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME)
        })
}

fn plausible(templates: &Templates, codes: &[u8]) -> bool {
    templates.height > 0 && REQUIRED_CODES.iter().all(|code| codes.contains(code))
}

fn build_fonts(calc: &Calc) -> Option<[Templates; 2]> {
    let large = extract(calc, FontKind::Large)?;
    let small = extract(calc, FontKind::Small)?;
    let large_templates = Templates::new(&large);
    let small_templates = Templates::new(&small);
    let codes = |templates: &Templates| templates.codes();
    if !plausible(&large_templates, &codes(&large_templates))
        || !plausible(&small_templates, &codes(&small_templates))
    {
        return None;
    }
    Some([large_templates, small_templates])
}

fn fonts(calc: &Calc) -> Option<Arc<[Templates; 2]>> {
    if !has_os(calc) {
        return None;
    }
    let key = os_hash(calc);
    let cached = |cache: &Vec<(u64, Arc<[Templates; 2]>)>| {
        cache
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, fonts)| Arc::clone(fonts))
    };
    if let Some(fonts) = FONT_CACHE.lock().ok().and_then(|cache| cached(&cache)) {
        return Some(fonts);
    }
    let fonts = Arc::new(build_fonts(calc)?);
    if let Ok(mut cache) = FONT_CACHE.lock() {
        if cache.len() >= MAX_CACHED_ROMS {
            cache.remove(0);
        }
        cache.push((key, Arc::clone(&fonts)));
    }
    Some(fonts)
}

fn spaces_for_gap(templates: &Templates, gap: usize) -> usize {
    let unit = match templates.kind {
        FontKind::Large => templates.space,
        FontKind::Small => SMALL_WORD_GAP,
    };
    if gap * 2 < templates.space {
        0
    } else {
        ((gap + unit / 2) / unit).max(1)
    }
}

pub fn read_text(pixels: &[u32], templates: &[Templates; 2]) -> ScreenText {
    let mut hits = recognize(pixels, LCD_WIDTH, LCD_HEIGHT, templates);
    hits.sort_by_key(|hit| (hit.y, hit.kind == FontKind::Small, hit.x));
    let mut lines: Vec<TextLine> = Vec::new();
    let mut previous: Option<Hit> = None;
    for hit in hits {
        let symbol = character(hit.code);
        match previous {
            Some(last) if last.y == hit.y && last.kind == hit.kind => {
                let line = lines
                    .last_mut()
                    .expect("a line exists for the previous hit");
                let gap = hit.x.saturating_sub(last.x + last.width);
                let font = &templates[usize::from(hit.kind == FontKind::Small)];
                let spaces = spaces_for_gap(font, gap);
                line.text.extend(std::iter::repeat_n(' ', spaces));
                line.text.push_str(symbol);
            }
            _ => lines.push(TextLine {
                text: symbol.to_string(),
                x: hit.x,
                y: hit.y,
                large: hit.kind == FontKind::Large,
            }),
        }
        previous = Some(hit);
    }
    for line in &mut lines {
        line.text = line.text.trim().to_string();
    }
    lines.retain(|line| !line.text.trim().is_empty());
    ScreenText { lines }
}

impl Calc {
    pub fn screen_text(&self) -> ScreenText {
        match fonts(self) {
            Some(templates) => read_text(&self.drawn_frame(), &templates),
            None => ScreenText::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> TextLine {
        TextLine {
            text: text.to_string(),
            x: 0,
            y: 0,
            large: true,
        }
    }

    #[test]
    fn gaps_become_spaces_scaled_to_the_font() {
        let large = Templates {
            kind: FontKind::Large,
            height: 16,
            space: 12,
            groups: Vec::new(),
        };
        let small = Templates {
            kind: FontKind::Small,
            height: 12,
            space: 2,
            groups: Vec::new(),
        };
        assert_eq!(spaces_for_gap(&large, 0), 0);
        assert_eq!(spaces_for_gap(&large, 24), 2);
        assert_eq!(spaces_for_gap(&small, 2), 1);
        assert_eq!(spaces_for_gap(&small, 16), 2);
    }

    #[test]
    fn screen_text_joins_and_searches_lines() {
        let text = ScreenText {
            lines: vec![line("2+2"), line("4")],
        };
        assert_eq!(text.text(), "2+2\n4");
        assert!(text.contains("+2"));
        assert!(!text.contains("2+2\n4"));
    }

    #[test]
    fn calculators_without_ti_os_have_no_text() {
        let calc = Calc::new(&[0x18, 0xFE]).unwrap();
        assert!(calc.screen_text().lines.is_empty());
    }
}
