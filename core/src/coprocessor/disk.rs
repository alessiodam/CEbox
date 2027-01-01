use crate::coprocessor::{FLASH_BYTES, bootloader::APPLICATION_START, image};

pub const SECTOR_BYTES: usize = 512;
pub const DISK_SECTORS: u32 = 8000;

const SECTORS_PER_TABLE: u32 = 32;
const TABLE_COPIES: u32 = 2;
const ROOT_ENTRIES: u16 = 64;
const ROOT_SECTORS: u32 = 4;
const FIRST_ROOT_SECTOR: u32 = 1 + TABLE_COPIES * SECTORS_PER_TABLE;
const FIRST_DATA_SECTOR: u32 = FIRST_ROOT_SECTOR + ROOT_SECTORS;
const MEDIA: u8 = 0xF8;
const VOLUME_SERIAL: u32 = 0x0042_0042;
const VOLUME_NAME: &[u8; 11] = b"TIBOOTPYOB ";
const VOLUME_ATTRIBUTES: u8 = 0x28;
const ENTRY_BYTES: usize = 32;
const ENTRIES_PER_TABLE_SECTOR: u32 = 256;
const END_OF_CHAIN: u16 = 0xFFFF;
const FILE_DATE: u16 = 0x4D99;
const FIRST_IMAGE_CLUSTER: u32 = 4;
const IMAGE_CLUSTERS: u32 = (FLASH_BYTES / image::PAYLOAD_BYTES) as u32;
const INFORMATION: &[u8] =
    b"UF2 Bootloader CEbox\r\nModel: TI-Python compatible\r\nBoard-ID: CEbox\r\n";
const INDEX: &[u8] = b"<!doctype html>\n<html><body>CEbox coprocessor bootloader</body></html>\n";

struct DirectoryEntry {
    name: &'static [u8; 11],
    attributes: u8,
    cluster: u16,
    size: u32,
}

const ROOT_DIRECTORY: [DirectoryEntry; 4] = [
    DirectoryEntry {
        name: VOLUME_NAME,
        attributes: VOLUME_ATTRIBUTES,
        cluster: 0,
        size: 0,
    },
    DirectoryEntry {
        name: b"INFO_UF2TXT",
        attributes: 0,
        cluster: 2,
        size: INFORMATION.len() as u32,
    },
    DirectoryEntry {
        name: b"INDEX   HTM",
        attributes: 0,
        cluster: 3,
        size: INDEX.len() as u32,
    },
    DirectoryEntry {
        name: b"CURRENT UF2",
        attributes: 0,
        cluster: FIRST_IMAGE_CLUSTER as u16,
        size: (FLASH_BYTES * 2) as u32,
    },
];

fn put(sector: &mut [u8], offset: usize, bytes: &[u8]) {
    sector[offset..offset + bytes.len()].copy_from_slice(bytes);
}

fn boot_sector(sector: &mut [u8]) {
    put(sector, 0, &[0xEB, 0xFE, 0x90]);
    put(sector, 3, b"MSDOS5.0");
    put(sector, 11, &(SECTOR_BYTES as u16).to_le_bytes());
    sector[13] = 1;
    put(sector, 14, &1u16.to_le_bytes());
    sector[16] = TABLE_COPIES as u8;
    put(sector, 17, &ROOT_ENTRIES.to_le_bytes());
    put(sector, 19, &(DISK_SECTORS as u16 - 2).to_le_bytes());
    sector[21] = MEDIA;
    put(sector, 22, &(SECTORS_PER_TABLE as u16).to_le_bytes());
    put(sector, 24, &1u16.to_le_bytes());
    put(sector, 26, &1u16.to_le_bytes());
    sector[38] = 0x29;
    put(sector, 39, &VOLUME_SERIAL.to_le_bytes());
    put(sector, 43, VOLUME_NAME);
    put(sector, 54, b"FAT16   ");
    put(sector, 510, &[0x55, 0xAA]);
}

fn table_sector(index: u32, sector: &mut [u8]) {
    for slot in 0..ENTRIES_PER_TABLE_SECTOR {
        let cluster = index * ENTRIES_PER_TABLE_SECTOR + slot;
        let last = FIRST_IMAGE_CLUSTER + IMAGE_CLUSTERS - 1;
        let next = match cluster {
            0 => 0xFF00 | u16::from(MEDIA),
            1..FIRST_IMAGE_CLUSTER => END_OF_CHAIN,
            _ if cluster < last => cluster as u16 + 1,
            _ if cluster == last => END_OF_CHAIN,
            _ => 0,
        };
        put(sector, slot as usize * 2, &next.to_le_bytes());
    }
}

fn root_sector(sector: &mut [u8]) {
    for (index, entry) in ROOT_DIRECTORY.iter().enumerate() {
        let start = index * ENTRY_BYTES;
        put(sector, start, entry.name);
        sector[start + 11] = entry.attributes;
        put(sector, start + 16, &FILE_DATE.to_le_bytes());
        put(sector, start + 24, &FILE_DATE.to_le_bytes());
        put(sector, start + 26, &entry.cluster.to_le_bytes());
        put(sector, start + 28, &entry.size.to_le_bytes());
    }
}

pub fn read_sector(index: u32) -> Vec<u8> {
    let mut sector = vec![0; SECTOR_BYTES];
    match index {
        0 => boot_sector(&mut sector),
        1..FIRST_ROOT_SECTOR => table_sector((index - 1) % SECTORS_PER_TABLE, &mut sector),
        FIRST_ROOT_SECTOR => root_sector(&mut sector),
        _ if index < FIRST_DATA_SECTOR => {}
        _ => match index - FIRST_DATA_SECTOR {
            0 => put(&mut sector, 0, INFORMATION),
            1 => put(&mut sector, 0, INDEX),
            file if file - 2 < IMAGE_CLUSTERS => {
                let block = file - 2;
                let hidden = [0xFF; image::PAYLOAD_BYTES];
                sector = image::block(0, block, IMAGE_CLUSTERS, &hidden);
            }
            _ => {}
        },
    }
    sector
}

const _: () = assert!((APPLICATION_START as usize).is_multiple_of(image::PAYLOAD_BYTES));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_information_file_is_found_through_the_directory() {
        let boot = read_sector(0);
        assert_eq!(boot[510..], [0x55, 0xAA]);
        let root = read_sector(FIRST_ROOT_SECTOR);
        let entry = root
            .chunks(ENTRY_BYTES)
            .find(|entry| entry.starts_with(b"INFO_UF2TXT"))
            .unwrap();
        let cluster = u32::from(entry[26]);
        let file = read_sector(FIRST_DATA_SECTOR + cluster - 2);
        assert!(file.starts_with(b"UF2 Bootloader"));
    }

    #[test]
    fn every_sector_number_is_answered() {
        for index in (0..DISK_SECTORS + 10).chain([u32::MAX]) {
            assert_eq!(read_sector(index).len(), SECTOR_BYTES);
        }
    }
}
