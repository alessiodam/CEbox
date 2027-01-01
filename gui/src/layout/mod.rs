mod panel;
mod persist;

pub use panel::{AREAS, Area, PANELS, Panel};

const MIN_SIDE: f32 = 160.0;
const MAX_SIDE: f32 = 1600.0;
const MIN_BOTTOM: f32 = 90.0;
const MAX_BOTTOM: f32 = 1400.0;
const MIN_WEIGHT: f32 = 0.1;
const MAX_WEIGHT: f32 = 10.0;
const MAX_PANES_PER_AREA: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub tabs: Vec<Panel>,
    pub active: usize,
    pub weight: f32,
}

impl Pane {
    fn new(tabs: Vec<Panel>, weight: f32) -> Pane {
        Pane {
            tabs,
            active: 0,
            weight,
        }
    }

    pub fn active(&self) -> Option<Panel> {
        self.tabs
            .get(self.active)
            .or_else(|| self.tabs.last())
            .copied()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Placement {
    Tab(Option<usize>),
    Before,
    After,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    areas: [Vec<Pane>; 4],
    pub left_width: f32,
    pub right_width: f32,
    pub bottom_height: f32,
    pub maximized: Option<Panel>,
}

impl Layout {
    fn empty() -> Layout {
        Layout {
            areas: Default::default(),
            left_width: 380.0,
            right_width: 420.0,
            bottom_height: 280.0,
            maximized: None,
        }
    }

    pub fn play() -> Layout {
        let mut layout = Layout::empty();
        layout.areas[Area::Center.index()] = vec![Pane::new(vec![Panel::Calculator], 1.0)];
        layout.areas[Area::Right.index()] = vec![Pane::new(
            vec![
                Panel::Files,
                Panel::Variables,
                Panel::Projects,
                Panel::Keys,
                Panel::Scripts,
                Panel::Usb,
                Panel::Settings,
            ],
            1.0,
        )];
        layout.right_width = 470.0;
        layout
    }

    pub fn debug() -> Layout {
        let mut layout = Layout::empty();
        layout.areas[Area::Left.index()] = vec![
            Pane::new(vec![Panel::Calculator], 1.8),
            Pane::new(
                vec![
                    Panel::Files,
                    Panel::Variables,
                    Panel::Projects,
                    Panel::Keys,
                    Panel::Scripts,
                    Panel::Usb,
                    Panel::Settings,
                ],
                1.0,
            ),
        ];
        layout.areas[Area::Center.index()] = vec![Pane::new(
            vec![
                Panel::Disassembly,
                Panel::Basic,
                Panel::Visualizer,
                Panel::Coprocessor,
            ],
            1.0,
        )];
        layout.areas[Area::Right.index()] = vec![
            Pane::new(vec![Panel::Registers], 1.1),
            Pane::new(vec![Panel::Watch, Panel::CallStack], 0.8),
            Pane::new(vec![Panel::Stack], 1.0),
        ];
        layout.areas[Area::Bottom.index()] = vec![Pane::new(
            vec![
                Panel::Memory,
                Panel::Breakpoints,
                Panel::Console,
                Panel::History,
                Panel::Profiler,
                Panel::Hardware,
                Panel::System,
            ],
            1.0,
        )];
        layout.left_width = 360.0;
        layout.right_width = 340.0;
        layout
    }

    pub fn panes(&self, area: Area) -> &[Pane] {
        &self.areas[area.index()]
    }

    pub fn locate(&self, panel: Panel) -> Option<(Area, usize, usize)> {
        AREAS.into_iter().find_map(|area| {
            self.panes(area)
                .iter()
                .enumerate()
                .find_map(|(pane, contents)| {
                    let tab = contents.tabs.iter().position(|tab| *tab == panel)?;
                    Some((area, pane, tab))
                })
        })
    }

    pub fn is_open(&self, panel: Panel) -> bool {
        self.locate(panel).is_some()
    }

    pub fn maximized_pane(&self) -> Option<(Area, usize)> {
        let panel = self.maximized?;
        self.locate(panel).map(|(area, pane, _)| (area, pane))
    }

    pub fn visible(&self) -> Vec<Panel> {
        if let Some((area, pane)) = self.maximized_pane() {
            return self.panes(area)[pane].active().into_iter().collect();
        }
        AREAS
            .into_iter()
            .flat_map(|area| self.panes(area).iter().filter_map(Pane::active))
            .collect()
    }

    pub fn activate(&mut self, panel: Panel) -> bool {
        let Some((area, pane, tab)) = self.locate(panel) else {
            return false;
        };
        self.areas[area.index()][pane].active = tab;
        if self
            .maximized_pane()
            .is_some_and(|shown| shown != (area, pane))
        {
            self.maximized = None;
        }
        true
    }

    pub fn show(&mut self, panel: Panel) {
        if !self.activate(panel) {
            let area = panel.home();
            self.insert(panel, area, 0, Placement::Tab(None));
        }
    }

    pub fn adopt(&mut self, panel: Panel) {
        let neighbour = if panel.is_debugger() {
            Panel::Disassembly
        } else {
            Panel::Variables
        };
        let Some((area, pane, tab)) = self.locate(neighbour) else {
            return;
        };
        let contents = &mut self.areas[area.index()][pane];
        contents.tabs.insert(tab + 1, panel);
        if contents.active > tab {
            contents.active += 1;
        }
    }

    pub fn close(&mut self, panel: Panel) {
        let Some((area, pane, tab)) = self.locate(panel) else {
            return;
        };
        let contents = &mut self.areas[area.index()][pane];
        contents.tabs.remove(tab);
        if contents.active > tab || contents.active >= contents.tabs.len() {
            contents.active = contents.active.saturating_sub(1);
        }
        if self.maximized == Some(panel) {
            self.maximized = None;
        }
        self.prune();
    }

    pub fn toggle_maximized(&mut self, panel: Panel) {
        self.maximized = match self.maximized_pane() {
            Some(_) => None,
            None => Some(panel),
        };
    }

    pub fn move_panel(&mut self, panel: Panel, area: Area, pane: usize, placement: Placement) {
        let source = self.locate(panel);
        let mut pane = pane;
        let mut placement = placement;
        if let Some((from_area, from_pane, from_tab)) = source {
            let staying = from_area == area && from_pane == pane;
            let sole = self.panes(from_area)[from_pane].tabs.len() == 1;
            if staying && sole && placement != Placement::Tab(None) {
                return;
            }
            if staying && let Placement::Tab(Some(index)) = placement {
                placement = Placement::Tab(Some(if index > from_tab { index - 1 } else { index }));
            }
            self.areas[from_area.index()][from_pane]
                .tabs
                .remove(from_tab);
            if from_area == area
                && from_pane < pane
                && self.panes(from_area)[from_pane].tabs.is_empty()
            {
                pane -= 1;
            }
        }
        self.prune();
        self.insert(panel, area, pane, placement);
        if self.maximized.is_some() && self.maximized_pane().is_none() {
            self.maximized = None;
        }
    }

    fn insert(&mut self, panel: Panel, area: Area, pane: usize, placement: Placement) {
        let panes = &mut self.areas[area.index()];
        let full = panes.len() >= MAX_PANES_PER_AREA;
        let pane = pane.min(panes.len());
        match placement {
            Placement::Tab(index) if pane < panes.len() => {
                let contents = &mut panes[pane];
                let at = index
                    .unwrap_or(contents.tabs.len())
                    .min(contents.tabs.len());
                contents.tabs.insert(at, panel);
                contents.active = at;
            }
            Placement::Before if !full => panes.insert(pane, Pane::new(vec![panel], 1.0)),
            Placement::After if !full && pane < panes.len() => {
                panes.insert(pane + 1, Pane::new(vec![panel], 1.0))
            }
            _ if panes.is_empty() || !full => panes.push(Pane::new(vec![panel], 1.0)),
            _ => {
                let contents = &mut panes[pane.min(MAX_PANES_PER_AREA - 1)];
                contents.tabs.push(panel);
                contents.active = contents.tabs.len() - 1;
            }
        }
    }

    fn prune(&mut self) {
        for panes in &mut self.areas {
            panes.retain(|pane| !pane.tabs.is_empty());
            for pane in panes.iter_mut() {
                pane.active = pane.active.min(pane.tabs.len() - 1);
            }
        }
    }

    pub fn resize_split(&mut self, area: Area, pane: usize, fraction: f32) {
        let panes = &mut self.areas[area.index()];
        if pane + 1 >= panes.len() {
            return;
        }
        let total: f32 = panes.iter().map(|pane| pane.weight).sum();
        let before: f32 = panes[..pane].iter().map(|pane| pane.weight).sum();
        let pair = panes[pane].weight + panes[pane + 1].weight;
        let minimum = (MIN_WEIGHT * pair).min(pair / 2.0);
        let first = (fraction.clamp(0.0, 1.0) * total - before).clamp(minimum, pair - minimum);
        panes[pane].weight = first;
        panes[pane + 1].weight = pair - first;
    }

    pub fn set_side(&mut self, area: Area, size: f32) {
        match area {
            Area::Left => self.left_width = size.clamp(MIN_SIDE, MAX_SIDE),
            Area::Right => self.right_width = size.clamp(MIN_SIDE, MAX_SIDE),
            Area::Bottom => self.bottom_height = size.clamp(MIN_BOTTOM, MAX_BOTTOM),
            Area::Center => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_a_tab_to_another_area_removes_the_empty_pane() {
        let mut layout = Layout::play();
        layout.move_panel(Panel::Calculator, Area::Left, 0, Placement::Tab(None));
        assert!(layout.panes(Area::Center).is_empty());
        assert_eq!(layout.locate(Panel::Calculator), Some((Area::Left, 0, 0)));
    }

    #[test]
    fn reordering_within_a_pane_lands_where_dropped() {
        let mut layout = Layout::play();
        layout.move_panel(Panel::Files, Area::Right, 0, Placement::Tab(Some(3)));
        assert_eq!(
            layout.panes(Area::Right)[0].tabs,
            vec![
                Panel::Variables,
                Panel::Projects,
                Panel::Files,
                Panel::Keys,
                Panel::Scripts,
                Panel::Usb,
                Panel::Settings
            ]
        );
        assert_eq!(layout.panes(Area::Right)[0].active, 2);
    }

    #[test]
    fn splitting_creates_a_pane_next_to_the_target() {
        let mut layout = Layout::play();
        layout.move_panel(Panel::Keys, Area::Right, 0, Placement::After);
        assert_eq!(layout.panes(Area::Right).len(), 2);
        assert_eq!(layout.panes(Area::Right)[1].tabs, vec![Panel::Keys]);
        layout.move_panel(Panel::Keys, Area::Right, 1, Placement::After);
        assert_eq!(layout.panes(Area::Right).len(), 2);
    }

    #[test]
    fn closing_and_showing_brings_a_panel_back_home() {
        let mut layout = Layout::play();
        layout.close(Panel::Calculator);
        assert!(!layout.is_open(Panel::Calculator));
        layout.show(Panel::Memory);
        assert_eq!(layout.locate(Panel::Memory), Some((Area::Bottom, 0, 0)));
        layout.show(Panel::Calculator);
        assert_eq!(layout.locate(Panel::Calculator), Some((Area::Center, 0, 0)));
    }

    #[test]
    fn visible_panels_follow_active_tabs_and_maximizing() {
        let mut layout = Layout::debug();
        assert!(layout.visible().contains(&Panel::Registers));
        layout.toggle_maximized(Panel::Memory);
        assert_eq!(layout.visible(), vec![Panel::Memory]);
        layout.activate(Panel::Registers);
        assert_eq!(layout.maximized, None);
    }

    #[test]
    fn split_resizing_keeps_both_panes_visible() {
        let mut layout = Layout::debug();
        layout.resize_split(Area::Right, 0, 0.0);
        let panes = layout.panes(Area::Right);
        assert!(panes[0].weight > 0.0 && panes[1].weight > 0.0);
        assert!((panes[0].weight + panes[1].weight - 1.9).abs() < 1e-4);
    }
}
