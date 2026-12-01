use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

use cebox_core::peripherals::{BLOCK_SIZE, BlockStorage};

const MAX_BLOCKS: u64 = u32::MAX as u64;

#[derive(Debug)]
pub struct ImageStorage {
    file: File,
    blocks: u32,
    writable: bool,
    overlay: BTreeMap<u32, Box<[u8; BLOCK_SIZE]>>,
}

impl ImageStorage {
    pub fn open(path: &Path) -> Result<ImageStorage, String> {
        let (file, writable) = match OpenOptions::new().read(true).write(true).open(path) {
            Ok(file) => (file, true),
            Err(_) => (
                File::open(path)
                    .map_err(|error| format!("could not open {}: {error}", path.display()))?,
                false,
            ),
        };
        let size = file
            .metadata()
            .map_err(|error| format!("could not read {}: {error}", path.display()))?
            .len();
        if size == 0 || size % BLOCK_SIZE as u64 != 0 || size / BLOCK_SIZE as u64 > MAX_BLOCKS {
            return Err(format!(
                "{} is {size} bytes, a disk image is a non-zero multiple of {BLOCK_SIZE} bytes up to 2 TiB",
                path.display()
            ));
        }
        Ok(ImageStorage {
            file,
            blocks: (size / BLOCK_SIZE as u64) as u32,
            writable,
            overlay: BTreeMap::new(),
        })
    }

    fn seek(&mut self, lba: u32) -> bool {
        lba < self.blocks
            && self
                .file
                .seek(SeekFrom::Start(u64::from(lba) * BLOCK_SIZE as u64))
                .is_ok()
    }
}

impl BlockStorage for ImageStorage {
    fn block_count(&self) -> u32 {
        self.blocks
    }

    fn read(&mut self, lba: u32, block: &mut [u8; BLOCK_SIZE]) -> bool {
        if let Some(saved) = self.overlay.get(&lba) {
            block.copy_from_slice(&saved[..]);
            return true;
        }
        self.seek(lba) && self.file.read_exact(block).is_ok()
    }

    fn write(&mut self, lba: u32, block: &[u8; BLOCK_SIZE]) -> bool {
        if lba >= self.blocks {
            return false;
        }
        if !self.writable {
            self.overlay.insert(lba, Box::new(*block));
            return true;
        }
        self.seek(lba) && self.file.write_all(block).is_ok()
    }

    fn writable(&self) -> bool {
        true
    }

    fn flush(&mut self) {
        let _ = self.file.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_round_trip_through_the_file_and_bad_sizes_are_refused() {
        let folder = std::env::temp_dir().join(format!("cebox-image-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("disk.img");
        std::fs::write(&path, vec![0; 4 * BLOCK_SIZE]).unwrap();
        let mut image = ImageStorage::open(&path).unwrap();
        assert_eq!(image.block_count(), 4);
        let block = [0x5A; BLOCK_SIZE];
        assert!(image.write(2, &block));
        assert!(!image.write(4, &block));
        let mut back = [0; BLOCK_SIZE];
        assert!(image.read(2, &mut back));
        assert_eq!(back, block);
        assert!(!image.read(9, &mut back));
        std::fs::write(&path, vec![0; 100]).unwrap();
        assert!(ImageStorage::open(&path).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
