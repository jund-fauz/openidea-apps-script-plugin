//! What is configured: the libraries, and which of them each project uses. Kept in the plugin's
//! storage. The library sources are read from the project they are in, and copied to the
//! plugin's folder, so that they still work while that project is closed.

use std::rc::Rc;

use openidea_plugin::{Error, Project, host};
use serde::{Deserialize, Serialize};

use crate::model::{File, Library};
use crate::typings;

const LIBRARIES: &str = "libraries";
const PROJECT: &str = "project:";
const SOURCES: [&str; 4] = [".js", ".gs", ".mjs", ".cjs"];
const DECLARATIONS: &str = ".d.ts";
const MAX_FILES: u32 = 5000;
/// Larger files are bundles, not sources.
const MAX_SIZE: usize = 2 << 20;
pub const BASE: &str = "google-apps-script";
const BASE_INDEX: &str = "node_modules/@types/google-apps-script/index.d.ts";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryConfig {
    pub name: String,
    /// Files and folders, absolute, with `/`.
    pub paths: Vec<String>,
    pub auto_enable: bool,
    pub doc_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectConfig {
    pub enabled: bool,
    /// Names of the active libraries.
    pub active: Vec<String>,
    /// The project's `jsconfig.json` extends the generated one, which has to stay up to date.
    pub typed: bool,
}

pub fn slashes(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_owned()
}

pub fn is_inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || folder.is_empty())
}

fn load<T: Default + for<'a> Deserialize<'a>>(key: &str) -> T {
    let text = host::storage::get(key).ok().flatten();
    text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(key: &str, value: &impl Serialize) -> Result<(), Error> {
    host::storage::set(key, &serde_json::to_string(value).map_err(|e| Error::Failed(e.to_string()))?)
}

pub fn libraries() -> Vec<LibraryConfig> {
    load(LIBRARIES)
}

pub fn save_libraries(libraries: &[LibraryConfig]) -> Result<(), Error> {
    save(LIBRARIES, &libraries)
}

pub fn project_config(root: &str) -> ProjectConfig {
    load(&format!("{PROJECT}{root}"))
}

pub fn save_project(root: &str, config: &ProjectConfig) -> Result<(), Error> {
    save(&format!("{PROJECT}{root}"), config)
}

/// Renames a library in every project, or removes it.
pub fn replace_in_projects(old: &str, new: Option<&str>) -> Result<(), Error> {
    for key in host::storage::keys(PROJECT)? {
        let mut config: ProjectConfig = load(&key);
        let Some(at) = config.active.iter().position(|n| n == old) else { continue };
        match new {
            Some(new) => new.clone_into(&mut config.active[at]),
            None => drop(config.active.remove(at)),
        }
        save(&key, &config)?;
    }
    Ok(())
}

/// Why a library can't have this name.
pub fn name_problem(name: &str, own: Option<&str>, libraries: &[LibraryConfig]) -> Option<String> {
    let mut chars = name.chars();
    let is_identifier = chars.next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$');
    if name.is_empty() {
        Some("Library name cannot be empty.".into())
    } else if name.eq_ignore_ascii_case(BASE) {
        Some(format!("'{name}' is reserved as the base Apps Script types library."))
    } else if !is_identifier {
        Some(format!("'{name}' is not a JavaScript name. Use the library's identifier in the script, such as MASTER."))
    } else if own != Some(name) && libraries.iter().any(|l| l.name == name) {
        Some(format!("A library named '{name}' is already configured."))
    } else {
        None
    }
}

pub fn is_script(path: &str) -> bool {
    SOURCES.iter().any(|e| path.ends_with(e))
}

/// Script files of a folder of the project (`""`: all of it), without dependencies and tools.
pub fn scripts(project: &Project, root: &str, folder: &str, declarations: bool) -> Vec<String> {
    let mut out = Vec::new();
    for extension in SOURCES.iter().chain(declarations.then_some(&DECLARATIONS)) {
        let glob = if folder.is_empty() { format!("**/*{extension}") } else { format!("{folder}/**/*{extension}") };
        out.extend(project.find_files(&glob, MAX_FILES).unwrap_or_default());
    }
    out.retain(|p| {
        let path = slashes(p);
        let inside = path.strip_prefix(root).unwrap_or(&path);
        !inside.split('/').any(|part| part == "node_modules" || part.len() > 1 && part.starts_with('.'))
    });
    out.sort();
    out.dedup();
    out
}

pub fn read_script(project: &Project, path: &str) -> Option<File> {
    let text = project.read_file(path).ok().filter(|t| t.len() <= MAX_SIZE)?;
    File::parse(&slashes(path), &text)
}

#[derive(Default, Serialize, Deserialize)]
struct Snapshot {
    /// Path and text.
    files: Vec<(String, String)>,
}

fn snapshot_path(name: &str) -> Result<String, Error> {
    Ok(format!("{}/library.{name}.json", slashes(&host::fs::plugin_dir()?)))
}

/// The sources as they are now. The error names the path no open project has.
fn read_sources(config: &LibraryConfig) -> Result<Vec<(String, String)>, String> {
    let mut files: Vec<(String, String)> = Vec::new();
    for path in &config.paths {
        let project = host::project_of(path).ok_or_else(|| path.clone())?;
        let root = project.root().map(|r| slashes(&r)).map_err(|_| path.clone())?;
        let folder = path.strip_prefix(&root).unwrap_or_default().trim_start_matches('/');
        let found = if is_script(path) || path.ends_with(DECLARATIONS) {
            vec![path.clone()]
        } else {
            scripts(&project, &root, folder, true)
        };
        if found.is_empty() && project.exists(path).is_ok_and(|e| !e) {
            return Err(path.clone());
        }
        for file in found {
            let text = project.read_file(&file).ok().filter(|t| t.len() <= MAX_SIZE);
            let file = slashes(&file);
            if let Some(text) = text
                && files.iter().all(|(p, _)| *p != file)
            {
                files.push((file, text));
            }
        }
    }
    Ok(files)
}

/// The library from its sources, or else from the copy of them, and the path that can't be read.
pub fn read_library(config: &LibraryConfig) -> (Library, Option<String>) {
    let copy = snapshot_path(&config.name);
    let (sources, unreadable) = match read_sources(config) {
        Ok(files) => {
            let snapshot = Snapshot { files };
            if let (Ok(path), Ok(text)) = (&copy, serde_json::to_string(&snapshot)) {
                write_changed(path, &text);
            }
            (snapshot, None)
        }
        Err(path) => {
            let text = copy.and_then(|p| host::fs::read_file(&p)).unwrap_or_default();
            (serde_json::from_str(&text).unwrap_or_default(), Some(path))
        }
    };
    let files = sources.files.iter().filter_map(|(path, text)| File::parse(path, text)).map(Rc::new).collect();
    (Library::new(&config.name, files), unreadable)
}

/// Writes a file of the plugin's own folder, unless it already has this text.
pub fn write_changed(path: &str, text: &str) {
    if host::fs::read_file(path).is_ok_and(|old| old == text) {
        return;
    }
    if let Err(e) = host::fs::write_file(path, text) {
        host::log(openidea_plugin::LogLevel::Warn, &format!("{path}: {e}"));
    }
}

pub fn has_base_types(project: &Project) -> bool {
    project.exists(BASE_INDEX).unwrap_or(false)
}

/// Puts the types that come with the plugin where the language server can read them.
pub fn write_bundled_types(folder: &str) {
    let path = format!("{folder}/{}", typings::BUNDLED_NAME);
    if host::fs::stat(&path).is_ok_and(|s| s.size == typings::BUNDLED.len() as u64) {
        return;
    }
    if let Err(e) = host::fs::write_file(&path, typings::BUNDLED) {
        host::log(openidea_plugin::LogLevel::Warn, &format!("{path}: {e}"));
    }
}

fn bundled_types() -> Vec<Rc<File>> {
    thread_local! {
        static FILE: Option<Rc<File>> = File::parse(typings::BUNDLED_NAME, typings::BUNDLED).map(Rc::new);
    }
    FILE.with(|f| f.iter().cloned().collect())
}

/// The declarations `@types/google-apps-script` refers to, for the names of its types. The
/// project's own copy comes first.
pub fn read_base_types(project: &Project) -> Vec<Rc<File>> {
    let Ok(index) = project.read_file(BASE_INDEX) else { return bundled_types() };
    let folder = BASE_INDEX.trim_end_matches("index.d.ts");
    let referred = index.lines().filter_map(|l| l.trim().strip_prefix("/// <reference path=\"")?.split('"').next());
    referred.filter_map(|name| read_script(project, &format!("{folder}{name}"))).map(Rc::new).collect()
}
