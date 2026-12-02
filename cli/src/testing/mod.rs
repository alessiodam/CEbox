mod artifacts;
mod assertions;
pub mod config;
mod discovery;
mod messages;
mod registry;
mod report;
mod runner;
mod terminal;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

use cebox_core::Calc;

use crate::{
    script::{calculator, folder_of},
    testing::{
        report::{Summary, TestResult},
        runner::{Job, Settings},
        terminal::Painter,
    },
};

pub const EXIT_PASSED: u8 = 0;
pub const EXIT_FAILED: u8 = 1;
pub const EXIT_USAGE: u8 = 2;
const DEFAULT_ARTIFACTS: &str = "cebox-artifacts";

fn display_name(path: &Path) -> String {
    path.strip_prefix(".")
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn boot_roms(
    files: &[PathBuf],
    command_line: Option<&Path>,
) -> Result<(Vec<PathBuf>, BTreeMap<PathBuf, Calc>), String> {
    let mut roms = Vec::with_capacity(files.len());
    let mut booted = BTreeMap::new();
    for file in files {
        let rom = config::resolve_rom(command_line, &folder_of(file)).ok_or_else(|| {
            format!("no rom for {}: use --rom, set CEBOX_ROM or add rom = \"...\" to a cebox.toml next to the tests", file.display())
        })?;
        if !booted.contains_key(&rom) {
            let mut calc = calculator::load_rom(&rom)?;
            calculator::boot(&mut calc)?;
            booted.insert(rom.clone(), calc);
        }
        roms.push(rom);
    }
    Ok((roms, booted))
}

fn write_report(path: &Path, text: String) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("failed to write {}: {error}", path.display());
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).map_err(failed)?;
    }
    fs::write(path, text).map_err(failed)
}

fn write_reports(
    options: &config::Options,
    results: &[TestResult],
    elapsed: std::time::Duration,
) -> Result<(), String> {
    if let Some(path) = &options.json {
        let text = serde_json::to_string_pretty(&report::json_report(results, elapsed))
            .map_err(|error| error.to_string())?;
        write_report(path, text + "\n")?;
    }
    if let Some(path) = &options.junit {
        write_report(path, report::junit_report(results, elapsed))?;
    }
    Ok(())
}

pub fn run(arguments: &[String]) -> u8 {
    let started = Instant::now();
    let prepared = config::parse_options(arguments, true).and_then(|options| {
        let files = discovery::discover(&options.paths)?;
        if files.is_empty() {
            return Err("no *.test.lua files found".to_string());
        }
        let files = match options.shard {
            Some(shard) => shard.select(files),
            None => files,
        };
        let (roms, booted) = boot_roms(&files, options.rom.as_deref())?;
        Ok((options, files, roms, booted))
    });
    let (options, files, roms, booted) = match prepared {
        Ok(prepared) => prepared,
        Err(message) => {
            eprintln!("{message}");
            return EXIT_USAGE;
        }
    };
    let settings = Settings {
        artifacts: options
            .artifacts
            .clone()
            .unwrap_or_else(|| PathBuf::from(DEFAULT_ARTIFACTS)),
        timeout: options.timeout,
        filter: options.filter.clone(),
        workers: (options.jobs / files.len().min(options.jobs).max(1)).max(1),
    };
    let jobs: Vec<Job> = files
        .iter()
        .zip(&roms)
        .map(|(path, rom)| Job {
            path,
            display: display_name(path),
            booted: &booted[rom],
            rom: rom.clone(),
        })
        .collect();
    let painter = Painter::for_stdout();
    let next = AtomicUsize::new(0);
    let collected: Mutex<Vec<Option<Vec<TestResult>>>> = Mutex::new(vec![None; jobs.len()]);
    let (sender, receiver) = mpsc::channel::<usize>();
    thread::scope(|scope| {
        for _ in 0..options.jobs.min(jobs.len()) {
            let sender = sender.clone();
            let (jobs, next, collected, settings) = (&jobs, &next, &collected, &settings);
            scope.spawn(move || {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(index) else {
                        break;
                    };
                    let results = runner::run_file(job, settings);
                    collected.lock().expect("a test worker panicked")[index] = Some(results);
                    if sender.send(index).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        for index in receiver {
            let block = {
                let collected = collected.lock().expect("a test worker panicked");
                let results = collected[index].as_deref().unwrap_or_default();
                (!results.is_empty())
                    .then(|| terminal::file_block(&painter, &jobs[index].display, results))
            };
            if let Some(block) = block {
                terminal::print(&block);
            }
        }
    });
    let results: Vec<TestResult> = collected
        .into_inner()
        .expect("a test worker panicked")
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    let elapsed = started.elapsed();
    terminal::print(&terminal::summary_line(&painter, &results, elapsed));
    if results.is_empty() {
        if let Some(shard) = options.shard {
            eprintln!("shard {}/{} ran no tests", shard.index, shard.count);
        } else {
            eprintln!("no tests ran, check the paths and --filter");
            return EXIT_USAGE;
        }
    }
    if let Err(message) = write_reports(&options, &results, elapsed) {
        eprintln!("{message}");
        return EXIT_USAGE;
    }
    if Summary::of(&results).succeeded() {
        EXIT_PASSED
    } else {
        EXIT_FAILED
    }
}
