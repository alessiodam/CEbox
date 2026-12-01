use std::{fs, path::PathBuf};

use cebox_core::{Calc, LCD_HEIGHT, LCD_PIXELS, LCD_WIDTH};
use gpui::{
    App, Context, Div, FocusHandle, Focusable, KeyDownEvent, PathPromptOptions, Render,
    SharedString, Window, div, img, prelude::*, px, rgb,
};

use crate::{
    emulator::Emulator,
    files,
    projects::{Project, Slot, Store, open, store::now},
    session,
    theme::{
        COLOR_BAD, COLOR_EDGE, COLOR_EDITING, COLOR_FAINT, COLOR_GOOD, COLOR_MUTED, COLOR_SURFACE,
        COLOR_TEXT, button, card, heading, primary_button, row, small_button, toggle_button,
    },
};

const MAX_STATE_BYTES: u64 = 0x80_0000;
const THUMBNAIL_WIDTH: f32 = LCD_WIDTH as f32 * 0.6;
const THUMBNAIL_HEIGHT: f32 = LCD_HEIGHT as f32 * 0.6;
const SLOT_GAP: f32 = 8.0;
const CARET: &str = "\u{258F}";
const SECONDS_PER_MINUTE: u64 = 60;
const SECONDS_PER_HOUR: u64 = 3600;
const SECONDS_PER_DAY: u64 = 86_400;

#[derive(Clone, PartialEq, Eq)]
enum Editing {
    Slot(String),
    Project,
    NewProject,
}

#[derive(Clone, PartialEq, Eq)]
enum Confirm {
    Slot(String),
    Project,
}

pub struct ProjectsView {
    emulator: Emulator,
    pub focus: FocusHandle,
    store: Option<Store>,
    project: Option<Project>,
    projects: Vec<Project>,
    slots: Vec<Slot>,
    editing: Option<(Editing, String)>,
    confirming: Option<Confirm>,
    message: Option<(String, bool)>,
}

fn ago(saved: u64) -> String {
    let seconds = now().saturating_sub(saved);
    match seconds {
        0..SECONDS_PER_MINUTE => "just now".to_string(),
        SECONDS_PER_MINUTE..SECONDS_PER_HOUR => format!("{} min ago", seconds / SECONDS_PER_MINUTE),
        SECONDS_PER_HOUR..SECONDS_PER_DAY => format!("{} h ago", seconds / SECONDS_PER_HOUR),
        _ => format!("{} days ago", seconds / SECONDS_PER_DAY),
    }
}

fn display_name(name: &str) -> String {
    if name.is_empty() {
        "Untitled".to_string()
    } else {
        name.to_string()
    }
}

fn field(text: &str) -> Div {
    div()
        .px(px(6.0))
        .py(px(3.0))
        .rounded(px(2.0))
        .bg(rgb(COLOR_EDITING))
        .text_color(rgb(COLOR_TEXT))
        .child(format!("{text}{CARET}"))
}

impl ProjectsView {
    pub fn new(emulator: Emulator, cx: &mut Context<ProjectsView>) -> ProjectsView {
        let mut view = ProjectsView {
            emulator,
            focus: cx.focus_handle(),
            store: None,
            project: None,
            projects: Vec::new(),
            slots: Vec::new(),
            editing: None,
            confirming: None,
            message: None,
        };
        view.refresh();
        view
    }

    fn refresh(&mut self) {
        let Some((store, project)) = open() else {
            self.message = Some(("no config folder: HOME is not set".to_string(), false));
            return;
        };
        self.projects = store.projects();
        self.slots = store.slots(&project);
        self.project = Some(project);
        self.store = Some(store);
    }

    fn report(&mut self, result: Result<String, String>) {
        self.message = Some(match result {
            Ok(text) => (text, true),
            Err(text) => (text, false),
        });
        self.refresh();
    }

    fn context(&self) -> Result<(&Store, &Project), String> {
        match (&self.store, &self.project) {
            (Some(store), Some(project)) => Ok((store, project)),
            _ => Err("no project is open".to_string()),
        }
    }

    fn capture(&self) -> Result<(Vec<u8>, Vec<u32>), String> {
        self.emulator
            .with(|machine| {
                let mut pixels = vec![0; LCD_PIXELS];
                machine.calc.render(&mut pixels);
                (machine.calc.save_state(), pixels)
            })
            .ok_or_else(|| "the emulator stopped".to_string())
    }

    fn save_named(&mut self, name: &str) -> Result<String, String> {
        let (state, pixels) = self.capture()?;
        let (store, project) = self.context()?;
        let slot = store.save_slot(project, name, &state, &pixels)?;
        Ok(format!("Saved {}", display_name(&slot.name)))
    }

    pub fn quick_save(&mut self) {
        let name = format!("Save {}", self.slots.len() + 1);
        let result = self.save_named(&name);
        self.report(result);
    }

    pub fn quick_load(&mut self) {
        let result = match self.slots.first().cloned() {
            Some(slot) => self.load(&slot),
            None => Err("no saves in this project yet".to_string()),
        };
        self.report(result);
    }

    fn load(&self, slot: &Slot) -> Result<String, String> {
        files::load_state(&self.emulator, &slot.state)?;
        Ok(format!("Loaded {}", display_name(&slot.name)))
    }

    fn overwrite(&mut self, slot: &Slot) -> Result<String, String> {
        let (state, pixels) = self.capture()?;
        let (store, project) = self.context()?;
        store.save_slot(project, &slot.name, &state, &pixels)?;
        store.delete_slot(project, slot)?;
        Ok(format!("Saved over {}", display_name(&slot.name)))
    }

    fn switch(&mut self, target: &Project) -> Result<String, String> {
        session::save(&self.emulator)?;
        let (store, _) = self.context()?;
        store.set_active(target)?;
        let autosave = store.autosave(target);
        if autosave.is_file() {
            files::load_state(&self.emulator, &autosave)?;
        } else if let Some(rom) = crate::startup_rom() {
            files::load_rom(&self.emulator, &rom)?;
        }
        Ok(format!("Opened {}", target.name))
    }

    fn create_project(&mut self, name: &str) -> Result<String, String> {
        let (store, _) = self.context()?;
        let project = store.create(name)?;
        self.switch(&project)
    }

    fn delete_project(&mut self) -> Result<String, String> {
        let (store, project) = self.context()?;
        let project = project.clone();
        let other = store
            .projects()
            .into_iter()
            .find(|candidate| candidate.id != project.id)
            .ok_or_else(|| "keep at least one project".to_string())?;
        self.switch(&other)?;
        let (store, _) = self.context()?;
        store.delete_project(&project)?;
        Ok(format!("Deleted {}", project.name))
    }

    fn commit(&mut self) {
        let Some((target, text)) = self.editing.take() else {
            return;
        };
        let result = match target {
            Editing::NewProject => self.create_project(&text),
            Editing::Project => self.context().and_then(|(store, project)| {
                store.rename_project(project, &text)?;
                Ok("Renamed the project".to_string())
            }),
            Editing::Slot(id) => self.context().and_then(|(store, project)| {
                let slot = store
                    .slots(project)
                    .into_iter()
                    .find(|slot| slot.id == id)
                    .ok_or_else(|| "that save is gone".to_string())?;
                store.rename_slot(project, &slot, &text)?;
                Ok("Renamed the save".to_string())
            }),
        };
        self.report(result);
    }

    pub fn key_down(&mut self, event: &KeyDownEvent) -> bool {
        let keystroke = &event.keystroke;
        let Some((_, text)) = &mut self.editing else {
            match (keystroke.modifiers.alt, keystroke.key.as_str()) {
                (true, "s") => self.quick_save(),
                (true, "l") => self.quick_load(),
                _ => return false,
            }
            return true;
        };
        match keystroke.key.as_str() {
            "enter" => self.commit(),
            "escape" => self.editing = None,
            "backspace" => {
                text.pop();
            }
            _ => {
                if let Some(typed) = keystroke.key_char.as_deref()
                    && !keystroke.modifiers.control
                    && !keystroke.modifiers.platform
                {
                    text.push_str(typed);
                }
            }
        }
        true
    }

    fn start_editing(
        &mut self,
        target: Editing,
        text: String,
        window: &mut Window,
        cx: &mut Context<ProjectsView>,
    ) {
        self.editing = Some((target, text));
        self.confirming = None;
        window.focus(&self.focus, cx);
    }

    fn import(&mut self, cx: &mut Context<ProjectsView>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Import states".into()),
        });
        cx.spawn(async move |this, cx| {
            let Some(paths) = receiver.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                let result = view.import_paths(&paths);
                view.report(result);
                cx.notify();
            });
        })
        .detach();
    }

    fn import_paths(&self, paths: &[PathBuf]) -> Result<String, String> {
        let (store, project) = self.context()?;
        for path in paths {
            let size = fs::metadata(path)
                .map_err(|error| format!("could not read {}: {error}", path.display()))?
                .len();
            if size > MAX_STATE_BYTES {
                return Err(format!("{} is too large to be a state", path.display()));
            }
            let bytes = fs::read(path)
                .map_err(|error| format!("could not read {}: {error}", path.display()))?;
            let calc = Calc::load_state(&bytes)
                .map_err(|error| format!("{} is not a CEbox state: {error}", path.display()))?;
            let mut pixels = vec![0; LCD_PIXELS];
            calc.render(&mut pixels);
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            store.save_slot(project, &name, &bytes, &pixels)?;
        }
        Ok(format!(
            "Imported {} state{}",
            paths.len(),
            if paths.len() == 1 { "" } else { "s" }
        ))
    }

    fn export(&mut self, slot: Slot, cx: &mut Context<ProjectsView>) {
        let folder = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let suggested = format!("{}.cebox", display_name(&slot.name));
        let receiver = cx.prompt_for_new_path(&folder, Some(&suggested));
        cx.spawn(async move |this, cx| {
            let Some(path) = receiver.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                let result = fs::copy(&slot.state, &path)
                    .map(|_| format!("Exported to {}", path.display()))
                    .map_err(|error| format!("could not write {}: {error}", path.display()));
                view.report(result);
                cx.notify();
            });
        })
        .detach();
    }

    fn projects_card(&self, cx: &mut Context<ProjectsView>) -> Div {
        let active = self.project.clone();
        let mut chips = row().flex_wrap();
        for project in self.projects.clone() {
            let selected = active.as_ref().is_some_and(|open| open.id == project.id);
            let id = format!("project-{}", project.id);
            chips = chips.child(toggle_button(id, project.name.clone(), selected).on_click(
                cx.listener(move |this, _, _, cx| {
                    if !selected {
                        let result = this.switch(&project);
                        this.report(result);
                    }
                    cx.notify();
                }),
            ));
        }
        let editing_project = self
            .editing
            .as_ref()
            .filter(|(target, _)| matches!(target, Editing::Project | Editing::NewProject));
        let actions = match editing_project {
            Some((target, text)) => row()
                .child(div().text_color(rgb(COLOR_MUTED)).child(
                    if *target == Editing::NewProject {
                        "New project:"
                    } else {
                        "Rename to:"
                    },
                ))
                .child(field(text))
                .child(
                    div()
                        .text_color(rgb(COLOR_FAINT))
                        .child("enter to keep, esc to cancel"),
                ),
            None if self.confirming == Some(Confirm::Project) => row()
                .child(div().text_color(rgb(COLOR_BAD)).child(format!(
                    "Delete {} and all its saves?",
                    active.as_ref().map_or("", |project| project.name.as_str())
                )))
                .child(button("project-delete-no", "Keep it").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.confirming = None;
                        cx.notify();
                    },
                )))
                .child(button("project-delete-yes", "Delete").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.confirming = None;
                        let result = this.delete_project();
                        this.report(result);
                        cx.notify();
                    },
                ))),
            None => row()
                .child(button("project-new", "+ New project").on_click(cx.listener(
                    |this, _, window, cx| {
                        this.start_editing(Editing::NewProject, String::new(), window, cx);
                        cx.notify();
                    },
                )))
                .child(
                    small_button("project-rename", "Rename").on_click(cx.listener(
                        |this, _, window, cx| {
                            let name = this
                                .project
                                .as_ref()
                                .map(|p| p.name.clone())
                                .unwrap_or_default();
                            this.start_editing(Editing::Project, name, window, cx);
                            cx.notify();
                        },
                    )),
                )
                .when(self.projects.len() > 1, |line| {
                    line.child(
                        small_button("project-delete", "Delete").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.confirming = Some(Confirm::Project);
                                cx.notify();
                            },
                        )),
                    )
                }),
        };
        card("Project")
            .child(chips)
            .child(actions)
            .child(div().text_color(rgb(COLOR_MUTED)).child(
                "Each project is its own calculator: switching saves this one and opens the other as you left it.",
            ))
    }

    fn slot_card(&self, slot: &Slot, cx: &mut Context<ProjectsView>) -> Div {
        let key = slot.id.clone();
        let thumbnail = if slot.thumbnail.is_file() {
            img(slot.thumbnail.clone())
                .w(px(THUMBNAIL_WIDTH))
                .h(px(THUMBNAIL_HEIGHT))
                .into_any_element()
        } else {
            div()
                .w(px(THUMBNAIL_WIDTH))
                .h(px(THUMBNAIL_HEIGHT))
                .bg(rgb(COLOR_EDGE))
                .into_any_element()
        };
        let renaming = self
            .editing
            .as_ref()
            .filter(|(target, _)| *target == Editing::Slot(slot.id.clone()));
        let title = match renaming {
            Some((_, text)) => field(text),
            None => div()
                .text_color(rgb(COLOR_TEXT))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(display_name(&slot.name)),
        };
        let load = slot.clone();
        let over = slot.clone();
        let rename = slot.clone();
        let exported = slot.clone();
        let removed = slot.clone();
        let confirming = self.confirming == Some(Confirm::Slot(slot.id.clone()));
        div()
            .w(px(THUMBNAIL_WIDTH + 2.0 * SLOT_GAP))
            .p(px(SLOT_GAP))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .rounded(px(2.0))
            .bg(rgb(COLOR_SURFACE))
            .border_1()
            .border_color(rgb(COLOR_EDGE))
            .child(thumbnail)
            .child(title)
            .child(div().text_color(rgb(COLOR_FAINT)).child(ago(slot.saved)))
            .child(
                row()
                    .child(
                        primary_button(format!("load-{key}"), "Load").on_click(cx.listener(
                            move |this, _, _, cx| {
                                let result = this.load(&load);
                                this.report(result);
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button(format!("over-{key}"), "Save here").on_click(cx.listener(
                            move |this, _, _, cx| {
                                let result = this.overwrite(&over);
                                this.report(result);
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(if confirming {
                row()
                    .child(div().text_color(rgb(COLOR_BAD)).child("Delete?"))
                    .child(
                        small_button(format!("keep-{key}"), "No").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.confirming = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        small_button(format!("gone-{key}"), "Yes").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.confirming = None;
                                let result = this.context().and_then(|(store, project)| {
                                    store.delete_slot(project, &removed)?;
                                    Ok(format!("Deleted {}", display_name(&removed.name)))
                                });
                                this.report(result);
                                cx.notify();
                            },
                        )),
                    )
            } else {
                row()
                    .child(
                        small_button(format!("rename-{key}"), "Rename").on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.start_editing(
                                    Editing::Slot(rename.id.clone()),
                                    rename.name.clone(),
                                    window,
                                    cx,
                                );
                                cx.notify();
                            },
                        )),
                    )
                    .child(small_button(format!("export-{key}"), "Export").on_click(
                        cx.listener(move |this, _, _, cx| this.export(exported.clone(), cx)),
                    ))
                    .child(
                        small_button(format!("delete-{key}"), "Delete").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.confirming = Some(Confirm::Slot(key.clone()));
                                cx.notify();
                            },
                        )),
                    )
            })
    }
}

impl Focusable for ProjectsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ProjectsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<ProjectsView>) -> impl IntoElement {
        let slots: Vec<Div> = self
            .slots
            .clone()
            .iter()
            .map(|slot| self.slot_card(slot, cx))
            .collect();
        let empty = slots.is_empty();
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.key_down(event) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.projects_card(cx))
            .child(
                row()
                    .justify_between()
                    .child(heading(format!("SAVES  {}", self.slots.len())))
                    .child(
                        row()
                            .child(button("import-states", "Import\u{2026}").on_click(
                                cx.listener(|this, _, _, cx| this.import(cx)),
                            ))
                            .child(primary_button("save-new", "Save new (Alt+S)").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.quick_save();
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .when_some(self.message.clone(), |view, (text, good)| {
                view.child(
                    div()
                        .text_color(rgb(if good { COLOR_GOOD } else { COLOR_BAD }))
                        .child(SharedString::from(text)),
                )
            })
            .when(empty, |view| {
                view.child(div().text_color(rgb(COLOR_MUTED)).child(
                    "No saves yet. Alt+S saves the calculator as it is right now, Alt+L loads the newest save.",
                ))
            })
            .child(div().flex().flex_wrap().gap(px(SLOT_GAP)).children(slots))
    }
}
