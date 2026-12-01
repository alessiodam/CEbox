mod store;
mod view;

use std::path::PathBuf;

use crate::settings::config_path;

pub use store::{Project, Slot, Store};
pub use view::ProjectsView;

const PROJECTS_FOLDER: &str = "projects";
const LEGACY_SESSION: &str = "session.cebox";

pub fn open() -> Option<(Store, Project)> {
    let store = Store::new(config_path(PROJECTS_FOLDER)?);
    let legacy = config_path(LEGACY_SESSION);
    let project = store.prepare(legacy.as_deref()).ok()?;
    Some((store, project))
}

pub fn active_autosave() -> Option<PathBuf> {
    let (store, project) = open()?;
    Some(store.autosave(&project))
}
