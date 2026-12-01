use std::{
    fs,
    path::{Path, PathBuf},
};

const TEST_SUFFIX: &str = ".test.lua";
const MAX_DEPTH: usize = 32;
const MAX_FILES: usize = 100_000;
const SKIPPED_FOLDERS: [&str; 2] = ["target", "node_modules"];

fn is_test_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(TEST_SUFFIX))
}

fn walk(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let entries = fs::read_dir(folder)
        .map_err(|error| format!("failed to read {}: {error}", folder.display()))?;
    let mut paths: Vec<(PathBuf, bool)> = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("failed to read {}: {error}", folder.display()))?;
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let skipped =
            name.starts_with('.') || (kind.is_dir() && SKIPPED_FOLDERS.contains(&name.as_str()));
        if !skipped && (kind.is_dir() || kind.is_file()) {
            paths.push((entry.path(), kind.is_dir()));
        }
    }
    paths.sort();
    for (path, directory) in paths {
        if found.len() >= MAX_FILES {
            return Err(format!(
                "more than {MAX_FILES} test files found, narrow the paths"
            ));
        }
        if directory {
            walk(&path, depth + 1, found)?;
        } else if is_test_file(&path) {
            found.push(path);
        }
    }
    Ok(())
}

pub fn discover(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let defaults = [PathBuf::from(".")];
    let roots = if paths.is_empty() {
        &defaults[..]
    } else {
        paths
    };
    let mut found = Vec::new();
    for root in roots {
        let metadata = fs::metadata(root)
            .map_err(|error| format!("failed to read {}: {error}", root.display()))?;
        if metadata.is_dir() {
            walk(root, 0, &mut found)?;
        } else {
            found.push(root.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    found.retain(|path| seen.insert(fs::canonicalize(path).unwrap_or_else(|_| path.clone())));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_test_files_recursively_in_order() {
        let root = std::env::temp_dir().join(format!("cebox-discovery-{}", std::process::id()));
        for folder in ["b/deep", "a", ".hidden"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in [
            "b/deep/z.test.lua",
            "a/m.test.lua",
            "a/helper.lua",
            ".hidden/x.test.lua",
            "top.test.lua",
        ] {
            fs::write(root.join(file), "").unwrap();
        }
        let found = discover(std::slice::from_ref(&root)).unwrap();
        let relative: Vec<String> = found
            .iter()
            .map(|path| {
                path.strip_prefix(&root)
                    .unwrap()
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect();
        assert_eq!(
            relative,
            ["a/m.test.lua", "b/deep/z.test.lua", "top.test.lua"]
        );
        let twice = discover(&[root.join("top.test.lua"), root.clone()]).unwrap();
        assert_eq!(twice.len(), 3);
        assert!(discover(&[root.join("missing")]).is_err());
    }
}
