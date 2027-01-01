use std::{
    env, fs,
    path::{Path, PathBuf},
};

use gpui::Global;

use cebox_core::Revision;

use crate::{capture::VideoFormat, keymap::Preset};

const CONFIG_FOLDER: &str = "cebox";
const SETTINGS_FILE: &str = "settings";
pub const MIN_SPEED: u32 = 25;
pub const MAX_SPEED: u32 = 1000;
pub const SPEED_STEPS: [u32; 9] = [25, 50, 75, 100, 150, 200, 300, 500, 1000];
pub const DEFAULT_SPEED: u32 = 100;
pub const MAX_BATTERY: u8 = 5;
pub const MAX_RESPONSE_MS: u32 = 200;
pub const RESPONSE_CHOICES: [u32; 4] = [0, 8, 16, 33];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsbDevice {
    None,
    Ethernet,
    WifiBridge,
    Disk(PathBuf),
    Folder(PathBuf),
    Passthrough(String),
}

impl UsbDevice {
    pub fn name(&self) -> String {
        match self {
            UsbDevice::None => "none".to_string(),
            UsbDevice::Ethernet => "ethernet".to_string(),
            UsbDevice::WifiBridge => "wifi".to_string(),
            UsbDevice::Disk(path) => format!("disk:{}", path.display()),
            UsbDevice::Folder(path) => format!("folder:{}", path.display()),
            UsbDevice::Passthrough(device) => format!("passthrough:{device}"),
        }
    }

    fn from_name(name: &str) -> UsbDevice {
        match name.split_once(':') {
            Some(("disk", path)) if !path.is_empty() => UsbDevice::Disk(PathBuf::from(path)),
            Some(("folder", path)) if !path.is_empty() => UsbDevice::Folder(PathBuf::from(path)),
            Some(("passthrough", device)) if !device.is_empty() => {
                UsbDevice::Passthrough(device.to_string())
            }
            _ => match name {
                "ethernet" => UsbDevice::Ethernet,
                "wifi" => UsbDevice::WifiBridge,
                _ => UsbDevice::None,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub keymap: Preset,
    pub battery: u8,
    pub speed: u32,
    pub rom: Option<PathBuf>,
    pub recording: VideoFormat,
    pub ghosting: bool,
    pub response_ms: u32,
    pub dma: bool,
    pub revision: Option<Revision>,
    pub restore: bool,
    pub usb: UsbDevice,
}

impl Global for Settings {}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            keymap: Preset::Cemu,
            battery: MAX_BATTERY,
            speed: DEFAULT_SPEED,
            rom: None,
            recording: VideoFormat::Gif,
            ghosting: true,
            response_ms: 0,
            dma: true,
            revision: None,
            restore: true,
            usb: UsbDevice::None,
        }
    }
}

pub fn revision_name(revision: Option<Revision>) -> &'static str {
    match revision {
        None => "auto",
        Some(Revision::PreA) => "pre-a",
        Some(Revision::I) => "i",
        Some(Revision::M) => "m",
    }
}

pub fn config_path(name: &str) -> Option<PathBuf> {
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join(CONFIG_FOLDER).join(name))
}

pub fn write_config(name: &str, text: &str) -> Result<(), String> {
    let path = config_path(name).ok_or_else(|| "no config folder: HOME is not set".to_string())?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)
            .map_err(|error| format!("could not create {}: {error}", folder.display()))?;
    }
    fs::write(&path, text).map_err(|error| format!("could not write {}: {error}", path.display()))
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let mut settings = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "keymap" => settings.keymap = Preset::from_name(value).unwrap_or_default(),
                "battery" => {
                    if let Ok(level) = value.parse::<u8>() {
                        settings.battery = level.min(MAX_BATTERY);
                    }
                }
                "speed" => {
                    if let Ok(speed) = value.parse::<u32>() {
                        settings.speed = speed.clamp(MIN_SPEED, MAX_SPEED);
                    }
                }
                "rom" if !value.is_empty() => settings.rom = Some(PathBuf::from(value)),
                "ghosting" => settings.ghosting = value != "0",
                "response" => {
                    settings.response_ms = value
                        .parse::<u32>()
                        .map_or(0, |milliseconds| milliseconds.min(MAX_RESPONSE_MS))
                }
                "dma" => settings.dma = value != "0",
                "revision" => settings.revision = Revision::from_name(value),
                "restore" => settings.restore = value != "0",
                "usb" => settings.usb = UsbDevice::from_name(value),
                "recording" => {
                    settings.recording = VideoFormat::from_name(value).unwrap_or(VideoFormat::Gif)
                }
                _ => {}
            }
        }
        settings
    }

    pub fn to_text(&self) -> String {
        let rom = self.rom.as_deref().map(Path::to_string_lossy);
        format!(
            "keymap={}\nbattery={}\nspeed={}\nrom={}\nrecording={}\nghosting={}\nresponse={}\ndma={}\nrevision={}\nrestore={}\nusb={}\n",
            self.keymap.name(),
            self.battery,
            self.speed,
            rom.unwrap_or_default(),
            self.recording.extension(),
            u8::from(self.ghosting),
            self.response_ms,
            u8::from(self.dma),
            revision_name(self.revision),
            u8::from(self.restore),
            self.usb.name()
        )
    }

    pub fn next_speed(&self, direction: i64) -> u32 {
        let next = if direction > 0 {
            SPEED_STEPS.iter().find(|step| **step > self.speed)
        } else {
            SPEED_STEPS.iter().rev().find(|step| **step < self.speed)
        };
        next.copied().unwrap_or(self.speed)
    }

    pub fn load() -> Settings {
        config_path(SETTINGS_FILE)
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| Settings::parse(&text))
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        write_config(SETTINGS_FILE, &self.to_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_steps_move_to_the_next_preset_and_stop_at_the_ends() {
        let mut settings = Settings::default();
        assert_eq!(settings.next_speed(1), 150);
        assert_eq!(settings.next_speed(-1), 75);
        settings.speed = 120;
        assert_eq!(settings.next_speed(1), 150);
        assert_eq!(settings.next_speed(-1), 100);
        settings.speed = MAX_SPEED;
        assert_eq!(settings.next_speed(1), MAX_SPEED);
        settings.speed = MIN_SPEED;
        assert_eq!(settings.next_speed(-1), MIN_SPEED);
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let settings = Settings {
            keymap: Preset::Wabbitemu,
            battery: 2,
            speed: 250,
            rom: Some(PathBuf::from("/roms/os.rom")),
            recording: VideoFormat::Mp4,
            ghosting: false,
            response_ms: 16,
            dma: false,
            revision: Some(Revision::PreA),
            restore: false,
            usb: UsbDevice::Folder(PathBuf::from("/home/someone/shared")),
        };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
    }

    #[test]
    fn bad_values_fall_back_or_clamp() {
        let settings = Settings::parse("keymap=nope\nbattery=9\nspeed=1\ngarbage\nrom=\n");
        assert_eq!(settings.keymap, Preset::Cemu);
        assert_eq!(settings.battery, MAX_BATTERY);
        assert_eq!(settings.speed, MIN_SPEED);
        assert_eq!(settings.rom, None);
    }
}
