mod activity;
mod arm_state;
mod breakpoints;
mod changes;
mod coprocessor;
mod describe;
mod dock;
mod dock_data;
mod edit;
mod hardware;
mod listing;
mod memory;
mod registers;
mod snapshot;
mod system;
mod visualizer;

use cebox_core::{
    debug::{AccessMask, RunLimit},
    disassembler::{Symbols, parse_include},
};
use gpui::{AnyElement, Context, KeyDownEvent, div, prelude::*, px, rgb};

use crate::{
    debugger::{
        arm_state::ArmView,
        changes::Changes,
        edit::{BreakKind, Edit},
        hardware::hardware,
        snapshot::{Request, Snapshot, capture},
        system::system,
        visualizer::{Visualizer, visualizer},
    },
    emulator::{Emulator, Machine},
    layout::Panel,
    theme::{COLOR_MUTED, monospace},
};

pub use describe::{describe, thousands};
pub use edit::Target;

const STEP_LIMIT_CYCLES: u64 = 48_000_000 * 30;
const MAX_BACK: usize = 64;
const INCLUDE_PATHS: [&str; 3] = [
    "CEdev/include/ti84pceg.inc",
    "CEdev/meta/libify/ti84pceg.inc",
    "CEdev/meta/ti84pceg.inc",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Into,
    Over,
    Out,
    BasicLine,
    ToCursor,
}

pub struct DebuggerView {
    emulator: Emulator,
    pub reveal: Option<Panel>,
    pub edit: Option<Edit>,
    pub memory_address: u32,
    pub listing_address: Option<u32>,
    pub selected: Option<u32>,
    pub back: Vec<u32>,
    symbols: Symbols,
    pub message: Option<String>,
    pub visualizer: Visualizer,
    pub basic_reformat: bool,
    pub break_kind: BreakKind,
    pub watches: Vec<String>,
    pub changes: Changes,
    pub arm: ArmView,
    scroll_remainder: f32,
}

fn load_symbols() -> Symbols {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let candidates = std::env::var_os("CEBOX_SYMBOLS")
        .map(std::path::PathBuf::from)
        .into_iter()
        .chain(
            home.into_iter()
                .flat_map(|home| INCLUDE_PATHS.map(|path| home.join(path))),
        );
    for path in candidates {
        if let Ok(text) = std::fs::read_to_string(&path) {
            return parse_include(&text);
        }
    }
    Symbols::new()
}

impl DebuggerView {
    pub fn new(emulator: Emulator) -> DebuggerView {
        DebuggerView {
            emulator,
            reveal: None,
            edit: None,
            memory_address: 0xD0_0000,
            listing_address: None,
            selected: None,
            back: Vec::new(),
            symbols: load_symbols(),
            message: None,
            visualizer: Visualizer::new(),
            basic_reformat: false,
            break_kind: BreakKind::Execute,
            watches: Vec::new(),
            changes: Changes::default(),
            arm: ArmView::default(),
            scroll_remainder: 0.0,
        }
    }

    pub fn act(&self, action: impl FnOnce(&mut Machine)) {
        self.emulator.with(action);
    }

    pub fn emulator(&self) -> &Emulator {
        &self.emulator
    }

    pub fn symbols(&self) -> &Symbols {
        &self.symbols
    }

    pub fn toggle_running(&mut self) {
        self.message = None;
        self.act(|machine| {
            if machine.running {
                machine.pause(None);
            } else {
                machine.resume();
            }
        });
    }

    pub fn step(&mut self, step: Step) {
        self.message = None;
        let cursor = self.selected;
        self.act(|machine| {
            if machine.running {
                machine.pause(None);
            }
            let limit = RunLimit::cycles(STEP_LIMIT_CYCLES);
            let calc = &mut machine.calc;
            let reason = match (step, cursor) {
                (Step::Into, _) => calc.step_instruction(),
                (Step::Over, _) => calc.step_over(limit),
                (Step::Out, _) => calc.step_out(limit),
                (Step::BasicLine, _) => calc.step_basic_line(limit),
                (Step::ToCursor, Some(address)) => calc.run_to(address, limit),
                (Step::ToCursor, None) => calc.step_instruction(),
            };
            machine.pause(Some(reason));
        });
        self.listing_address = None;
    }

    pub fn mark_cycles(&mut self) {
        self.act(|machine| {
            let total = machine.calc.schedule.total_cycles();
            machine.calc.debug.mark_cycles(total);
        });
    }

    pub fn toggle_breakpoint(&mut self, address: u32) {
        self.act(|machine| {
            let debug = &mut machine.calc.debug;
            let existing = debug
                .breakpoints()
                .iter()
                .find(|breakpoint| {
                    breakpoint.start == address && breakpoint.mask == AccessMask::EXECUTE
                })
                .map(|breakpoint| breakpoint.id);
            match existing {
                Some(id) => {
                    debug.remove_breakpoint(id);
                }
                None => {
                    debug.add_breakpoint(address, address, AccessMask::EXECUTE);
                }
            }
        });
    }

    pub fn navigate(&mut self, address: u32) {
        let current = self
            .listing_address
            .or_else(|| self.emulator.with(|machine| machine.calc.cpu.pc));
        if let Some(current) = current {
            if self.back.len() == MAX_BACK {
                self.back.remove(0);
            }
            self.back.push(current);
        }
        self.listing_address = Some(address);
        self.selected = Some(address);
        self.reveal = Some(Panel::Disassembly);
    }

    pub fn go_back(&mut self) {
        if let Some(address) = self.back.pop() {
            self.listing_address = Some(address);
            self.selected = Some(address);
        }
    }

    pub fn follow_pc(&mut self) {
        self.listing_address = None;
        self.selected = None;
    }

    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }

    pub fn key_down(&mut self, event: &KeyDownEvent) -> bool {
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        if self.edit.is_some() {
            match key {
                "enter" => self.commit(),
                "escape" => self.edit = None,
                "backspace" => self.erase(),
                _ => {
                    if let Some(text) = keystroke.key_char.as_deref() {
                        self.type_text(text);
                    }
                }
            }
            return true;
        }
        let shift = keystroke.modifiers.shift;
        let alt = keystroke.modifiers.alt;
        match key {
            "f5" => self.toggle_running(),
            "f10" => self.step(Step::Over),
            "f11" if shift => self.step(Step::Out),
            "f11" => self.step(Step::Into),
            "f4" => self.step(Step::ToCursor),
            "f7" => self.step(Step::BasicLine),
            "f9" => {
                let address = self
                    .selected
                    .or_else(|| self.emulator.with(|machine| machine.calc.cpu.pc));
                if let Some(address) = address {
                    self.toggle_breakpoint(address);
                }
            }
            "left" if alt => self.go_back(),
            "g" => self.begin_edit(Target::ListingGoto),
            "escape" => self.follow_pc(),
            _ => return false,
        }
        true
    }

    fn capture(&self, panels: &[Panel]) -> Option<Snapshot> {
        let machine = self.emulator.lock()?;
        Some(capture(
            &machine,
            &Request {
                listing_address: self.listing_address,
                memory_address: self.memory_address,
                panels,
                symbols: &self.symbols,
                watches: &self.watches,
                arm: &self.arm,
            },
        ))
    }

    pub fn scroll_lines(&mut self, delta: f32) -> i32 {
        self.scroll_remainder += delta;
        let lines = self.scroll_remainder.trunc();
        self.scroll_remainder -= lines;
        lines as i32
    }
}

impl DebuggerView {
    fn panel(
        &mut self,
        panel: Panel,
        snapshot: &Snapshot,
        cx: &mut Context<DebuggerView>,
    ) -> AnyElement {
        match panel {
            Panel::Disassembly => self.listing(snapshot, cx).into_any_element(),
            Panel::Registers => self.registers_panel(snapshot, cx).into_any_element(),
            Panel::Watch => self.watch_panel(snapshot, cx).into_any_element(),
            Panel::CallStack => self.call_stack_panel(snapshot, cx).into_any_element(),
            Panel::Stack => self.stack_panel(snapshot, cx).into_any_element(),
            Panel::Memory => self.memory_panel(snapshot, cx).into_any_element(),
            Panel::Breakpoints => self.breakpoints_panel(snapshot, cx).into_any_element(),
            Panel::History => self.history_panel(snapshot, cx).into_any_element(),
            Panel::Profiler => self.profiler_panel(snapshot, cx).into_any_element(),
            Panel::Console => self.console_panel(snapshot, cx).into_any_element(),
            Panel::Hardware => hardware(self, snapshot, cx).into_any_element(),
            Panel::System => system(snapshot).into_any_element(),
            Panel::Basic => self.basic_panel(snapshot, cx).into_any_element(),
            Panel::Coprocessor => self.coprocessor_panel(snapshot, cx).into_any_element(),
            Panel::Visualizer => visualizer(self, cx).into_any_element(),
            _ => div().into_any_element(),
        }
    }

    pub fn render_panels(
        &mut self,
        panels: &[Panel],
        cx: &mut Context<DebuggerView>,
    ) -> Vec<(Panel, AnyElement)> {
        if panels.contains(&Panel::Visualizer) {
            let emulator = self.emulator.clone();
            self.visualizer.refresh(&emulator);
        }
        let Some(snapshot) = self.capture(panels) else {
            return panels
                .iter()
                .map(|panel| {
                    let stopped = div()
                        .text_color(rgb(COLOR_MUTED))
                        .child("The emulator stopped.");
                    (*panel, stopped.into_any_element())
                })
                .collect();
        };
        self.changes.observe(&snapshot, self.memory_address);
        let font = monospace(cx);
        panels
            .iter()
            .map(|panel| {
                let element = self.panel(*panel, &snapshot, cx);
                let wrapped = div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .font_family(font.clone())
                    .text_size(px(12.0))
                    .child(element);
                (*panel, wrapped.into_any_element())
            })
            .collect()
    }
}
