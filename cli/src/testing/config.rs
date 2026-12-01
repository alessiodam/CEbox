use std::{
    env, fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use crate::script::{DEFAULT_TIMEOUT_SECONDS, environment::normalize};

const CONFIG_FILE: &str = "cebox.toml";
const ROM_VARIABLE: &str = "CEBOX_ROM";
const MAX_CONFIG_BYTES: u64 = 64 * 1024;
const MAX_TIMEOUT_SECONDS: f64 = 24.0 * 60.0 * 60.0;
const MAX_JOBS: usize = 256;
const MAX_SHARDS: usize = 1024;

pub struct Options {
    pub paths: Vec<PathBuf>,
    pub rom: Option<PathBuf>,
    pub filter: Option<String>,
    pub jobs: usize,
    pub json: Option<PathBuf>,
    pub junit: Option<PathBuf>,
    pub artifacts: Option<PathBuf>,
    pub timeout: Duration,
    pub shard: Option<Shard>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shard {
    pub index: usize,
    pub count: usize,
}

impl Shard {
    pub fn parse(text: &str) -> Result<Shard, String> {
        let invalid = || {
            format!(
                "--shard must be INDEX/COUNT with 1 <= INDEX <= COUNT <= {MAX_SHARDS}, not {text}"
            )
        };
        let (index, count) = text.split_once('/').ok_or_else(invalid)?;
        let index: usize = index.trim().parse().map_err(|_| invalid())?;
        let count: usize = count.trim().parse().map_err(|_| invalid())?;
        if index == 0 || index > count || count > MAX_SHARDS {
            return Err(invalid());
        }
        Ok(Shard { index, count })
    }

    pub fn select<T>(&self, items: Vec<T>) -> Vec<T> {
        items
            .into_iter()
            .enumerate()
            .filter(|(position, _)| position % self.count == self.index - 1)
            .map(|(_, item)| item)
            .collect()
    }
}

pub fn parse_options(arguments: &[String], test_mode: bool) -> Result<Options, String> {
    let mut options = Options {
        paths: Vec::new(),
        rom: None,
        filter: None,
        jobs: thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1),
        json: None,
        junit: None,
        artifacts: None,
        timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECONDS),
        shard: None,
    };
    let mut iterator = arguments.iter();
    while let Some(argument) = iterator.next() {
        if !argument.starts_with("--") {
            options.paths.push(PathBuf::from(argument));
            continue;
        }
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (argument.as_str(), None),
        };
        let mut value = || {
            inline
                .clone()
                .or_else(|| iterator.next().cloned())
                .ok_or(format!("{name} needs a value"))
        };
        match name {
            "--rom" => options.rom = Some(PathBuf::from(value()?)),
            "--artifacts" => options.artifacts = Some(PathBuf::from(value()?)),
            "--timeout" => {
                let text = value()?;
                let seconds: f64 = text
                    .parse()
                    .map_err(|_| format!("{text} is not a number of seconds"))?;
                if !(seconds > 0.0 && seconds <= MAX_TIMEOUT_SECONDS) {
                    return Err(format!(
                        "--timeout must be between 0 and {MAX_TIMEOUT_SECONDS} seconds"
                    ));
                }
                options.timeout = Duration::from_secs_f64(seconds);
            }
            "--filter" if test_mode => options.filter = Some(value()?),
            "--json" if test_mode => options.json = Some(PathBuf::from(value()?)),
            "--junit" if test_mode => options.junit = Some(PathBuf::from(value()?)),
            "--shard" if test_mode => options.shard = Some(Shard::parse(&value()?)?),
            "--jobs" if test_mode => {
                let text = value()?;
                options.jobs = text
                    .parse()
                    .ok()
                    .filter(|jobs| (1..=MAX_JOBS).contains(jobs))
                    .ok_or(format!(
                        "--jobs must be a whole number from 1 to {MAX_JOBS}, not {text}"
                    ))?;
            }
            _ => return Err(format!("unknown option {argument}")),
        }
    }
    Ok(options)
}

pub fn resolve_rom(command_line: Option<&Path>, start: &Path) -> Option<PathBuf> {
    if let Some(path) = command_line {
        return Some(path.to_path_buf());
    }
    if let Some(path) = env::var_os(ROM_VARIABLE).filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path));
    }
    config_rom(start)
}

fn config_rom(start: &Path) -> Option<PathBuf> {
    let start = normalize(start);
    for folder in start.ancestors() {
        let file = folder.join(CONFIG_FILE);
        let Ok(metadata) = fs::metadata(&file) else {
            continue;
        };
        if metadata.len() > MAX_CONFIG_BYTES {
            continue;
        }
        if let Some(rom) = fs::read_to_string(&file)
            .ok()
            .as_deref()
            .and_then(parse_rom_key)
        {
            return Some(folder.join(rom));
        }
    }
    None
}

fn quoted(text: &str) -> Option<String> {
    let mut characters = text.chars();
    match characters.next()? {
        '\'' => Some(characters.as_str().split_once('\'')?.0.to_string()),
        '"' => {
            let mut value = String::new();
            while let Some(character) = characters.next() {
                match character {
                    '"' => return Some(value),
                    '\\' => match characters.next()? {
                        'n' => value.push('\n'),
                        't' => value.push('\t'),
                        other => value.push(other),
                    },
                    other => value.push(other),
                }
            }
            None
        }
        _ => None,
    }
}

pub fn parse_rom_key(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            return None;
        }
        let Some(rest) = line.strip_prefix("rom") else {
            continue;
        };
        if let Some(value) = rest.trim_start().strip_prefix('=') {
            return quoted(value.trim_start()).filter(|value| !value.is_empty());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn rom_key_is_read_from_the_top_level_only() {
        assert_eq!(
            parse_rom_key("# comment\nrom = \"../ROM/a.rom\"\n").as_deref(),
            Some("../ROM/a.rom")
        );
        assert_eq!(
            parse_rom_key("rom='C:\\roms\\b.rom' # note").as_deref(),
            Some("C:\\roms\\b.rom")
        );
        assert_eq!(parse_rom_key("rom = \"q\\\"x\"").as_deref(), Some("q\"x"));
        assert_eq!(parse_rom_key("roms = 1\n[tests]\nrom = \"x\""), None);
        assert_eq!(parse_rom_key("rom = \"unterminated"), None);
        assert_eq!(parse_rom_key("rom = 5"), None);
    }

    #[test]
    fn config_files_are_found_walking_up() {
        let root = env::temp_dir().join(format!("cebox-config-{}", std::process::id()));
        let nested = root.join("a/b");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join(CONFIG_FILE), "rom = \"roms/os.rom\"\n").unwrap();
        assert_eq!(
            config_rom(&nested),
            Some(normalize(&root).join("roms/os.rom"))
        );
        assert_eq!(
            resolve_rom(Some(Path::new("x.rom")), &nested),
            Some(PathBuf::from("x.rom"))
        );
    }

    #[test]
    fn options_are_checked() {
        let options = parse_options(
            &strings(&["tests", "--jobs=3", "--timeout", "2.5", "--filter", "home"]),
            true,
        )
        .unwrap();
        assert_eq!(options.paths, [PathBuf::from("tests")]);
        assert_eq!(options.jobs, 3);
        assert_eq!(options.timeout, Duration::from_millis(2500));
        assert_eq!(options.filter.as_deref(), Some("home"));
        assert!(parse_options(&strings(&["--jobs", "0"]), true).is_err());
        assert!(parse_options(&strings(&["--timeout", "-1"]), true).is_err());
        assert!(parse_options(&strings(&["--filter", "x"]), false).is_err());
        assert!(parse_options(&strings(&["--rom"]), true).is_err());
        assert!(parse_options(&strings(&["--shard", "1/2"]), false).is_err());
        assert_eq!(
            parse_options(&strings(&["--shard=2/3"]), true)
                .unwrap()
                .shard,
            Some(Shard { index: 2, count: 3 })
        );
    }

    #[test]
    fn shards_are_checked_and_split_files_round_robin() {
        for bad in ["0/2", "3/2", "1", "a/b", "1/0", "1/2/3", "1/1025", "-1/2"] {
            assert!(Shard::parse(bad).is_err(), "{bad} was accepted");
        }
        let files: Vec<u32> = (0..7).collect();
        let first = Shard::parse("1/3").unwrap().select(files.clone());
        let second = Shard::parse("2/3").unwrap().select(files.clone());
        let third = Shard::parse(" 3 / 3 ").unwrap().select(files.clone());
        assert_eq!(first, [0, 3, 6]);
        assert_eq!(second, [1, 4]);
        assert_eq!(third, [2, 5]);
        assert_eq!(Shard::parse("1/1").unwrap().select(files.clone()), files);
        assert!(Shard::parse("8/9").unwrap().select(files).is_empty());
    }
}
