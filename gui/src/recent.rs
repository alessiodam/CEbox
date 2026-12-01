use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::settings::{config_path, write_config};

const RECENT_FILE: &str = "recent";
const RECENT_LIMIT: usize = 8;

fn merged(existing: Vec<PathBuf>, path: PathBuf) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = existing
        .into_iter()
        .filter(|entry| *entry != path)
        .collect();
    list.insert(0, path);
    list.truncate(RECENT_LIMIT);
    list
}

pub fn list() -> Vec<PathBuf> {
    let text = config_path(RECENT_FILE)
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .take(RECENT_LIMIT)
        .collect()
}

pub fn add(path: &Path) {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text: String = merged(list(), path)
        .iter()
        .map(|entry| format!("{}\n", entry.display()))
        .collect();
    let _ = write_config(RECENT_FILE, &text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_path_comes_first_without_duplicates() {
        let existing: Vec<PathBuf> = (0..8)
            .map(|index| PathBuf::from(format!("/{index}")))
            .collect();
        let list = merged(existing, PathBuf::from("/3"));
        assert_eq!(list.len(), RECENT_LIMIT);
        assert_eq!(list[0], PathBuf::from("/3"));
        assert_eq!(
            list.iter()
                .filter(|entry| entry.as_path() == Path::new("/3"))
                .count(),
            1
        );
        let list = merged(list, PathBuf::from("/new"));
        assert_eq!(list.len(), RECENT_LIMIT);
        assert_eq!(list[0], PathBuf::from("/new"));
    }
}
