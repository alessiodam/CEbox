use std::sync::OnceLock;

use gpui::{App, Div, FontWeight, SharedString, Stateful, div, prelude::*, px, rgb};

const MONOSPACE_CANDIDATES: [&str; 6] = [
    "JetBrains Mono",
    "JetBrainsMono Nerd Font Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Adwaita Mono",
    "Liberation Mono",
];
const MONOSPACE_FALLBACK: &str = "monospace";

pub const COLOR_BACKGROUND: u32 = 0x1A1A1A;
pub const COLOR_SURFACE: u32 = 0x222222;
pub const COLOR_EDGE: u32 = 0x303030;
pub const COLOR_EDGE_STRONG: u32 = 0x444444;
pub const COLOR_TEXT: u32 = 0xD6D6D6;
pub const COLOR_MUTED: u32 = 0x9B9B9B;
pub const COLOR_FAINT: u32 = 0x6B6B6B;
pub const COLOR_ACCENT: u32 = 0x7AA6D1;
pub const COLOR_ACCENT_STRONG: u32 = 0x35618D;
pub const COLOR_ACCENT_SOFT: u32 = 0x263442;
pub const COLOR_ACCENT_HOVER: u32 = 0x3F6E9C;
pub const COLOR_ON_ACCENT: u32 = 0xF2F2F2;
pub const COLOR_GOOD: u32 = 0x86B87F;
pub const COLOR_WARN: u32 = 0xD6AA5E;
pub const COLOR_BAD: u32 = 0xD26B6B;
pub const COLOR_HIGHLIGHT: u32 = 0x2C3035;
pub const COLOR_BUTTON: u32 = 0x2B2B2B;
pub const COLOR_BUTTON_HOVER: u32 = 0x353535;
pub const COLOR_EDITING: u32 = 0x2B4560;

const RADIUS: f32 = 2.0;
const CONTROL_HEIGHT: f32 = 24.0;
const SMALL_HEIGHT: f32 = 20.0;
pub const TAB_HEIGHT: f32 = 28.0;

static MONOSPACE: OnceLock<SharedString> = OnceLock::new();

pub fn monospace(cx: &App) -> SharedString {
    MONOSPACE
        .get_or_init(|| {
            let installed = cx.text_system().all_font_names();
            MONOSPACE_CANDIDATES
                .iter()
                .find(|candidate| installed.iter().any(|name| name == *candidate))
                .copied()
                .unwrap_or(MONOSPACE_FALLBACK)
                .into()
        })
        .clone()
}

pub fn card(title: &'static str) -> Div {
    let section = div().flex().flex_col().gap(px(6.0));
    if title.is_empty() {
        section
    } else {
        section.child(heading(title))
    }
}

pub fn heading(title: impl Into<SharedString>) -> Div {
    div()
        .pb(px(2.0))
        .border_b_1()
        .border_color(rgb(COLOR_EDGE))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(COLOR_MUTED))
        .child(title.into())
}

struct ButtonColors {
    background: u32,
    hover: u32,
    border: u32,
    text: u32,
}

const PLAIN: ButtonColors = ButtonColors {
    background: COLOR_BUTTON,
    hover: COLOR_BUTTON_HOVER,
    border: COLOR_EDGE,
    text: COLOR_TEXT,
};

const PRIMARY: ButtonColors = ButtonColors {
    background: COLOR_ACCENT_STRONG,
    hover: COLOR_ACCENT_HOVER,
    border: COLOR_ACCENT_STRONG,
    text: COLOR_ON_ACCENT,
};

const ACTIVE: ButtonColors = ButtonColors {
    background: COLOR_ACCENT_SOFT,
    hover: COLOR_HIGHLIGHT,
    border: COLOR_ACCENT_STRONG,
    text: COLOR_ACCENT,
};

fn styled_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    colors: ButtonColors,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_none()
        .px(px(8.0))
        .h(px(CONTROL_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(RADIUS))
        .bg(rgb(colors.background))
        .border_1()
        .border_color(rgb(colors.border))
        .text_color(rgb(colors.text))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |style| style.bg(rgb(colors.hover)))
        .active(|style| style.bg(rgb(COLOR_EDGE)))
        .child(label.into())
}

pub fn button(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
    styled_button(id, label, PLAIN)
}

pub fn primary_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    styled_button(id, label, PRIMARY).font_weight(FontWeight::MEDIUM)
}

pub fn toggle_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    styled_button(id, label, if active { ACTIVE } else { PLAIN })
}

pub fn ghost_button(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_none()
        .px(px(6.0))
        .h(px(CONTROL_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(RADIUS))
        .text_color(rgb(COLOR_MUTED))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|style| style.bg(rgb(COLOR_BUTTON)).text_color(rgb(COLOR_TEXT)))
        .active(|style| style.bg(rgb(COLOR_EDGE)))
        .child(label.into())
}

pub fn small_button(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_none()
        .px(px(6.0))
        .h(px(SMALL_HEIGHT))
        .flex()
        .items_center()
        .rounded(px(RADIUS))
        .bg(rgb(COLOR_BUTTON))
        .border_1()
        .border_color(rgb(COLOR_EDGE))
        .text_size(px(11.0))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|style| style.bg(rgb(COLOR_BUTTON_HOVER)))
        .child(label.into())
}

pub fn tab(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_none()
        .h(px(TAB_HEIGHT))
        .px(px(10.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .relative()
        .border_r_1()
        .border_color(rgb(COLOR_EDGE))
        .when(active, |tab| {
            tab.bg(rgb(COLOR_BACKGROUND))
                .text_color(rgb(COLOR_TEXT))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(px(2.0))
                        .bg(rgb(COLOR_ACCENT)),
                )
        })
        .when(!active, |tab| {
            tab.bg(rgb(COLOR_SURFACE))
                .text_color(rgb(COLOR_MUTED))
                .hover(|style| style.text_color(rgb(COLOR_TEXT)))
        })
        .whitespace_nowrap()
        .cursor_pointer()
        .child(label.into())
}

pub fn badge(label: impl Into<SharedString>, color: u32) -> Div {
    div()
        .flex_none()
        .px(px(4.0))
        .rounded(px(RADIUS))
        .border_1()
        .border_color(rgb(COLOR_EDGE))
        .text_size(px(10.5))
        .text_color(rgb(color))
        .child(label.into())
}

pub fn checkbox(checked: bool) -> Div {
    div()
        .flex_none()
        .size(px(14.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(rgb(if checked {
            COLOR_ACCENT_STRONG
        } else {
            COLOR_EDGE_STRONG
        }))
        .bg(rgb(if checked {
            COLOR_ACCENT_STRONG
        } else {
            COLOR_SURFACE
        }))
        .text_size(px(11.0))
        .text_color(rgb(COLOR_ON_ACCENT))
        .when(checked, |checkbox| checkbox.child("\u{2713}"))
}

pub fn progress(fraction: f32, color: u32) -> Div {
    let fraction = fraction.clamp(0.0, 1.0);
    div()
        .h(px(4.0))
        .w_full()
        .bg(rgb(COLOR_EDGE))
        .overflow_hidden()
        .child(div().h_full().w(gpui::relative(fraction)).bg(rgb(color)))
}

pub fn segment() -> Div {
    div()
        .flex_none()
        .flex()
        .flex_row()
        .rounded(px(RADIUS))
        .overflow_hidden()
        .bg(rgb(COLOR_BUTTON))
        .border_1()
        .border_color(rgb(COLOR_EDGE))
}

pub fn segment_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .px(px(7.0))
        .h(px(SMALL_HEIGHT))
        .flex()
        .items_center()
        .text_size(px(11.0))
        .cursor_pointer()
        .text_color(rgb(if active { COLOR_TEXT } else { COLOR_MUTED }))
        .when(active, |segment| segment.bg(rgb(COLOR_ACCENT_STRONG)))
        .when(!active, |segment| {
            segment.hover(|style| style.text_color(rgb(COLOR_TEXT)))
        })
        .child(label.into())
}

pub fn divider() -> Div {
    div().flex_none().w(px(1.0)).h(px(16.0)).bg(rgb(COLOR_EDGE))
}

pub fn row() -> Div {
    div().flex().flex_row().items_center().gap(px(6.0))
}
