use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use cebox::{
    network::{self, Network},
    passthrough::Passthrough,
    storage,
};
use cebox_core::{
    Calc, LCD_HEIGHT, LCD_PIXELS, LCD_WIDTH, LinkStatus,
    debug::{RunLimit, StopReason},
    peripherals::{Ethernet, MassStorage, Peripheral},
};

use crate::{
    capture::{Capture, VideoFormat},
    recording::{
        Input, InputEvent, KeyRecording, KeySession, LOG_LIMIT, RECORDING_LIMIT, key_name,
    },
    settings::UsbDevice,
    settings::{DEFAULT_SPEED, MAX_BATTERY},
};

const STATISTICS_INTERVAL: Duration = Duration::from_millis(500);
const RESEED_INTERVAL: Duration = Duration::from_secs(1);
const MAX_LAG_FRAMES: u32 = 4;
const MINIMUM_HOLD_FRAMES: u64 = 3;
const PAUSED_POLL: Duration = Duration::from_millis(10);
const FRAMES_PER_SECOND: u16 = 60;
const FRAME_TIME: Duration = Duration::from_nanos(1_000_000_000 / FRAMES_PER_SECOND as u64);
const PERCENT: u32 = 100;
const CHANNEL_MASK: u32 = 0xFF;
const WEIGHT_SCALE: u32 = 256;
const CHANNEL_SHIFTS: [u32; 3] = [0, 8, 16];
const MAX_YIELDS: u32 = 10_000;
const SCREEN_REFRESH_INTERVAL: Duration = Duration::from_millis(15);
const TURBO_PERCENT: u32 = 2000;

struct Hold {
    key: (usize, usize),
    pressed_frame: u64,
    released: bool,
}

pub fn response_weight(milliseconds: u32) -> u32 {
    if milliseconds == 0 {
        return WEIGHT_SCALE;
    }
    let frame = 1000.0 / f64::from(FRAMES_PER_SECOND);
    let share = 1.0 - (-frame / f64::from(milliseconds)).exp();
    ((share * f64::from(WEIGHT_SCALE)).round() as u32).clamp(1, WEIGHT_SCALE)
}

fn blend(previous: u32, next: u32, weight: u32) -> u32 {
    let mut mixed = 0;
    for shift in CHANNEL_SHIFTS {
        let old = (previous >> shift & CHANNEL_MASK) as i32;
        let new = (next >> shift & CHANNEL_MASK) as i32;
        let step = (new - old) * weight as i32 / WEIGHT_SCALE as i32;
        let step = if step == 0 {
            (new - old).signum()
        } else {
            step
        };
        mixed |= ((old + step) as u32) << shift;
    }
    mixed
}

pub struct Machine {
    pub calc: Calc,
    pub running: bool,
    pub throttle: bool,
    pub quit: bool,
    pub stop: Option<StopReason>,
    pub pixels: Vec<u32>,
    pub screen_frame: u64,
    pub speed: f64,
    pub generation: u64,
    pub speed_percent: u32,
    pub battery: u8,
    pub ghosting: bool,
    pub dma: bool,
    pub response_weight: u32,
    fresh: Vec<u32>,
    pub key_log: VecDeque<InputEvent>,
    pub key_recording: Option<KeyRecording>,
    pub screen_recording: Option<Capture>,
    pub network: Option<Network>,
    holds: Vec<Hold>,
}

impl Machine {
    fn log(&mut self, input: Input) {
        let event = InputEvent {
            cycles: self.calc.elapsed_cycles(),
            frames: self.calc.frames,
            input,
        };
        if self.key_log.len() == LOG_LIMIT {
            self.key_log.pop_front();
        }
        self.key_log.push_back(event);
        if let Some(recording) = &mut self.key_recording
            && recording.events.len() < RECORDING_LIMIT
        {
            recording.events.push(event);
        }
    }

    fn apply_key(&mut self, row: usize, column: usize, pressed: bool) {
        self.calc.key(row, column, pressed);
        if let Some(name) = key_name(row, column) {
            self.log(Input::Key(name, pressed));
        }
    }

    pub fn key(&mut self, row: usize, column: usize, pressed: bool) {
        if pressed {
            self.holds.retain(|hold| hold.key != (row, column));
            self.holds.push(Hold {
                key: (row, column),
                pressed_frame: self.calc.frames,
                released: false,
            });
            self.apply_key(row, column, true);
        } else if let Some(hold) = self.holds.iter_mut().find(|hold| hold.key == (row, column)) {
            hold.released = true;
        }
    }

    fn release_expired_keys(&mut self) {
        let frames = self.calc.frames;
        let expired: Vec<(usize, usize)> = self
            .holds
            .iter()
            .filter(|hold| hold.released && frames >= hold.pressed_frame + MINIMUM_HOLD_FRAMES)
            .map(|hold| hold.key)
            .collect();
        for (row, column) in expired {
            self.holds.retain(|hold| hold.key != (row, column));
            self.apply_key(row, column, false);
        }
    }

    pub fn reset(&mut self) {
        self.calc.reset();
        self.log(Input::Reset);
        self.refresh_screen();
    }

    pub fn start_key_recording(&mut self) {
        self.key_recording = Some(KeyRecording {
            state: self.calc.save_state(),
            start_cycles: self.calc.elapsed_cycles(),
            start_frames: self.calc.frames,
            events: Vec::new(),
        });
    }

    pub fn stop_key_recording(&mut self) -> Option<KeySession> {
        let recording = self.key_recording.take()?;
        let mut screen = vec![0; LCD_PIXELS];
        self.calc.render(&mut screen);
        Some(KeySession {
            state: recording.state,
            start_cycles: recording.start_cycles,
            end_cycles: self.calc.elapsed_cycles(),
            frames: self.calc.frames.saturating_sub(recording.start_frames),
            events: recording.events,
            screen,
        })
    }

    pub fn start_screen_recording(
        &mut self,
        format: VideoFormat,
        path: PathBuf,
    ) -> Result<(), String> {
        let mut capture = Capture::start(format, path, LCD_WIDTH, LCD_HEIGHT)?;
        capture.push(&self.pixels);
        self.screen_recording = Some(capture);
        Ok(())
    }

    pub fn set_dma(&mut self, enabled: bool) {
        self.dma = enabled;
        self.calc.lcd.dma = enabled;
    }

    pub fn set_ghosting(&mut self, enabled: bool) {
        self.ghosting = enabled;
        self.calc.keypad.ghosting = enabled;
    }

    pub fn set_battery(&mut self, level: u8) {
        self.battery = level.min(MAX_BATTERY);
        self.calc.control.battery_level = self.battery;
    }

    pub fn refresh_screen(&mut self) {
        self.calc.render(&mut self.fresh);
        let weight = self.response_weight;
        for (shown, fresh) in self.pixels.iter_mut().zip(&self.fresh) {
            *shown = if weight < WEIGHT_SCALE {
                blend(*shown, *fresh, weight)
            } else {
                *fresh
            };
        }
        self.screen_frame += 1;
        self.generation += 1;
    }

    pub fn pause(&mut self, reason: Option<StopReason>) {
        self.running = false;
        self.stop = reason;
        self.refresh_screen();
    }

    pub fn resume(&mut self) {
        self.running = true;
        self.stop = None;
    }

    pub fn attach_ethernet(&mut self) -> Result<(), String> {
        self.calc
            .attach_usb(Box::new(Ethernet::new()))
            .map_err(|error| format!("could not plug in the adapter: {error}"))?;
        self.network = self.calc.network_wire().map(Network::start);
        Ok(())
    }

    pub fn attach_wifi_bridge(&mut self) -> Result<(), String> {
        self.calc
            .attach_wifi_bridge()
            .map_err(|error| format!("could not plug in the Wi-Fi bridge: {error}"))?;
        self.network = self.calc.network_wire().map(Network::start);
        Ok(())
    }

    pub fn attach(&mut self, device: &UsbDevice) -> Result<(), String> {
        let plug = |calc: &mut Calc, device: Box<dyn Peripheral>| {
            calc.attach_usb(device)
                .map_err(|error| format!("could not plug in the device: {error}"))
        };
        match device {
            UsbDevice::None => Ok(()),
            UsbDevice::Ethernet => self.attach_ethernet(),
            UsbDevice::WifiBridge => self.attach_wifi_bridge(),
            UsbDevice::Disk(path) => plug(&mut self.calc, Box::new(storage::image_disk(path)?)),
            UsbDevice::Folder(path) => {
                let (disk, report) = storage::folder_disk(path)?;
                for line in report {
                    eprintln!("{line}");
                }
                plug(&mut self.calc, Box::new(disk))
            }
            UsbDevice::Passthrough(wanted) => {
                plug(&mut self.calc, Box::new(Passthrough::open(wanted)?))
            }
        }
    }

    pub fn flush_storage(&mut self) {
        let disk = self
            .calc
            .usb_peripheral()
            .and_then(|device| device.as_any_mut().downcast_mut::<MassStorage>());
        if let Some(disk) = disk
            && let Ok(mut storage) = disk.storage().lock()
        {
            storage.flush();
        }
    }

    pub fn plugged_in(&mut self) -> Option<&'static str> {
        if self.calc.wifi_bridge().is_some() {
            return Some("The Wi-Fi bridge");
        }
        if self.calc.ethernet().is_some() {
            return Some("The Ethernet adapter");
        }
        let device = self.calc.usb_peripheral()?;
        Some(if device.as_any_mut().is::<MassStorage>() {
            "A USB disk"
        } else {
            "A USB device"
        })
    }

    pub fn detach_usb(&mut self) {
        self.calc.detach_usb();
        self.calc.detach_wifi_bridge();
        self.network = None;
    }

    pub fn replace(&mut self, calc: Calc) {
        let ethernet = self.calc.ethernet().is_some();
        let bridge = self.calc.wifi_bridge().is_some();
        self.calc = calc;
        if ethernet && self.calc.ethernet().is_none() {
            let _ = self.attach_ethernet();
        }
        if bridge && self.calc.wifi_bridge().is_none() {
            let _ = self.attach_wifi_bridge();
        }
        self.calc.control.battery_level = self.battery;
        self.calc.keypad.ghosting = self.ghosting;
        self.calc.lcd.dma = self.dma;
        self.key_recording = None;
        self.holds.clear();
        self.refresh_screen();
    }
}

struct Shared {
    machine: Mutex<Machine>,
    waiting: AtomicUsize,
}

#[derive(Clone)]
pub struct Emulator {
    shared: Arc<Shared>,
}

impl Emulator {
    pub fn start(calc: Calc) -> Emulator {
        let machine = Machine {
            calc,
            running: true,
            throttle: true,
            quit: false,
            stop: None,
            pixels: vec![0; LCD_PIXELS],
            screen_frame: 0,
            speed: 0.0,
            generation: 0,
            speed_percent: DEFAULT_SPEED,
            battery: MAX_BATTERY,
            ghosting: true,
            dma: true,
            response_weight: WEIGHT_SCALE,
            fresh: vec![0; LCD_PIXELS],
            key_log: VecDeque::new(),
            key_recording: None,
            screen_recording: None,
            network: None,
            holds: Vec::new(),
        };
        let shared = Arc::new(Shared {
            machine: Mutex::new(machine),
            waiting: AtomicUsize::new(0),
        });
        let worker = Arc::clone(&shared);
        thread::spawn(move || run(&worker));
        Emulator { shared }
    }

    pub fn lock(&self) -> Option<MutexGuard<'_, Machine>> {
        self.shared.waiting.fetch_add(1, Ordering::AcqRel);
        let guard = self.shared.machine.lock().ok();
        self.shared.waiting.fetch_sub(1, Ordering::AcqRel);
        guard
    }

    pub fn with<T>(&self, action: impl FnOnce(&mut Machine) -> T) -> Option<T> {
        self.lock().map(|mut machine| action(&mut machine))
    }
}

impl Drop for Emulator {
    fn drop(&mut self) {
        if Arc::strong_count(&self.shared) == 2
            && let Ok(mut machine) = self.shared.machine.lock()
        {
            machine.quit = true;
        }
    }
}

fn give_way(shared: &Shared) {
    for _ in 0..MAX_YIELDS {
        if shared.waiting.load(Ordering::Acquire) == 0 {
            return;
        }
        thread::yield_now();
    }
}

fn run(shared: &Shared) {
    let mut next_frame = Instant::now();
    let mut last_refresh = Instant::now();
    let mut window_start = Instant::now();
    let mut window_frames = 0u32;
    let mut last_reseed: Option<Instant> = None;
    loop {
        let (running, target_percent) = {
            let Ok(mut guard) = shared.machine.lock() else {
                return;
            };
            let machine = &mut *guard;
            if machine.quit {
                return;
            }
            if last_reseed.is_none_or(|at| at.elapsed() >= RESEED_INTERVAL) {
                let mut seed = [0; 3];
                if network::random_bytes(&mut seed) {
                    machine.calc.reseed_noise(seed);
                }
                last_reseed = Some(Instant::now());
            }
            if machine.running {
                machine.release_expired_keys();
                let reason = machine.calc.run(RunLimit::frames(1));
                if reason == StopReason::Limit {
                    let every_frame = machine.screen_recording.is_some()
                        || machine.response_weight < WEIGHT_SCALE;
                    if every_frame || last_refresh.elapsed() >= SCREEN_REFRESH_INTERVAL {
                        machine.refresh_screen();
                        last_refresh = Instant::now();
                    }
                    if let Some(recorder) = &mut machine.screen_recording {
                        recorder.push(&machine.pixels);
                    }
                    window_frames += 1;
                } else {
                    machine.pause(Some(reason));
                }
                let elapsed = window_start.elapsed();
                if elapsed >= STATISTICS_INTERVAL {
                    machine.speed = f64::from(window_frames)
                        / f64::from(FRAMES_PER_SECOND)
                        / elapsed.as_secs_f64();
                    window_start = Instant::now();
                    window_frames = 0;
                }
            }
            let transferring = matches!(machine.calc.link_status(), LinkStatus::Busy { .. });
            let target_percent = if !machine.throttle || transferring {
                TURBO_PERCENT
            } else {
                machine.speed_percent
            };
            (machine.running, target_percent)
        };
        give_way(shared);
        if !running {
            thread::sleep(PAUSED_POLL);
            next_frame = Instant::now();
            continue;
        }
        let frame_time = FRAME_TIME * PERCENT / target_percent.max(1);
        next_frame += frame_time;
        let now = Instant::now();
        if next_frame > now {
            thread::sleep(next_frame - now);
        } else {
            if now - next_frame > frame_time * MAX_LAG_FRAMES {
                next_frame = now;
            }
            thread::yield_now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_moves_each_channel_toward_the_new_frame() {
        let half = response_weight(24);
        assert!((120..=136).contains(&half));
        let mixed = blend(0x00_0000, 0xFF_FFFF, half);
        assert!((0x78..=0x88).contains(&(mixed & 0xFF)));
        assert_eq!(blend(0x10_2030, 0x10_2030, half), 0x10_2030);
        assert_eq!(blend(0x00_0000, 0x00_0001, 1), 0x00_0001);
        assert_eq!(response_weight(0), WEIGHT_SCALE);
        assert!(response_weight(8) > response_weight(33));
    }
}
