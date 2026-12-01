mod flush;
mod geometry;
mod names;
mod tree;

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use cebox_core::peripherals::{BLOCK_SIZE, BlockStorage};

use crate::storage::folder::{
    geometry::{
        BACKUP_BOOT_SECTOR, BACKUP_FSINFO_SECTOR, BAD_CLUSTER, END_OF_CHAIN, ENTRIES_PER_SECTOR,
        FIRST_CLUSTER, FSINFO_SECTOR, Geometry, MEDIA_ENTRY, PARTITION_START,
    },
    tree::{LABEL, Tree},
};

pub const DEFAULT_SECTORS: u32 = 8 * 1024 * 1024;
const MAX_OVERLAY_BLOCKS: usize = 1024 * 1024;

#[derive(Debug)]
pub struct FolderStorage {
    geometry: Geometry,
    tree: Tree,
    overlay: HashMap<u32, Box<[u8; BLOCK_SIZE]>>,
    directory_cache: Option<(usize, Vec<u8>)>,
    open: Option<(usize, File)>,
    pub report: Vec<String>,
}

impl FolderStorage {
    pub fn open(root: &Path, sectors: u32) -> Result<FolderStorage, String> {
        let root = fs::canonicalize(root)
            .map_err(|error| format!("could not open {}: {error}", root.display()))?;
        if !root.is_dir() {
            return Err(format!("{} is not a folder", root.display()));
        }
        let geometry = Geometry::new(sectors)
            .ok_or_else(|| "the virtual disk is too small for FAT32".to_string())?;
        let tree = Tree::scan(&root, &geometry)?;
        let report = tree.skipped.clone();
        Ok(FolderStorage {
            geometry,
            tree,
            overlay: HashMap::new(),
            directory_cache: None,
            open: None,
            report,
        })
    }

    fn fat_sector(&self, index: u32, block: &mut [u8; BLOCK_SIZE]) {
        let limit = self.geometry.clusters + FIRST_CLUSTER;
        for slot in 0..ENTRIES_PER_SECTOR {
            let cluster = index * ENTRIES_PER_SECTOR + slot;
            let value = match cluster {
                0 => MEDIA_ENTRY,
                1 => END_OF_CHAIN,
                _ if cluster >= limit => BAD_CLUSTER,
                _ => match self.tree.owner(cluster) {
                    Some((node, offset)) if offset + 1 == self.tree.nodes[node].count => {
                        END_OF_CHAIN
                    }
                    Some(_) => cluster + 1,
                    None => 0,
                },
            };
            let at = slot as usize * 4;
            block[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
    }

    fn file_sector(&mut self, node: usize, offset: u64, block: &mut [u8; BLOCK_SIZE]) -> bool {
        let entry = &self.tree.nodes[node];
        if entry.released {
            return true;
        }
        if offset >= entry.len {
            return true;
        }
        if self.open.as_ref().is_none_or(|(open, _)| *open != node) {
            let current = fs::metadata(&entry.host);
            let unchanged = current.as_ref().is_ok_and(|metadata| {
                metadata.len() == entry.len && metadata.modified().ok() == entry.modified
            });
            if !unchanged {
                return false;
            }
            let Ok(file) = File::open(&entry.host) else {
                return false;
            };
            self.open = Some((node, file));
        }
        let Some((_, file)) = self.open.as_mut() else {
            return false;
        };
        if file.seek(SeekFrom::Start(offset)).is_err() {
            return false;
        }
        let mut filled = 0;
        while filled < BLOCK_SIZE {
            match file.read(&mut block[filled..]) {
                Ok(0) => break,
                Ok(count) => filled += count,
                Err(_) => return false,
            }
        }
        true
    }

    fn synthesize(&mut self, lba: u32, block: &mut [u8; BLOCK_SIZE]) -> bool {
        block.fill(0);
        if lba == 0 {
            *block = self.geometry.master_boot_record();
            return true;
        }
        let Some(relative) = lba.checked_sub(PARTITION_START) else {
            return true;
        };
        match relative {
            0 | BACKUP_BOOT_SECTOR => *block = self.geometry.boot_sector(&LABEL),
            FSINFO_SECTOR | BACKUP_FSINFO_SECTOR => *block = self.geometry.fsinfo(),
            _ => {}
        }
        if lba < self.geometry.fat_start() {
            return true;
        }
        if lba < self.geometry.data_start() {
            let index = (lba - self.geometry.fat_start()) % self.geometry.fat_sectors;
            self.fat_sector(index, block);
            return true;
        }
        let Some((cluster, sector)) = self.geometry.cluster_of(lba) else {
            return true;
        };
        let Some((node, offset)) = self.tree.owner(cluster) else {
            return true;
        };
        let position = (u64::from(offset) * u64::from(self.geometry.per_cluster)
            + u64::from(sector))
            * BLOCK_SIZE as u64;
        if self.tree.nodes[node].directory {
            if self
                .directory_cache
                .as_ref()
                .is_none_or(|(cached, _)| *cached != node)
            {
                let bytes = self
                    .tree
                    .directory_bytes(node, self.geometry.cluster_bytes());
                self.directory_cache = Some((node, bytes));
            }
            if let Some((_, bytes)) = &self.directory_cache {
                let start = position as usize;
                if let Some(source) = bytes.get(start..start + BLOCK_SIZE) {
                    block.copy_from_slice(source);
                }
            }
            return true;
        }
        self.file_sector(node, position, block)
    }

    fn sector(&mut self, lba: u32) -> [u8; BLOCK_SIZE] {
        let mut block = [0; BLOCK_SIZE];
        if !BlockStorage::read(self, lba, &mut block) {
            block.fill(0);
        }
        block
    }
}

impl BlockStorage for FolderStorage {
    fn block_count(&self) -> u32 {
        self.geometry.total
    }

    fn read(&mut self, lba: u32, block: &mut [u8; BLOCK_SIZE]) -> bool {
        if lba >= self.geometry.total {
            return false;
        }
        if let Some(saved) = self.overlay.get(&lba) {
            block.copy_from_slice(&saved[..]);
            return true;
        }
        self.synthesize(lba, block)
    }

    fn write(&mut self, lba: u32, block: &[u8; BLOCK_SIZE]) -> bool {
        if lba >= self.geometry.total
            || (self.overlay.len() >= MAX_OVERLAY_BLOCKS && !self.overlay.contains_key(&lba))
        {
            return false;
        }
        self.overlay.insert(lba, Box::new(*block));
        if lba == PARTITION_START {
            self.flush();
        }
        true
    }

    fn writable(&self) -> bool {
        true
    }

    fn flush(&mut self) {
        flush::apply(self);
        self.open = None;
        self.directory_cache = None;
    }
}
