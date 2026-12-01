use gpui::{Context, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent, Window};

use crate::{keymap::calculator_key, settings::Settings, shell::Shell};

impl Shell {
    fn shortcut(&mut self, key: &str, window: &mut Window, cx: &mut Context<Shell>) -> bool {
        match key {
            "f2" => self
                .projects
                .update(cx, |projects, _| projects.quick_save()),
            "f3" => self
                .projects
                .update(cx, |projects, _| projects.quick_load()),
            "f6" => self.toggle_throttle(),
            "f7" => self.toggle_running(),
            "f8" => self.change_speed(1, cx),
            "f9" => self.save_screenshot(),
            "f10" => self.reset(),
            "f11" => window.toggle_fullscreen(),
            _ => return false,
        }
        true
    }

    pub fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Shell>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        if keystroke.modifiers.alt && !event.is_held && matches!(keystroke.key.as_str(), "s" | "l")
        {
            let save = keystroke.key == "s";
            self.projects.update(cx, |projects, cx| {
                if save {
                    projects.quick_save();
                } else {
                    projects.quick_load();
                }
                cx.notify();
            });
            return;
        }
        let debugger_keys = self.active.is_debugger() || self.debugger.read(cx).editing();
        if debugger_keys && !self.held.contains_key(&keystroke.key) {
            let handled = self
                .debugger
                .update(cx, |debugger, _| debugger.key_down(event));
            if handled || self.active.is_debugger() {
                if !handled && !event.is_held {
                    self.shortcut(&keystroke.key, window, cx);
                }
                cx.notify();
                return;
            }
        }
        if event.is_held || self.held.contains_key(&keystroke.key) {
            return;
        }
        let preset = cx.global::<Settings>().keymap;
        match calculator_key(preset, keystroke) {
            Some(name) => {
                self.held.insert(keystroke.key.clone(), name);
                self.press(name, true);
            }
            None => {
                if self.shortcut(&keystroke.key, window, cx) {
                    cx.notify();
                }
            }
        }
    }

    pub fn key_up(&mut self, event: &KeyUpEvent, _window: &mut Window, _cx: &mut Context<Shell>) {
        if let Some(name) = self.held.remove(&event.keystroke.key) {
            self.press(name, false);
        }
    }

    pub fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        if !self.focus.is_focused(window) || self.active.is_debugger() {
            self.shift = event.modifiers.shift;
            self.control = event.modifiers.control;
            return;
        }
        let preset = cx.global::<Settings>().keymap;
        let modifiers = event.modifiers;
        if modifiers.shift != self.shift
            && let Some(name) = preset.shift_key()
        {
            self.press(name, modifiers.shift);
        }
        if modifiers.control != self.control
            && let Some(name) = preset.control_key()
        {
            self.press(name, modifiers.control);
        }
        self.shift = modifiers.shift;
        self.control = modifiers.control;
    }
}
