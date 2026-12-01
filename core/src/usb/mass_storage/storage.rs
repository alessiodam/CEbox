use std::{
    fmt::Debug,
    sync::{Arc, Mutex},
};

use crate::usb::mass_storage::BLOCK_SIZE;

pub trait BlockStorage: Debug + Send {
    fn block_count(&self) -> u32;
    fn read(&mut self, lba: u32, block: &mut [u8; BLOCK_SIZE]) -> bool;
    fn write(&mut self, lba: u32, block: &[u8; BLOCK_SIZE]) -> bool;
    fn writable(&self) -> bool;
    fn flush(&mut self) {}
}

pub type SharedStorage = Arc<Mutex<Box<dyn BlockStorage>>>;

#[derive(Debug)]
pub struct MemoryStorage {
    pub blocks: Vec<u8>,
}

fn block_range(lba: u32) -> std::ops::Range<usize> {
    usize::try_from(lba)
        .ok()
        .and_then(|lba| lba.checked_mul(BLOCK_SIZE))
        .and_then(|start| Some(start..start.checked_add(BLOCK_SIZE)?))
        .unwrap_or(usize::MAX..usize::MAX)
}

impl BlockStorage for MemoryStorage {
    fn block_count(&self) -> u32 {
        (self.blocks.len() / BLOCK_SIZE) as u32
    }

    fn read(&mut self, lba: u32, block: &mut [u8; BLOCK_SIZE]) -> bool {
        match self.blocks.get(block_range(lba)) {
            Some(source) => {
                block.copy_from_slice(source);
                true
            }
            None => false,
        }
    }

    fn write(&mut self, lba: u32, block: &[u8; BLOCK_SIZE]) -> bool {
        match self.blocks.get_mut(block_range(lba)) {
            Some(target) => {
                target.copy_from_slice(block);
                true
            }
            None => false,
        }
    }

    fn writable(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_blocks_read_back_and_reject_out_of_range_addresses() {
        let mut storage = MemoryStorage {
            blocks: vec![0; 2 * BLOCK_SIZE + 7],
        };
        assert_eq!(storage.block_count(), 2);
        assert!(storage.write(1, &[9; BLOCK_SIZE]));
        let mut block = [0; BLOCK_SIZE];
        assert!(storage.read(1, &mut block));
        assert_eq!(block, [9; BLOCK_SIZE]);
        for lba in [2, 3, u32::MAX / BLOCK_SIZE as u32, u32::MAX] {
            assert!(!storage.read(lba, &mut block), "read {lba}");
            assert!(!storage.write(lba, &block), "write {lba}");
        }
    }
}
