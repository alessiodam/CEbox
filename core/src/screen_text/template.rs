use crate::screen_text::glyphs::{Font, FontKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rectangle {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Rectangle {
    pub fn offset(self, x: usize, y: usize) -> Rectangle {
        Rectangle {
            left: self.left + x,
            top: self.top + y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }

    pub fn intersects(self, other: Rectangle) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }

    pub fn grown(self, limit_width: usize, limit_height: usize) -> Rectangle {
        Rectangle {
            left: self.left.saturating_sub(1),
            top: self.top.saturating_sub(1),
            right: (self.right + 1).min(limit_width),
            bottom: (self.bottom + 1).min(limit_height),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    LeftAndUp,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    pub x: usize,
    pub y: usize,
    pub edge: Edge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub code: u8,
    pub width: usize,
    pub height: usize,
    pub mask: Vec<bool>,
    pub ink: usize,
    pub anchor_x: usize,
    pub anchor_y: usize,
    pub background: usize,
    pub ink_box: Rectangle,
    pub probe: Probe,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Templates {
    pub kind: FontKind,
    pub height: usize,
    pub space: usize,
    pub groups: Vec<(Probe, Vec<Template>)>,
}

fn preferred(code: u8, other: u8) -> bool {
    let printable = |code: u8| (b' '..=b'~').contains(&code);
    printable(code) && !printable(other)
}

fn template(code: u8, width: usize, height: usize, mask: &[bool]) -> Option<Template> {
    let ink = mask.iter().filter(|set| **set).count();
    let background = mask.iter().position(|set| !set)?;
    let (anchor_x, anchor_y) = (0..width)
        .flat_map(|x| (0..height).map(move |y| (x, y)))
        .find(|(x, y)| mask[y * width + x])?;
    let probe = if anchor_x > 0 && anchor_y > 0 {
        Probe {
            x: anchor_x,
            y: anchor_y,
            edge: Edge::LeftAndUp,
        }
    } else {
        let index =
            (1..mask.len()).find(|index| index % width != 0 && mask[index - 1] && !mask[*index])?;
        Probe {
            x: index % width,
            y: index / width,
            edge: Edge::Left,
        }
    };
    let mut ink_box = Rectangle {
        left: width,
        top: height,
        right: 0,
        bottom: 0,
    };
    for (index, _) in mask.iter().enumerate().filter(|(_, set)| **set) {
        let (x, y) = (index % width, index / width);
        ink_box.left = ink_box.left.min(x);
        ink_box.top = ink_box.top.min(y);
        ink_box.right = ink_box.right.max(x + 1);
        ink_box.bottom = ink_box.bottom.max(y + 1);
    }
    Some(Template {
        code,
        width,
        height,
        mask: mask.to_vec(),
        ink,
        anchor_x,
        anchor_y,
        background,
        ink_box,
        probe,
    })
}

impl Templates {
    pub fn new(font: &Font) -> Templates {
        let mut unique: Vec<Template> = Vec::new();
        for glyph in &font.glyphs {
            if glyph.width == 0 || glyph.mask.len() != glyph.width * font.height {
                continue;
            }
            let Some(candidate) = template(glyph.code, glyph.width, font.height, &glyph.mask)
            else {
                continue;
            };
            match unique
                .iter_mut()
                .find(|known| known.width == candidate.width && known.mask == candidate.mask)
            {
                Some(known) if preferred(candidate.code, known.code) => *known = candidate,
                Some(_) => {}
                None => unique.push(candidate),
            }
        }
        let mut groups: Vec<(Probe, Vec<Template>)> = Vec::new();
        for template in unique {
            match groups
                .iter_mut()
                .find(|(probe, _)| *probe == template.probe)
            {
                Some((_, members)) => members.push(template),
                None => groups.push((template.probe, vec![template])),
            }
        }
        let space = font
            .glyphs
            .iter()
            .find(|glyph| glyph.code == b' ')
            .map_or(1, |glyph| glyph.width.max(1));
        Templates {
            kind: font.kind,
            height: font.height,
            space,
            groups,
        }
    }

    pub fn codes(&self) -> Vec<u8> {
        self.groups
            .iter()
            .flat_map(|(_, members)| members.iter().map(|template| template.code))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen_text::glyphs::Glyph;

    #[test]
    fn duplicate_bitmaps_keep_the_printable_code_and_blank_glyphs_are_dropped() {
        let mask = vec![true, false, false, false];
        let glyph = |code: u8, mask: &[bool]| Glyph {
            code,
            width: 2,
            mask: mask.to_vec(),
        };
        let font = Font {
            kind: FontKind::Small,
            height: 2,
            glyphs: vec![
                glyph(0x80, &mask),
                glyph(b'.', &mask),
                glyph(b' ', &[false; 4]),
            ],
        };
        let templates = Templates::new(&font);
        assert_eq!(templates.codes(), vec![b'.']);
        assert_eq!(templates.space, 2);
    }
}
