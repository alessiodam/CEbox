use gpui::{
    Context, Div, FontWeight, MouseButton, SharedString, Stateful, canvas, div, prelude::*, px, rgb,
};

use crate::{
    faces::{CONTROL_ROWS, FUNCTION_ROW, Face, MAIN_ROWS, Tone},
    shell::Shell,
};

pub const NATURAL_WIDTH: f32 = 420.0;
pub const NATURAL_HEIGHT: f32 = 872.0;
const BODY_PADDING: f32 = 20.0;
const BODY_TOP: f32 = 20.0;
const BODY_BOTTOM: f32 = 24.0;
const SCREEN_WIDTH: f32 = 356.0;
const STAGE_PADDING: f32 = 12.0;
const MINIMUM_SCALE: f32 = 0.3;
const MAXIMUM_SCALE: f32 = 2.2;
const MINIMUM_SCREEN_WIDTH: f32 = 80.0;
const LCD_ASPECT: f32 = 320.0 / 240.0;
const BEZEL_PADDING: f32 = 12.0;
const BEZEL_GAP: f32 = 16.0;
const KEY_WIDTH: f32 = 64.0;
const KEY_HEIGHT: f32 = 30.0;
const FUNCTION_HEIGHT: f32 = 22.0;
const LABEL_HEIGHT: f32 = 13.0;
const ROW_GAP: f32 = 6.0;
const COLUMN_GAP: f32 = 15.0;
const PAD_SIZE: f32 = 104.0;
const ARROW_LONG: f32 = 38.0;
const ARROW_SHORT: f32 = 28.0;
const COLOR_BODY: u32 = 0x24272C;
const COLOR_BODY_EDGE: u32 = 0x3A404A;
const COLOR_BEZEL: u32 = 0x08090B;
const COLOR_BRAND: u32 = 0x8C939D;
const COLOR_DARK_KEY: u32 = 0x353A42;
const COLOR_DARK_KEY_EDGE: u32 = 0x1A1D22;
const COLOR_LIGHT_KEY: u32 = 0xEDEFF2;
const COLOR_LIGHT_KEY_EDGE: u32 = 0xA9AEB6;
const COLOR_FUNCTION_KEY: u32 = 0xC9CDD3;
const COLOR_FUNCTION_KEY_EDGE: u32 = 0x8D939B;
const COLOR_SECOND_KEY: u32 = 0x2F86E0;
const COLOR_SECOND_KEY_EDGE: u32 = 0x1A5596;
const COLOR_ALPHA_KEY: u32 = 0x35A75A;
const COLOR_ALPHA_KEY_EDGE: u32 = 0x1E6A37;
const COLOR_PAD: u32 = 0x23272D;
const COLOR_TEXT_DARK: u32 = 0x15171A;
const COLOR_TEXT_LIGHT: u32 = 0xF4F5F7;
const COLOR_SECOND_LABEL: u32 = 0x6CB6FF;
const COLOR_ALPHA_LABEL: u32 = 0x6EDB92;

fn tone_colors(tone: Tone) -> (u32, u32, u32) {
    match tone {
        Tone::Function => (COLOR_FUNCTION_KEY, COLOR_FUNCTION_KEY_EDGE, COLOR_TEXT_DARK),
        Tone::Dark => (COLOR_DARK_KEY, COLOR_DARK_KEY_EDGE, COLOR_TEXT_LIGHT),
        Tone::Light => (COLOR_LIGHT_KEY, COLOR_LIGHT_KEY_EDGE, COLOR_TEXT_DARK),
        Tone::Second => (COLOR_SECOND_KEY, COLOR_SECOND_KEY_EDGE, COLOR_TEXT_LIGHT),
        Tone::Alpha => (COLOR_ALPHA_KEY, COLOR_ALPHA_KEY_EDGE, COLOR_TEXT_LIGHT),
    }
}

impl Shell {
    fn pressable(&self, name: &'static str, cx: &mut Context<Shell>) -> Stateful<Div> {
        div()
            .id(SharedString::from(name))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| this.press(name, true)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| this.press(name, false)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| this.press(name, false)),
            )
    }

    fn key_labels(face: &Face, scale: f32) -> Div {
        div()
            .w(px(KEY_WIDTH * scale))
            .h(px(LABEL_HEIGHT * scale))
            .px(px(2.0 * scale))
            .flex()
            .flex_row()
            .justify_between()
            .items_end()
            .text_size(px(9.0 * scale))
            .line_height(px(LABEL_HEIGHT * scale))
            .child(div().text_color(rgb(COLOR_SECOND_LABEL)).child(face.second))
            .child(div().text_color(rgb(COLOR_ALPHA_LABEL)).child(face.alpha))
    }

    fn key(&self, face: Face, height: f32, scale: f32, cx: &mut Context<Shell>) -> Div {
        let (background, edge, text) = tone_colors(face.tone);
        let light = face.tone == Tone::Light;
        let cap = self
            .pressable(face.name, cx)
            .w(px(KEY_WIDTH * scale))
            .h(px(height * scale))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(background))
            .border_b(px(3.0 * scale))
            .border_color(rgb(edge))
            .text_color(rgb(text))
            .text_size(px(if light { 15.0 } else { 12.0 } * scale))
            .font_weight(if light {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .hover(|style| style.opacity(0.92))
            .active(|style| style.border_b(px(0.0)).mt(px(3.0 * scale)))
            .when(face.tone == Tone::Function, |cap| cap.rounded_full())
            .when(face.tone != Tone::Function, |cap| {
                cap.rounded(px(7.0 * scale))
            })
            .child(face.label);
        div()
            .flex()
            .flex_col()
            .items_center()
            .h(px((LABEL_HEIGHT + height) * scale))
            .child(Shell::key_labels(&face, scale))
            .child(cap)
    }

    fn key_row(&self, faces: &[Face], height: f32, scale: f32, cx: &mut Context<Shell>) -> Div {
        let mut row = div().flex().flex_row().justify_between();
        for face in faces {
            row = row.child(self.key(*face, height, scale, cx));
        }
        row
    }

    fn arrow(
        &self,
        name: &'static str,
        label: &'static str,
        size: (f32, f32),
        scale: f32,
        cx: &mut Context<Shell>,
    ) -> Stateful<Div> {
        self.pressable(name, cx)
            .absolute()
            .w(px(size.0 * scale))
            .h(px(size.1 * scale))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0 * scale))
            .bg(rgb(COLOR_DARK_KEY))
            .text_color(rgb(COLOR_TEXT_LIGHT))
            .text_size(px(11.0 * scale))
            .hover(|style| style.opacity(0.9))
            .active(|style| style.bg(rgb(COLOR_DARK_KEY_EDGE)))
            .child(label)
    }

    fn pad(&self, scale: f32, cx: &mut Context<Shell>) -> Div {
        let center = PAD_SIZE / 2.0;
        let inset = 4.0 * scale;
        let vertical = (ARROW_LONG, ARROW_SHORT);
        let horizontal = (ARROW_SHORT, ARROW_LONG);
        div()
            .relative()
            .w(px(PAD_SIZE * scale))
            .h(px(PAD_SIZE * scale))
            .rounded_full()
            .bg(rgb(COLOR_PAD))
            .border_1()
            .border_color(rgb(COLOR_BODY_EDGE))
            .child(
                self.arrow("up", "\u{25b2}", vertical, scale, cx)
                    .top(px(inset))
                    .left(px((center - ARROW_LONG / 2.0) * scale)),
            )
            .child(
                self.arrow("down", "\u{25bc}", vertical, scale, cx)
                    .bottom(px(inset))
                    .left(px((center - ARROW_LONG / 2.0) * scale)),
            )
            .child(
                self.arrow("left", "\u{25c0}", horizontal, scale, cx)
                    .left(px(inset))
                    .top(px((center - ARROW_LONG / 2.0) * scale)),
            )
            .child(
                self.arrow("right", "\u{25b6}", horizontal, scale, cx)
                    .right(px(inset))
                    .top(px((center - ARROW_LONG / 2.0) * scale)),
            )
    }

    fn keypad(&self, scale: f32, cx: &mut Context<Shell>) -> Div {
        let gap = px(ROW_GAP * scale);
        let mut controls = div().flex().flex_col().gap(gap);
        for row in CONTROL_ROWS {
            controls = controls.child(
                self.key_row(&row, KEY_HEIGHT, scale, cx)
                    .gap(px(COLUMN_GAP * scale)),
            );
        }
        let middle = div()
            .flex()
            .flex_row()
            .justify_between()
            .items_start()
            .child(controls)
            .child(
                div()
                    .pr(px(6.0 * scale))
                    .pt(px(LABEL_HEIGHT * scale))
                    .child(self.pad(scale, cx)),
            );
        let mut keypad = div()
            .w(px((KEY_WIDTH * 5.0 + COLUMN_GAP * 4.0) * scale))
            .flex()
            .flex_col()
            .gap(gap)
            .child(self.key_row(&FUNCTION_ROW, FUNCTION_HEIGHT, scale, cx))
            .child(middle);
        for row in MAIN_ROWS {
            keypad = keypad.child(self.key_row(&row, KEY_HEIGHT, scale, cx));
        }
        keypad
    }

    fn calculator_scale(&self) -> f32 {
        let available = self.calculator_size.get();
        let width = f32::from(available.width) - STAGE_PADDING * 2.0;
        let height = f32::from(available.height) - STAGE_PADDING * 2.0;
        (width / NATURAL_WIDTH)
            .min(height / NATURAL_HEIGHT)
            .clamp(MINIMUM_SCALE, MAXIMUM_SCALE)
    }

    pub fn screen_width(&self) -> f32 {
        if self.keypad {
            return SCREEN_WIDTH * self.calculator_scale();
        }
        let available = self.calculator_size.get();
        let width = f32::from(available.width) - STAGE_PADDING * 2.0;
        let height = f32::from(available.height) - STAGE_PADDING * 2.0;
        width.min(height * LCD_ASPECT).max(MINIMUM_SCREEN_WIDTH)
    }

    pub fn calculator_panel(&mut self, cx: &mut Context<Shell>) -> Div {
        let measured = self.calculator_size.clone();
        let body = if self.keypad {
            let scale = self.calculator_scale();
            self.calculator(scale, cx)
        } else {
            let width = self.screen_width();
            div().child(self.screen.element(width))
        };
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, _, _| measured.set(bounds.size),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(body)
    }

    fn calculator(&mut self, scale: f32, cx: &mut Context<Shell>) -> Div {
        let screen_width = SCREEN_WIDTH * scale;
        let bezel = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.0 * scale))
            .p(px(BEZEL_PADDING * scale))
            .pb(px(8.0 * scale))
            .rounded(px(16.0 * scale))
            .bg(rgb(COLOR_BEZEL))
            .border_1()
            .border_color(rgb(COLOR_DARK_KEY_EDGE))
            .child(
                div()
                    .rounded(px(3.0 * scale))
                    .overflow_hidden()
                    .child(self.screen.element(screen_width)),
            )
            .child(
                div()
                    .h(px(14.0 * scale))
                    .text_size(px(9.5 * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(COLOR_BRAND))
                    .child("TI-84 Plus CE"),
            );
        div()
            .flex_none()
            .w(px(NATURAL_WIDTH * scale))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(BEZEL_GAP * scale))
            .pt(px(BODY_TOP * scale))
            .pb(px(BODY_BOTTOM * scale))
            .px(px(BODY_PADDING * scale))
            .rounded(px(18.0 * scale))
            .bg(rgb(COLOR_BODY))
            .border_1()
            .border_color(rgb(COLOR_BODY_EDGE))
            .child(bezel)
            .child(self.keypad(scale, cx))
    }
}
