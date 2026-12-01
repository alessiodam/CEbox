use std::{env, path::PathBuf};

use cebox_core::find_key;
use gpui::{
    App, Context, FocusHandle, Focusable, Render, SharedString, Window, div, prelude::*, px, rgb,
};

use crate::{
    emulator::Emulator,
    recording::{self, Input, InputEvent, KeySession},
    theme::{
        COLOR_ACCENT, COLOR_BAD, COLOR_GOOD, COLOR_MUTED, COLOR_TEXT, COLOR_WARN, button, card,
        monospace, row,
    },
};

const SHOWN_EVENTS: usize = 300;
const FRAMES_PER_SECOND: f64 = 60.0;
const COLOR_RECORDING: u32 = 0xC94848;

pub struct KeysView {
    emulator: Emulator,
    pub focus: FocusHandle,
    session: Option<KeySession>,
    message: Option<String>,
}

fn seconds(frames: u64) -> String {
    format!("{:.3} s", frames as f64 / FRAMES_PER_SECOND)
}

fn event_row(index: usize, event: &InputEvent) -> impl IntoElement {
    let (label, action, color) = match event.input {
        Input::Key(name, pressed) => (
            find_key(name).map_or(name, |key| key.label),
            if pressed {
                "\u{25bc} down"
            } else {
                "\u{25b2} up"
            },
            if pressed { COLOR_GOOD } else { COLOR_MUTED },
        ),
        Input::Reset => ("reset", "\u{21bb} reset", COLOR_WARN),
    };
    row()
        .id(SharedString::from(format!("event-{index}")))
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(2.0))
        .hover(|style| style.bg(rgb(0x1E2430)))
        .child(
            div()
                .w(px(96.0))
                .text_color(rgb(COLOR_MUTED))
                .child(seconds(event.frames)),
        )
        .child(
            div()
                .w(px(130.0))
                .text_color(rgb(0x5D646E))
                .child(format!("cycle {}", event.cycles)),
        )
        .child(div().w(px(90.0)).text_color(rgb(COLOR_TEXT)).child(label))
        .child(div().text_color(rgb(color)).child(action))
}

impl KeysView {
    pub fn new(emulator: Emulator, cx: &mut Context<KeysView>) -> KeysView {
        KeysView {
            emulator,
            focus: cx.focus_handle(),
            session: None,
            message: None,
        }
    }

    fn toggle_recording(&mut self) {
        let stopped = self.emulator.with(|machine| {
            if machine.key_recording.is_some() {
                machine.stop_key_recording()
            } else {
                machine.start_key_recording();
                None
            }
        });
        match stopped.flatten() {
            Some(session) => {
                self.message = Some(format!(
                    "Recorded {} inputs over {}",
                    session.events.len(),
                    seconds(session.frames)
                ));
                self.session = Some(session);
            }
            None => self.message = Some("Recording keys".to_string()),
        }
    }

    fn export(&mut self, as_test: bool, cx: &mut Context<KeysView>) {
        if self.session.is_none() {
            self.message = Some(
                "Record a session first: press Record, use the calculator, then Stop".to_string(),
            );
            return;
        }
        let folder = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(env::temp_dir);
        let suggested = if as_test {
            "recorded.test.lua"
        } else {
            "recorded.lua"
        };
        let receiver = cx.prompt_for_new_path(&folder, Some(suggested));
        cx.spawn(async move |this, cx| {
            let Some(path) = receiver.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                if let Some(session) = &view.session {
                    view.message = Some(match recording::save(session, &path, as_test) {
                        Ok(message) | Err(message) => message,
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Focusable for KeysView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for KeysView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<KeysView>) -> impl IntoElement {
        window.request_animation_frame();
        let (events, recording) = self
            .emulator
            .with(|machine| {
                let events: Vec<InputEvent> = machine
                    .key_log
                    .iter()
                    .rev()
                    .take(SHOWN_EVENTS)
                    .copied()
                    .collect();
                let recording = machine
                    .key_recording
                    .as_ref()
                    .map(|recording| recording.events.len());
                (events, recording)
            })
            .unwrap_or_default();
        let status = match recording {
            Some(count) => format!("Recording, {count} inputs so far"),
            None => self.message.clone().unwrap_or_else(|| {
                "Record a session, then save it as a test or a script".to_string()
            }),
        };
        let has_session = self.session.is_some();
        let toolbar = row()
            .gap(px(6.0))
            .child(
                button(
                    "record",
                    if recording.is_some() {
                        "\u{25a0} Stop"
                    } else {
                        "\u{25cf} Record"
                    },
                )
                .when(recording.is_some(), |button| {
                    button.bg(rgb(COLOR_RECORDING))
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_recording();
                    cx.notify();
                })),
            )
            .child(
                button("save-test", "Save as test")
                    .when(!has_session, |button| button.text_color(rgb(COLOR_MUTED)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export(true, cx);
                        cx.notify();
                    })),
            )
            .child(
                button("save-script", "Save as script")
                    .when(!has_session, |button| button.text_color(rgb(COLOR_MUTED)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export(false, cx);
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(
                button("clear", "Clear").on_click(cx.listener(|this, _, _, cx| {
                    this.emulator.with(|machine| machine.key_log.clear());
                    cx.notify();
                })),
            );
        let mut list = div().flex().flex_col();
        if events.is_empty() {
            list = list.child(
                div()
                    .px(px(6.0))
                    .text_color(rgb(COLOR_MUTED))
                    .child("No keys yet. Press keys on the calculator or the keyboard."),
            );
        }
        for (index, event) in events.iter().enumerate() {
            list = list.child(event_row(index, event));
        }
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(toolbar)
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(if recording.is_some() {
                        COLOR_BAD
                    } else {
                        COLOR_ACCENT
                    }))
                    .child(status),
            )
            .child(
                card("History, newest first")
                    .flex_1()
                    .min_h(px(0.0))
                    .font_family(monospace(cx))
                    .child(
                        div()
                            .id("key-history")
                            .flex_1()
                            .overflow_y_scroll()
                            .child(list),
                    ),
            )
    }
}
