use std::{fs, path::Path};

use cebox_core::{Calc, RAM_SIZE, coprocessor::FLASH_BYTES, flashfile, tifile};

use crate::emulator::Emulator;

const MAX_ROM_BYTES: u64 = 0x40_0000;
const MAX_STATE_BYTES: u64 = 0x80_0000;
const MAX_VARIABLE_FILE_BYTES: u64 = 0x40_0000;
const STATE_EXTENSION: &str = "cebox";
const ROM_EXTENSION: &str = "rom";
const FIRMWARE_EXTENSIONS: [&str; 2] = ["uf2", "bin"];
const MAX_FIRMWARE_BYTES: u64 = 2 * FLASH_BYTES as u64;
const VARIABLE_PREFIX: &str = "8x";
const FLASH_PREFIX: &str = "8e";

fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let size = fs::metadata(path)
        .map_err(|error| format!("could not read {}: {error}", path.display()))?
        .len();
    if size > limit {
        return Err(format!(
            "{} is {size} bytes, the limit is {limit} bytes",
            path.display()
        ));
    }
    fs::read(path).map_err(|error| format!("could not read {}: {error}", path.display()))
}

pub fn load_rom(emulator: &Emulator, path: &Path) -> Result<String, String> {
    let image = read_limited(path, MAX_ROM_BYTES)?;
    let calc = Calc::with_revision(&image, crate::settings::Settings::load().revision)
        .map_err(|error| format!("could not load {}: {error}", path.display()))?;
    emulator.with(|machine| machine.replace(calc));
    crate::remember_rom(path);
    Ok(format!("Loaded ROM {}", path.display()))
}

pub fn load_state(emulator: &Emulator, path: &Path) -> Result<String, String> {
    let bytes = read_limited(path, MAX_STATE_BYTES)?;
    let calc = Calc::load_state(&bytes)
        .map_err(|error| format!("could not load {}: {error}", path.display()))?;
    emulator.with(|machine| machine.replace(calc));
    Ok(format!("Loaded state {}", path.display()))
}

pub fn save_state(emulator: &Emulator, path: &Path) -> Result<String, String> {
    let bytes = emulator
        .with(|machine| machine.calc.save_state())
        .ok_or_else(|| "the emulator stopped".to_string())?;
    fs::write(path, bytes)
        .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    Ok(format!("Saved state {}", path.display()))
}

fn send_flash_file(emulator: &Emulator, path: &Path, bytes: &[u8]) -> Result<String, String> {
    let flash = flashfile::parse(bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    emulator
        .with(|machine| machine.calc.send_flash_file(&flash))
        .ok_or_else(|| "the emulator stopped".to_string())?
        .map_err(|error| format!("could not send: {error}"))?;
    Ok(format!("Sending {}", String::from_utf8_lossy(&flash.name)))
}

pub fn unplug_first(device: &str) -> String {
    format!("{device} is plugged into the USB port. Unplug it in the USB tab to send files.")
}

pub fn send_files(emulator: &Emulator, paths: &[impl AsRef<Path>]) -> Result<String, String> {
    if let Some(device) = emulator.with(|machine| machine.plugged_in()).flatten() {
        return Err(unplug_first(device));
    }
    let mut variables = Vec::new();
    for path in paths {
        let path = path.as_ref();
        let bytes = read_limited(path, MAX_VARIABLE_FILE_BYTES)?;
        if flashfile::is_flash_file(&bytes) {
            if paths.len() > 1 {
                return Err("send apps and OS files one at a time".to_string());
            }
            return send_flash_file(emulator, path, &bytes);
        }
        let parsed =
            tifile::parse(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
        variables.extend(parsed);
    }
    let count = variables.len();
    emulator
        .with(|machine| machine.calc.send_variables(&variables))
        .ok_or_else(|| "the emulator stopped".to_string())?
        .map_err(|error| format!("could not send: {error}"))?;
    Ok(format!(
        "Sending {count} variable{}",
        if count == 1 { "" } else { "s" }
    ))
}

pub fn export_rom(emulator: &Emulator, path: &Path) -> Result<String, String> {
    let bytes = emulator
        .with(|machine| machine.calc.flash.data.clone())
        .ok_or_else(|| "the emulator stopped".to_string())?;
    fs::write(path, bytes)
        .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    Ok(format!("Exported ROM {}", path.display()))
}

pub fn export_ram(emulator: &Emulator, path: &Path) -> Result<String, String> {
    let bytes = emulator
        .with(|machine| machine.calc.ram.clone())
        .ok_or_else(|| "the emulator stopped".to_string())?;
    fs::write(path, bytes)
        .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    Ok(format!("Exported RAM {}", path.display()))
}

pub fn import_ram(emulator: &Emulator, path: &Path) -> Result<String, String> {
    let bytes = read_limited(path, RAM_SIZE as u64)?;
    if bytes.len() != RAM_SIZE {
        return Err(format!(
            "{} is {} bytes, a RAM image is {RAM_SIZE} bytes",
            path.display(),
            bytes.len()
        ));
    }
    emulator
        .with(|machine| machine.calc.ram.copy_from_slice(&bytes))
        .ok_or_else(|| "the emulator stopped".to_string())?;
    Ok(format!("Imported RAM {}", path.display()))
}

pub fn load_arm_firmware(emulator: &Emulator, path: &Path) -> Result<String, String> {
    let image = read_limited(path, MAX_FIRMWARE_BYTES)?;
    emulator
        .with(|machine| machine.calc.load_arm_firmware(&image))
        .ok_or_else(|| "the emulator stopped".to_string())?
        .map_err(|error| format!("could not load {}: {error}", path.display()))?;
    Ok(format!("Loaded coprocessor firmware {}", path.display()))
}

pub fn open_paths(emulator: &Emulator, paths: &[impl AsRef<Path>]) -> Result<String, String> {
    let mut variable_files = Vec::new();
    let mut message = String::new();
    for path in paths {
        let path = path.as_ref();
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if extension == ROM_EXTENSION {
            message = load_rom(emulator, path)?;
        } else if extension == STATE_EXTENSION {
            message = load_state(emulator, path)?;
        } else if FIRMWARE_EXTENSIONS.contains(&extension.as_str()) {
            message = load_arm_firmware(emulator, path)?;
        } else if extension.starts_with(VARIABLE_PREFIX) || extension.starts_with(FLASH_PREFIX) {
            variable_files.push(path.to_path_buf());
        } else {
            return Err(format!(
                "{} is not a ROM (.rom), a state (.cebox), coprocessor firmware (.uf2, .bin) or a calculator file (.8xp, .8xv, .8ek, .8eu...)",
                path.display()
            ));
        }
    }
    if variable_files.is_empty() {
        Ok(message)
    } else {
        send_files(emulator, &variable_files)
    }
}
