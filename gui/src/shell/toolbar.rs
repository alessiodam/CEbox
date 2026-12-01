use gpui::{Context, Div, FontWeight, Stateful, deferred, div, prelude::*, px, rgb};

use crate::{
    capture::VIDEO_FORMATS,
    debugger::Step,
    layout::Layout,
    recent,
    settings::Settings,
    shell::{Menu, Shell},
    theme::{
        COLOR_BAD, COLOR_EDGE, COLOR_FAINT, COLOR_MUTED, COLOR_SURFACE, COLOR_TEXT, button,
        divider, ghost_button, segment, segment_button, toggle_button,
    },
};

const TOOLBAR_HEIGHT: f32 = 36.0;
const MENU_OFFSET: f32 = 28.0;
const FRAMES_PER_SECOND: f64 = 60.0;
const SPEED_WIDTH: f32 = 44.0;

fn group() -> Div {
    div().flex().flex_row().items_center().gap(px(3.0))
}

impl Shell {
    fn step_button(
        &self,
        id: &'static str,
        label: &'static str,
        step: Step,
        cx: &mut Context<Shell>,
    ) -> Stateful<Div> {
        button(id, label).on_click(cx.listener(move |this, _, _, cx| {
            this.debugger.update(cx, |debugger, _| debugger.step(step));
            cx.notify();
        }))
    }

    fn menu_anchor(&self, button: Stateful<Div>, view: bool, cx: &mut Context<Shell>) -> Div {
        let open = matches!(
            (&self.menu, view),
            (Some(Menu::View), true) | (Some(Menu::Open(_)), false)
        );
        let dropdown = match &self.menu {
            Some(Menu::Open(entries)) if !view => Some(self.open_menu(entries, cx)),
            Some(Menu::View) if view => Some(self.view_menu(cx)),
            _ => None,
        };
        div()
            .relative()
            .child(button.when(open, |button| button.bg(rgb(COLOR_EDGE))))
            .when_some(dropdown, |anchor, dropdown| {
                let placed = div().absolute().top(px(MENU_OFFSET)).child(dropdown);
                let placed = if view {
                    placed.right(px(0.0))
                } else {
                    placed.left(px(0.0))
                };
                anchor.child(deferred(placed).priority(1))
            })
    }

    pub fn toolbar(&self, compact: bool, cx: &mut Context<Shell>) -> Div {
        let label = |full: &'static str, short: &'static str| if compact { short } else { full };
        let machine = &self.screen.machine;
        let running = machine.running;
        let turbo = !machine.throttle;
        let recording = machine.recording_ticks;
        let open = self.menu_anchor(
            button("open", "Open").on_click(cx.listener(|this, _, _, cx| {
                this.menu = match this.menu {
                    Some(Menu::Open(_)) => None,
                    _ => Some(Menu::Open(recent::list())),
                };
                cx.notify();
            })),
            false,
            cx,
        );
        let files = group().child(open).child(
            button("save-state", label("Save state", "Save"))
                .on_click(cx.listener(|this, _, _, cx| this.choose_save(cx))),
        );
        let run = group()
            .child(
                toggle_button("run", if running { "Pause" } else { "Run" }, !running).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.toggle_running();
                        cx.notify();
                    }),
                ),
            )
            .child(
                button("reset", "Reset").on_click(cx.listener(|this, _, _, cx| {
                    this.reset();
                    cx.notify();
                })),
            );
        let steps = group()
            .child(self.step_button("over", label("Step over", "Over"), Step::Over, cx))
            .child(self.step_button("into", label("Step into", "Into"), Step::Into, cx))
            .child(self.step_button("out", label("Step out", "Out"), Step::Out, cx));
        let speed = group()
            .child(ghost_button("speed-down", "\u{2212}").on_click(cx.listener(
                |this, _, _, cx| {
                    this.change_speed(-1, cx);
                    cx.notify();
                },
            )))
            .child(
                div()
                    .w(px(SPEED_WIDTH))
                    .flex()
                    .justify_center()
                    .text_color(rgb(if turbo { COLOR_FAINT } else { COLOR_TEXT }))
                    .child(format!("{}%", machine.target_percent)),
            )
            .child(
                ghost_button("speed-up", "+").on_click(cx.listener(|this, _, _, cx| {
                    this.change_speed(1, cx);
                    cx.notify();
                })),
            )
            .child(toggle_button("turbo", "Turbo", turbo).on_click(cx.listener(
                |this, _, _, cx| {
                    this.toggle_throttle();
                    cx.notify();
                },
            )));
        let capture = group()
            .child(
                button("screenshot", label("Screenshot", "Shot")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.save_screenshot();
                        cx.notify();
                    },
                )),
            )
            .child(
                button(
                    "record",
                    match recording {
                        Some(ticks) => format!("Stop {:.1} s", ticks as f64 / FRAMES_PER_SECOND),
                        None => "Record".to_string(),
                    },
                )
                .when(recording.is_some(), |button| {
                    button
                        .text_color(rgb(COLOR_BAD))
                        .border_color(rgb(COLOR_BAD))
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_recording(cx);
                    cx.notify();
                })),
            )
            .when(recording.is_none() && !compact, |capture| {
                let chosen = cx.global::<Settings>().recording;
                capture.child(
                    VIDEO_FORMATS
                        .into_iter()
                        .fold(segment(), |formats, format| {
                            formats.child(
                                segment_button(
                                    format!("format-{}", format.extension()),
                                    format.name(),
                                    format == chosen,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.set_recording_format(format, cx);
                                        cx.notify();
                                    },
                                )),
                            )
                        }),
                )
            });
        let debugging = self
            .layout
            .visible()
            .iter()
            .any(|panel| panel.is_debugger());
        let layouts = segment()
            .child(
                segment_button("layout-play", "Play", !debugging).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.set_layout(Layout::play());
                        cx.notify();
                    },
                )),
            )
            .child(
                segment_button("layout-debug", "Debug", debugging).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.set_layout(Layout::debug());
                        cx.notify();
                    },
                )),
            );
        let view = self.menu_anchor(
            button("view", "View").on_click(cx.listener(|this, _, _, cx| {
                this.menu = match this.menu {
                    Some(Menu::View) => None,
                    _ => Some(Menu::View),
                };
                cx.notify();
            })),
            true,
            cx,
        );
        let title = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("CEbox"))
            .child(
                div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_color(rgb(COLOR_MUTED))
                    .child(self.title.clone()),
            );
        div()
            .flex_none()
            .h(px(TOOLBAR_HEIGHT))
            .px(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .bg(rgb(COLOR_SURFACE))
            .border_b_1()
            .border_color(rgb(COLOR_EDGE))
            .child(files)
            .child(divider())
            .child(run)
            .child(steps)
            .child(divider())
            .child(speed)
            .child(divider())
            .child(capture)
            .child(div().w(px(6.0)))
            .child(title)
            .child(layouts)
            .child(view)
    }
}
