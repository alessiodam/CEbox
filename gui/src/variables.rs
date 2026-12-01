use std::{env, fs, path::PathBuf};

use cebox_core::{
    basic::{detokenize, is_compiled, reformat},
    os::{VatEntry, format_float},
    tifile::{self, Variable, display_name, file_extension, type_name},
};
use gpui::{
    App, Context, Div, FocusHandle, Focusable, KeyDownEvent, Render, SharedString, Window, div,
    prelude::*, px, rgb,
};

use crate::{
    emulator::Emulator,
    theme::{
        COLOR_ACCENT, COLOR_GOOD, COLOR_HIGHLIGHT, COLOR_MUTED, COLOR_TEXT, COLOR_WARN, button,
        card, monospace as style_monospace, row,
    },
};

const LIST_SHARE: f32 = 0.42;
const NAME_LENGTH: usize = 8;
const FLOAT_BYTES: usize = 9;
const MAX_PREVIEW_BYTES: usize = 4096;
const PROGRAM_TYPES: [u8; 2] = [0x05, 0x06];
const COMPILED_NOTE: &str = "Compiled eZ80 program (C, ICE or assembly). It has no TI-BASIC source to show. Run starts it, the Debug layout steps through it.";

fn compiled(variable: &Variable) -> bool {
    PROGRAM_TYPES.contains(&variable.type_id) && is_compiled(variable.data.get(2..).unwrap_or(&[]))
}

fn kind_label(variable: &Variable) -> &'static str {
    if compiled(variable) {
        "compiled program"
    } else {
        type_name(variable.type_id)
    }
}
const STRING_TYPE: u8 = 0x04;
const EQUATION_TYPE: u8 = 0x03;
const REAL_LIST_TYPE: u8 = 0x01;
const MATRIX_TYPE: u8 = 0x02;
const FIRST_LETTER: u8 = b'A';
const THETA: u8 = 0x5B;
const REAL_TYPES: [u8; 2] = [0x00, 0x0C];
const KEYWORDS: [&str; 24] = [
    "If ", "Then", "Else", "End", "For(", "While ", "Repeat ", "Goto ", "Lbl ", "Return", "Stop",
    "Disp ", "Input ", "Prompt ", "Output(", "ClrHome", "getKey", "Pause ", "Menu(", "prgm",
    "DelVar ", "IS>(", "DS<(", "Wait ",
];

struct Item {
    variable: Variable,
    summary: String,
}

pub struct VariablesView {
    emulator: Emulator,
    pub focus: FocusHandle,
    selected: Option<usize>,
    items: Vec<Item>,
    show_system: bool,
    reformat: bool,
    message: Option<String>,
}

fn is_system(entry: &VatEntry) -> bool {
    let first = entry.name.first().copied().unwrap_or(0);
    let user_letter = first.is_ascii_uppercase() || first == THETA;
    first < FIRST_LETTER || (REAL_TYPES.contains(&entry.type_id) && !user_letter)
}

fn variable_of(entry: &VatEntry, data: Vec<u8>) -> Variable {
    let mut name = [0u8; NAME_LENGTH];
    for (slot, byte) in name.iter_mut().zip(&entry.name) {
        *slot = *byte;
    }
    Variable {
        type_id: entry.type_id,
        name,
        version: entry.version,
        archived: entry.archived,
        data,
    }
}

fn preview(variable: &Variable) -> String {
    let data = &variable.data;
    let body = data.get(2..).unwrap_or(&[]);
    if compiled(variable) {
        return COMPILED_NOTE.to_string();
    }
    match variable.type_id {
        type_id
            if PROGRAM_TYPES.contains(&type_id)
                || type_id == STRING_TYPE
                || type_id == EQUATION_TYPE =>
        {
            detokenize(body)
        }
        REAL_LIST_TYPE => body
            .chunks(FLOAT_BYTES)
            .map(|chunk| format_float(chunk).unwrap_or_else(|| "?".to_string()))
            .collect::<Vec<_>>()
            .join(", "),
        MATRIX_TYPE => {
            let columns = usize::from(data.first().copied().unwrap_or(1)).max(1);
            body.chunks(FLOAT_BYTES * columns)
                .map(|row| {
                    let values: Vec<String> = row
                        .chunks(FLOAT_BYTES)
                        .map(|chunk| format_float(chunk).unwrap_or_default())
                        .collect();
                    format!("[{}]", values.join(", "))
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => match format_float(data) {
            Some(value) if data.len() == FLOAT_BYTES => value,
            _ => data
                .iter()
                .take(MAX_PREVIEW_BYTES)
                .collect::<Vec<_>>()
                .chunks(16)
                .map(|line| {
                    line.iter()
                        .map(|byte| format!("{byte:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>()
                .join("\n"),
        },
    }
}

fn highlighted_line(line: &str) -> Div {
    let keyword = KEYWORDS
        .iter()
        .any(|keyword| line.trim_start().starts_with(keyword));
    let color = if line.trim_start().starts_with('"') {
        COLOR_GOOD
    } else if keyword {
        COLOR_ACCENT
    } else {
        COLOR_TEXT
    };
    div().text_color(rgb(color)).child(if line.is_empty() {
        " ".to_string()
    } else {
        line.to_string()
    })
}

impl VariablesView {
    pub fn new(emulator: Emulator, cx: &mut Context<VariablesView>) -> VariablesView {
        let mut view = VariablesView {
            emulator,
            focus: cx.focus_handle(),
            selected: None,
            items: Vec::new(),
            show_system: false,
            reformat: false,
            message: None,
        };
        view.refresh();
        view
    }

    pub fn refresh(&mut self) {
        let show_system = self.show_system;
        let items = self.emulator.with(|machine| {
            let calc = &machine.calc;
            calc.vat()
                .iter()
                .filter(|entry| show_system || !is_system(entry))
                .map(|entry| {
                    let variable = variable_of(entry, calc.variable_bytes(entry));
                    let summary = calc.variable_summary(entry);
                    Item { variable, summary }
                })
                .filter(|item| {
                    let empty = matches!(item.variable.type_id, REAL_LIST_TYPE | EQUATION_TYPE)
                        && item
                            .variable
                            .data
                            .get(..2)
                            .is_none_or(|size| size == [0, 0]);
                    show_system || !empty
                })
                .collect::<Vec<_>>()
        });
        self.items = items.unwrap_or_default();
        self.items.sort_by_key(|item| display_name(&item.variable));
        if self.selected.is_some_and(|index| index >= self.items.len()) {
            self.selected = None;
        }
    }

    fn key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<VariablesView>,
    ) {
        let last = self.items.len().saturating_sub(1);
        match event.keystroke.key.as_str() {
            "down" => self.selected = Some(self.selected.map_or(0, |index| (index + 1).min(last))),
            "up" => self.selected = Some(self.selected.map_or(0, |index| index.saturating_sub(1))),
            "enter" => self.run_selected(),
            "f5" => self.refresh(),
            _ => return,
        }
        cx.notify();
    }

    fn run_selected(&mut self) {
        let Some(item) = self.selected.and_then(|index| self.items.get(index)) else {
            return;
        };
        let name = display_name(&item.variable);
        let result = self
            .emulator
            .with(|machine| machine.calc.launch_program(&name));
        self.message = Some(match result {
            Some(Ok(())) => format!("Started {name}"),
            Some(Err(error)) => error.to_string(),
            None => "the emulator stopped".to_string(),
        });
    }

    fn export_selected(&mut self, cx: &mut Context<VariablesView>) {
        let Some(item) = self.selected.and_then(|index| self.items.get(index)) else {
            return;
        };
        let variable = item.variable.clone();
        let suggested = format!(
            "{}.{}",
            display_name(&variable),
            file_extension(variable.type_id)
        );
        let folder = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(env::temp_dir);
        let receiver = cx.prompt_for_new_path(&folder, Some(&suggested));
        cx.spawn(async move |this, cx| {
            let Some(path) = receiver.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let result = fs::write(
                &path,
                tifile::write(std::slice::from_ref(&variable), "Exported with CEbox"),
            );
            let _ = this.update(cx, |view, cx| {
                view.message = Some(match result {
                    Ok(()) => format!("Saved {}", path.display()),
                    Err(error) => format!("could not write {}: {error}", path.display()),
                });
                cx.notify();
            });
        })
        .detach();
    }
}

impl Focusable for VariablesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for VariablesView {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<VariablesView>,
    ) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap(px(1.0));
        for (index, item) in self.items.iter().enumerate() {
            let selected = self.selected == Some(index);
            list = list.child(
                row()
                    .id(SharedString::from(format!("variable-{index}")))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(2.0))
                    .cursor_pointer()
                    .when(selected, |line| line.bg(rgb(COLOR_HIGHLIGHT)))
                    .hover(|style| style.bg(rgb(0x1E2430)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = Some(index);
                        cx.notify();
                    }))
                    .child(div().w(px(90.0)).child(display_name(&item.variable)))
                    .child(
                        div()
                            .w(px(110.0))
                            .text_color(rgb(COLOR_MUTED))
                            .child(kind_label(&item.variable)),
                    )
                    .child(
                        div()
                            .text_color(rgb(if item.variable.archived {
                                COLOR_WARN
                            } else {
                                COLOR_MUTED
                            }))
                            .child(item.summary.clone()),
                    ),
            );
        }
        let mut detail = card("Preview").flex_1();
        if let Some(item) = self.selected.and_then(|index| self.items.get(index)) {
            let program = PROGRAM_TYPES.contains(&item.variable.type_id);
            let basic = program && !compiled(&item.variable);
            let mut text = div().flex().flex_col().font_family(style_monospace(cx));
            let source = preview(&item.variable);
            let lines: Vec<String> = if basic && self.reformat {
                reformat(&source)
                    .into_iter()
                    .map(|(_, line)| line)
                    .collect()
            } else {
                source.lines().map(str::to_string).collect()
            };
            for line in &lines {
                text = text.child(highlighted_line(line));
            }
            detail = detail
                .child(
                    row()
                        .child(
                            div()
                                .text_size(px(14.0))
                                .child(display_name(&item.variable)),
                        )
                        .child(div().text_color(rgb(COLOR_MUTED)).child(format!(
                            "{}, {} bytes{}",
                            kind_label(&item.variable),
                            item.variable.data.len(),
                            if item.variable.archived {
                                ", archived"
                            } else {
                                ""
                            }
                        )))
                        .child(div().flex_1())
                        .when(basic, |actions| {
                            actions.child(
                                button(
                                    "reformat",
                                    if self.reformat {
                                        "As stored"
                                    } else {
                                        "Reformat"
                                    },
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.reformat = !this.reformat;
                                        cx.notify();
                                    },
                                )),
                            )
                        })
                        .when(program, |actions| {
                            actions.child(button("run", "Run").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.run_selected();
                                    cx.notify();
                                },
                            )))
                        })
                        .child(
                            button("export", "Save as file")
                                .on_click(cx.listener(|this, _, _, cx| this.export_selected(cx))),
                        ),
                )
                .child(div().id("preview").flex_1().overflow_y_scroll().child(text));
        } else {
            detail = detail.child(
                div()
                    .text_color(rgb(COLOR_MUTED))
                    .child("Select a variable to preview it."),
            );
        }
        let toolbar = row()
            .gap(px(6.0))
            .child(
                button("refresh", "Refresh").on_click(cx.listener(|this, _, _, cx| {
                    this.refresh();
                    cx.notify();
                })),
            )
            .child(
                button(
                    "system",
                    if self.show_system {
                        "Hide system"
                    } else {
                        "Show system"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_system = !this.show_system;
                    this.refresh();
                    cx.notify();
                })),
            )
            .child(
                div().text_color(rgb(COLOR_MUTED)).child(
                    self.message
                        .clone()
                        .unwrap_or_else(|| format!("{} variables", self.items.len())),
                ),
            );
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(VariablesView::key_down))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(toolbar)
            .child(
                card("On the calculator")
                    .h(gpui::relative(LIST_SHARE))
                    .min_h(px(0.0))
                    .child(
                        div()
                            .id("variable-list")
                            .flex_1()
                            .overflow_y_scroll()
                            .child(list),
                    ),
            )
            .child(detail.min_h(px(0.0)))
    }
}
