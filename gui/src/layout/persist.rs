use crate::{
    layout::{
        AREAS, Area, Layout, MAX_PANES_PER_AREA, MAX_WEIGHT, MIN_WEIGHT, PANELS, Pane, Panel,
    },
    settings::{config_path, write_config},
};

const LAYOUT_FILE: &str = "layout";
const ADDED_SINCE_UNVERSIONED: [Panel; 2] = [Panel::Projects, Panel::Coprocessor];

impl Layout {
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "left_width={}\nright_width={}\nbottom_height={}\n",
            self.left_width, self.right_width, self.bottom_height
        );
        let known: Vec<String> = PANELS.iter().map(|panel| panel.name()).collect();
        text.push_str(&format!("known={}\n", known.join(",")));
        for area in AREAS {
            for pane in self.panes(area) {
                let tabs: Vec<String> = pane.tabs.iter().map(|panel| panel.name()).collect();
                text.push_str(&format!(
                    "pane={} {} {} {}\n",
                    area.name(),
                    pane.active,
                    pane.weight,
                    tabs.join(",")
                ));
            }
        }
        text
    }

    pub fn parse(text: &str) -> Option<Layout> {
        let mut layout = Layout::empty();
        let mut seen = Vec::new();
        let mut known: Option<Vec<Panel>> = None;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let number = value.trim().parse::<f32>().ok().filter(|v| v.is_finite());
            match (key.trim(), number) {
                ("left_width", Some(size)) => layout.set_side(Area::Left, size),
                ("right_width", Some(size)) => layout.set_side(Area::Right, size),
                ("bottom_height", Some(size)) => layout.set_side(Area::Bottom, size),
                ("known", _) => {
                    known = Some(value.split(',').filter_map(Panel::from_name).collect());
                }
                ("pane", _) => {
                    let mut fields = value.split_whitespace();
                    let (Some(area), Some(active), Some(weight), Some(tabs)) = (
                        fields.next().and_then(Area::from_name),
                        fields.next().and_then(|field| field.parse::<usize>().ok()),
                        fields.next().and_then(|field| field.parse::<f32>().ok()),
                        fields.next(),
                    ) else {
                        continue;
                    };
                    let tabs: Vec<Panel> = tabs
                        .split(',')
                        .filter_map(Panel::from_name)
                        .filter(|panel| {
                            let fresh = !seen.contains(panel);
                            seen.push(*panel);
                            fresh
                        })
                        .collect();
                    let panes = &mut layout.areas[area.index()];
                    if tabs.is_empty() || panes.len() >= MAX_PANES_PER_AREA {
                        continue;
                    }
                    let weight = if weight.is_finite() {
                        weight.clamp(MIN_WEIGHT, MAX_WEIGHT)
                    } else {
                        1.0
                    };
                    panes.push(Pane {
                        active: active.min(tabs.len() - 1),
                        tabs,
                        weight,
                    });
                }
                _ => {}
            }
        }
        if seen.is_empty() {
            return None;
        }
        let known = known.unwrap_or_else(|| {
            PANELS
                .into_iter()
                .filter(|panel| !ADDED_SINCE_UNVERSIONED.contains(panel))
                .collect()
        });
        for panel in PANELS {
            if !known.contains(&panel) && !seen.contains(&panel) {
                layout.adopt(panel);
            }
        }
        Some(layout)
    }

    pub fn load() -> Option<Layout> {
        let text = std::fs::read_to_string(config_path(LAYOUT_FILE)?).ok()?;
        Layout::parse(&text)
    }

    pub fn save(&self) -> Result<(), String> {
        write_config(LAYOUT_FILE, &self.to_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::MAX_SIDE;

    #[test]
    fn a_new_debugger_panel_joins_the_disassembly() {
        let layout = Layout::parse("pane=center 0 1 disassembly,ti-basic\n").unwrap();
        assert_eq!(
            layout.panes(Area::Center)[0].tabs,
            vec![Panel::Disassembly, Panel::Coprocessor, Panel::Basic]
        );
    }

    #[test]
    fn a_new_panel_joins_an_old_layout_once() {
        let old = "pane=center 0 1 calculator\npane=right 1 1 files,variables,keys\n";
        let layout = Layout::parse(old).unwrap();
        let pane = &layout.panes(Area::Right)[0];
        assert_eq!(
            pane.tabs,
            vec![Panel::Files, Panel::Variables, Panel::Projects, Panel::Keys]
        );
        assert_eq!(pane.active, 1);
        let mut closed = layout.clone();
        closed.close(Panel::Projects);
        let again = Layout::parse(&closed.to_text()).unwrap();
        assert!(!again.is_open(Panel::Projects));
    }

    #[test]
    fn layouts_survive_a_round_trip() {
        let mut layout = Layout::debug();
        layout.activate(Panel::Console);
        layout.resize_split(Area::Right, 0, 0.2);
        layout.set_side(Area::Left, 512.0);
        assert_eq!(Layout::parse(&layout.to_text()), Some(layout));
    }

    #[test]
    fn hostile_layout_text_is_cleaned_up() {
        let text = "left_width=NaN\nright_width=99999\npane=left 99 inf calculator,calculator,nope\npane=up 0 1 files\npane=right x\ngarbage\n";
        let layout = Layout::parse(text).unwrap();
        assert_eq!(layout.panes(Area::Left).len(), 1);
        assert_eq!(layout.panes(Area::Left)[0].tabs, vec![Panel::Calculator]);
        assert_eq!(layout.panes(Area::Left)[0].active, 0);
        assert_eq!(layout.panes(Area::Left)[0].weight, 1.0);
        assert_eq!(layout.right_width, MAX_SIDE);
        assert!(layout.panes(Area::Right).is_empty());
        assert_eq!(Layout::parse("nothing here"), None);
    }
}
