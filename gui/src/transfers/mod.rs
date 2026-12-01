mod entry;
mod rows;

use std::{fs, path::PathBuf};

use gpui::{
    App, Context, Div, ExternalPaths, FocusHandle, Focusable, PathPromptOptions, Render, Window,
    div, prelude::*, px, rgb,
};

use crate::{
    emulator::Emulator,
    files,
    settings::{Settings, config_path, write_config},
    theme::{
        COLOR_BAD, COLOR_MUTED, COLOR_WARN, button, ghost_button, heading, primary_button, row,
    },
    transfers::entry::Entry,
};

pub use entry::is_calculator_file;

const LIST_FILE: &str = "transfer-list";
const SELECTED: &str = "1";
const UNSELECTED: &str = "0";

pub struct TransfersView {
    emulator: Emulator,
    pub focus: FocusHandle,
    entries: Vec<Entry>,
    message: Option<(String, bool)>,
}

impl TransfersView {
    pub fn new(emulator: Emulator, cx: &mut Context<TransfersView>) -> TransfersView {
        let text = config_path(LIST_FILE)
            .and_then(|path| fs::read_to_string(path).ok())
            .unwrap_or_default();
        cx.observe_global::<Settings>(|_, cx| cx.notify()).detach();
        let entries = text
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(flag, path)| Entry::new(PathBuf::from(path), flag == SELECTED))
            .collect();
        TransfersView {
            emulator,
            focus: cx.focus_handle(),
            entries,
            message: None,
        }
    }

    fn save(&self) {
        let text: String = self
            .entries
            .iter()
            .map(|entry| {
                format!(
                    "{}\t{}\n",
                    if entry.selected { SELECTED } else { UNSELECTED },
                    entry.path.display()
                )
            })
            .collect();
        let _ = write_config(LIST_FILE, &text);
    }

    pub fn add(&mut self, paths: &[PathBuf]) {
        for path in paths {
            let path = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
            match self.entries.iter_mut().find(|entry| entry.path == path) {
                Some(entry) => *entry = Entry::new(path, true),
                None => self.entries.push(Entry::new(path, true)),
            }
        }
        self.save();
    }

    pub fn add_and_send(&mut self, paths: &[PathBuf]) {
        self.add(paths);
        self.send_paths(paths.to_vec());
    }

    fn send_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            self.message = Some(("Select files to send".to_string(), false));
            return;
        }
        let result = files::send_files(&self.emulator, &paths);
        self.message = Some(match result {
            Ok(message) => (message, true),
            Err(message) => (message, false),
        });
    }

    fn send_selected(&mut self) {
        let paths = self
            .entries
            .iter()
            .filter(|entry| entry.selected)
            .map(|entry| entry.path.clone())
            .collect();
        self.send_paths(paths);
    }

    fn set_all(&mut self, selected: bool) {
        for entry in &mut self.entries {
            entry.selected = selected;
        }
        self.save();
    }

    fn choose(&mut self, cx: &mut Context<TransfersView>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add calculator files".into()),
        });
        cx.spawn(async move |this, cx| {
            let Some(paths) = receiver.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.add(&paths);
                cx.notify();
            });
        })
        .detach();
    }
}

impl Focusable for TransfersView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TransfersView {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<TransfersView>,
    ) -> impl IntoElement {
        let selected = self.entries.iter().filter(|entry| entry.selected).count();
        let all_selected = selected == self.entries.len() && selected > 0;
        let toolbar = row()
            .justify_between()
            .child(
                row()
                    .gap(px(6.0))
                    .child(
                        button("transfer-add", "+ Add files")
                            .on_click(cx.listener(|this, _, _, cx| this.choose(cx))),
                    )
                    .child(
                        ghost_button(
                            "transfer-select-all",
                            if all_selected {
                                "Select none"
                            } else {
                                "Select all"
                            },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_all(!all_selected);
                            cx.notify();
                        })),
                    ),
            )
            .child(
                primary_button("transfer-send", format!("Send {selected}")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.send_selected();
                        cx.notify();
                    },
                )),
            );
        let mut list = div().flex().flex_col().gap(px(2.0));
        if self.entries.is_empty() {
            list = list.child(
                div()
                    .px(px(6.0))
                    .py(px(10.0))
                    .text_color(rgb(COLOR_MUTED))
                    .child("No files. Drop .8x* files on the window or use Add files."),
            );
        }
        let rows: Vec<Div> = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| self.entry_row(index, entry, cx))
            .collect();
        list = list.children(rows);
        let footer = self.link_footer(cx);
        let plugged = self.emulator.with(|machine| machine.plugged_in()).flatten();
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                let calculator_files: Vec<PathBuf> = paths
                    .paths()
                    .iter()
                    .filter(|path| is_calculator_file(path))
                    .cloned()
                    .collect();
                if !calculator_files.is_empty() {
                    this.add_and_send(&calculator_files);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                row()
                    .justify_between()
                    .child(heading(format!("TRANSFER LIST  {}", self.entries.len())))
                    .when_some(self.message.clone(), |line, (message, good)| {
                        line.child(
                            div()
                                .text_size(px(11.0))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_color(rgb(if good { COLOR_MUTED } else { COLOR_BAD }))
                                .child(message),
                        )
                    }),
            )
            .when_some(plugged, |view, device| {
                view.child(
                    div()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(2.0))
                        .border_1()
                        .border_color(rgb(COLOR_WARN))
                        .text_color(rgb(COLOR_WARN))
                        .child(files::unplug_first(device)),
                )
            })
            .child(toolbar)
            .child(
                div()
                    .id("transfer-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(list),
            )
            .children(footer)
    }
}
