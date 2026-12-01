mod actions;
mod calculator;
mod dock;
mod input;
mod menu;
mod region;
mod screen;
mod status;
mod toolbar;

use std::{cell::Cell, collections::HashMap, path::PathBuf, rc::Rc, thread::JoinHandle};

use cebox_core::find_key;
use gpui::{
    AnyElement, Context, Entity, ExternalPaths, FocusHandle, Pixels, Render, Size, Window,
    deferred, div, prelude::*, px, rgb, size,
};

use crate::{
    debugger::DebuggerView,
    emulator::Emulator,
    keys::KeysView,
    layout::{Layout, Panel},
    projects::ProjectsView,
    scripts::ScriptsView,
    settings_view::SettingsView,
    shell::screen::Screen,
    theme::{COLOR_BACKGROUND, COLOR_TEXT},
    transfers::TransfersView,
    usb_view::UsbView,
    variables::VariablesView,
};

pub const WINDOW_WIDTH: f32 = 1440.0;
pub const WINDOW_HEIGHT: f32 = 920.0;
pub const MINIMUM_WIDTH: f32 = 760.0;
pub const MINIMUM_HEIGHT: f32 = 560.0;
pub const STATE_EXTENSION: &str = "cebox";
pub const ROM_EXTENSION: &str = "rom";
const INITIAL_CALCULATOR_WIDTH: f32 = 420.0;
const INITIAL_CALCULATOR_HEIGHT: f32 = 760.0;

pub enum Menu {
    Open(Vec<PathBuf>),
    View,
}

pub struct Shell {
    emulator: Emulator,
    pub focus: FocusHandle,
    screen: Screen,
    held: HashMap<String, &'static str>,
    shift: bool,
    control: bool,
    layout: Layout,
    active: Panel,
    keypad: bool,
    calculator_size: Rc<Cell<Size<Pixels>>>,
    debugger: Entity<DebuggerView>,
    transfers: Entity<TransfersView>,
    variables: Entity<VariablesView>,
    keys: Entity<KeysView>,
    scripts: Entity<ScriptsView>,
    settings: Entity<SettingsView>,
    usb: Entity<UsbView>,
    pub(super) projects: Entity<ProjectsView>,
    message: Option<String>,
    menu: Option<Menu>,
    confirming_fresh: bool,
    title: String,
    encoding: Option<JoinHandle<Result<PathBuf, String>>>,
}

impl Shell {
    pub fn new(
        emulator: Emulator,
        title: String,
        layout: Layout,
        cx: &mut Context<Shell>,
    ) -> Shell {
        let debugger = cx.new(|_| DebuggerView::new(emulator.clone()));
        let transfers = cx.new(|cx| TransfersView::new(emulator.clone(), cx));
        let variables = cx.new(|cx| VariablesView::new(emulator.clone(), cx));
        let keys = cx.new(|cx| KeysView::new(emulator.clone(), cx));
        let scripts = cx.new(|cx| ScriptsView::new(emulator.clone(), cx));
        let settings = cx.new(|cx| SettingsView::new(emulator.clone(), cx));
        let usb = cx.new(|cx| UsbView::new(emulator.clone(), cx));
        let projects = cx.new(|cx| ProjectsView::new(emulator.clone(), cx));
        Shell {
            emulator,
            focus: cx.focus_handle(),
            screen: Screen::new(),
            held: HashMap::new(),
            shift: false,
            control: false,
            layout,
            active: Panel::Calculator,
            keypad: true,
            calculator_size: Rc::new(Cell::new(size(
                px(INITIAL_CALCULATOR_WIDTH),
                px(INITIAL_CALCULATOR_HEIGHT),
            ))),
            debugger,
            transfers,
            variables,
            keys,
            scripts,
            settings,
            usb,
            projects,
            message: None,
            menu: None,
            confirming_fresh: false,
            title,
            encoding: None,
        }
    }

    fn press(&self, name: &str, pressed: bool) {
        if let Some(key) = find_key(name) {
            self.emulator
                .with(|machine| machine.key(key.row, key.column, pressed));
        }
    }

    fn report(&mut self, result: Result<String, String>) {
        self.message = Some(match result {
            Ok(message) | Err(message) => message,
        });
    }

    fn save_layout(&mut self) {
        if let Err(message) = self.layout.save() {
            self.message = Some(message);
        }
    }

    fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
        self.save_layout();
    }

    pub fn show_panel(&mut self, panel: Panel, cx: &mut Context<Shell>) {
        self.layout.show(panel);
        self.active = panel;
        self.save_layout();
        if panel == Panel::Variables {
            self.variables.update(cx, |variables, cx| {
                variables.refresh();
                cx.notify();
            });
        }
    }

    fn focus_panel(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Shell>) {
        self.active = panel;
        if panel == Panel::Calculator || panel.is_debugger() {
            window.focus(&self.focus, cx);
        }
    }

    fn content(
        &mut self,
        panel: Panel,
        debugger_panels: &mut Vec<(Panel, AnyElement)>,
        cx: &mut Context<Shell>,
    ) -> AnyElement {
        match panel {
            Panel::Calculator => self.calculator_panel(cx).into_any_element(),
            Panel::Files => self.transfers.clone().into_any_element(),
            Panel::Variables => self.variables.clone().into_any_element(),
            Panel::Keys => self.keys.clone().into_any_element(),
            Panel::Scripts => self.scripts.clone().into_any_element(),
            Panel::Settings => self.settings.clone().into_any_element(),
            Panel::Usb => self.usb.clone().into_any_element(),
            Panel::Projects => self.projects.clone().into_any_element(),
            _ => dock::take(debugger_panels, panel),
        }
    }

    fn render_debugger(
        &mut self,
        visible: &[Panel],
        cx: &mut Context<Shell>,
    ) -> Vec<(Panel, AnyElement)> {
        let panels: Vec<Panel> = visible
            .iter()
            .copied()
            .filter(|panel| panel.is_debugger())
            .collect();
        let (rendered, reveal, message) = self.debugger.update(cx, |debugger, cx| {
            let rendered = if panels.is_empty() {
                Vec::new()
            } else {
                debugger.render_panels(&panels, cx)
            };
            (rendered, debugger.reveal.take(), debugger.message.take())
        });
        if let Some(panel) = reveal {
            self.show_panel(panel, cx);
        }
        if message.is_some() {
            self.message = message;
        }
        rendered
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Shell>) -> impl IntoElement {
        let screen_width = self.screen_width();
        self.screen
            .refresh(&self.emulator, screen_width * window.scale_factor());
        self.poll_encoding();
        window.request_animation_frame();
        let visible = self.layout.visible();
        let mut debugger_panels = self.render_debugger(&visible, cx);
        let mut contents = Vec::with_capacity(visible.len());
        for panel in self.layout.visible() {
            let element = self.content(panel, &mut debugger_panels, cx);
            contents.push((panel, element));
        }
        let compact = f32::from(window.viewport_size().width) < WINDOW_WIDTH;
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Shell::key_down))
            .on_key_up(cx.listener(Shell::key_up))
            .on_modifiers_changed(cx.listener(Shell::modifiers_changed))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.open_paths(paths.paths(), cx);
                cx.notify();
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(COLOR_BACKGROUND))
            .text_color(rgb(COLOR_TEXT))
            .text_size(px(12.0))
            .child(self.toolbar(compact, cx))
            .child(self.dock_region(contents, window, cx))
            .child(self.status_bar(cx))
            .when(self.confirming_fresh, |root| {
                root.child(deferred(self.fresh_dialog(cx)).priority(2))
            })
    }
}
