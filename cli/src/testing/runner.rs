use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use cebox_core::Calc;
use mlua::{AnyUserData, Function, Lua};

use crate::{
    script::{self, calculator::Calculator, environment, sandbox},
    testing::{
        artifacts,
        assertions::{self, AssertionFailure, TestContext},
        registry::{self, TestCase},
        report::{Status, TestResult},
    },
};

const TRACEBACK_MARKER: &str = "\nstack traceback:";
const FILE_TEST_NAME: &str = "(file)";

pub struct Settings {
    pub artifacts: PathBuf,
    pub timeout: Duration,
    pub filter: Option<String>,
    pub workers: usize,
}

pub struct Job<'a> {
    pub path: &'a Path,
    pub display: String,
    pub booted: &'a Calc,
    pub rom: PathBuf,
}

struct Outcome {
    status: Status,
    message: String,
    location: Option<String>,
}

fn root_message(error: &mlua::Error) -> String {
    match error {
        mlua::Error::CallbackError { cause, .. } | mlua::Error::WithContext { cause, .. } => {
            root_message(cause)
        }
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::RuntimeError(message) => message
            .split(TRACEBACK_MARKER)
            .next()
            .unwrap_or_default()
            .to_string(),
        other => other
            .to_string()
            .split(TRACEBACK_MARKER)
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_string(),
    }
}

pub fn location_in(text: &str, path: &Path, display: &str) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    let pattern = format!("{name}:");
    let mut search = text;
    while let Some(found) = search.find(&pattern) {
        let after = &search[found + pattern.len()..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() {
            return Some(format!("{display}:{digits}"));
        }
        search = after;
    }
    None
}

fn classify(error: &mlua::Error, job: &Job, timed_out: Option<String>) -> Outcome {
    let full = error.to_string();
    let location = location_in(&full, job.path, &job.display);
    let (status, mut message) = match (error.downcast_ref::<AssertionFailure>(), timed_out) {
        (Some(failure), _) => (Status::Fail, failure.0.clone()),
        (None, Some(timeout)) => (Status::Error, timeout),
        (None, None) => (Status::Error, root_message(error)),
    };
    if let Some(rest) = message
        .split_once(": ")
        .filter(|(prefix, _)| location_in(prefix, job.path, &job.display).is_some())
    {
        message = rest.1.to_string();
    }
    Outcome {
        status,
        message,
        location,
    }
}

fn blank(job: &Job, name: &str, status: Status) -> TestResult {
    TestResult {
        file: job.display.clone(),
        name: name.to_string(),
        status,
        duration_ms: 0,
        message: None,
        location: None,
        artifacts: Vec::new(),
        frames: 0,
        cycles: 0,
        output: String::new(),
    }
}

fn errored(job: &Job, name: &str, outcome: Outcome) -> TestResult {
    TestResult {
        message: Some(outcome.message),
        location: outcome.location,
        ..blank(job, name, outcome.status)
    }
}

fn timed_out(lua: &Lua) -> Option<String> {
    let environment = environment::environment(lua).ok()?;
    environment.expired().then(|| environment.timeout_message())
}

fn selected(test: &TestCase, job: &Job, filter: Option<&str>) -> bool {
    filter.is_none_or(|filter| {
        let filter = filter.to_lowercase();
        test.name.to_lowercase().contains(&filter) || job.display.to_lowercase().contains(&filter)
    })
}

fn run_test(
    lua: &Lua,
    job: &Job,
    settings: &Settings,
    test: &TestCase,
    function: &Function,
    start: &Calc,
) -> TestResult {
    let folder = artifacts::test_folder(&settings.artifacts, &job.display, &test.name);
    lua.set_app_data(TestContext {
        folder: folder.clone(),
        artifacts: RefCell::new(Vec::new()),
    });
    if let Ok(environment) = environment::environment(lua) {
        environment.restart_clock();
        environment.take_output();
    }
    let started = Instant::now();
    let calculator =
        Calculator::new(lua, start.clone()).and_then(|calculator| lua.create_userdata(calculator));
    let outcome = calculator
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|data: &AnyUserData| {
            for hook in &test.hooks {
                hook.call::<()>(data)?;
            }
            function.call::<()>(data)
        });
    let duration_ms = started.elapsed().as_millis() as u64;
    let output = environment::environment(lua)
        .map(|environment| environment.take_output())
        .unwrap_or_default();
    let mut result = TestResult {
        duration_ms,
        output,
        ..blank(job, &test.name, Status::Pass)
    };
    let calc = calculator
        .as_ref()
        .ok()
        .and_then(|data| data.borrow::<Calculator>().ok());
    if let Some(calculator) = &calc {
        result.frames = calculator.calc.frames.saturating_sub(start.frames);
        result.cycles = calculator
            .calc
            .elapsed_cycles()
            .saturating_sub(start.elapsed_cycles());
    }
    if let Err(error) = outcome {
        let outcome = classify(&error, job, timed_out(lua));
        result.status = outcome.status;
        result.location = outcome.location;
        let mut message = outcome.message;
        if let Some(calculator) = &calc {
            match artifacts::save(&folder, &calculator.calc, &message, &result.output) {
                Ok(saved) => result.artifacts.extend(saved),
                Err(problem) => message.push_str(&format!(" ({problem})")),
            }
        }
        result.message = Some(message);
    }
    drop(calc);
    if let Some(context) = lua.remove_app_data::<TestContext>() {
        let mut recorded = context.artifacts.into_inner();
        recorded.append(&mut result.artifacts);
        result.artifacts = recorded;
    }
    drop(calculator);
    let _ = lua.gc_collect();
    result
}

fn run_setup(lua: &Lua, setup: &Function, booted: &Calc) -> mlua::Result<Calc> {
    environment::environment(lua)?.restart_clock();
    let data = lua.create_userdata(Calculator::new(lua, booted.clone())?)?;
    setup.call::<()>(&data)?;
    let calc = data.borrow::<Calculator>()?.calc.clone();
    Ok(calc)
}

struct Loaded {
    lua: Lua,
    tests: Vec<TestCase>,
    setup: Option<Function>,
}

fn load(job: &Job, settings: &Settings) -> Result<Loaded, Box<TestResult>> {
    let prepared = script::prepare(
        job.path,
        Some(&settings.artifacts),
        settings.timeout,
        Some(job.rom.clone()),
    )
    .and_then(|lua| {
        let globals = lua.globals();
        let registry = registry::install(&lua, &globals)?;
        assertions::install(&lua, &globals)?;
        {
            let environment = environment::environment(&lua)?;
            *environment.booted.borrow_mut() = Some(job.booted.clone());
            environment.capture_output();
            environment.restart_clock();
        }
        Ok((lua, registry))
    });
    let (lua, registry) = prepared.map_err(|error| {
        Box::new(errored(
            job,
            FILE_TEST_NAME,
            Outcome {
                status: Status::Error,
                message: error.to_string(),
                location: None,
            },
        ))
    })?;
    let loaded =
        sandbox::load_file(&lua, job.path, &job.display).and_then(|chunk| chunk.call::<()>(()));
    if let Err(error) = loaded {
        let outcome = classify(&error, job, timed_out(&lua));
        return Err(Box::new(errored(job, FILE_TEST_NAME, outcome)));
    }
    registry.borrow_mut().close();
    let tests = std::mem::take(&mut registry.borrow_mut().tests);
    let setup = registry.borrow_mut().setup.take();
    Ok(Loaded { lua, tests, setup })
}

fn run_case(
    loaded: &Loaded,
    job: &Job,
    settings: &Settings,
    index: usize,
    start: &Calc,
) -> TestResult {
    let test = &loaded.tests[index];
    match &test.function {
        None => blank(job, &test.name, Status::Skipped),
        Some(function) => run_test(&loaded.lua, job, settings, test, function, start),
    }
}

fn run_parallel(
    loaded: &Loaded,
    job: &Job,
    settings: &Settings,
    chosen: &[usize],
    start: &Calc,
) -> Vec<TestResult> {
    let next = AtomicUsize::new(0);
    let collected: Mutex<Vec<Option<TestResult>>> = Mutex::new(vec![None; chosen.len()]);
    let work = |loaded: &Loaded| {
        loop {
            let slot = next.fetch_add(1, Ordering::Relaxed);
            let Some(index) = chosen.get(slot) else {
                break;
            };
            let result = run_case(loaded, job, settings, *index, start);
            collected.lock().expect("a test worker panicked")[slot] = Some(result);
        }
    };
    let count = loaded.tests.len();
    thread::scope(|scope| {
        for _ in 1..settings.workers.min(chosen.len()) {
            scope.spawn(|| match load(job, settings) {
                Ok(worker) if worker.tests.len() == count => work(&worker),
                _ => {}
            });
        }
        work(loaded);
    });
    collected
        .into_inner()
        .expect("a test worker panicked")
        .into_iter()
        .flatten()
        .collect()
}

pub fn run_file(job: &Job, settings: &Settings) -> Vec<TestResult> {
    let loaded = match load(job, settings) {
        Ok(loaded) => loaded,
        Err(result) => return vec![*result],
    };
    let chosen: Vec<usize> = loaded
        .tests
        .iter()
        .enumerate()
        .filter(|(_, test)| selected(test, job, settings.filter.as_deref()))
        .map(|(index, _)| index)
        .collect();
    if chosen.is_empty() {
        return Vec::new();
    }
    let start = match &loaded.setup {
        None => Ok(job.booted.clone()),
        Some(setup) => run_setup(&loaded.lua, setup, job.booted)
            .map_err(|error| classify(&error, job, timed_out(&loaded.lua))),
    };
    let start = match start {
        Ok(start) => start,
        Err(outcome) => {
            return chosen
                .iter()
                .map(|index| {
                    errored(
                        job,
                        &loaded.tests[*index].name,
                        Outcome {
                            status: Status::Error,
                            message: format!("setup failed: {}", outcome.message),
                            location: outcome.location.clone(),
                        },
                    )
                })
                .collect();
        }
    };
    if settings.workers > 1 && chosen.len() > 1 {
        run_parallel(&loaded, job, settings, &chosen, &start)
    } else {
        chosen
            .iter()
            .map(|index| run_case(&loaded, job, settings, *index, &start))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations_come_from_the_test_file_in_tracebacks() {
        let path = Path::new("examples/tests/home.test.lua");
        let text = "boom\nstack traceback:\n\t[C]: in ?\n\thelper.lua:3: in function 'x'\n\texamples/tests/home.test.lua:12: in function <examples/tests/home.test.lua:10>";
        assert_eq!(
            location_in(text, path, "tests/home.test.lua").as_deref(),
            Some("tests/home.test.lua:12")
        );
        assert_eq!(location_in("home.test.lua: no line", path, "x"), None);
    }

    fn run_with_workers(workers: usize) -> Vec<(String, Status)> {
        let folder =
            std::env::temp_dir().join(format!("cebox-parallel-{}-{workers}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("order.test.lua");
        std::fs::write(
            &path,
            "setup(function(calc) calc:poke(0xD00000, \"\\7\") end)\n\
             for index = 1, 6 do\n\
               test(\"case \" .. index, function(calc)\n\
                 expect(calc:memory(0xD00000, 1):byte()):to_be(7)\n\
                 calc:poke(0xD00000, string.char(index))\n\
                 if index == 4 then error(\"four\") end\n\
               end)\n\
             end\n\
             skip(\"skipped\", function() end)\n",
        )
        .unwrap();
        let booted = Calc::new(&[0xFF; 0x100]).unwrap();
        let job = Job {
            path: &path,
            display: "order.test.lua".to_string(),
            booted: &booted,
            rom: folder.join("unused.rom"),
        };
        let settings = Settings {
            artifacts: folder.join("artifacts"),
            timeout: Duration::from_secs(5),
            filter: None,
            workers,
        };
        let results = run_file(&job, &settings)
            .into_iter()
            .map(|result| (result.name, result.status))
            .collect();
        std::fs::remove_dir_all(&folder).unwrap();
        results
    }

    #[test]
    fn tests_of_one_file_run_in_parallel_with_the_same_results_in_order() {
        let serial = run_with_workers(1);
        assert_eq!(serial.len(), 7);
        assert_eq!(serial[3], ("case 4".to_string(), Status::Error));
        assert_eq!(serial[0], ("case 1".to_string(), Status::Pass));
        assert_eq!(serial[6], ("skipped".to_string(), Status::Skipped));
        assert_eq!(run_with_workers(4), serial);
    }
}
