use std::sync::Arc;

use cebox_core::{LCD_HEIGHT, LCD_WIDTH, LinkStatus, debug::StopReason};
use gpui::{App, Corners, Div, RenderImage, Window, canvas, div, prelude::*, px};

use crate::{emulator::Emulator, raster};

const MINIMUM_SCALE: usize = 2;
const FRAMES_PER_SECOND: f64 = 60.0;

pub struct Screen {
    image: Option<Arc<RenderImage>>,
    image_scale: usize,
    stale: Vec<Arc<RenderImage>>,
    shown_frame: u64,
    pub pixels: Vec<u32>,
    pub machine: MachineView,
}

#[derive(Clone, Default)]
pub struct MachineView {
    pub running: bool,
    pub throttle: bool,
    pub speed: f64,
    pub target_percent: u32,
    pub seconds: f64,
    pub recording_ticks: Option<u64>,
    pub link: Option<LinkStatus>,
    pub stop: Option<StopReason>,
    pub pc: u32,
    pub cycles: u64,
}

impl Screen {
    pub fn new() -> Screen {
        Screen {
            image: None,
            image_scale: MINIMUM_SCALE,
            stale: Vec::new(),
            shown_frame: u64::MAX,
            pixels: vec![0; LCD_WIDTH * LCD_HEIGHT],
            machine: MachineView::default(),
        }
    }

    pub fn refresh(&mut self, emulator: &Emulator, width: f32) {
        let scale = MINIMUM_SCALE.max((width / LCD_WIDTH as f32).ceil() as usize);
        let Some(machine) = emulator.lock() else {
            return;
        };
        self.machine = MachineView {
            running: machine.running,
            throttle: machine.throttle,
            speed: if machine.running { machine.speed } else { 0.0 },
            target_percent: machine.speed_percent,
            seconds: machine.calc.frames as f64 / FRAMES_PER_SECOND,
            recording_ticks: machine
                .screen_recording
                .as_ref()
                .map(|recorder| recorder.ticks()),
            link: Some(machine.calc.link_status()),
            stop: machine.stop,
            pc: machine.calc.cpu.pc,
            cycles: machine.calc.schedule.total_cycles(),
        };
        if machine.screen_frame == self.shown_frame && scale == self.image_scale {
            return;
        }
        self.shown_frame = machine.screen_frame;
        self.pixels.copy_from_slice(&machine.pixels);
        drop(machine);
        if let Some(old) = self.image.take() {
            self.stale.push(old);
        }
        self.image_scale = scale;
        self.image = raster::image(&self.pixels, LCD_WIDTH, LCD_HEIGHT, scale);
    }

    pub fn element(&mut self, width: f32) -> Div {
        let image = self.image.clone();
        let stale = std::mem::take(&mut self.stale);
        let height = width * LCD_HEIGHT as f32 / LCD_WIDTH as f32;
        div().w(px(width)).h(px(height)).child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window: &mut Window, _: &mut App| {
                    for old in stale {
                        let _ = window.drop_image(old);
                    }
                    if let Some(image) = image {
                        let _ =
                            window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
                    }
                },
            )
            .size_full(),
        )
    }
}
