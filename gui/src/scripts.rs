use std::{
    fs,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
    time::Duration,
};

use cebox::script::{ScriptRun, run_on};
use gpui::{
    App, Context, Div, FocusHandle, Focusable, PathPromptOptions, Render, SharedString, Window,
    div, prelude::*, px, rgb,
};

use crate::{
    emulator::Emulator,
    settings::{config_path, write_config},
    theme::{
        COLOR_BAD, COLOR_EDGE, COLOR_FAINT, COLOR_GOOD, COLOR_HIGHLIGHT, COLOR_MUTED, COLOR_TEXT,
        button, card, ghost_button, heading, monospace, primary_button, row,
    },
};

const LIST_FILE: &str = "scripts";
const TIMEOUT: Duration = Duration::from_secs(60);
const EXAMPLE: &str = "-- calc is the running calculator. The emulator pauses while a script runs.\ncalc:type(\"2+2\\n\")\ncalc:run{until_stable = true}\nfor _, line in ipairs(calc:screen_text()) do print(line) end\n";

struct Finished {
    name: String,
    output: String,
    error: Option<String>,
}

pub struct ScriptsView {
    emulator: Emulator,
    pub focus: FocusHandle,
    scripts: Vec<PathBuf>,
    running: Option<(String, bool, JoinHandle<ScriptRun>)>,
    last: Option<Finished>,
}

impl ScriptsView {
    pub fn new(emulator: Emulator, cx: &mut Context<ScriptsView>) -> ScriptsView {
        let scripts = config_path(LIST_FILE)
            .and_then(|path| fs::read_to_string(path).ok())
            .unwrap_or_default()
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(PathBuf::from)
            .collect();
        ScriptsView {
            emulator,
            focus: cx.focus_handle(),
            scripts,
            running: None,
            last: None,
        }
    }

    fn save(&self) {
        let text: String = self
            .scripts
            .iter()
            .map(|path| format!("{}\n", path.display()))
            .collect();
        let _ = write_config(LIST_FILE, &text);
    }

    fn add(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            let path = fs::canonicalize(&path).unwrap_or(path);
            if !self.scripts.contains(&path) {
                self.scripts.push(path);
            }
        }
        self.save();
    }

    fn create_example(&mut self) {
        let Some(path) = config_path("example.lua") else {
            return;
        };
        if !path.exists() && write_config("example.lua", EXAMPLE).is_err() {
            return;
        }
        self.add(vec![path]);
    }

    fn choose(&mut self, cx: &mut Context<ScriptsView>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add Lua scripts".into()),
        });
        cx.spawn(async move |this, cx| {
            let Some(paths) = receiver.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.add(paths);
                cx.notify();
            });
        })
        .detach();
    }

    fn start(&mut self, path: PathBuf) {
        if self.running.is_some() {
            return;
        }
        let Some((calc, was_running)) = self.emulator.with(|machine| {
            let was_running = machine.running;
            machine.pause(None);
            (machine.calc.clone(), was_running)
        }) else {
            return;
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let worker = thread::spawn(move || run_on(calc, &path, TIMEOUT));
        self.running = Some((name, was_running, worker));
    }

    fn poll(&mut self) {
        if !self
            .running
            .as_ref()
            .is_some_and(|(_, _, worker)| worker.is_finished())
        {
            return;
        }
        let Some((name, was_running, worker)) = self.running.take() else {
            return;
        };
        let finished = match worker.join() {
            Ok(run) => {
                let error = run.result.err();
                let output = run.output;
                let calc = run.calc;
                self.emulator.with(|machine| {
                    machine.calc = calc;
                    machine.refresh_screen();
                    if was_running {
                        machine.resume();
                    }
                });
                Finished {
                    name,
                    output,
                    error,
                }
            }
            Err(_) => Finished {
                name,
                output: String::new(),
                error: Some("the script crashed the runner".to_string()),
            },
        };
        self.last = Some(finished);
    }

    fn script_row(&self, index: usize, path: &Path, cx: &mut Context<ScriptsView>) -> Div {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let folder = path
            .parent()
            .map(|folder| folder.display().to_string())
            .unwrap_or_default();
        let run_path = path.to_path_buf();
        row()
            .px(px(8.0))
            .py(px(6.0))
            .rounded(px(2.0))
            .hover(|style| style.bg(rgb(COLOR_HIGHLIGHT)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(div().text_color(rgb(COLOR_TEXT)).child(name))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(COLOR_FAINT))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(folder),
                    ),
            )
            .child(
                primary_button(
                    SharedString::from(format!("run-script-{index}")),
                    "\u{25b6} Run",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start(run_path.clone());
                    cx.notify();
                })),
            )
            .child(
                ghost_button(
                    SharedString::from(format!("remove-script-{index}")),
                    "\u{2715}",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if index < this.scripts.len() {
                        this.scripts.remove(index);
                    }
                    this.save();
                    cx.notify();
                })),
            )
    }
}

impl Focusable for ScriptsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ScriptsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ScriptsView>) -> impl IntoElement {
        self.poll();
        if self.running.is_some() {
            window.request_animation_frame();
        }
        let mut list = div().flex().flex_col().gap(px(2.0));
        if self.scripts.is_empty() {
            list = list.child(div().text_color(rgb(COLOR_MUTED)).child(
                "No scripts yet. Add a Lua file or start from the example. A script gets the running calculator as calc, with the same API as cebox test.",
            ));
        }
        let rows: Vec<Div> = self
            .scripts
            .iter()
            .enumerate()
            .map(|(index, path)| self.script_row(index, path, cx))
            .collect();
        list = list.children(rows);
        let status = match (&self.running, &self.last) {
            (Some((name, _, _)), _) => div()
                .text_color(rgb(COLOR_MUTED))
                .child(format!("Running {name}, the emulator is paused")),
            (None, Some(finished)) => match &finished.error {
                Some(error) => div()
                    .text_color(rgb(COLOR_BAD))
                    .child(format!("{} failed: {error}", finished.name)),
                None => div()
                    .text_color(rgb(COLOR_GOOD))
                    .child(format!("{} finished", finished.name)),
            },
            (None, None) => div(),
        };
        let output = self
            .last
            .as_ref()
            .map(|finished| finished.output.clone())
            .unwrap_or_default();
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                row()
                    .gap(px(6.0))
                    .child(
                        button("script-add", "+ Add script")
                            .on_click(cx.listener(|this, _, _, cx| this.choose(cx))),
                    )
                    .child(button("script-example", "Example").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.create_example();
                            cx.notify();
                        },
                    ))),
            )
            .child(list)
            .child(status)
            .child(
                card("")
                    .flex_1()
                    .min_h(px(0.0))
                    .child(heading("OUTPUT"))
                    .child(
                        div()
                            .id("script-output")
                            .flex_1()
                            .overflow_y_scroll()
                            .font_family(monospace(cx))
                            .border_t_1()
                            .border_color(rgb(COLOR_EDGE))
                            .pt(px(6.0))
                            .child(if output.is_empty() {
                                "print() output shows here".to_string()
                            } else {
                                output
                            }),
                    ),
            )
    }
}
