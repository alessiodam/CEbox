use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::storage::folder::{
    geometry::{FIRST_CLUSTER, Geometry, ROOT_CLUSTER},
    names::{
        ATTRIBUTE_DIRECTORY, ATTRIBUTE_VOLUME, ENTRY_SIZE, NAME_SIZE, display_short, long_entries,
        safe_name, unique_short,
    },
};

pub const LABEL: [u8; NAME_SIZE] = *b"CEBOX      ";
const ATTRIBUTE_ARCHIVE: u8 = 0x20;
const MAX_DEPTH: usize = 16;
const MAX_CHILDREN: usize = 4096;
const MAX_NODES: usize = 65_536;
const MAX_FILE: u64 = u32::MAX as u64;
const DOT: [u8; NAME_SIZE] = *b".          ";
const DOT_DOT: [u8; NAME_SIZE] = *b"..         ";

#[derive(Clone, Debug)]
pub struct Node {
    pub host: PathBuf,
    pub parent: usize,
    pub short: [u8; NAME_SIZE],
    pub long: Option<String>,
    pub directory: bool,
    pub children: Vec<usize>,
    pub len: u64,
    pub modified: Option<SystemTime>,
    pub first: u32,
    pub count: u32,
    pub released: bool,
}

#[derive(Debug)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub extents: Vec<(u32, u32, usize)>,
    pub skipped: Vec<String>,
}

fn entry(short: &[u8; NAME_SIZE], attribute: u8, first: u32, size: u32) -> [u8; ENTRY_SIZE] {
    let mut bytes = [0; ENTRY_SIZE];
    bytes[..NAME_SIZE].copy_from_slice(short);
    bytes[11] = attribute;
    bytes[20..22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
    bytes[26..28].copy_from_slice(&(first as u16).to_le_bytes());
    bytes[28..32].copy_from_slice(&size.to_le_bytes());
    bytes
}

impl Tree {
    pub fn scan(root: &Path, geometry: &Geometry) -> Result<Tree, String> {
        let mut tree = Tree {
            nodes: vec![Node {
                host: root.to_path_buf(),
                parent: 0,
                short: LABEL,
                long: None,
                directory: true,
                children: Vec::new(),
                len: 0,
                modified: None,
                first: ROOT_CLUSTER,
                count: 0,
                released: false,
            }],
            extents: Vec::new(),
            skipped: Vec::new(),
        };
        let mut queue = vec![(0usize, 0usize)];
        let mut position = 0;
        while position < queue.len() {
            let (index, depth) = queue[position];
            position += 1;
            for child in tree.read_folder(index, depth)? {
                if tree.nodes[child].directory {
                    queue.push((child, depth + 1));
                }
            }
        }
        tree.allocate(geometry)?;
        Ok(tree)
    }

    fn read_folder(&mut self, index: usize, depth: usize) -> Result<Vec<usize>, String> {
        let folder = self.nodes[index].host.clone();
        let listing = fs::read_dir(&folder)
            .map_err(|error| format!("could not read {}: {error}", folder.display()))?;
        let mut entries: Vec<_> = listing.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());
        let mut added = Vec::new();
        for item in entries {
            let path = item.path();
            let Some(name) = item.file_name().to_str().map(str::to_string) else {
                self.skipped
                    .push(format!("{}: name is not UTF-8", path.display()));
                continue;
            };
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            let directory = metadata.is_dir();
            let skip = if !safe_name(&name) {
                Some("unsafe name")
            } else if !directory && !metadata.is_file() {
                Some("not a regular file or folder")
            } else if directory && depth + 1 >= MAX_DEPTH {
                Some("folder too deep")
            } else if metadata.len() > MAX_FILE {
                Some("4 GiB or larger")
            } else if added.len() >= MAX_CHILDREN || self.nodes.len() >= MAX_NODES {
                Some("too many entries")
            } else {
                None
            };
            if let Some(reason) = skip {
                self.skipped.push(format!("{}: {reason}", path.display()));
                continue;
            }
            let siblings: Vec<[u8; NAME_SIZE]> = added
                .iter()
                .map(|child: &usize| self.nodes[*child].short)
                .collect();
            let Some(short) = unique_short(&name, &|candidate| siblings.contains(candidate)) else {
                self.skipped
                    .push(format!("{}: no free short name", path.display()));
                continue;
            };
            let long = (display_short(&short).as_deref() != Some(name.as_str())).then_some(name);
            self.nodes.push(Node {
                host: path,
                parent: index,
                short,
                long,
                directory,
                children: Vec::new(),
                len: if directory { 0 } else { metadata.len() },
                modified: metadata.modified().ok(),
                first: 0,
                count: 0,
                released: false,
            });
            added.push(self.nodes.len() - 1);
        }
        self.nodes[index].children = added.clone();
        Ok(added)
    }

    fn entry_count(&self, index: usize) -> usize {
        let node = &self.nodes[index];
        let fixed = if index == 0 { 1 } else { 2 };
        fixed
            + node
                .children
                .iter()
                .map(|child| {
                    let child = &self.nodes[*child];
                    1 + child
                        .long
                        .as_ref()
                        .map_or(0, |long| long.encode_utf16().count().div_ceil(13))
                })
                .sum::<usize>()
    }

    fn allocate(&mut self, geometry: &Geometry) -> Result<(), String> {
        let cluster_bytes = geometry.cluster_bytes();
        let mut low = FIRST_CLUSTER;
        let mut high = geometry.clusters + FIRST_CLUSTER;
        for index in 0..self.nodes.len() {
            if self.nodes[index].directory {
                let count = (self.entry_count(index) * ENTRY_SIZE)
                    .div_ceil(cluster_bytes)
                    .max(1) as u32;
                self.nodes[index].first = low;
                self.nodes[index].count = count;
                low += count;
            }
        }
        for index in 0..self.nodes.len() {
            let node = &mut self.nodes[index];
            if node.directory || node.len == 0 {
                continue;
            }
            let count = node.len.div_ceil(cluster_bytes as u64) as u32;
            high = high.saturating_sub(count);
            node.first = high;
            node.count = count;
        }
        if high < low {
            return Err("the folder does not fit on the virtual disk".to_string());
        }
        self.extents = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.count > 0)
            .map(|(index, node)| (node.first, node.count, index))
            .collect();
        self.extents.sort_unstable();
        Ok(())
    }

    pub fn owner(&self, cluster: u32) -> Option<(usize, u32)> {
        let position = self
            .extents
            .partition_point(|(first, _, _)| *first <= cluster)
            .checked_sub(1)?;
        let (first, count, node) = self.extents[position];
        (cluster < first + count).then_some((node, cluster - first))
    }

    pub fn directory_bytes(&self, index: usize, cluster_bytes: usize) -> Vec<u8> {
        let node = &self.nodes[index];
        let mut bytes = Vec::with_capacity(node.count as usize * cluster_bytes);
        if index == 0 {
            bytes.extend_from_slice(&entry(&LABEL, ATTRIBUTE_VOLUME, 0, 0));
        } else {
            let parent = if node.parent == 0 {
                0
            } else {
                self.nodes[node.parent].first
            };
            bytes.extend_from_slice(&entry(&DOT, ATTRIBUTE_DIRECTORY, node.first, 0));
            bytes.extend_from_slice(&entry(&DOT_DOT, ATTRIBUTE_DIRECTORY, parent, 0));
        }
        for child in &node.children {
            let child = &self.nodes[*child];
            if let Some(long) = &child.long {
                for long_entry in long_entries(long, &child.short) {
                    bytes.extend_from_slice(&long_entry);
                }
            }
            let attribute = if child.directory {
                ATTRIBUTE_DIRECTORY
            } else {
                ATTRIBUTE_ARCHIVE
            };
            bytes.extend_from_slice(&entry(
                &child.short,
                attribute,
                child.first,
                child.len as u32,
            ));
        }
        bytes.resize(node.count as usize * cluster_bytes, 0);
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_go_low_files_go_high_and_names_are_unique() {
        let root = std::env::temp_dir().join(format!("cebox-tree-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Sub Folder")).unwrap();
        fs::write(root.join("README.md"), b"hello").unwrap();
        fs::write(root.join("readme.MD"), vec![1; 100_000]).unwrap();
        fs::write(root.join("Sub Folder/NOTE.TXT"), b"x").unwrap();
        let geometry = Geometry::new(8 * 1024 * 1024).unwrap();
        let tree = Tree::scan(&root, &geometry).unwrap();
        assert_eq!(tree.nodes[0].first, ROOT_CLUSTER);
        let shorts: Vec<_> = tree.nodes[0]
            .children
            .iter()
            .map(|child| tree.nodes[*child].short)
            .collect();
        assert_eq!(shorts.len(), fs::read_dir(&root).unwrap().count());
        assert!(
            shorts
                .iter()
                .all(|short| shorts.iter().filter(|other| *other == short).count() == 1)
        );
        let big = tree
            .nodes
            .iter()
            .position(|node| node.len == 100_000)
            .unwrap();
        assert_eq!(tree.owner(tree.nodes[big].first), Some((big, 0)));
        let folder = tree
            .nodes
            .iter()
            .position(|node| node.directory && node.host.ends_with("Sub Folder"))
            .unwrap();
        assert!(tree.nodes[big].first > tree.nodes[folder].first);
        let directory = tree.directory_bytes(0, geometry.cluster_bytes());
        assert_eq!(&directory[..NAME_SIZE], &LABEL);
        assert_eq!(directory.len(), geometry.cluster_bytes());
        fs::remove_dir_all(&root).unwrap();
    }
}
