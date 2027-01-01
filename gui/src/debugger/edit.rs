use cebox_core::debug::{AccessMask, Expression, PortWatch, Template};
use gpui::{Context, SharedString, div, prelude::*, px, rgb};

use crate::{
    debugger::{
        DebuggerView,
        arm_state::ARM_LINE_MASK,
        hardware::{write_lcd, write_timer},
        snapshot::set_register,
        visualizer::MAX_DIMENSION,
    },
    emulator::Machine,
    theme::{COLOR_EDITING, COLOR_FAINT, COLOR_HIGHLIGHT},
};

const MAX_EDIT_LENGTH: usize = 200;
const ADDRESS_MASK: i64 = 0xFF_FFFF;
const LINE_ADDRESS_MASK: u32 = 0xFF_FFF0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BreakKind {
    Execute,
    Read,
    Write,
    Access,
    Port,
}

pub const BREAK_KINDS: [(BreakKind, &str); 5] = [
    (BreakKind::Execute, "Execute"),
    (BreakKind::Read, "Read"),
    (BreakKind::Write, "Write"),
    (BreakKind::Access, "Read/write"),
    (BreakKind::Port, "Port"),
];

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Target {
    Register(&'static str),
    MemoryByte(u32),
    MemoryGoto,
    ListingGoto,
    NewBreakpoint,
    Condition(u32),
    Log(u32),
    HitCount(u32),
    NewWatch,
    TimerRegister(usize),
    LcdRegister(usize),
    ArmRegister(usize),
    ArmByte(u32),
    ArmListing,
    ArmMemory,
    ArmBreakpoint,
    VisualizerAddress,
    VisualizerWidth,
    VisualizerHeight,
}

pub struct Edit {
    pub target: Target,
    pub text: String,
}

impl BreakKind {
    fn mask(self) -> AccessMask {
        AccessMask {
            read: matches!(self, BreakKind::Read | BreakKind::Access),
            write: matches!(self, BreakKind::Write | BreakKind::Access),
            execute: self == BreakKind::Execute,
        }
    }
}

pub fn editable(
    view: &DebuggerView,
    id: impl Into<SharedString>,
    target: Target,
    text: impl Into<SharedString>,
    cx: &mut Context<DebuggerView>,
) -> gpui::Stateful<gpui::Div> {
    let editing = view.edit.as_ref().filter(|edit| edit.target == target);
    let shown: SharedString = match editing {
        Some(edit) => format!("{}\u{258f}", edit.text).into(),
        None => text.into(),
    };
    let placeholder = shown.is_empty();
    div()
        .id(id.into())
        .flex_none()
        .px(px(4.0))
        .min_w(px(18.0))
        .whitespace_nowrap()
        .rounded(px(2.0))
        .cursor_text()
        .when(editing.is_some(), |field| field.bg(rgb(COLOR_EDITING)))
        .when(placeholder, |field| field.text_color(rgb(COLOR_FAINT)))
        .hover(|style| style.bg(rgb(COLOR_HIGHLIGHT)))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.begin_edit(target.clone());
            cx.notify();
        }))
        .child(shown)
}

impl DebuggerView {
    pub fn begin_edit(&mut self, target: Target) {
        let text = match &target {
            Target::Condition(id) | Target::Log(id) | Target::HitCount(id) => {
                self.breakpoint_text(&target, *id)
            }
            _ => String::new(),
        };
        self.edit = Some(Edit { target, text });
    }

    fn breakpoint_text(&self, target: &Target, id: u32) -> String {
        self.emulator
            .with(|machine| {
                let breakpoint = machine
                    .calc
                    .debug
                    .breakpoints()
                    .iter()
                    .find(|breakpoint| breakpoint.id == id)?;
                Some(match target {
                    Target::Condition(_) => breakpoint
                        .condition
                        .as_ref()
                        .map(|condition| condition.text().to_string())
                        .unwrap_or_default(),
                    Target::Log(_) => breakpoint
                        .log
                        .as_ref()
                        .map(|log| log.text().to_string())
                        .unwrap_or_default(),
                    _ => match breakpoint.hit_target {
                        0 => String::new(),
                        hits => hits.to_string(),
                    },
                })
            })
            .flatten()
            .unwrap_or_default()
    }

    pub fn type_text(&mut self, text: &str) {
        if let Some(edit) = &mut self.edit
            && edit.text.len() + text.len() <= MAX_EDIT_LENGTH
            && text.chars().all(|character| !character.is_control())
        {
            edit.text.push_str(text);
        }
    }

    pub fn erase(&mut self) {
        if let Some(edit) = &mut self.edit {
            edit.text.pop();
        }
    }

    fn value(&self, text: &str) -> Result<i64, String> {
        let expression =
            Expression::parse(text, &self.symbols).map_err(|error| format!("{text}: {error}"))?;
        self.emulator
            .with(|machine| machine.calc.evaluate(&expression))
            .ok_or_else(|| "the emulator stopped".to_string())
    }

    fn address(&self, text: &str) -> Result<u32, String> {
        let value = self.value(text)?;
        u32::try_from(value)
            .ok()
            .filter(|value| i64::from(*value) <= ADDRESS_MASK)
            .ok_or_else(|| format!("{text} is {value}, not a 24 bit address"))
    }

    fn arm_address(&self, text: &str) -> Result<u32, String> {
        let value = self.value(text)?;
        u32::try_from(value).map_err(|_| format!("{text} is {value}, not a 32 bit address"))
    }

    fn size(text: &str) -> Result<usize, String> {
        text.trim()
            .parse::<usize>()
            .ok()
            .filter(|size| (1..=MAX_DIMENSION).contains(size))
            .ok_or_else(|| format!("{text} is not a size from 1 to {MAX_DIMENSION}"))
    }

    pub fn commit(&mut self) {
        let Some(edit) = self.edit.take() else {
            return;
        };
        let text = edit.text.trim().to_string();
        if let Err(message) = self.apply(&edit.target, &text) {
            self.message = Some(message);
        } else {
            self.act(Machine::refresh_screen);
        }
    }

    fn apply(&mut self, target: &Target, text: &str) -> Result<(), String> {
        match target {
            Target::Condition(id) => {
                let condition = (!text.is_empty())
                    .then(|| Expression::parse(text, &self.symbols))
                    .transpose()
                    .map_err(|error| format!("condition {text}: {error}"))?;
                let id = *id;
                self.act(|machine| {
                    machine.calc.debug.set_condition(id, condition);
                });
            }
            Target::Log(id) => {
                let log = (!text.is_empty())
                    .then(|| Template::parse(text, &self.symbols))
                    .transpose()
                    .map_err(|error| format!("log {text}: {error}"))?;
                let id = *id;
                self.act(|machine| {
                    machine.calc.debug.set_log(id, log);
                });
            }
            Target::HitCount(id) => {
                let hits = if text.is_empty() {
                    0
                } else {
                    text.parse::<u64>()
                        .map_err(|_| format!("{text} is not a hit count"))?
                };
                let id = *id;
                self.act(|machine| {
                    machine.calc.debug.set_hit_target(id, hits);
                });
            }
            Target::NewWatch => {
                Expression::parse(text, &self.symbols)
                    .map_err(|error| format!("watch {text}: {error}"))?;
                self.watches.push(text.to_string());
            }
            Target::VisualizerWidth => self.visualizer.width = DebuggerView::size(text)?,
            Target::VisualizerHeight => self.visualizer.height = DebuggerView::size(text)?,
            Target::Register(name) => {
                let value = self.value(text)? as u32;
                self.act(|machine| set_register(&mut machine.calc, name, value));
            }
            Target::MemoryByte(address) => {
                let value = self.value(text)? as u8;
                let address = *address;
                self.act(|machine| machine.calc.poke(address, value));
            }
            Target::MemoryGoto => self.memory_address = self.address(text)? & LINE_ADDRESS_MASK,
            Target::ListingGoto => self.navigate(self.address(text)?),
            Target::NewBreakpoint => {
                let address = self.address(text)?;
                self.add_breakpoint(address);
            }
            Target::TimerRegister(index) => {
                let value = self.value(text)? as u32;
                let index = *index;
                self.act(|machine| write_timer(&mut machine.calc, index, value));
            }
            Target::LcdRegister(index) => {
                let value = self.value(text)? as u32;
                let index = *index;
                self.act(|machine| write_lcd(&mut machine.calc, index, value));
            }
            Target::ArmRegister(index) => {
                let value = self.value(text)? as u32;
                let index = *index;
                self.with_chip(|chip| chip.cpu.set_register(index, value));
            }
            Target::ArmByte(address) => {
                let value = self.value(text)? as u8;
                let address = *address;
                self.with_chip(|chip| {
                    chip.poke(address, value);
                });
            }
            Target::ArmListing => self.arm.listing = Some(self.arm_address(text)?),
            Target::ArmMemory => self.arm.memory = self.arm_address(text)? & ARM_LINE_MASK,
            Target::ArmBreakpoint => {
                let address = self.arm_address(text)?;
                let mask = match self.break_kind {
                    BreakKind::Port => AccessMask::EXECUTE,
                    kind => kind.mask(),
                };
                self.with_chip(|chip| {
                    chip.debug.add_breakpoint(address, address, mask);
                });
            }
            Target::VisualizerAddress => self.visualizer.address = self.address(text)?,
        }
        Ok(())
    }

    pub fn add_breakpoint(&mut self, address: u32) {
        let kind = self.break_kind;
        self.act(|machine| {
            let debug = &mut machine.calc.debug;
            if kind == BreakKind::Port {
                debug.watch_port(
                    address as u16,
                    PortWatch {
                        read: true,
                        write: true,
                        freeze: false,
                    },
                );
            } else {
                debug.add_breakpoint(address, address, kind.mask());
            }
        });
    }
}
