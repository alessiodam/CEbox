#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Panel {
    Calculator,
    Files,
    Variables,
    Keys,
    Scripts,
    Settings,
    Usb,
    Projects,
    Disassembly,
    Registers,
    Watch,
    CallStack,
    Stack,
    Memory,
    Breakpoints,
    History,
    Profiler,
    Console,
    Hardware,
    System,
    Basic,
    Visualizer,
    Coprocessor,
}

pub const PANELS: [Panel; 23] = [
    Panel::Calculator,
    Panel::Files,
    Panel::Variables,
    Panel::Keys,
    Panel::Scripts,
    Panel::Settings,
    Panel::Usb,
    Panel::Projects,
    Panel::Disassembly,
    Panel::Registers,
    Panel::Watch,
    Panel::CallStack,
    Panel::Stack,
    Panel::Memory,
    Panel::Breakpoints,
    Panel::History,
    Panel::Profiler,
    Panel::Console,
    Panel::Hardware,
    Panel::System,
    Panel::Basic,
    Panel::Visualizer,
    Panel::Coprocessor,
];

impl Panel {
    pub fn title(self) -> &'static str {
        match self {
            Panel::Calculator => "Calculator",
            Panel::Files => "Files",
            Panel::Variables => "Variables",
            Panel::Keys => "Keys",
            Panel::Scripts => "Scripts",
            Panel::Settings => "Settings",
            Panel::Usb => "USB",
            Panel::Projects => "Projects",
            Panel::Disassembly => "Disassembly",
            Panel::Registers => "Registers",
            Panel::Watch => "Watch",
            Panel::CallStack => "Call stack",
            Panel::Stack => "Stack",
            Panel::Memory => "Memory",
            Panel::Breakpoints => "Breakpoints",
            Panel::History => "History",
            Panel::Profiler => "Profiler",
            Panel::Console => "Console",
            Panel::Hardware => "Hardware",
            Panel::System => "TI-OS",
            Panel::Basic => "TI-BASIC",
            Panel::Visualizer => "Visualizer",
            Panel::Coprocessor => "Coprocessor",
        }
    }

    pub fn name(self) -> String {
        self.title().to_ascii_lowercase().replace(' ', "-")
    }

    pub fn from_name(name: &str) -> Option<Panel> {
        PANELS
            .into_iter()
            .find(|panel| panel.name().eq_ignore_ascii_case(name.trim()))
    }

    pub fn home(self) -> Area {
        match self {
            Panel::Calculator
            | Panel::Disassembly
            | Panel::Basic
            | Panel::Visualizer
            | Panel::Coprocessor => Area::Center,
            Panel::Memory
            | Panel::Breakpoints
            | Panel::History
            | Panel::Profiler
            | Panel::Console
            | Panel::Hardware
            | Panel::System => Area::Bottom,
            _ => Area::Right,
        }
    }

    pub fn is_debugger(self) -> bool {
        !matches!(
            self,
            Panel::Calculator
                | Panel::Files
                | Panel::Variables
                | Panel::Keys
                | Panel::Scripts
                | Panel::Settings
                | Panel::Usb
                | Panel::Projects
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Area {
    Left,
    Center,
    Right,
    Bottom,
}

pub const AREAS: [Area; 4] = [Area::Left, Area::Center, Area::Right, Area::Bottom];

impl Area {
    pub fn name(self) -> &'static str {
        match self {
            Area::Left => "left",
            Area::Center => "center",
            Area::Right => "right",
            Area::Bottom => "bottom",
        }
    }

    pub(super) fn from_name(name: &str) -> Option<Area> {
        AREAS.into_iter().find(|area| area.name() == name)
    }

    pub(super) fn index(self) -> usize {
        self as usize
    }

    pub fn is_horizontal(self) -> bool {
        self == Area::Bottom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_names_round_trip() {
        for panel in PANELS {
            assert_eq!(Panel::from_name(&panel.name()), Some(panel));
        }
        assert_eq!(Panel::from_name("Variables"), Some(Panel::Variables));
    }
}
