use std::{
    cell::{Cell, RefCell},
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use cebox_core::Calc;
use mlua::{AppDataRef, Lua};

pub struct Environment {
    roots: Vec<PathBuf>,
    timeout: Duration,
    deadline: Cell<Instant>,
    capture: RefCell<Option<String>>,
    pub rom: Option<PathBuf>,
    pub booted: RefCell<Option<Calc>>,
    pub machines: Rc<()>,
}

impl Environment {
    pub fn new(
        base: &Path,
        extra_roots: &[PathBuf],
        timeout: Duration,
        rom: Option<PathBuf>,
    ) -> Environment {
        let roots = std::iter::once(base)
            .chain(extra_roots.iter().map(PathBuf::as_path))
            .map(|root| follow_links(&normalize(root)))
            .collect();
        Environment {
            roots,
            timeout,
            deadline: Cell::new(Instant::now() + timeout),
            capture: RefCell::new(None),
            rom,
            booted: RefCell::new(None),
            machines: Rc::new(()),
        }
    }

    pub fn base(&self) -> &Path {
        &self.roots[0]
    }

    pub fn resolve(&self, path: &str) -> mlua::Result<PathBuf> {
        let joined = self.base().join(path);
        let resolved = follow_links(&normalize(&joined));
        if self.roots.iter().any(|root| resolved.starts_with(root)) {
            Ok(resolved)
        } else {
            Err(mlua::Error::runtime(format!(
                "{path} is outside the script folder and the artifacts folder"
            )))
        }
    }

    pub fn restart_clock(&self) {
        self.deadline.set(Instant::now() + self.timeout);
    }

    pub fn expired(&self) -> bool {
        Instant::now() >= self.deadline.get()
    }

    pub fn check_deadline(&self) -> mlua::Result<()> {
        if self.expired() {
            Err(mlua::Error::runtime(self.timeout_message()))
        } else {
            Ok(())
        }
    }

    pub fn timeout_message(&self) -> String {
        format!("timed out after {} s", self.timeout.as_secs_f64())
    }

    pub fn capture_output(&self) {
        *self.capture.borrow_mut() = Some(String::new());
    }

    pub fn take_output(&self) -> String {
        self.capture
            .borrow_mut()
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    pub fn write_output(&self, text: &str) {
        match self.capture.borrow_mut().as_mut() {
            Some(buffer) => buffer.push_str(text),
            None => {
                let mut stdout = std::io::stdout().lock();
                let _ = stdout.write_all(text.as_bytes());
                let _ = stdout.flush();
            }
        }
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in absolute(path).components() {
        match component {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            other => result.push(other),
        }
    }
    result
}

fn follow_links(path: &Path) -> PathBuf {
    let mut existing = path.to_path_buf();
    let mut missing = Vec::new();
    loop {
        if let Ok(mut canonical) = existing.canonicalize() {
            canonical.extend(missing.iter().rev());
            return canonical;
        }
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                missing.push(name.to_os_string());
                existing = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

pub fn environment(lua: &Lua) -> mlua::Result<AppDataRef<'_, Environment>> {
    lua.app_data_ref::<Environment>()
        .ok_or_else(|| mlua::Error::runtime("the script environment is missing"))
}

pub fn read_limited(path: &Path, limit: u64) -> mlua::Result<Vec<u8>> {
    let failed = |error: std::io::Error| {
        mlua::Error::runtime(format!("failed to read {}: {error}", path.display()))
    };
    let size = fs::metadata(path).map_err(failed)?.len();
    if size > limit {
        return Err(mlua::Error::runtime(format!(
            "{} is {size} bytes, the limit is {limit} bytes",
            path.display()
        )));
    }
    fs::read(path).map_err(failed)
}
