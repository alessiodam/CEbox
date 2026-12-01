use std::cmp::Reverse;

use crate::screen_text::{
    glyphs::FontKind,
    template::{Edge, Rectangle, Template, Templates},
};

const WEAK_CODES: &[u8] = b".,'`|_";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub kind: FontKind,
    pub code: u8,
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub ink: usize,
    ink_box: Rectangle,
}

impl Hit {
    fn new(kind: FontKind, template: &Template, x: usize, y: usize) -> Hit {
        Hit {
            kind,
            code: template.code,
            x,
            y,
            width: template.width,
            ink: template.ink,
            ink_box: template.ink_box.offset(x, y),
        }
    }

    fn line(&self) -> (FontKind, usize) {
        (self.kind, self.y)
    }
}

struct Screen<'a> {
    pixels: &'a [u32],
    width: usize,
    height: usize,
}

impl Screen<'_> {
    fn at(&self, x: usize, y: usize) -> u32 {
        self.pixels[y * self.width + x]
    }

    fn has_edge(&self, x: usize, y: usize, edge: Edge) -> bool {
        let pixel = self.at(x, y);
        x > 0
            && self.at(x - 1, y) != pixel
            && (edge == Edge::Left || (y > 0 && self.at(x, y - 1) != pixel))
    }

    fn foreground(&self, template: &Template, x: usize, y: usize) -> u32 {
        self.at(x + template.anchor_x, y + template.anchor_y)
    }

    fn matches(&self, template: &Template, x: usize, y: usize) -> bool {
        let foreground = self.foreground(template, x, y);
        let background = self.at(
            x + template.background % template.width,
            y + template.background / template.width,
        );
        foreground != background
            && template
                .mask
                .chunks_exact(template.width)
                .enumerate()
                .all(|(row, bits)| {
                    let start = (y + row) * self.width + x;
                    self.pixels[start..start + template.width]
                        .iter()
                        .zip(bits)
                        .all(|(pixel, ink)| *pixel == if *ink { foreground } else { background })
                })
    }

    fn matches_near_ink(&self, template: &Template, x: usize, y: usize) -> bool {
        let foreground = self.foreground(template, x, y);
        let area = template.ink_box.grown(template.width, template.height);
        let mut background = None;
        for row in area.top..area.bottom {
            for column in area.left..area.right {
                let pixel = self.at(x + column, y + row);
                if template.mask[row * template.width + column] {
                    if pixel != foreground {
                        return false;
                    }
                } else if *background.get_or_insert(pixel) != pixel || pixel == foreground {
                    return false;
                }
            }
        }
        true
    }

    fn fits(&self, template: &Template, x: usize, y: usize) -> bool {
        x + template.width <= self.width && y + template.height <= self.height
    }
}

struct Edges {
    left: Vec<usize>,
    left_and_up: Vec<usize>,
}

impl Edges {
    fn new(screen: &Screen) -> Edges {
        let mut edges = Edges {
            left: Vec::new(),
            left_and_up: Vec::new(),
        };
        for y in 0..screen.height {
            for x in 0..screen.width {
                let index = y * screen.width + x;
                if screen.has_edge(x, y, Edge::Left) {
                    edges.left.push(index);
                }
                if screen.has_edge(x, y, Edge::LeftAndUp) {
                    edges.left_and_up.push(index);
                }
            }
        }
        edges
    }
}

fn find_hits(screen: &Screen, edges: &Edges, templates: &Templates, hits: &mut Vec<Hit>) {
    for (probe, members) in &templates.groups {
        let starts = match probe.edge {
            Edge::LeftAndUp => &edges.left_and_up,
            Edge::Left => &edges.left,
        };
        for index in starts {
            let (column, row) = (index % screen.width, index / screen.width);
            let (Some(x), Some(y)) = (column.checked_sub(probe.x), row.checked_sub(probe.y)) else {
                continue;
            };
            for template in members {
                if screen.fits(template, x, y) && screen.matches(template, x, y) {
                    hits.push(Hit::new(templates.kind, template, x, y));
                }
            }
        }
    }
}

fn find_line_hits(
    screen: &Screen,
    templates: &Templates,
    y: usize,
    accepted: &[Hit],
    hits: &mut Vec<Hit>,
) {
    for (probe, members) in &templates.groups {
        for x in 0..screen.width.saturating_sub(probe.x) {
            if y + probe.y >= screen.height
                || !screen.has_edge(x + probe.x, y + probe.y, probe.edge)
            {
                continue;
            }
            for template in members {
                if !screen.fits(template, x, y) || !screen.matches_near_ink(template, x, y) {
                    continue;
                }
                let hit = Hit::new(templates.kind, template, x, y);
                if !overlaps(accepted, hit) {
                    hits.push(hit);
                }
            }
        }
    }
}

fn overlaps(accepted: &[Hit], hit: Hit) -> bool {
    accepted
        .iter()
        .any(|known| known.ink_box.intersects(hit.ink_box))
}

fn accept(accepted: &mut Vec<Hit>, mut hits: Vec<Hit>) {
    let mut support: Vec<((FontKind, usize), usize)> = Vec::new();
    for hit in &hits {
        match support.iter_mut().find(|(line, _)| *line == hit.line()) {
            Some((_, count)) => *count += 1,
            None => support.push((hit.line(), 1)),
        }
    }
    let support_of = |hit: &Hit| {
        support
            .iter()
            .find(|(line, _)| *line == hit.line())
            .map_or(0, |(_, count)| *count)
    };
    hits.sort_by_cached_key(|hit| {
        (
            Reverse(support_of(hit)),
            Reverse(hit.ink),
            Reverse(hit.width),
            hit.y,
            hit.x,
        )
    });
    for hit in hits {
        if !overlaps(accepted, hit) {
            accepted.push(hit);
        }
    }
}

fn drop_weak_lines(hits: &mut Vec<Hit>) {
    let strong: Vec<(FontKind, usize)> = hits
        .iter()
        .filter(|hit| !WEAK_CODES.contains(&hit.code))
        .map(Hit::line)
        .collect();
    hits.retain(|hit| strong.contains(&hit.line()));
}

pub fn recognize(pixels: &[u32], width: usize, height: usize, fonts: &[Templates]) -> Vec<Hit> {
    if pixels.len() < width * height {
        return Vec::new();
    }
    let screen = Screen {
        pixels,
        width,
        height,
    };
    let edges = Edges::new(&screen);
    let mut candidates = Vec::new();
    for templates in fonts.iter().filter(|templates| templates.height > 0) {
        find_hits(&screen, &edges, templates, &mut candidates);
    }
    let mut accepted = Vec::new();
    accept(&mut accepted, candidates);
    drop_weak_lines(&mut accepted);
    let mut lines: Vec<(FontKind, usize)> = accepted.iter().map(Hit::line).collect();
    lines.sort_by_key(|(kind, y)| (*y, *kind == FontKind::Small));
    lines.dedup();
    let mut candidates = Vec::new();
    for (kind, y) in lines {
        for templates in fonts.iter().filter(|templates| templates.kind == kind) {
            find_line_hits(&screen, templates, y, &accepted, &mut candidates);
        }
    }
    accept(&mut accepted, candidates);
    accepted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen_text::glyphs::{Font, Glyph};

    const WHITE: u32 = 0xFF_FFFF;
    const RED: u32 = 0xFF_0000;
    const BLUE: u32 = 0x00_00FF;

    fn font() -> Templates {
        let glyph = |code: u8, rows: [&str; 3]| {
            let mask: Vec<bool> = rows.concat().chars().map(|pixel| pixel == '#').collect();
            Glyph {
                code,
                width: 3,
                mask,
            }
        };
        Templates::new(&Font {
            kind: FontKind::Large,
            height: 3,
            glyphs: vec![
                glyph(b'L', ["#..", "##.", "..."]),
                glyph(b'T', ["##.", "#..", "..."]),
            ],
        })
    }

    fn paint(screen: &mut [u32], width: usize, x: usize, rows: [&str; 3], color: u32) {
        for (y, row) in rows.iter().enumerate() {
            for (offset, pixel) in row.chars().enumerate() {
                if pixel == '#' {
                    screen[y * width + x + offset] = color;
                }
            }
        }
    }

    #[test]
    fn glyphs_match_in_any_color_on_any_background() {
        let width = 8;
        let mut screen = vec![WHITE; width * 3];
        for row in screen.chunks_mut(width) {
            row[3..6].fill(BLUE);
        }
        paint(&mut screen, width, 0, ["#..", "##.", "..."], RED);
        paint(&mut screen, width, 3, ["##.", "#..", "..."], WHITE);
        let hits = recognize(&screen, width, 3, &[font()]);
        let mut codes: Vec<(usize, u8)> = hits.iter().map(|hit| (hit.x, hit.code)).collect();
        codes.sort();
        assert_eq!(codes, vec![(0, b'L'), (3, b'T')]);
    }

    #[test]
    fn short_screens_give_no_hits() {
        assert!(recognize(&[0; 4], 8, 3, &[font()]).is_empty());
    }
}
