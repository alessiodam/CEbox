mod folder;
mod image;

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use cebox_core::peripherals::{BlockStorage, MassStorage};

pub use folder::{DEFAULT_SECTORS, FolderStorage};
pub use image::ImageStorage;

pub fn image_disk(path: &Path) -> Result<MassStorage, String> {
    let storage: Box<dyn BlockStorage> = Box::new(ImageStorage::open(path)?);
    Ok(MassStorage::new(Arc::new(Mutex::new(storage))))
}

pub fn folder_disk(path: &Path) -> Result<(MassStorage, Vec<String>), String> {
    let storage = FolderStorage::open(path, DEFAULT_SECTORS)?;
    let report = storage.report.clone();
    let storage: Box<dyn BlockStorage> = Box::new(storage);
    Ok((MassStorage::new(Arc::new(Mutex::new(storage))), report))
}
