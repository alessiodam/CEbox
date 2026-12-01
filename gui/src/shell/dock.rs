use gpui::{
    AnyElement, Context, Div, MouseButton, Render, SharedString, Stateful, Window, div, prelude::*,
    px, relative, rgb, rgba,
};

use crate::{
    layout::{Area, Pane, Panel, Placement},
    shell::Shell,
    theme::{
        COLOR_ACCENT, COLOR_ACCENT_SOFT, COLOR_BUTTON_HOVER, COLOR_EDGE, COLOR_FAINT,
        COLOR_SURFACE, COLOR_TEXT, TAB_HEIGHT, ghost_button, tab, toggle_button,
    },
};

pub(super) const DROP_HIGHLIGHT: u32 = 0x7AA6D140;
const CONTENT_PADDING: f32 = 8.0;
const CLOSE_SIZE: f32 = 14.0;

#[derive(Clone, Copy)]
pub struct DraggedTab(pub Panel);

struct DragPreview(&'static str);

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .h(px(TAB_HEIGHT))
            .flex()
            .items_center()
            .bg(rgb(COLOR_SURFACE))
            .border_1()
            .border_color(rgb(COLOR_ACCENT))
            .text_color(rgb(COLOR_TEXT))
            .text_size(px(12.0))
            .child(self.0)
    }
}

pub(super) fn weighted(weight: f32) -> Div {
    let mut cell = div()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .overflow_hidden()
        .flex()
        .flex_col();
    let style = gpui::Styled::style(&mut cell);
    style.flex_grow = Some(weight);
    style.flex_shrink = Some(1.0);
    style.flex_basis = Some(relative(0.0).into());
    cell
}

pub(super) fn take(contents: &mut Vec<(Panel, AnyElement)>, panel: Panel) -> AnyElement {
    match contents.iter().position(|(shown, _)| *shown == panel) {
        Some(index) => contents.swap_remove(index).1,
        None => div().into_any_element(),
    }
}

fn wrap(panel: Panel, element: AnyElement) -> AnyElement {
    match panel {
        Panel::Calculator => div().size_full().child(element).into_any_element(),
        Panel::Disassembly
        | Panel::Files
        | Panel::Variables
        | Panel::Keys
        | Panel::Scripts
        | Panel::Usb
        | Panel::Settings => div()
            .size_full()
            .p(px(CONTENT_PADDING))
            .child(element)
            .into_any_element(),
        _ => div()
            .id(SharedString::from(format!("scroll-{}", panel.name())))
            .size_full()
            .overflow_y_scroll()
            .p(px(CONTENT_PADDING))
            .child(element)
            .into_any_element(),
    }
}

impl Shell {
    pub(super) fn drop_tab(&mut self, panel: Panel, area: Area, pane: usize, placement: Placement) {
        self.layout.move_panel(panel, area, pane, placement);
        self.active = panel;
        self.save_layout();
    }

    fn close_panel(&mut self, panel: Panel) {
        self.layout.close(panel);
        self.save_layout();
    }

    fn tab_handle(
        &self,
        panel: Panel,
        selected: bool,
        place: (Area, usize, usize),
        cx: &mut Context<Shell>,
    ) -> Stateful<Div> {
        let (area, pane, position) = place;
        let close = div()
            .id(SharedString::from(format!("close-{}", panel.name())))
            .size(px(CLOSE_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(rgb(COLOR_FAINT))
            .hover(|style| {
                style
                    .bg(rgb(COLOR_BUTTON_HOVER))
                    .text_color(rgb(COLOR_TEXT))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.close_panel(panel);
                cx.notify();
            }))
            .child("\u{d7}");
        tab(format!("tab-{}", panel.name()), panel.title(), selected)
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    if event.click_count() >= 2 {
                        this.layout.toggle_maximized(panel);
                    } else {
                        this.layout.activate(panel);
                        this.show_panel(panel, cx);
                    }
                    this.focus_panel(panel, window, cx);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, _, cx| {
                    this.close_panel(panel);
                    cx.notify();
                }),
            )
            .on_drag(DraggedTab(panel), move |_, _, _, cx| {
                cx.new(|_| DragPreview(panel.title()))
            })
            .drag_over::<DraggedTab>(|style, _, _, _| style.bg(rgb(COLOR_ACCENT_SOFT)))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab(dragged.0, area, pane, Placement::Tab(Some(position)));
                cx.notify();
            }))
            .child(close)
    }

    fn pane_actions(&self, active: Option<Panel>, cx: &mut Context<Shell>) -> Div {
        let maximized = self.layout.maximized.is_some();
        div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .px(px(4.0))
            .when(active == Some(Panel::Calculator), |actions| {
                actions.child(
                    toggle_button("keypad", "Keypad", self.keypad)
                        .h(px(20.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.keypad = !this.keypad;
                            cx.notify();
                        })),
                )
            })
            .when(maximized, |actions| {
                actions.child(
                    ghost_button("restore", "Restore")
                        .h(px(20.0))
                        .text_size(px(11.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.layout.maximized = None;
                            cx.notify();
                        })),
                )
            })
    }

    fn drop_overlay(&self, area: Area, pane: usize, cx: &mut Context<Shell>) -> Div {
        let mut overlay = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .when(area.is_horizontal(), |overlay| overlay.flex_row())
            .when(!area.is_horizontal(), |overlay| overlay.flex_col());
        for (placement, weight) in [
            (Placement::Before, 1.0),
            (Placement::Tab(None), 2.0),
            (Placement::After, 1.0),
        ] {
            overlay = overlay.child(
                weighted(weight)
                    .drag_over::<DraggedTab>(|style, _, _, _| style.bg(rgba(DROP_HIGHLIGHT)))
                    .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                        this.drop_tab(dragged.0, area, pane, placement);
                        cx.notify();
                    })),
            );
        }
        overlay
    }

    pub(super) fn pane(
        &mut self,
        area: Area,
        index: usize,
        pane: &Pane,
        contents: &mut Vec<(Panel, AnyElement)>,
        cx: &mut Context<Shell>,
    ) -> Div {
        let active = pane.active();
        let mut tabs = div()
            .id(SharedString::from(format!("tabs-{}-{index}", area.name())))
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_row()
            .overflow_x_scroll();
        for (position, panel) in pane.tabs.iter().copied().enumerate() {
            tabs = tabs.child(self.tab_handle(
                panel,
                active == Some(panel),
                (area, index, position),
                cx,
            ));
        }
        tabs = tabs.child(
            div()
                .flex_1()
                .min_w(px(24.0))
                .h_full()
                .drag_over::<DraggedTab>(|style, _, _, _| style.bg(rgb(COLOR_ACCENT_SOFT)))
                .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                    this.drop_tab(dragged.0, area, index, Placement::Tab(None));
                    cx.notify();
                })),
        );
        let bar = div()
            .flex_none()
            .h(px(TAB_HEIGHT))
            .flex()
            .flex_row()
            .items_center()
            .bg(rgb(COLOR_SURFACE))
            .border_b_1()
            .border_color(rgb(COLOR_EDGE))
            .child(tabs)
            .child(self.pane_actions(active, cx));
        let content = active.map(|panel| wrap(panel, take(contents, panel)));
        let body = div()
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    if let Some(panel) = active {
                        this.focus_panel(panel, window, cx);
                    }
                }),
            )
            .children(content)
            .when(cx.has_active_drag(), |body| {
                body.child(self.drop_overlay(area, index, cx))
            });
        div().size_full().flex().flex_col().child(bar).child(body)
    }
}
