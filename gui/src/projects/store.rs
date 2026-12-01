use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use cebox_core::{LCD_HEIGHT, LCD_WIDTH, png};

const META_FILE: &str = "meta";
const ACTIVE_FILE: &str = "active";
const AUTOSAVE_FILE: &str = "autosave.cebox";
const SLOT_FOLDER: &str = "slots";
const STATE_EXTENSION: &str = "cebox";
const THUMBNAIL_EXTENSION: &str = "png";
const META_EXTENSION: &str = "meta";
const PARTIAL_EXTENSION: &str = "partial";
const DEFAULT_PROJECT: &str = "Default";
const NAME_LIMIT: usize = 48;
const PROJECT_PREFIX: &str = "p";
const SLOT_PREFIX: &str = "s";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub id: String,
    pub name: String,
    pub saved: u64,
    pub state: PathBuf,
    pub thumbnail: PathBuf,
}

pub struct Store {
    root: PathBuf,
}

pub fn clean_name(text: &str) -> String {
    let name: String = text
        .chars()
        .filter(|character| !character.is_control())
        .take(NAME_LIMIT)
        .collect();
    name.trim().to_string()
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
}

fn read_meta(path: &Path) -> Vec<(String, String)> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

fn meta_value<'a>(meta: &'a [(String, String)], key: &str) -> Option<&'a str> {
    meta.iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let partial = path.with_extension(PARTIAL_EXTENSION);
    fs::write(&partial, bytes)
        .map_err(|error| format!("could not write {}: {error}", partial.display()))?;
    fs::rename(&partial, path)
        .map_err(|error| format!("could not write {}: {error}", path.display()))
}

fn create_folder(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path)
        .map_err(|error| format!("could not create {}: {error}", path.display()))
}

fn unique_id(prefix: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut stamp = now_millis();
    loop {
        let id = format!("{prefix}{stamp}");
        if !taken(&id) {
            return id;
        }
        stamp += 1;
    }
}

impl Store {
    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }

    pub fn prepare(&self, legacy_session: Option<&Path>) -> Result<Project, String> {
        create_folder(&self.root)?;
        if let Some(project) = self.active() {
            return Ok(project);
        }
        let project = match self.projects().into_iter().next() {
            Some(project) => project,
            None => {
                let project = self.create(DEFAULT_PROJECT)?;
                if let Some(session) = legacy_session.filter(|path| path.is_file()) {
                    let _ = fs::rename(session, self.autosave(&project));
                }
                project
            }
        };
        self.set_active(&project)?;
        Ok(project)
    }

    fn folder(&self, project: &Project) -> PathBuf {
        self.root.join(&project.id)
    }

    fn slot_folder(&self, project: &Project) -> PathBuf {
        self.folder(project).join(SLOT_FOLDER)
    }

    pub fn autosave(&self, project: &Project) -> PathBuf {
        self.folder(project).join(AUTOSAVE_FILE)
    }

    pub fn projects(&self) -> Vec<Project> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut projects: Vec<Project> = entries
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|id| valid_id(id))
            .map(|id| {
                let meta = read_meta(&self.root.join(&id).join(META_FILE));
                let name = meta_value(&meta, "name").map_or_else(|| id.clone(), clean_name);
                Project { id, name }
            })
            .collect();
        projects.sort_by(|left, right| left.id.cmp(&right.id));
        projects
    }

    pub fn active(&self) -> Option<Project> {
        let id = fs::read_to_string(self.root.join(ACTIVE_FILE)).ok()?;
        self.projects()
            .into_iter()
            .find(|project| project.id == id.trim())
    }

    pub fn set_active(&self, project: &Project) -> Result<(), String> {
        write_atomic(&self.root.join(ACTIVE_FILE), project.id.as_bytes())
    }

    pub fn create(&self, name: &str) -> Result<Project, String> {
        let name = clean_name(name);
        let name = if name.is_empty() {
            DEFAULT_PROJECT.to_string()
        } else {
            name
        };
        let id = unique_id(PROJECT_PREFIX, |id| self.root.join(id).exists());
        let project = Project { id, name };
        create_folder(&self.slot_folder(&project))?;
        self.rename_project(&project, &project.name)?;
        Ok(project)
    }

    pub fn rename_project(&self, project: &Project, name: &str) -> Result<(), String> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err("a project needs a name".to_string());
        }
        write_atomic(
            &self.folder(project).join(META_FILE),
            format!("name={name}\n").as_bytes(),
        )
    }

    pub fn delete_project(&self, project: &Project) -> Result<(), String> {
        if self.projects().len() <= 1 {
            return Err("keep at least one project".to_string());
        }
        fs::remove_dir_all(self.folder(project))
            .map_err(|error| format!("could not delete {}: {error}", project.name))
    }

    pub fn slots(&self, project: &Project) -> Vec<Slot> {
        let folder = self.slot_folder(project);
        let Ok(entries) = fs::read_dir(&folder) else {
            return Vec::new();
        };
        let mut slots: Vec<Slot> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == STATE_EXTENSION)
            })
            .filter_map(|path| {
                let id = path.file_stem()?.to_str()?.to_string();
                valid_id(&id).then_some(())?;
                let meta = read_meta(&folder.join(&id).with_extension(META_EXTENSION));
                Some(Slot {
                    name: meta_value(&meta, "name").map_or_else(|| id.clone(), clean_name),
                    saved: meta_value(&meta, "saved")
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(0),
                    thumbnail: folder.join(&id).with_extension(THUMBNAIL_EXTENSION),
                    state: path,
                    id,
                })
            })
            .collect();
        slots.sort_by(|left, right| right.saved.cmp(&left.saved).then(right.id.cmp(&left.id)));
        slots
    }

    pub fn save_slot(
        &self,
        project: &Project,
        name: &str,
        state: &[u8],
        pixels: &[u32],
    ) -> Result<Slot, String> {
        let folder = self.slot_folder(project);
        create_folder(&folder)?;
        let id = unique_id(SLOT_PREFIX, |id| {
            folder.join(id).with_extension(STATE_EXTENSION).exists()
        });
        let base = folder.join(&id);
        let thumbnail = base.with_extension(THUMBNAIL_EXTENSION);
        if pixels.len() == LCD_WIDTH * LCD_HEIGHT {
            write_atomic(&thumbnail, &png::encode(pixels, LCD_WIDTH, LCD_HEIGHT))?;
        }
        let saved = now();
        let name = clean_name(name);
        write_atomic(
            &base.with_extension(META_EXTENSION),
            format!("name={name}\nsaved={saved}\n").as_bytes(),
        )?;
        let state_path = base.with_extension(STATE_EXTENSION);
        write_atomic(&state_path, state)?;
        Ok(Slot {
            id,
            name,
            saved,
            state: state_path,
            thumbnail,
        })
    }

    pub fn rename_slot(&self, project: &Project, slot: &Slot, name: &str) -> Result<(), String> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err("a save needs a name".to_string());
        }
        let meta = self
            .slot_folder(project)
            .join(&slot.id)
            .with_extension(META_EXTENSION);
        write_atomic(
            &meta,
            format!("name={name}\nsaved={}\n", slot.saved).as_bytes(),
        )
    }

    pub fn delete_slot(&self, project: &Project, slot: &Slot) -> Result<(), String> {
        let base = self.slot_folder(project).join(&slot.id);
        for extension in [THUMBNAIL_EXTENSION, META_EXTENSION] {
            let _ = fs::remove_file(base.with_extension(extension));
        }
        fs::remove_file(base.with_extension(STATE_EXTENSION))
            .map_err(|error| format!("could not delete {}: {error}", slot.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> Store {
        let root = std::env::temp_dir().join(format!("cebox-projects-{name}-{}", now_millis()));
        let _ = fs::remove_dir_all(&root);
        Store::new(root)
    }

    #[test]
    fn the_first_start_makes_a_default_project_and_adopts_the_old_session() {
        let store = store("first");
        let legacy = std::env::temp_dir().join(format!("cebox-legacy-{}.cebox", now_millis()));
        fs::write(&legacy, b"state").unwrap();
        let project = store.prepare(Some(&legacy)).unwrap();
        assert_eq!(project.name, DEFAULT_PROJECT);
        assert_eq!(fs::read(store.autosave(&project)).unwrap(), b"state");
        assert!(!legacy.exists());
        assert_eq!(store.prepare(None).unwrap(), project);
        fs::remove_dir_all(&store.root).unwrap();
    }

    #[test]
    fn slots_save_rename_list_newest_first_and_delete() {
        let store = store("slots");
        let project = store.prepare(None).unwrap();
        let pixels = vec![0x00FF_8800; LCD_WIDTH * LCD_HEIGHT];
        let first = store
            .save_slot(&project, "Before the boss", b"one", &pixels)
            .unwrap();
        let second = store
            .save_slot(&project, "After\nthe boss", b"two", &[])
            .unwrap();
        assert!(first.thumbnail.is_file() && !second.thumbnail.exists());
        let slots = store.slots(&project);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].name, "Afterthe boss");
        store.rename_slot(&project, &first, "Checkpoint").unwrap();
        assert!(
            store
                .slots(&project)
                .iter()
                .any(|slot| slot.name == "Checkpoint")
        );
        assert_eq!(fs::read(&first.state).unwrap(), b"one");
        store.delete_slot(&project, &first).unwrap();
        assert_eq!(
            store.slots(&project),
            vec![store.slots(&project)[0].clone()]
        );
        assert!(!first.thumbnail.exists());
        fs::remove_dir_all(&store.root).unwrap();
    }

    #[test]
    fn projects_are_created_renamed_switched_and_the_last_one_is_kept() {
        let store = store("projects");
        let default = store.prepare(None).unwrap();
        let game = store.create("  Game dev  ").unwrap();
        assert_eq!(game.name, "Game dev");
        store.set_active(&game).unwrap();
        assert_eq!(store.active(), Some(game.clone()));
        store.rename_project(&game, "Games").unwrap();
        assert!(store.rename_project(&game, "\n").is_err());
        assert_eq!(store.projects().len(), 2);
        store.delete_project(&default).unwrap();
        assert!(store.delete_project(&game).is_err());
        assert_eq!(store.projects()[0].name, "Games");
        fs::remove_dir_all(&store.root).unwrap();
    }

    #[test]
    fn hostile_folder_contents_are_ignored() {
        let store = store("hostile");
        let project = store.prepare(None).unwrap();
        let slots = store.slot_folder(&project);
        fs::write(slots.join("../../escape.cebox"), b"x").unwrap();
        fs::write(slots.join("bad name.cebox"), b"x").unwrap();
        fs::write(slots.join("s1.meta"), b"name=\x01\x02\nsaved=nope").unwrap();
        fs::write(slots.join("s1.cebox"), b"x").unwrap();
        let listed = store.slots(&project);
        assert_eq!(listed.len(), 1);
        assert_eq!((listed[0].name.as_str(), listed[0].saved), ("", 0));
        fs::remove_dir_all(&store.root).unwrap();
    }
}
