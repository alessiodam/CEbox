use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use cebox_core::{LCD_HEIGHT, LCD_WIDTH, png};
use gpui::Context;

use crate::{
    capture::VideoFormat,
    clipboard, files,
    layout::Panel,
    recent,
    settings::Settings,
    shell::{ROM_EXTENSION, STATE_EXTENSION, Shell},
    transfers::is_calculator_file,
};

fn screenshot_folder() -> PathBuf {
    env::var_os("XDG_PICTURES_DIR")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join("Pictures")))
        .unwrap_or_else(env::temp_dir)
}

const PNG_EXTENSION: &str = "png";

pub fn timestamped(prefix: &str, extension: &str) -> PathBuf {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    screenshot_folder().join(format!("{prefix}-{seconds}.{extension}"))
}

fn has_extension(path: &Path, wanted: &str) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(wanted))
}

fn saved_and_copied(path: &Path) -> String {
    match clipboard::copy_file(path) {
        Ok(()) => format!("Saved {} and copied it", path.display()),
        Err(message) => format!("Saved {} ({message})", path.display()),
    }
}

impl Shell {
    pub fn toggle_running(&mut self) {
        self.emulator.with(|machine| {
            if machine.running {
                machine.pause(None);
            } else {
                machine.resume();
            }
        });
    }

    pub fn toggle_throttle(&mut self) {
        self.emulator
            .with(|machine| machine.throttle = !machine.throttle);
    }

    pub fn change_speed(&mut self, step: i64, cx: &mut Context<Shell>) {
        let settings = cx.global_mut::<Settings>();
        settings.speed = settings.next_speed(step);
        let speed = settings.speed;
        let saved = settings.save();
        self.emulator.with(|machine| machine.speed_percent = speed);
        if let Err(message) = saved {
            self.message = Some(message);
        }
    }

    pub fn reset(&mut self) {
        self.emulator.with(|machine| machine.reset());
        self.message = Some("Reset".to_string());
    }

    pub fn save_screenshot(&mut self) {
        let path = timestamped("cebox", PNG_EXTENSION);
        let encoded = png::encode(&self.screen.pixels, LCD_WIDTH, LCD_HEIGHT);
        let result = path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&path, encoded));
        self.message = Some(match result {
            Ok(()) => saved_and_copied(&path),
            Err(error) => format!("Could not save the screenshot: {error}"),
        });
    }

    pub fn toggle_recording(&mut self, cx: &mut Context<Shell>) {
        if self.encoding.is_some() {
            self.message = Some("The last recording is still being written".to_string());
            return;
        }
        let format = cx.global::<Settings>().recording;
        let path = timestamped("cebox-recording", format.extension());
        let result = self
            .emulator
            .with(|machine| match machine.screen_recording.take() {
                Some(capture) => Ok(Some(capture.finish())),
                None => machine.start_screen_recording(format, path).map(|()| None),
            });
        self.message = Some(match result {
            Some(Ok(Some(encoding))) => {
                self.encoding = Some(encoding);
                "Writing the recording".to_string()
            }
            Some(Ok(None)) => format!("Recording the screen as {}", format.name()),
            Some(Err(message)) => message,
            None => "The emulator stopped".to_string(),
        });
    }

    pub fn poll_encoding(&mut self) {
        if !self
            .encoding
            .as_ref()
            .is_some_and(|encoding| encoding.is_finished())
        {
            return;
        }
        let Some(encoding) = self.encoding.take() else {
            return;
        };
        self.message = Some(match encoding.join() {
            Ok(Ok(path)) => saved_and_copied(&path),
            Ok(Err(message)) => format!("Could not save the recording: {message}"),
            Err(_) => "The recording writer crashed".to_string(),
        });
    }

    pub fn set_recording_format(&mut self, format: VideoFormat, cx: &mut Context<Shell>) {
        let settings = cx.global_mut::<Settings>();
        settings.recording = format;
        if let Err(message) = settings.save() {
            self.message = Some(message);
        }
    }

    pub fn open_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Shell>) {
        let (calculator_files, others): (Vec<PathBuf>, Vec<PathBuf>) = paths
            .iter()
            .cloned()
            .partition(|path| is_calculator_file(path));
        if !others.is_empty() {
            let result = files::open_paths(&self.emulator, &others);
            if result.is_ok() {
                for path in &others {
                    if has_extension(path, STATE_EXTENSION) || has_extension(path, ROM_EXTENSION) {
                        recent::add(path);
                        if let Some(name) = path.file_name() {
                            self.title = name.to_string_lossy().into_owned();
                        }
                    }
                }
            }
            self.report(result);
        }
        if !calculator_files.is_empty() {
            self.show_panel(Panel::Files, cx);
            self.transfers.update(cx, |transfers, cx| {
                transfers.add_and_send(&calculator_files);
                cx.notify();
            });
        }
    }
}
