use std::{
    fs,
    path::{Path, PathBuf},
};

const KILOBYTE: f64 = 1024.0;
const KINDS: [(&str, &str); 14] = [
    ("8xp", "Program"),
    ("8xv", "AppVar"),
    ("8xl", "List"),
    ("8xm", "Matrix"),
    ("8xn", "Real"),
    ("8xc", "Complex"),
    ("8xs", "String"),
    ("8xy", "Equation"),
    ("8xg", "Group"),
    ("8xi", "Picture"),
    ("8ci", "Image"),
    ("8xd", "GDB"),
    ("8ek", "App"),
    ("8eu", "OS"),
];

pub struct Entry {
    pub path: PathBuf,
    pub selected: bool,
    pub size: Option<u64>,
}

impl Entry {
    pub fn new(path: PathBuf, selected: bool) -> Entry {
        let size = fs::metadata(&path).ok().map(|metadata| metadata.len());
        Entry {
            path,
            selected,
            size,
        }
    }

    pub fn name(&self) -> String {
        self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    pub fn kind(&self) -> String {
        let extension = self
            .path
            .extension()
            .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        KINDS
            .iter()
            .find(|(known, _)| *known == extension)
            .map_or_else(
                || extension.to_ascii_uppercase(),
                |(_, kind)| kind.to_string(),
            )
    }
}

pub fn format_size(bytes: u64) -> String {
    if bytes < KILOBYTE as u64 {
        format!("{bytes} B")
    } else {
        format!("{:.1} KB", bytes as f64 / KILOBYTE)
    }
}

pub fn is_calculator_file(path: &Path) -> bool {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|extension| extension.starts_with("8x") || extension.starts_with("8e"))
}
