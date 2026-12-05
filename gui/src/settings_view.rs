use std::path::{Path, PathBuf};

use cebox_core::Revision;
use gpui::{
    App, Context, Div, FocusHandle, Focusable, PathPromptOptions, Render, SharedString, Window,
    div, prelude::*, px, rgb,
};

use crate::{
    emulator::Emulator,
    files,
    keymap::{PRESETS, Preset},
    settings::{MAX_BATTERY, RESPONSE_CHOICES, SPEED_STEPS, Settings, revision_name},
    theme::{COLOR_MUTED, COLOR_TEXT, button, card, row, toggle_button},
};

pub struct SettingsView {
    emulator: Emulator,
    pub focus: FocusHandle,
    message: Option<String>,
}

fn preset_hint(preset: Preset) -> &'static str {
    match preset {
        Preset::Cemu => "Letters type their alpha key, symbols their key, Tab is 2nd, F12 is on",
        Preset::Tilem => {
            "Letters are menus, Shift and a letter types it, F6 to F11 are math to mode"
        }
        Preset::Wabbitemu => {
            "Shift is 2nd, Ctrl is alpha, Backspace is clear (right Shift is not told apart)"
        }
    }
}

fn choice(id: String, label: String, selected: bool) -> gpui::Stateful<Div> {
    toggle_button(SharedString::from(id), label, selected)
}

fn hint(text: impl Into<SharedString>) -> Div {
    div().text_color(rgb(COLOR_MUTED)).child(text.into())
}

impl SettingsView {
    pub fn new(emulator: Emulator, cx: &mut Context<SettingsView>) -> SettingsView {
        SettingsView {
            emulator,
            focus: cx.focus_handle(),
            message: None,
        }
    }

    fn change(&mut self, cx: &mut Context<SettingsView>, update: impl FnOnce(&mut Settings)) {
        update(cx.global_mut::<Settings>());
        let settings = cx.global::<Settings>().clone();
        self.emulator.with(|machine| {
            machine.speed_percent = settings.speed;
            machine.set_battery(settings.battery);
            machine.set_ghosting(settings.ghosting);
            machine.set_dma(settings.dma);
            machine.response_weight = crate::emulator::response_weight(settings.response_ms);
        });
        self.message = Some(match settings.save() {
            Ok(()) => "Saved".to_string(),
            Err(message) => message,
        });
        cx.notify();
    }

    fn choose_rom(&mut self, cx: &mut Context<SettingsView>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Startup ROM".into()),
        });
        cx.spawn(async move |this, cx| {
            let chosen = receiver.await.ok().and_then(Result::ok).flatten();
            let Some(path) = chosen.and_then(|paths| paths.into_iter().next()) else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.change(cx, |settings| settings.rom = Some(path))
            });
        })
        .detach();
    }

    fn export(
        &mut self,
        cx: &mut Context<SettingsView>,
        name: &'static str,
        action: fn(&Emulator, &Path) -> Result<String, String>,
    ) {
        let folder = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let receiver = cx.prompt_for_new_path(&folder, Some(name));
        cx.spawn(async move |this, cx| {
            let Some(path) = receiver.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.message = Some(action(&view.emulator, &path).unwrap_or_else(|error| error));
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_ram(&mut self, cx: &mut Context<SettingsView>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import a RAM image".into()),
        });
        cx.spawn(async move |this, cx| {
            let chosen = receiver.await.ok().and_then(Result::ok).flatten();
            let Some(path) = chosen.and_then(|paths| paths.into_iter().next()) else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.message =
                    Some(files::import_ram(&view.emulator, &path).unwrap_or_else(|error| error));
                cx.notify();
            });
        })
        .detach();
    }

    fn images(&self, cx: &mut Context<SettingsView>) -> Div {
        card("Memory images")
            .child(
                row()
                    .gap(px(6.0))
                    .child(
                        button("export-rom", "Export ROM").on_click(cx.listener(
                            |this, _, _, cx| this.export(cx, "calculator.rom", files::export_rom),
                        )),
                    )
                    .child(
                        button("export-ram", "Export RAM").on_click(cx.listener(
                            |this, _, _, cx| this.export(cx, "calculator.ram", files::export_ram),
                        )),
                    )
                    .child(
                        button("import-ram", "Import RAM")
                            .on_click(cx.listener(|this, _, _, cx| this.choose_ram(cx))),
                    ),
            )
            .child(hint(
                "The ROM holds the flash as it is now, with the OS, apps and archive. The RAM image is the raw RAM and VRAM",
            ))
    }

    fn keymap(&self, settings: &Settings, cx: &mut Context<SettingsView>) -> Div {
        let mut choices = row().gap(px(6.0));
        for preset in PRESETS {
            choices = choices.child(
                choice(
                    format!("keymap-{}", preset.name()),
                    preset.name().to_string(),
                    settings.keymap == preset,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change(cx, |settings| settings.keymap = preset)
                })),
            );
        }
        card("Keyboard layout")
            .child(choices)
            .child(hint(preset_hint(settings.keymap)))
    }

    fn ghosting(&self, settings: &Settings, cx: &mut Context<SettingsView>) -> Div {
        let enabled = settings.ghosting;
        let dma = settings.dma;
        card("Hardware feel")
            .child(
                row()
                    .gap(px(6.0))
                    .child(
                        choice("ghosting".to_string(), "Key ghosting".to_string(), enabled)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change(cx, |settings| settings.ghosting = !enabled)
                            })),
                    )

                    .child(
                        choice("dma".to_string(), "LCD DMA timing".to_string(), dma).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.change(cx, |settings| settings.dma = !dma)
                            }),
                        ),
                    ),
            )
            .child(RESPONSE_CHOICES.into_iter().fold(
                row()
                    .gap(px(6.0))
                    .child(div().text_color(rgb(COLOR_MUTED)).child("LCD response")),
                |choices, milliseconds| {
                    choices.child(
                        choice(
                            format!("response-{milliseconds}"),
                            if milliseconds == 0 {
                                "Instant".to_string()
                            } else {
                                format!("{milliseconds} ms")
                            },
                            settings.response_ms == milliseconds,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change(cx, |settings| settings.response_ms = milliseconds)
                        })),
                    )
                },
            ))
            .child(hint(
                "Ghosting: three held keys at the corners of a rectangle also read the fourth. LCD response: pixels approach each new frame with this time constant like liquid crystal does, so flickering greyscale looks right. LCD DMA timing: the controller reads the screen while the program draws (with real tearing) and takes memory cycles from the CPU like on hardware; off runs about 25% faster",
            ))
    }

    fn battery(&self, settings: &Settings, cx: &mut Context<SettingsView>) -> Div {
        let mut choices = row().gap(px(6.0));
        for level in 0..=MAX_BATTERY {
            choices = choices.child(
                choice(
                    format!("battery-{level}"),
                    level.to_string(),
                    settings.battery == level,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change(cx, |settings| settings.battery = level)
                })),
            );
        }
        card("Battery level").child(choices).child(hint(
            "0 is empty, 5 is full. TI-OS reads it when it checks the battery",
        ))
    }

    fn speed(&self, settings: &Settings, cx: &mut Context<SettingsView>) -> Div {
        let mut presets = div().flex().flex_row().flex_wrap().gap(px(6.0));
        for speed in SPEED_STEPS {
            presets = presets.child(
                choice(
                    format!("speed-{speed}"),
                    format!("{speed}%"),
                    settings.speed == speed,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change(cx, |settings| settings.speed = speed)
                })),
            );
        }
        card("Emulation speed").child(presets).child(hint(
            "Target while Turbo (F6) is off. Turbo and file transfers run at 2000%",
        ))
    }

    fn revision(&self, settings: &Settings, cx: &mut Context<SettingsView>) -> Div {
        let mut choices = row().gap(px(6.0));
        for (revision, label) in [
            (None, "From boot code"),
            (Some(Revision::PreA), "Pre-A"),
            (Some(Revision::I), "I"),
        ] {
            choices = choices.child(
                choice(
                    format!("revision-{}", revision_name(revision)),
                    label.to_string(),
                    settings.revision == revision,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change(cx, |settings| settings.revision = revision)
                })),
            );
        }
        card("Hardware revision")
            .child(choices)
            .child(hint("Used the next time a ROM is opened"))
    }

    fn rom(&self, settings: &Settings, cx: &mut Context<SettingsView>) -> Div {
        let path = settings.rom.as_ref().map_or_else(
            || "Last opened ROM".to_string(),
            |path| path.display().to_string(),
        );
        card("Startup ROM")
            .child(
                div()
                    .text_color(rgb(if settings.rom.is_some() {
                        COLOR_TEXT
                    } else {
                        COLOR_MUTED
                    }))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(path),
            )
            .child(
                row()
                    .gap(px(6.0))
                    .child(
                        button("rom-choose", "Choose")
                            .on_click(cx.listener(|this, _, _, cx| this.choose_rom(cx))),
                    )
                    .child(button("rom-clear", "Use last opened").on_click(cx.listener(
                        |this, _, _, cx| this.change(cx, |settings| settings.rom = None),
                    ))),
            )
    }
}

impl SettingsView {
    fn session(&self, settings: &Settings, cx: &mut Context<SettingsView>) -> Div {
        let restore = settings.restore;
        card("Session")
            .child(
                row()
                    .gap(px(6.0))
                    .child(
                        choice(
                            "restore".to_string(),
                            "Restore the last session on start".to_string(),
                            restore,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change(cx, |settings| settings.restore = !restore)
                        })),
                    )
                    .child(button("session-save", "Save now").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.message = Some(match crate::session::save(&this.emulator) {
                                Ok(()) => "Session saved".to_string(),
                                Err(message) => message,
                            });
                            cx.notify();
                        },
                    ))),
            )
            .child(hint(
                "The calculator is saved when the window closes. Start fresh from ROM in the Open menu erases it, and --fresh skips it once.",
            ))
    }
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<SettingsView>) -> impl IntoElement {
        let settings = cx.global::<Settings>().clone();
        let sram_seed = self
            .emulator
            .with(|machine| machine.calc.sram_seed_hex())
            .unwrap_or_else(|| "unavailable".to_string());
        div()
            .id("settings")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.keymap(&settings, cx))
            .child(self.battery(&settings, cx))
            .child(self.ghosting(&settings, cx))
            .child(self.speed(&settings, cx))
            .child(self.rom(&settings, cx))
            .child(
                card("SRAM noise seed")
                    .child(div().text_color(rgb(COLOR_TEXT)).child(sram_seed.clone()))
                    .child(hint(format!(
                        "Reuse with --sram-seed={sram_seed} when opening a ROM"
                    ))),
            )
            .child(self.session(&settings, cx))
            .child(self.revision(&settings, cx))
            .child(self.images(cx))
            .child(hint(self.message.clone().unwrap_or_else(|| {
                "Changes apply at once and are saved".to_string()
            })))
    }
}
