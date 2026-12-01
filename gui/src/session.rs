use std::{fs, path::PathBuf};

use crate::{emulator::Emulator, files, settings::Settings};

const PARTIAL_EXTENSION: &str = "partial";

pub fn path() -> Option<PathBuf> {
    crate::projects::active_autosave()
}

pub fn saved() -> Option<PathBuf> {
    path().filter(|path| path.is_file())
}

pub fn save(emulator: &Emulator) -> Result<(), String> {
    let target = path().ok_or_else(|| "no config folder: HOME is not set".to_string())?;
    let partial = target.with_extension(PARTIAL_EXTENSION);
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)
            .map_err(|error| format!("could not create {}: {error}", folder.display()))?;
    }
    files::save_state(emulator, &partial)?;
    fs::rename(&partial, &target)
        .map_err(|error| format!("could not write {}: {error}", target.display()))
}

pub fn save_on_exit(emulator: &Emulator) {
    emulator.with(|machine| machine.flush_storage());
    if !Settings::load().restore {
        return;
    }
    if let Err(message) = save(emulator) {
        eprintln!("could not save the session: {message}");
    }
}

pub fn discard() -> Result<(), String> {
    match saved() {
        Some(path) => fs::remove_file(&path)
            .map_err(|error| format!("could not delete {}: {error}", path.display())),
        None => Ok(()),
    }
}

pub fn start_fresh(emulator: &Emulator) -> Result<String, String> {
    let rom = crate::startup_rom()
        .ok_or_else(|| "no ROM to start from: open one or pick one in Settings".to_string())?;
    files::load_rom(emulator, &rom)?;
    discard()?;
    Ok(format!("Started fresh from {}", rom.display()))
}
