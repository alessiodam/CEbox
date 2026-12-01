#![no_main]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
    sync::OnceLock,
};

use cebox::storage::FolderStorage;
use cebox_core::peripherals::{BLOCK_SIZE, BlockStorage};
use libfuzzer_sys::fuzz_target;

const SECTORS: u32 = 70_000;
const PARTITION_START: u32 = 2048;
const SECTORS_PER_CLUSTER: usize = 13;
const RESERVED_SECTORS: usize = 14;
const FAT_COPIES: usize = 16;
const SECTORS_PER_FAT: usize = 36;
const STEP_SIZE: usize = 2 + BLOCK_SIZE;
const DATA_REGION_FLAG: u16 = 0x8000;
const OFFSET_MASK: u16 = 0x7FFF;

fn sandbox() -> &'static Path {
    static SANDBOX: OnceLock<PathBuf> = OnceLock::new();
    SANDBOX.get_or_init(|| {
        let path = env::temp_dir().join(format!("cebox-fuzz-fat-{}", process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("the fuzz sandbox can be created");
        path
    })
}

fn little(block: &[u8; BLOCK_SIZE], at: usize, width: usize) -> u32 {
    block[at..at + width]
        .iter()
        .rev()
        .fold(0, |value, &byte| value << 8 | u32::from(byte))
}

fn regions(storage: &mut FolderStorage) -> (u32, u32) {
    let mut boot = [0; BLOCK_SIZE];
    assert!(storage.read(PARTITION_START, &mut boot));
    let reserved = little(&boot, RESERVED_SECTORS, 2);
    let copies = u32::from(boot[FAT_COPIES]);
    let per_fat = little(&boot, SECTORS_PER_FAT, 4);
    assert!(boot[SECTORS_PER_CLUSTER] > 0);
    let fat = PARTITION_START + reserved;
    (fat, fat + copies * per_fat)
}

fn entries(path: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(path)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

fuzz_target!(|data: &[u8]| {
    let sandbox = sandbox();
    let root = sandbox.join("disk");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("Programs")).expect("the disk folder can be created");
    fs::write(root.join("HELLO.TXT"), b"hello").expect("a host file can be written");
    fs::write(root.join("Programs/Long Name.8xp"), [7; 600]).expect("a host file can be written");
    let mut storage = FolderStorage::open(&root, SECTORS).expect("the folder opens");
    let (fat, data_start) = regions(&mut storage);
    for step in data.as_chunks::<STEP_SIZE>().0 {
        let selector = u16::from_le_bytes([step[0], step[1]]);
        let base = if selector & DATA_REGION_FLAG != 0 {
            data_start
        } else {
            fat
        };
        let block: &[u8; BLOCK_SIZE] = step[2..].try_into().expect("steps hold one block");
        let _ = storage.write(base + u32::from(selector & OFFSET_MASK), block);
    }
    storage.flush();
    drop(storage);
    assert_eq!(entries(sandbox), std::slice::from_ref(&root));
});
