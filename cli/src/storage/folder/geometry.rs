use cebox_core::peripherals::BLOCK_SIZE;

pub const PARTITION_START: u32 = 2048;
pub const RESERVED_SECTORS: u32 = 32;
pub const FAT_COPIES: u32 = 2;
pub const ROOT_CLUSTER: u32 = 2;
pub const FIRST_CLUSTER: u32 = 2;
pub const FSINFO_SECTOR: u32 = 1;
pub const BACKUP_BOOT_SECTOR: u32 = 6;
pub const BACKUP_FSINFO_SECTOR: u32 = 7;
pub const ENTRIES_PER_SECTOR: u32 = (BLOCK_SIZE / 4) as u32;
pub const END_OF_CHAIN: u32 = 0x0FFF_FFFF;
pub const BAD_CLUSTER: u32 = 0x0FFF_FFF7;
pub const MEDIA_ENTRY: u32 = 0x0FFF_FFF8;
pub const ENTRY_MASK: u32 = 0x0FFF_FFFF;
const MIN_FAT32_CLUSTERS: u32 = 65_525;
const MAX_SECTORS_PER_CLUSTER: u32 = 128;
const PARTITION_TYPE_FAT32_LBA: u8 = 0x0C;
const MEDIA_FIXED: u8 = 0xF8;
const BOOT_SIGNATURE: [u8; 2] = [0x55, 0xAA];
const EXTENDED_BOOT_SIGNATURE: u8 = 0x29;
const FSINFO_LEAD: [u8; 4] = *b"RRaA";
const FSINFO_STRUCT: [u8; 4] = *b"rrAa";
const UNKNOWN_FREE: u32 = 0xFFFF_FFFF;
const VOLUME_SERIAL: u32 = 0xCEB0_0001;
const SECTORS_PER_TRACK: u16 = 63;
const HEADS: u16 = 255;
const PARTITION_ENTRY: usize = 446;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub total: u32,
    pub per_cluster: u32,
    pub fat_sectors: u32,
    pub clusters: u32,
}

fn le16(block: &mut [u8], at: usize, value: u16) {
    block[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn le32(block: &mut [u8], at: usize, value: u32) {
    block[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

impl Geometry {
    pub fn new(total: u32) -> Option<Geometry> {
        let partition = total.checked_sub(PARTITION_START)?;
        let mut per_cluster = MAX_SECTORS_PER_CLUSTER;
        while per_cluster >= 1 {
            let mut fat_sectors = 1;
            for _ in 0..8 {
                let data = partition.checked_sub(RESERVED_SECTORS + FAT_COPIES * fat_sectors)?;
                let clusters = data / per_cluster;
                fat_sectors = (clusters + FIRST_CLUSTER).div_ceil(ENTRIES_PER_SECTOR);
            }
            let data = partition.checked_sub(RESERVED_SECTORS + FAT_COPIES * fat_sectors)?;
            let clusters = data / per_cluster;
            if clusters >= MIN_FAT32_CLUSTERS {
                return Some(Geometry {
                    total,
                    per_cluster,
                    fat_sectors,
                    clusters,
                });
            }
            per_cluster /= 2;
        }
        None
    }

    pub fn fat_start(&self) -> u32 {
        PARTITION_START + RESERVED_SECTORS
    }

    pub fn data_start(&self) -> u32 {
        self.fat_start() + FAT_COPIES * self.fat_sectors
    }

    pub fn cluster_bytes(&self) -> usize {
        self.per_cluster as usize * BLOCK_SIZE
    }

    pub fn cluster_of(&self, sector: u32) -> Option<(u32, u32)> {
        let offset = sector.checked_sub(self.data_start())?;
        let cluster = FIRST_CLUSTER + offset / self.per_cluster;
        (cluster < self.clusters + FIRST_CLUSTER).then_some((cluster, offset % self.per_cluster))
    }

    pub fn first_sector(&self, cluster: u32) -> u32 {
        self.data_start() + (cluster - FIRST_CLUSTER) * self.per_cluster
    }

    pub fn master_boot_record(&self) -> [u8; BLOCK_SIZE] {
        let mut block = [0; BLOCK_SIZE];
        let entry = &mut block[PARTITION_ENTRY..PARTITION_ENTRY + 16];
        entry[1..4].copy_from_slice(&[0xFE, 0xFF, 0xFF]);
        entry[4] = PARTITION_TYPE_FAT32_LBA;
        entry[5..8].copy_from_slice(&[0xFE, 0xFF, 0xFF]);
        le32(entry, 8, PARTITION_START);
        le32(entry, 12, self.total - PARTITION_START);
        block[BLOCK_SIZE - 2..].copy_from_slice(&BOOT_SIGNATURE);
        block
    }

    pub fn boot_sector(&self, label: &[u8; 11]) -> [u8; BLOCK_SIZE] {
        let mut block = [0; BLOCK_SIZE];
        block[..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
        block[3..11].copy_from_slice(b"CEBOX   ");
        le16(&mut block, 11, BLOCK_SIZE as u16);
        block[13] = self.per_cluster as u8;
        le16(&mut block, 14, RESERVED_SECTORS as u16);
        block[16] = FAT_COPIES as u8;
        block[21] = MEDIA_FIXED;
        le16(&mut block, 24, SECTORS_PER_TRACK);
        le16(&mut block, 26, HEADS);
        le32(&mut block, 28, PARTITION_START);
        le32(&mut block, 32, self.total - PARTITION_START);
        le32(&mut block, 36, self.fat_sectors);
        le32(&mut block, 44, ROOT_CLUSTER);
        le16(&mut block, 48, FSINFO_SECTOR as u16);
        le16(&mut block, 50, BACKUP_BOOT_SECTOR as u16);
        block[64] = 0x80;
        block[66] = EXTENDED_BOOT_SIGNATURE;
        le32(&mut block, 67, VOLUME_SERIAL);
        block[71..82].copy_from_slice(label);
        block[82..90].copy_from_slice(b"FAT32   ");
        block[BLOCK_SIZE - 2..].copy_from_slice(&BOOT_SIGNATURE);
        block
    }

    pub fn fsinfo(&self) -> [u8; BLOCK_SIZE] {
        let mut block = [0; BLOCK_SIZE];
        block[..4].copy_from_slice(&FSINFO_LEAD);
        block[484..488].copy_from_slice(&FSINFO_STRUCT);
        le32(&mut block, 488, UNKNOWN_FREE);
        le32(&mut block, 492, UNKNOWN_FREE);
        block[BLOCK_SIZE - 2..].copy_from_slice(&BOOT_SIGNATURE);
        block
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOUR_GIB: u32 = 8 * 1024 * 1024;

    #[test]
    fn four_gib_uses_the_largest_cluster_that_still_counts_as_fat32() {
        let geometry = Geometry::new(FOUR_GIB).unwrap();
        assert_eq!(geometry.per_cluster, 64);
        assert!(geometry.clusters >= MIN_FAT32_CLUSTERS);
        assert!((geometry.clusters + 2) <= geometry.fat_sectors * ENTRIES_PER_SECTOR);
        assert!(geometry.first_sector(geometry.clusters + 1) + geometry.per_cluster <= FOUR_GIB);
    }

    #[test]
    fn tiny_disks_are_refused() {
        assert!(Geometry::new(1000).is_none());
        assert!(Geometry::new(60_000).is_none());
    }

    #[test]
    fn the_boot_sector_passes_fatdrvce_checks() {
        let geometry = Geometry::new(FOUR_GIB).unwrap();
        let boot = geometry.boot_sector(b"CEBOX      ");
        assert_eq!(boot[12], boot[16]);
        assert_eq!(boot[39], 0);
        assert!(boot[13].is_power_of_two());
        let info = geometry.fsinfo();
        assert_eq!(&info[..3], b"RRa");
        assert_eq!(&info[510..], &BOOT_SIGNATURE);
    }
}
