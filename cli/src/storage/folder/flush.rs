use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::storage::folder::{
    FolderStorage,
    geometry::{ENTRIES_PER_SECTOR, ENTRY_MASK, FIRST_CLUSTER, ROOT_CLUSTER},
    names::{
        ATTRIBUTE_DIRECTORY, ATTRIBUTE_LONG, ATTRIBUTE_VOLUME, DELETED, ENTRY_SIZE, LongName,
        NAME_SIZE, display_short, safe_name,
    },
    tree::Node,
};

const END_MARKER: u32 = 0x0FFF_FFF8;
const MAX_FOUND: usize = 65_536;
const MAX_DEPTH: usize = 16;
const PARTIAL_SUFFIX: &str = ".cebox-partial";
const CONFLICT_SUFFIX: &str = ".calc";

struct Found {
    parent: Option<usize>,
    name: String,
    short: [u8; NAME_SIZE],
    directory: bool,
    first: u32,
    size: u32,
    path: PathBuf,
    original: Option<usize>,
}

impl FolderStorage {
    fn fat_entry(&mut self, cluster: u32) -> u32 {
        let sector = self.geometry.fat_start() + cluster / ENTRIES_PER_SECTOR;
        let block = self.sector(sector);
        let at = (cluster % ENTRIES_PER_SECTOR) as usize * 4;
        u32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]) & ENTRY_MASK
    }

    fn chain(&mut self, first: u32, visited: &mut HashSet<u32>) -> Vec<u32> {
        let limit = self.geometry.clusters + FIRST_CLUSTER;
        let mut chain = Vec::new();
        let mut cluster = first;
        while (FIRST_CLUSTER..limit).contains(&cluster)
            && visited.insert(cluster)
            && chain.len() < self.geometry.clusters as usize
        {
            chain.push(cluster);
            let next = self.fat_entry(cluster);
            if next >= END_MARKER {
                break;
            }
            cluster = next;
        }
        chain
    }

    fn read_chain(&mut self, chain: &[u32], limit: usize) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(limit);
        'clusters: for cluster in chain {
            let start = self.geometry.first_sector(*cluster);
            for sector in 0..self.geometry.per_cluster {
                if bytes.len() >= limit {
                    break 'clusters;
                }
                bytes.extend_from_slice(&self.sector(start + sector));
            }
        }
        bytes.truncate(limit);
        bytes
    }

    fn decode(&mut self) -> Vec<Found> {
        let mut found: Vec<Found> = Vec::new();
        let mut visited = HashSet::new();
        let mut queue: Vec<(Option<usize>, u32, usize)> = vec![(None, ROOT_CLUSTER, 0)];
        while let Some((parent, cluster, depth)) = queue.pop() {
            let chain = self.chain(cluster, &mut visited);
            let bytes = self.read_chain(&chain, chain.len() * self.geometry.cluster_bytes());
            let mut long = LongName::default();
            for raw in bytes.as_chunks::<ENTRY_SIZE>().0 {
                if raw[0] == 0 {
                    break;
                }
                if raw[0] == DELETED {
                    long.clear();
                    continue;
                }
                if raw[11] == ATTRIBUTE_LONG {
                    long.push(raw);
                    continue;
                }
                let short: [u8; NAME_SIZE] =
                    raw[..NAME_SIZE].try_into().unwrap_or([b' '; NAME_SIZE]);
                let long_name = long.take(&short);
                if raw[11] & ATTRIBUTE_VOLUME != 0 || short[0] == b'.' {
                    continue;
                }
                let Some(name) = long_name
                    .filter(|name| safe_name(name))
                    .or_else(|| display_short(&short))
                else {
                    self.report
                        .push("skipped an entry with an unsafe name".to_string());
                    continue;
                };
                if found.len() >= MAX_FOUND {
                    self.report.push("too many entries on the disk".to_string());
                    return found;
                }
                let directory = raw[11] & ATTRIBUTE_DIRECTORY != 0;
                let first = u32::from(u16::from_le_bytes([raw[20], raw[21]])) << 16
                    | u32::from(u16::from_le_bytes([raw[26], raw[27]]));
                let size = u32::from_le_bytes([raw[28], raw[29], raw[30], raw[31]]);
                found.push(Found {
                    parent,
                    name,
                    short,
                    directory,
                    first,
                    size,
                    path: PathBuf::new(),
                    original: None,
                });
                if directory && depth + 1 < MAX_DEPTH {
                    queue.push((Some(found.len() - 1), first, depth + 1));
                }
            }
        }
        found
    }

    fn resolve(&self, found: &mut [Found]) {
        let mut claimed = HashSet::new();
        for index in 0..found.len() {
            let parent_path = match found[index].parent {
                Some(parent) => found[parent].path.clone(),
                None => self.tree.nodes[0].host.clone(),
            };
            let parent_node = match found[index].parent {
                Some(parent) => found[parent].original,
                None => Some(0),
            };
            let original = (found[index].first != 0)
                .then(|| {
                    self.tree.nodes.iter().position(|node| {
                        !node.released
                            && node.first == found[index].first
                            && node.directory == found[index].directory
                    })
                })
                .flatten()
                .filter(|node| *node != 0 && claimed.insert(*node));
            let same_place = original.is_some_and(|node| {
                Some(self.tree.nodes[node].parent) == parent_node
                    && self.tree.nodes[node].short == found[index].short
            });
            found[index].original = original;
            found[index].path = match original {
                Some(node) if same_place => self.tree.nodes[node].host.clone(),
                _ => parent_path.join(&found[index].name),
            };
        }
    }

    fn rebase(&mut self, old: &Path, new: &Path) {
        for node in &mut self.tree.nodes {
            if let Ok(rest) = node.host.strip_prefix(old) {
                node.host = new.join(rest);
            }
        }
    }

    fn write_file(&mut self, entry: &Found, original: Option<usize>) {
        let mut visited = HashSet::new();
        let chain = self.chain(entry.first, &mut visited);
        let size = entry.size as usize;
        if chain.len() * self.geometry.cluster_bytes() < size {
            self.report.push(format!(
                "{}: chain shorter than the file, kept on the calculator",
                entry.path.display()
            ));
            return;
        }
        let data = self.read_chain(&chain, size);
        self.open = None;
        let conflict = original.is_some_and(|node| {
            let node = &self.tree.nodes[node];
            fs::metadata(&node.host).is_ok_and(|metadata| {
                metadata.len() != node.len || metadata.modified().ok() != node.modified
            })
        });
        let target = if conflict {
            let mut name = entry.path.as_os_str().to_owned();
            name.push(CONFLICT_SUFFIX);
            self.report.push(format!(
                "{} changed on both sides, the calculator copy is {}",
                entry.path.display(),
                PathBuf::from(&name).display()
            ));
            PathBuf::from(name)
        } else {
            entry.path.clone()
        };
        let mut partial = target.as_os_str().to_owned();
        partial.push(PARTIAL_SUFFIX);
        let written = fs::write(&partial, &data).and_then(|()| fs::rename(&partial, &target));
        if let Err(error) = written {
            let _ = fs::remove_file(&partial);
            self.report
                .push(format!("could not write {}: {error}", target.display()));
            return;
        }
        let metadata = fs::metadata(&target).ok();
        let modified = metadata
            .as_ref()
            .and_then(|metadata| metadata.modified().ok());
        match original {
            Some(node) if !conflict => {
                let node = &mut self.tree.nodes[node];
                node.len = data.len() as u64;
                node.modified = modified;
            }
            _ => {}
        }
    }

    fn changed(&mut self, entry: &Found, node: usize) -> bool {
        let original = &self.tree.nodes[node];
        if u64::from(entry.size) != original.len {
            return true;
        }
        let (first, count) = (original.first, original.count);
        let mut visited = HashSet::new();
        let chain = self.chain(entry.first, &mut visited);
        if chain != (first..first + count).collect::<Vec<u32>>() {
            return true;
        }
        chain.iter().any(|cluster| {
            let start = self.geometry.first_sector(*cluster);
            (0..self.geometry.per_cluster)
                .any(|sector| self.overlay.contains_key(&(start + sector)))
        })
    }
}

pub fn apply(storage: &mut FolderStorage) {
    let mut found = storage.decode();
    storage.resolve(&mut found);
    let mut seen = HashSet::new();
    for index in 0..found.len() {
        let original = found[index].original;
        if let Some(node) = original {
            seen.insert(node);
            let old = storage.tree.nodes[node].host.clone();
            if old != found[index].path {
                storage.open = None;
                match fs::rename(&old, &found[index].path) {
                    Ok(()) => storage.rebase(&old, &found[index].path),
                    Err(error) => storage
                        .report
                        .push(format!("could not move {}: {error}", old.display())),
                }
            }
            let parent = found[index]
                .parent
                .and_then(|parent| found[parent].original)
                .unwrap_or(0);
            let node = &mut storage.tree.nodes[node];
            node.short = found[index].short;
            node.parent = parent;
        }
        let entry = &found[index];
        if entry.directory {
            if original.is_none()
                && let Err(error) = fs::create_dir_all(&entry.path)
            {
                storage.report.push(format!(
                    "could not create {}: {error}",
                    entry.path.display()
                ));
            }
            continue;
        }
        let needs_write = match original {
            Some(node) => storage.changed(entry, node),
            None => true,
        };
        if needs_write {
            let snapshot = Found {
                parent: entry.parent,
                name: entry.name.clone(),
                short: entry.short,
                directory: false,
                first: entry.first,
                size: entry.size,
                path: entry.path.clone(),
                original,
            };
            storage.write_file(&snapshot, original);
        }
        if original.is_none() {
            let modified = fs::metadata(&entry.path)
                .ok()
                .and_then(|metadata| metadata.modified().ok());
            storage.tree.nodes.push(Node {
                host: entry.path.clone(),
                parent: usize::MAX,
                short: entry.short,
                long: None,
                directory: false,
                children: Vec::new(),
                len: u64::from(entry.size),
                modified,
                first: entry.first,
                count: 0,
                released: false,
            });
            seen.insert(storage.tree.nodes.len() - 1);
        }
    }
    let mut removed: Vec<usize> = (1..storage.tree.nodes.len())
        .filter(|node| !seen.contains(node) && !storage.tree.nodes[*node].released)
        .collect();
    storage.open = None;
    removed
        .sort_by_key(|node| std::cmp::Reverse(storage.tree.nodes[*node].host.components().count()));
    for node in removed {
        let entry = &storage.tree.nodes[node];
        let result = if entry.directory {
            fs::remove_dir(&entry.host)
        } else {
            let unchanged = fs::metadata(&entry.host).is_ok_and(|metadata| {
                metadata.len() == entry.len && metadata.modified().ok() == entry.modified
            });
            if unchanged {
                fs::remove_file(&entry.host)
            } else {
                Ok(())
            }
        };
        if let Err(error) = result {
            let message = format!("could not remove {}: {error}", entry.host.display());
            storage.report.push(message);
        }
        storage.tree.nodes[node].released = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cebox_core::peripherals::{BLOCK_SIZE, BlockStorage};

    const SECTORS: u32 = 8 * 1024 * 1024;

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("cebox-folder-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Programs")).unwrap();
        fs::write(root.join("HELLO.TXT"), b"hello from the host").unwrap();
        fs::write(root.join("Programs/Long Name.8xp"), vec![7; 3000]).unwrap();
        root
    }

    #[test]
    fn mounting_and_flushing_without_writes_changes_nothing() {
        let root = folder("idle");
        let mut storage = FolderStorage::open(&root, SECTORS).unwrap();
        let found = storage.decode();
        let names: Vec<&str> = found.iter().map(|entry| entry.name.as_str()).collect();
        assert!(names.contains(&"HELLO.TXT"));
        assert!(names.contains(&"Long Name.8xp"));
        storage.flush();
        assert!(storage.report.is_empty(), "{:?}", storage.report);
        assert_eq!(
            fs::read(root.join("HELLO.TXT")).unwrap(),
            b"hello from the host"
        );
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_rewritten_sector_reaches_the_host_file() {
        let root = folder("write");
        let mut storage = FolderStorage::open(&root, SECTORS).unwrap();
        let node = storage
            .tree
            .nodes
            .iter()
            .position(|node| node.host.ends_with("HELLO.TXT"))
            .unwrap();
        let first = storage.tree.nodes[node].first;
        let sector = storage.geometry.first_sector(first);
        let mut block = [0; BLOCK_SIZE];
        assert!(storage.read(sector, &mut block));
        assert_eq!(&block[..5], b"hello");
        block[..5].copy_from_slice(b"HOWDY");
        assert!(storage.write(sector, &block));
        storage.flush();
        assert_eq!(
            fs::read(root.join("HELLO.TXT")).unwrap(),
            b"HOWDY from the host"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn host_changes_after_mount_fail_reads_instead_of_mixing_data() {
        let root = folder("guard");
        let mut storage = FolderStorage::open(&root, SECTORS).unwrap();
        let node = storage
            .tree
            .nodes
            .iter()
            .position(|node| node.host.ends_with("HELLO.TXT"))
            .unwrap();
        let sector = storage
            .geometry
            .first_sector(storage.tree.nodes[node].first);
        fs::write(
            root.join("HELLO.TXT"),
            b"changed underneath, longer than before",
        )
        .unwrap();
        let mut block = [0; BLOCK_SIZE];
        assert!(!storage.read(sector, &mut block));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn hostile_directory_data_never_panics_or_escapes() {
        let root = folder("hostile");
        let mut storage = FolderStorage::open(&root, SECTORS).unwrap();
        let root_sector = storage.geometry.first_sector(ROOT_CLUSTER);
        for seed in 0..32u32 {
            let block: [u8; BLOCK_SIZE] = std::array::from_fn(|index| {
                (index as u32)
                    .wrapping_mul(2_654_435_761)
                    .wrapping_add(seed)
                    .rotate_left(seed) as u8
            });
            storage.write(root_sector, &block);
            let fat = storage.geometry.fat_start();
            storage.write(fat, &block);
            storage.flush();
        }
        assert!(
            fs::read_dir(root.parent().unwrap())
                .unwrap()
                .filter_map(Result::ok)
                .all(|entry| !entry.file_name().to_string_lossy().contains(PARTIAL_SUFFIX))
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
