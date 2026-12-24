//! What is configured: the libraries, and which of them each project uses. Kept in the plugin's
//! storage. Libraries come from `appsscript.json` and are downloaded with clasp (see `versions`).
//! Files and folders attached to a library are read from the project they are in, and copied to
//! the plugin's folder, so that they still work while that project is closed.

use std::collections::BTreeMap;
use std::rc::Rc;

use openidea_plugin::{Error, Project, host};
use serde::{Deserialize, Serialize};

use crate::model::{File, Library};
use crate::typings;
use crate::versions::{CLASP_FILE, clasp_script_id};

const LIBRARIES: &str = "libraries";
const PROJECT: &str = "project:";
/// Set once `auto_enable` is what the user chose, see `libraries`.
const AUTO_CHOSEN: &str = "auto-enable-chosen";
const SOURCES: [&str; 4] = [".js", ".gs", ".mjs", ".cjs"];
const DECLARATIONS: &str = ".d.ts";
const MAX_FILES: u32 = 5000;
/// Larger files are bundles, not sources.
const MAX_SIZE: usize = 2 << 20;
pub const BASE: &str = "@types/google-apps-script";
const OWN_LABEL: &str = "@types/google-apps-script (from node_modules)";

/// Path and text of files.
pub type Sources = Vec<(String, String)>;

pub const BASE_INDEX: &str = "node_modules/@types/google-apps-script/index.d.ts";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryConfig {
    pub name: String,
    /// Attached files and folders, absolute, with `/`. None for a library that only clasp has.
    pub paths: Vec<String>,
    pub auto_enable: bool,
    pub doc_urls: Vec<String>,
    /// Before 0.3.0 there was one.
    #[serde(skip_serializing)]
    pub doc_url: String,
}

impl Default for LibraryConfig {
    fn default() -> LibraryConfig {
        LibraryConfig {
            name: String::new(),
            paths: Vec::new(),
            auto_enable: true,
            doc_urls: Vec::new(),
            doc_url: String::new(),
        }
    }
}

/// A downloaded version (`None`: HEAD) of a script.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    pub script_id: String,
    pub version: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectConfig {
    pub enabled: bool,
    /// The Apps Script types themselves are switched off, while libraries are on.
    pub without_base: bool,
    /// Names of the active libraries.
    pub active: Vec<String>,
    /// The plugin made a `jsconfig.json` before 0.8.0, and the user wasn't told yet that it can go.
    pub typed: bool,
    /// Names already imported from `appsscript.json`, so that one switched off stays off.
    pub imported: Vec<String>,
    /// The download of each library that was used last, for when the wanted one can't be downloaded.
    pub used: BTreeMap<String, Download>,
}

impl ProjectConfig {
    /// Follows the libraries of `appsscript.json`: gone ones are switched off unless they have files
    /// of their own, and new ones on if `switches_on` says so. True if anything changed.
    pub fn import(
        &mut self,
        listed: &[&str],
        libraries: &[LibraryConfig],
        switches_on: impl Fn(&LibraryConfig) -> bool,
    ) -> bool {
        let before = self.clone();
        let (base, mut active) = (self.has_base(), std::mem::take(&mut self.active));
        let config = |name: &str| libraries.iter().find(|l| l.name == name);
        let has_files = |name: &str| config(name).is_some_and(|l| !l.paths.is_empty());
        active.retain(|n| listed.contains(&n.as_str()) || !before.imported.contains(n) || has_files(n));
        for name in listed.iter().filter(|n| before.imported.iter().all(|i| i != *n)) {
            if active.iter().all(|a| a != name) && config(name).is_some_and(&switches_on) {
                active.push((*name).to_owned());
            }
        }
        self.imported = listed.iter().map(|n| (*n).to_owned()).collect();
        self.switch(base, active);
        *self != before
    }

    /// The environment is on while anything of it is.
    pub fn switch(&mut self, base: bool, active: Vec<String>) {
        self.enabled = base || !active.is_empty();
        self.without_base = self.enabled && !base;
        self.active = active;
    }

    pub fn has_base(&self) -> bool {
        self.enabled && !self.without_base
    }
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
    let mut all: Vec<LibraryConfig> = load(LIBRARIES);
    // Up to 0.8.0-dev.5 an imported library was stored as not enabled automatically, though it was.
    if host::storage::get(AUTO_CHOSEN).ok().flatten().is_none() {
        all.iter_mut().filter(|l| l.paths.is_empty()).for_each(|l| l.auto_enable = true);
    }
    for library in &mut all {
        let url = std::mem::take(&mut library.doc_url);
        if !url.is_empty() && library.doc_urls.is_empty() {
            library.doc_urls.push(url);
        }
    }
    all
}

pub fn save_libraries(libraries: &[LibraryConfig]) -> Result<(), Error> {
    save(LIBRARIES, &libraries)?;
    host::storage::set(AUTO_CHOSEN, "true")
}

pub fn project_config(root: &str) -> ProjectConfig {
    load(&format!("{PROJECT}{root}"))
}

pub fn save_project(root: &str, config: &ProjectConfig) -> Result<(), Error> {
    save(&format!("{PROJECT}{root}"), config)
}

/// The scripts that projects used under a library's name, those of `root` first.
pub fn used_scripts(root: &str, name: &str) -> Vec<String> {
    let mut keys = host::storage::keys(PROJECT).unwrap_or_default();
    let own = format!("{PROJECT}{root}");
    keys.sort_by_key(|key| *key != own);
    keys.iter().filter_map(|key| Some(load::<ProjectConfig>(key).used.remove(name)?.script_id)).collect()
}

/// Renames a library in every project, or removes it.
pub fn replace_in_projects(old: &str, new: Option<&str>) -> Result<(), Error> {
    for key in host::storage::keys(PROJECT)? {
        let mut config: ProjectConfig = load(&key);
        let Some(at) = config.active.iter().position(|n| n == old) else { continue };
        match new {
            Some(new) => new.clone_into(&mut config.active[at]),
            None => {
                let (base, mut active) = (config.has_base(), std::mem::take(&mut config.active));
                active.remove(at);
                config.switch(base, active);
            }
        }
        save(&key, &config)?;
    }
    Ok(())
}

pub fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

/// Why a library can't have this name.
pub fn name_problem(name: &str, own: Option<&str>, libraries: &[LibraryConfig]) -> Option<String> {
    if name.is_empty() {
        Some("Library name cannot be empty.".into())
    } else if name.eq_ignore_ascii_case(BASE) {
        Some(format!("'{name}' is reserved as the base Apps Script types library."))
    } else if !is_identifier(name) {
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
    files: Sources,
}

fn snapshot_path(name: &str) -> Result<String, Error> {
    Ok(format!("{}/library.{name}.json", slashes(&host::fs::plugin_dir()?)))
}

fn is_source(path: &str) -> bool {
    is_script(path) || path.ends_with(DECLARATIONS)
}

/// The scripts and declarations in a folder outside the projects, without dependencies and tools.
pub fn read_folder(folder: &str) -> Result<Sources, Error> {
    let directory = host::fs::stat(&host::fs::plugin_dir()?)?.kind;
    let mut folders = vec![folder.to_owned()];
    let mut out = Sources::new();
    while let Some(folder) = folders.pop() {
        for entry in host::fs::read_dir(&folder)? {
            let path = format!("{folder}/{}", entry.name);
            if entry.kind == directory {
                if entry.name != "node_modules" && !entry.name.starts_with('.') {
                    folders.push(path);
                }
            } else if is_source(&path)
                && let Some(text) = host::fs::read_file(&path).ok().filter(|t| t.len() <= MAX_SIZE)
            {
                out.push((path, text));
                if out.len() >= MAX_FILES as usize {
                    return Ok(out);
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

fn read_path(path: &str) -> Result<Sources, Error> {
    let Some(project) = host::project_of(path) else {
        if is_source(path) {
            return Ok(vec![(path.to_owned(), host::fs::read_file(path)?)]);
        }
        return read_folder(path);
    };
    let root = slashes(&project.root()?);
    let folder = path.strip_prefix(&root).unwrap_or_default().trim_start_matches('/');
    let found = if is_source(path) { vec![path.to_owned()] } else { scripts(&project, &root, folder, true) };
    if found.is_empty() && !project.exists(path)? {
        return Err(Error::NotFound(path.to_owned()));
    }
    let read = |file: String| Some((slashes(&file), project.read_file(&file).ok().filter(|t| t.len() <= MAX_SIZE)?));
    Ok(found.into_iter().filter_map(read).collect())
}

/// The script an attached file or folder belongs to, by the `.clasp.json` of its project, or else
/// the one next to it.
pub fn script_of(path: &str) -> Option<String> {
    let text = match host::project_of(path) {
        Some(project) => project.read_file(&format!("{}/{CLASP_FILE}", slashes(&project.root().ok()?))).ok()?,
        None => {
            let parent = path.rsplit_once('/').map(|(folder, _)| folder);
            let mut folders = [Some(path), parent].into_iter().flatten();
            folders.find_map(|folder| host::fs::read_file(&format!("{folder}/{CLASP_FILE}")).ok())?
        }
    };
    clasp_script_id(&text)
}

/// Whether all attached files of a library can be read now.
pub fn has_readable_files(config: &LibraryConfig) -> bool {
    let is_readable = |path: &String| match host::project_of(path) {
        Some(project) => project.exists(path).unwrap_or(false),
        None => host::fs::stat(path).is_ok(),
    };
    !config.paths.is_empty() && config.paths.iter().all(is_readable)
}

/// The library's own files as they are now, or else the copy of them, and the path that can't be
/// read.
fn own_sources(config: &LibraryConfig) -> (Sources, Option<String>) {
    let copy = snapshot_path(&config.name);
    let mut files = Sources::new();
    for path in &config.paths {
        let Ok(found) = read_path(path) else {
            let text = copy.and_then(|p| host::fs::read_file(&p)).unwrap_or_default();
            return (serde_json::from_str::<Snapshot>(&text).unwrap_or_default().files, Some(path.clone()));
        };
        for file in found {
            if files.iter().all(|(p, _)| *p != file.0) {
                files.push(file);
            }
        }
    }
    let snapshot = Snapshot { files };
    if let (Ok(path), Ok(text)) = (&copy, serde_json::to_string(&snapshot)) {
        write_changed(path, &text);
    }
    (snapshot.files, None)
}

/// The library with its own files, and the path that can't be read. With `downloaded` files
/// it has those, and its own `.d.ts` files: Apps Script doesn't store them.
pub fn read_library(config: &LibraryConfig, downloaded: Option<Sources>) -> (Library, Option<String>) {
    let (own, unreadable) = own_sources(config);
    let sources = match downloaded {
        None => own,
        Some(mut files) => {
            let parent = |path: &str| path.rsplit_once('/').map(|(p, _)| p.to_owned()).unwrap_or_default();
            let is_direct = |path: &str| config.paths.iter().any(|p| *p == path || *p == parent(path));
            files.extend(own.into_iter().filter(|(p, _)| p.ends_with(DECLARATIONS) && is_direct(p)));
            files
        }
    };
    let files = sources.iter().filter_map(|(path, text)| File::parse(path, text)).map(Rc::new).collect();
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

/// Which Apps Script types the project gets, for display.
pub fn base_label(project: &Project) -> &'static str {
    if has_base_types(project) { OWN_LABEL } else { typings::BUNDLED_LABEL }
}

/// Puts types that come with the plugin where the language server can read them, and returns the path.
pub fn write_bundled(folder: &str, name: &str, text: &str) -> String {
    let path = format!("{folder}/{name}");
    if host::fs::stat(&path).is_ok_and(|s| s.size == text.len() as u64) {
        return path;
    }
    if let Err(e) = host::fs::write_file(&path, text) {
        host::log(openidea_plugin::LogLevel::Warn, &format!("{path}: {e}"));
    }
    path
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
