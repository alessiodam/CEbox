use std::path::{Path, PathBuf};

use gpui::{Context, Div, PathPromptOptions, SharedString, div, prelude::*, px, rgb, rgba};

use crate::{
    files,
    layout::{Layout, PANELS},
    recent, session,
    shell::Shell,
    theme::{
        COLOR_ACCENT, COLOR_EDGE, COLOR_EDGE_STRONG, COLOR_FAINT, COLOR_HIGHLIGHT, COLOR_MUTED,
        COLOR_SURFACE, COLOR_TEXT, button, primary_button,
    },
};

const MENU_WIDTH: f32 = 360.0;
const VIEW_MENU_WIDTH: f32 = 220.0;
const CHECK_WIDTH: f32 = 16.0;
const DIALOG_WIDTH: f32 = 380.0;
const DIALOG_SHADE: u32 = 0x0000_0099;

fn file_label(path: &Path) -> (String, String) {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let folder = path
        .parent()
        .map(|folder| folder.display().to_string())
        .unwrap_or_default();
    (name, folder)
}

fn separator() -> Div {
    div().h(px(1.0)).my(px(3.0)).bg(rgb(COLOR_EDGE))
}

fn section(title: &'static str) -> Div {
    div()
        .px(px(8.0))
        .py(px(2.0))
        .text_size(px(11.0))
        .text_color(rgb(COLOR_MUTED))
        .child(title)
}

fn item(id: impl Into<SharedString>) -> gpui::Stateful<Div> {
    div()
        .id(id.into())
        .px(px(8.0))
        .py(px(3.0))
        .cursor_pointer()
        .hover(|style| style.bg(rgb(COLOR_HIGHLIGHT)))
}

impl Shell {
    pub fn choose_open(&mut self, cx: &mut Context<Shell>) {
        self.menu = None;
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Open a ROM, a state or calculator files".into()),
        });
        cx.spawn(async move |this, cx| {
            let Some(paths) = receiver.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.open_paths(&paths, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_fresh(&mut self) {
        self.confirming_fresh = false;
        let result = session::start_fresh(&self.emulator);
        if result.is_ok() {
            self.title = crate::startup_rom()
                .and_then(|rom| {
                    rom.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_default();
        }
        self.report(result);
    }

    pub fn fresh_dialog(&self, cx: &mut Context<Shell>) -> Div {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(DIALOG_SHADE))
            .child(
                div()
                    .w(px(DIALOG_WIDTH))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .p(px(14.0))
                    .bg(rgb(COLOR_SURFACE))
                    .border_1()
                    .border_color(rgb(COLOR_EDGE_STRONG))
                    .child(div().text_color(rgb(COLOR_TEXT)).child("Start fresh from the ROM?"))
                    .child(div().text_color(rgb(COLOR_MUTED)).child(
                        "Everything on the emulated calculator is erased and the saved session is deleted. Save a state first to keep it.",
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(6.0))
                            .child(button("fresh-cancel", "Cancel").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.confirming_fresh = false;
                                    cx.notify();
                                },
                            )))
                            .child(primary_button("fresh-confirm", "Start fresh").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.start_fresh();
                                    cx.notify();
                                }),
                            )),
                    ),
            )
    }

    pub fn choose_save(&mut self, cx: &mut Context<Shell>) {
        let folder = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let receiver = cx.prompt_for_new_path(&folder, Some("calculator.cebox"));
        cx.spawn(async move |this, cx| {
            let Some(path) = receiver.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                let result = files::save_state(&view.emulator, &path);
                if result.is_ok() {
                    recent::add(&path);
                }
                view.report(result);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_menu(&self, entries: &[PathBuf], cx: &mut Context<Shell>) -> Div {
        let mut menu = div()
            .w(px(MENU_WIDTH))
            .flex()
            .flex_col()
            .py(px(3.0))
            .bg(rgb(COLOR_SURFACE))
            .border_1()
            .border_color(rgb(COLOR_EDGE_STRONG))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }))
            .child(
                item("menu-open")
                    .on_click(cx.listener(|this, _, _, cx| this.choose_open(cx)))
                    .child("Open file\u{2026}"),
            )
            .child(
                item("menu-fresh")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu = None;
                        this.confirming_fresh = true;
                        cx.notify();
                    }))
                    .child("Start fresh from ROM\u{2026}"),
            )
            .child(separator())
            .child(section("Recent"));
        if entries.is_empty() {
            menu = menu.child(
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .text_color(rgb(COLOR_FAINT))
                    .child("No recent ROMs or states"),
            );
        }
        for (index, path) in entries.iter().enumerate() {
            let (name, folder) = file_label(path);
            let path = path.clone();
            menu = menu.child(
                item(format!("recent-{index}"))
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .whitespace_nowrap()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.menu = None;
                        this.open_paths(std::slice::from_ref(&path), cx);
                        cx.notify();
                    }))
                    .child(div().flex_none().text_color(rgb(COLOR_TEXT)).child(name))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .text_color(rgb(COLOR_FAINT))
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(folder),
                    ),
            );
        }
        menu
    }

    pub fn view_menu(&self, cx: &mut Context<Shell>) -> Div {
        let mut menu = div()
            .w(px(VIEW_MENU_WIDTH))
            .flex()
            .flex_col()
            .py(px(3.0))
            .bg(rgb(COLOR_SURFACE))
            .border_1()
            .border_color(rgb(COLOR_EDGE_STRONG))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }));
        let mut debugger_heading = false;
        menu = menu.child(section("Emulator"));
        for panel in PANELS {
            if panel.is_debugger() && !debugger_heading {
                debugger_heading = true;
                menu = menu.child(separator()).child(section("Debugger"));
            }
            let open = self.layout.is_open(panel);
            menu = menu.child(
                item(format!("view-{}", panel.name()))
                    .flex()
                    .flex_row()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.layout.is_open(panel) {
                            this.layout.close(panel);
                            this.save_layout();
                        } else {
                            this.show_panel(panel, cx);
                            this.focus_panel(panel, window, cx);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(CHECK_WIDTH))
                            .text_color(rgb(COLOR_ACCENT))
                            .child(if open { "\u{2713}" } else { "" }),
                    )
                    .child(panel.title()),
            );
        }
        menu.child(separator())
            .child(section("Layout"))
            .child(layout_item(
                "view-play",
                "Play: calculator and files",
                Layout::play,
                cx,
            ))
            .child(layout_item(
                "view-debug",
                "Debug: every debugger panel",
                Layout::debug,
                cx,
            ))
    }
}

fn layout_item(
    id: &'static str,
    label: &'static str,
    build: fn() -> Layout,
    cx: &mut Context<Shell>,
) -> gpui::Stateful<Div> {
    item(id)
        .pl(px(8.0 + CHECK_WIDTH))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.set_layout(build());
            cx.notify();
        }))
        .child(label)
}
