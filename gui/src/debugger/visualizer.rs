use std::{cell::RefCell, sync::Arc};

use cebox_core::{
    LCD_HEIGHT, LCD_WIDTH,
    visualizer::{bytes_needed, control_with_mode, render_memory},
};
use gpui::{
    App, Context, Corners, Div, RenderImage, SharedString, Window, canvas, div, prelude::*, px, rgb,
};

use crate::{
    debugger::{DebuggerView, Target, edit::editable},
    emulator::Emulator,
    raster,
    theme::{COLOR_MUTED, button, row},
};

pub const MAX_DIMENSION: usize = 1024;
const VRAM_ADDRESS: u32 = 0xD4_0000;
const ADDRESS_MASK: u32 = 0xFF_FFFF;
const MODE_SHIFT: u32 = 1;
const MODE_MASK: u32 = 7;
const RGB565_MODE: u8 = 6;
const SCALES: [usize; 4] = [1, 2, 3, 4];
const MODES: [(u8, &str); 8] = [
    (0, "1 bpp"),
    (1, "2 bpp"),
    (2, "4 bpp"),
    (3, "8 bpp"),
    (6, "565"),
    (4, "555"),
    (7, "444"),
    (5, "888"),
];
const COLOR_SELECTED: u32 = 0x2F7FD0;
const COLOR_FRAME: u32 = 0x0B0C0E;

pub struct Visualizer {
    pub address: u32,
    pub mode: u8,
    pub width: usize,
    pub height: usize,
    pub scale: usize,
    pixels: Vec<u32>,
    image: Option<Arc<RenderImage>>,
    stale: RefCell<Vec<Arc<RenderImage>>>,
}

impl Visualizer {
    pub fn new() -> Visualizer {
        Visualizer {
            address: VRAM_ADDRESS,
            mode: RGB565_MODE,
            width: LCD_WIDTH,
            height: LCD_HEIGHT,
            scale: 1,
            pixels: Vec::new(),
            image: None,
            stale: RefCell::new(Vec::new()),
        }
    }

    pub fn follow_lcd(&mut self, emulator: &Emulator) {
        if let Some((address, control)) =
            emulator.with(|machine| (machine.calc.lcd.upbase, machine.calc.lcd.control))
        {
            self.address = address;
            self.mode = ((control >> MODE_SHIFT) & MODE_MASK) as u8;
            self.width = LCD_WIDTH;
            self.height = LCD_HEIGHT;
        }
    }

    pub fn refresh(&mut self, emulator: &Emulator) {
        let (width, height) = (self.width.max(1), self.height.max(1));
        let mut pixels = vec![0; width * height];
        let rendered = emulator.with(|machine| {
            let calc = &machine.calc;
            let data = calc.peek_range(self.address, bytes_needed(self.mode, width, height));
            let control = control_with_mode(calc.lcd.control, self.mode);
            render_memory(&data, control, &calc.lcd.palette, &mut pixels);
        });
        if rendered.is_none() || (pixels == self.pixels && self.image.is_some()) {
            return;
        }
        if let Some(old) = self.image.take() {
            self.stale.borrow_mut().push(old);
        }
        self.image = raster::image(&pixels, width, height, 1);
        self.pixels = pixels;
    }
}

fn controls(view: &DebuggerView, cx: &mut Context<DebuggerView>) -> Div {
    let state = &view.visualizer;
    let mut modes = row().gap(px(4.0)).flex_wrap();
    for (mode, label) in MODES {
        modes = modes.child(
            button(SharedString::from(format!("mode-{mode}")), label)
                .when(state.mode == mode, |button| button.bg(rgb(COLOR_SELECTED)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.visualizer.mode = mode;
                    cx.notify();
                })),
        );
    }
    let mut scales = row().gap(px(4.0));
    for scale in SCALES {
        scales = scales.child(
            button(
                SharedString::from(format!("scale-{scale}")),
                format!("{scale}x"),
            )
            .when(state.scale == scale, |button| {
                button.bg(rgb(COLOR_SELECTED))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.visualizer.scale = scale;
                cx.notify();
            })),
        );
    }
    let field = |name: &'static str| div().text_color(rgb(COLOR_MUTED)).child(name);
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            row()
                .child(field("Address"))
                .child(editable(
                    view,
                    "visualizer-address".to_string(),
                    Target::VisualizerAddress,
                    format!("{:06X}", state.address & ADDRESS_MASK),
                    cx,
                ))
                .child(field("Width"))
                .child(editable(
                    view,
                    "visualizer-width".to_string(),
                    Target::VisualizerWidth,
                    state.width.to_string(),
                    cx,
                ))
                .child(field("Height"))
                .child(editable(
                    view,
                    "visualizer-height".to_string(),
                    Target::VisualizerHeight,
                    state.height.to_string(),
                    cx,
                ))
                .child(div().flex_1())
                .child(button("visualizer-lcd", "Use LCD").on_click(cx.listener(
                    |this, _, _, cx| {
                        let emulator = this.emulator().clone();
                        this.visualizer.follow_lcd(&emulator);
                        cx.notify();
                    },
                ))),
        )
        .child(modes)
        .child(row().child(field("Scale")).child(scales))
}

pub fn visualizer(view: &DebuggerView, cx: &mut Context<DebuggerView>) -> Div {
    let state = &view.visualizer;
    let image = state.image.clone();
    let stale = state.stale.take();
    let screen = canvas(
        |_, _, _| (),
        move |bounds, (), window: &mut Window, _: &mut App| {
            for old in stale {
                let _ = window.drop_image(old);
            }
            if let Some(image) = image {
                let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
            }
        },
    )
    .w(px((state.width * state.scale) as f32))
    .h(px((state.height * state.scale) as f32));
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(controls(view, cx))
        .child(
            div()
                .id("visualizer-view")
                .flex_1()
                .overflow_scroll()
                .child(
                    div().flex().child(
                        div()
                            .p(px(6.0))
                            .rounded(px(2.0))
                            .bg(rgb(COLOR_FRAME))
                            .child(screen),
                    ),
                ),
        )
        .child(div().text_color(rgb(COLOR_MUTED)).child(format!(
            "{} bytes from ${:06X}, palette and byte order from the LCD controller",
            bytes_needed(state.mode, state.width, state.height),
            state.address & ADDRESS_MASK
        )))
}
