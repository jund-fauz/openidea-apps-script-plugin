//! The plugin itself: events in, published problems and status items out, and the commands.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

use openidea_plugin::hover::{Hover, HoverProvider};
use openidea_plugin::language_features::{CodeLens, LanguageFeatures};
use openidea_plugin::providers::{CodeAction, CompletionList, Document, Providers};
use openidea_plugin::{
    Context, Diagnostic, Error, Event, EventKind, Invocation, Location, NotificationAction, NotificationLevel, PickItem, Plugin,
    Position, Project, Range, ScriptLibraries, StatusItem, StatusMenuEntry, SubscriptionOptions, TextEdit, host, register_plugin, text,
};

use crate::environment::{self as env, Download, LibraryConfig, ProjectConfig, is_inside, slashes};
use crate::model::{Edit, File, Library, World};
use crate::services::Service;
use crate::typecheck::{self, Checker, Mode};
use crate::typings;
use crate::versions::{self, Dependency, Problem, Refresh};
use crate::{checks, completion, hints, hover, imports, services, suppress, syntax};

mod dialogs;

/// The status items while the environment is on and off. An item's icon can't change, so there are
/// two, of which one is hidden.
const STATUS: &str = "environment";
const STATUS_OFF: &str = "environment-off";
/// A status item menu has at most 64 entries.
const MAX_MENU: usize = 64;
const START: &str = "start";
const VERSIONS: &str = "versions";
const TYPES: &str = "types";
const REFRESH: &str = "refresh";
const PROBLEMS: &str = "problems";
/// With the project's key: shows the status in a window whose libraries another one downloads.
const STATUS_TIMER: &str = "status.";
/// The host refuses shorter timers.
const START_DELAY_MS: u32 = 250;
const TYPE_DELAY_MS: u32 = 300;
const PROBLEMS_DELAY_MS: u32 = 1000;
const STATUS_DELAY_MS: u32 = 1000;
const REFRESH_DELAY_MS: u32 = 500;
/// How old the latest code of a library gets while its project is worked on.
const HEAD_AGE: Duration = Duration::from_secs(5 * 60);
/// How long files are checked at a time: meanwhile completion has to wait.
const PROBLEMS_SLICE: Duration = Duration::from_millis(40);
/// The host watches at most 32 paths.
const MAX_WATCHED: usize = 32;
/// The host runs at most 8 processes of a plugin.
const MAX_CHECKERS: usize = 6;
/// Remembers that the user was told about the permission to run Node.js.
const TOLD_NODE: &str = "told-node";
const NODE_URL: &str = "https://nodejs.org/en/download";
const API_URL: &str = "https://script.google.com/home/usersettings";
const INSTALL_CLASP: &str = "npm install -g @google/clasp";
const LOG_IN: &str = "clasp login";
const OLD_CONFIG: &str =
    "jsconfig.json was made by an earlier version of this plugin and is no longer needed. Delete it, so that the types come straight from the plugin.";

#[derive(Default)]
struct State {
    config: ProjectConfig,
    /// The project's scripts by path, without library sources.
    files: BTreeMap<String, Rc<File>>,
    /// Those of them that don't parse now: `files` has what they were before.
    broken: BTreeSet<String>,
    libraries: Vec<Rc<Library>>,
    types: Vec<Rc<File>>,
    /// The project's own `.d.ts` files.
    declarations: Vec<String>,
    /// The folders with an `appsscript.json`: each is a script with globals of its own.
    scripts: Vec<String>,
    /// The advanced services each of those manifests turns on.
    services: BTreeMap<String, Vec<Service>>,
    /// The language server has the plugin's types, as no configuration of the project is in the way.
    typed: bool,
}

#[derive(Default)]
pub struct Main {
    /// Projects with the environment on, by root.
    projects: BTreeMap<String, State>,
    /// Roots that were looked at, also those with the environment off.
    seen: BTreeSet<String>,
    /// Libraries by name, or `NAME@script id.version` for downloaded ones.
    libraries: BTreeMap<String, Rc<Library>>,
    /// The libraries in the `appsscript.json` of each project that was looked at.
    manifests: BTreeMap<String, Vec<Dependency>>,
    /// Script ids whose latest code was downloaded in this session, and when.
    fresh: BTreeMap<String, Instant>,
    /// Libraries whose latest code is downloaded again, after `refreshing`: project and library.
    refreshes: VecDeque<(String, Dependency)>,
    refreshing: Option<(String, Dependency, Refresh)>,
    /// When that was last started by itself, so that a failing clasp isn't on every change.
    refreshed: Option<Instant>,
    /// The project whose user asked for it, and what was done since.
    asked: Option<(String, Vec<String>)>,
    /// Failed downloads already shown, by project, so that the same one isn't on every change.
    reported: BTreeMap<String, BTreeSet<String>>,
    /// Folders outside the projects that are watched, by project.
    watched: BTreeMap<String, BTreeSet<String>>,
    /// The type checkers of the projects, by root.
    checkers: BTreeMap<String, Checker>,
    /// The files that are open in any window.
    open: BTreeSet<String>,
    /// Files whose problems are still to be found, by project.
    unchecked: BTreeMap<String, BTreeSet<String>>,
    /// The files whose problems were published, by project, and whether there were any.
    published: BTreeMap<String, BTreeMap<String, bool>>,
    /// The hints of open files, and the text they are for.
    hints: BTreeMap<String, (String, Vec<ShownHint>)>,
    /// What the open dialogs are about, by project and dialog.
    dialogs: BTreeMap<(String, &'static str), serde_json::Value>,
}

#[derive(Clone)]
struct ShownHint {
    range: Range,
    title: String,
    targets: Vec<(String, String)>,
}

/// A `jsconfig.json` or `tsconfig.json` in the project, which the IDE uses instead of the plugin's
/// types.
#[derive(Debug, PartialEq, Eq)]
enum OwnConfig {
    /// Made by the plugin before 0.8.0.
    Old,
    /// Extends the generated one.
    Extends,
    /// Knows nothing of the plugin.
    Other(&'static str),
}

/// A line of the status item's menu.
enum Entry {
    Header(&'static str),
    Separator,
    Command { label: String, id: &'static str, arg: Option<String> },
}

fn entry(label: impl Into<String>, id: &'static str) -> Entry {
    Entry::Command { label: label.into(), id, arg: None }
}

fn entry_for(label: String, id: &'static str, arg: &str) -> Entry {
    Entry::Command { label, id, arg: Some(arg.to_owned()) }
}

fn is_on(setting: &str) -> bool {
    host::setting_bool(setting).unwrap_or(true)
}

fn info(title: &str, body: &str) {
    host::notify(NotificationLevel::Info, title, body);
}

fn warn(title: &str, body: &str, actions: &[NotificationAction]) {
    if host::notify_with_actions(NotificationLevel::Warning, title, body, actions).is_err() {
        host::notify(NotificationLevel::Warning, title, body);
    }
}

/// Like `warn`, in a window of the project, whichever window the current call is from.
fn warn_in(project: &Project, title: &str, body: &str, actions: &[NotificationAction]) {
    if project.notify(NotificationLevel::Warning, title, body, actions).is_err() {
        warn(title, body, actions);
    }
}

fn info_in(project: &Project, title: &str, body: &str) {
    if project.notify(NotificationLevel::Info, title, body, &[]).is_err() {
        info(title, body);
    }
}

fn root_of(project: &Project) -> Result<String, Error> {
    project.root().map(|r| slashes(&r))
}

fn text_edits(file: &File, edits: Vec<Edit>) -> Vec<TextEdit> {
    edits.into_iter().map(|e| TextEdit { range: file.range(e.start, e.end), text: e.text }).collect()
}

/// A name for the generated files of a project.
fn key_of(root: &str) -> String {
    let hash = root.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("p{hash:016x}")
}

impl State {
    fn world<'a>(&'a self, file: &'a File) -> World<'a> {
        World { file, project: &self.files, libraries: &self.libraries, types: &self.types }
    }

    /// Whether a file goes to Apps Script, rather than being one of the project's tools.
    fn is_pushed(&self, path: &str) -> bool {
        let is_script = path.ends_with(".js") || path.ends_with(".gs");
        is_script && (self.scripts.is_empty() || self.scripts.iter().any(|folder| is_inside(path, folder)))
    }

    /// The folder whose files share their globals with a file: that of the manifest, or else the project's.
    fn script_of<'a>(&'a self, root: &'a str, path: &str) -> &'a str {
        let folders = self.scripts.iter().filter(|f| is_inside(path, f));
        folders.max_by_key(|f| f.len()).map_or(root, String::as_str)
    }
}

impl Main {
    // Projects

    fn library(&mut self, config: &LibraryConfig, pin: Option<&Dependency>) -> Rc<Library> {
        let name = &config.name;
        let key = pin.map_or_else(|| name.clone(), |d| format!("{name}@{}.{}", d.script_id, d.version.unwrap_or(0)));
        if let Some(library) = self.libraries.get(&key) {
            return library.clone();
        }
        let files = pin.and_then(|d| versions::read(&d.script_id, d.version));
        let library = Rc::new(env::read_library(config, files).0);
        self.libraries.insert(key, library.clone());
        library
    }

    /// Forgets a library with all its versions. True if any was known.
    fn forget(&mut self, name: &str) -> bool {
        let before = self.libraries.len();
        self.libraries.retain(|key, _| key.split('@').next() != Some(name));
        self.libraries.len() != before
    }

    /// The manifest's entry of a library.
    fn dependency(&self, root: &str, name: &str) -> Option<&Dependency> {
        self.manifests.get(root)?.iter().find(|d| d.name == name)
    }

    /// The download the project uses in place of the library's attached files. For the latest code,
    /// those come first while they can be read. Until the version of the manifest is downloaded,
    /// this is the one that was used last, or else the latest code.
    fn pin(&self, root: &str, name: &str) -> Option<Dependency> {
        let wanted = self.dependency(root, name).filter(|d| d.version.is_some() || !has_files(name))?;
        let is_there = |version: &Option<u32>| versions::is_downloaded(&wanted.script_id, *version);
        if is_there(&wanted.version) {
            return Some(wanted.clone());
        }
        let used = env::project_config(root).used.remove(name).filter(|u| u.script_id == wanted.script_id);
        let version = used.map(|u| u.version).into_iter().chain([None]).find(is_there)?;
        Some(Dependency { version, ..wanted.clone() })
    }

    /// Whether the version of the manifest is there, rather than an earlier one.
    fn is_loaded(&self, root: &str, name: &str) -> bool {
        self.pin(root, name).is_some_and(|pin| Some(&pin) == self.dependency(root, name))
    }

    /// The name with the version the project uses, such as `MASTER v57`.
    fn label(&self, root: &str, name: &str) -> String {
        match self.pin(root, name).and_then(|d| d.version) {
            Some(version) => format!("{name} v{version}"),
            None => name.to_owned(),
        }
    }

    fn version_text(&self, root: &str, name: &str) -> Option<String> {
        Some(match self.dependency(root, name)?.version {
            None if has_files(name) || self.is_loaded(root, name) => "HEAD".into(),
            None => "HEAD, not loaded".into(),
            Some(v) if self.is_loaded(root, name) => format!("v{v}"),
            Some(v) => format!("v{v}, not loaded"),
        })
    }

    /// What is active, for display.
    fn active_labels(&self, project: &Project, root: &str, config: &ProjectConfig) -> Vec<String> {
        let base = config.has_base().then(|| env::base_label(project).to_owned());
        base.into_iter().chain(config.active.iter().map(|n| self.label(root, n))).collect()
    }

    /// Reads the project again if its environment is on.
    fn load(&mut self, project: &Project) -> Result<(), Error> {
        let root = root_of(project)?;
        self.seen.insert(root.clone());
        let mut config = env::project_config(&root);
        let manifest = versions::read_manifest(project).map(|(_, text)| text);
        // while it is edited and isn't JSON, what it said before still counts
        let is_known = manifest.as_deref().is_some_and(versions::is_valid);
        if is_known || manifest.is_none() {
            self.manifests.insert(root.clone(), manifest.map(|t| versions::parse(&t)).unwrap_or_default());
        }
        if config.enabled && is_known {
            self.import_listed(&root, &mut config, |l| l.auto_enable)?;
        }
        if !config.enabled {
            self.checkers.remove(&root);
            if let Some(state) = self.projects.remove(&root) {
                self.clear_problems(&root, state.files.into_keys().collect());
            }
            return disconnect(project, &root);
        }
        let _task = host::begin_task("Reading Apps Script files", false);
        let configs = env::libraries();
        let active: Vec<_> = configs.iter().filter(|l| config.active.contains(&l.name)).collect();
        let mut libraries = Vec::new();
        let used = config.used.clone();
        for library in &active {
            let name = &library.name;
            let pin = self.pin(&root, name);
            match (&pin, self.dependency(&root, name)) {
                (Some(d), Some(wanted)) if d == wanted => {
                    let download = Download { script_id: d.script_id.clone(), version: d.version };
                    config.used.insert(name.clone(), download);
                }
                (None, Some(Dependency { version: None, .. })) => drop(config.used.remove(name)),
                _ => {}
            }
            libraries.push(self.library(library, pin.as_ref()));
        }
        if config.used != used {
            env::save_project(&root, &config)?;
        }
        let is_library = |path: &str| active.iter().any(|l| l.paths.iter().any(|p| is_inside(path, p)));
        let known = self.projects.get(&root).map(|s| &s.files);
        let mut files = BTreeMap::new();
        let mut broken = BTreeSet::new();
        for path in env::scripts(project, &root, "", false).into_iter().filter(|p| !is_library(&slashes(p))) {
            if let Some(file) = env::read_script(project, &path) {
                files.insert(file.path.clone(), Rc::new(file));
            } else if let Some((path, file)) = known.and_then(|files| files.get_key_value(&slashes(&path))) {
                files.insert(path.clone(), file.clone());
                broken.insert(path.clone());
            }
        }
        let mut declarations = env::scripts(project, &root, "", true);
        declarations.retain(|p| p.ends_with(".d.ts") && !is_library(&slashes(p)));
        let declarations = declarations.iter().map(|p| absolute(&root, p)).collect();
        let types = if config.has_base() { env::read_base_types(project) } else { Vec::new() };
        let is_old = std::mem::take(&mut config.typed);
        let scripts = script_folders(project, &root);
        // like above, one that isn't JSON now keeps what it said
        let before = self.projects.get(&root).map(|s| &s.services);
        let enabled = |folder: &String| {
            let text = project.read_file(&format!("{folder}/{}", versions::MANIFEST)).ok()?;
            let services = if versions::is_valid(&text) {
                versions::parse_services(&text)
            } else {
                before?.get(folder)?.clone()
            };
            Some((folder.clone(), services))
        };
        let services = scripts.iter().filter_map(enabled).collect();
        let mut state =
            State { config, files, broken, libraries, types, declarations, scripts, services, typed: false };
        match self.connect(project, &root, &state) {
            Ok(()) => state.typed = gets_types(project, &root),
            Err(e) => host::log(openidea_plugin::LogLevel::Warn, &format!("types of {root}: {e}")),
        }
        if is_old {
            env::save_project(&root, &state.config)?;
            if own_config(project, &root)? == Some(OwnConfig::Old) {
                info_in(project, "Apps Script Environment", OLD_CONFIG);
            }
        }
        let is_gone = |path: &&String| !state.files.contains_key(*path) && !self.open.contains(*path);
        let gone = self.published.get(&root).map(|p| p.keys().filter(is_gone).cloned().collect()).unwrap_or_default();
        self.projects.insert(root.clone(), state);
        self.checkers.entry(root.clone()).or_default().changed();
        self.clear_problems(&root, gone);
        self.check_all(&root);
        Ok(())
    }

    /// Imports the libraries the manifest lists, unless they already were, and switches on those that
    /// `switches_on` says.
    fn import_listed(
        &self,
        root: &str,
        config: &mut ProjectConfig,
        switches_on: fn(&LibraryConfig) -> bool,
    ) -> Result<(), Error> {
        let mut libraries = env::libraries();
        let before = libraries.len();
        let mut listed = Vec::new();
        for library in self.manifests.get(root).into_iter().flatten() {
            let name = library.name.as_str();
            let is_new = libraries.iter().all(|l| l.name != name);
            if is_new && env::name_problem(name, None, &libraries).is_some() {
                continue;
            }
            // one that was removed stays away until it is imported again
            if is_new && !config.imported.iter().any(|n| n == name) {
                libraries.push(LibraryConfig { name: name.to_owned(), ..LibraryConfig::default() });
            }
            listed.push(name);
        }
        if libraries.len() != before {
            env::save_libraries(&libraries)?;
        }
        if config.import(&listed, &libraries, switches_on) {
            env::save_project(root, config)?;
        }
        Ok(())
    }

    fn load_once(&mut self, project: &Project) {
        if root_of(project).is_ok_and(|root| !self.seen.contains(&root)) {
            let _ = self.load(project);
            request_versions();
        }
    }

    fn load_all(&mut self) {
        for project in host::projects().unwrap_or_default() {
            let _ = self.load(&project);
        }
    }

    /// The project with the environment on that a file is in.
    fn state_of(&self, path: &str) -> Option<(&String, &State)> {
        self.projects.iter().filter(|(root, _)| is_inside(path, root)).max_by_key(|(root, _)| root.len())
    }

    /// Reads changed files again. True if any of them matters.
    fn update(&mut self, root: &str, paths: &[String]) -> bool {
        let Some(project) = host::project_of(root) else { return false };
        let configs = env::libraries();
        let mut changed = false;
        let mut stale = false;
        let mut manifest = false;
        let mut gone = Vec::new();
        for path in paths {
            let absolute = absolute(root, path);
            let name = absolute.rsplit('/').next().unwrap_or_default();
            manifest |= name == versions::MANIFEST || name == versions::CLASP_FILE;
            for library in &configs {
                if library.paths.iter().any(|p| is_inside(&absolute, p) || is_inside(p, &absolute)) {
                    stale |= self.forget(&library.name);
                }
            }
            let Some(state) = self.projects.get_mut(root) else { continue };
            if absolute.ends_with(".d.ts") && !absolute.contains("/node_modules/") {
                manifest = true;
            }
            let is_active = |l: &&LibraryConfig| state.config.active.contains(&l.name);
            let mut active = configs.iter().filter(is_active);
            if !env::is_script(&absolute)
                || absolute.contains("/node_modules/")
                || active.any(|l| l.paths.iter().any(|p| is_inside(&absolute, p)))
            {
                continue;
            }
            changed = true;
            match env::read_script(&project, &absolute) {
                Some(file) => {
                    state.broken.remove(&absolute);
                    state.files.insert(absolute, Rc::new(file));
                }
                // while a file doesn't parse, what it declared before still counts
                None if project.exists(&absolute).unwrap_or(false) => drop(state.broken.insert(absolute)),
                None => {
                    state.files.remove(&absolute);
                    gone.push(absolute);
                }
            }
        }
        self.clear_problems(root, gone);
        if manifest {
            let _ = self.load(&project);
            request_versions();
        }
        if stale {
            self.load_all();
        }
        let changed = changed || stale || manifest;
        if changed && let Some(checker) = self.checkers.get_mut(root) {
            checker.changed();
        }
        changed
    }

    // Problems

    /// Publishes the problems of the project's open files.
    fn check(&mut self, root: &str) {
        self.open.extend(host::open_editors().unwrap_or_default().iter().map(|e| slashes(&e.path)));
        let is_here = |path: &&String| env::is_script(path) && self.state_of(path).is_some_and(|(r, _)| r == root);
        for path in self.open.iter().filter(is_here).cloned().collect::<Vec<_>>() {
            let Some(project) = host::project_of(&path) else { continue };
            // while it doesn't parse, the server reports why, and the problems from before stay
            let Some(file) = env::read_script(&project, &path) else { continue };
            self.check_file(root, &file);
        }
    }

    /// Publishes the problems of the project's open files now, and soon those of the others: they
    /// share their globals.
    fn check_all(&mut self, root: &str) {
        self.check(root);
        let Some(state) = self.projects.get(root) else { return };
        self.unchecked.insert(root.to_owned(), state.files.keys().cloned().collect());
        let _ = host::schedule(PROBLEMS, PROBLEMS_DELAY_MS);
    }

    /// Checks some of the waiting files, and the rest later.
    fn check_waiting(&mut self) {
        let start = Instant::now();
        while start.elapsed() < PROBLEMS_SLICE {
            self.unchecked.retain(|_, paths| !paths.is_empty());
            let Some(mut waiting) = self.unchecked.first_entry() else { return };
            let root = waiting.key().clone();
            let Some(path) = waiting.get_mut().pop_first() else { continue };
            let Some(state) = self.projects.get(&root).filter(|s| !s.broken.contains(&path)) else { continue };
            if let Some(file) = state.files.get(&path).cloned() {
                self.check_file(&root, &file);
            }
        }
        let _ = host::schedule(PROBLEMS, START_DELAY_MS);
    }

    fn check_file(&mut self, root: &str, file: &File) {
        let Some(state) = self.projects.get(root) else { return };
        let world = state.world(file);
        let mut found = imports::diagnostics(world);
        found.extend(checks::diagnostics(world));
        if state.is_pushed(&file.path) {
            found.extend(syntax::diagnostics(file));
        }
        // without a manifest it isn't known what is on
        let missing = match state.services.get(state.script_of(root, &file.path)) {
            Some(enabled) if state.is_pushed(&file.path) => services::diagnostics(world, enabled),
            _ => Vec::new(),
        };
        let without: Vec<_> = missing.iter().map(|d| d.range).collect();
        found.extend(missing);
        let suppressed = suppress::find(file);
        found.retain(|d| {
            let is_covered = |code| suppressed.iter().any(|s| s.covers(code, d.range.start));
            d.code.as_deref().is_none_or(|code| is_on(code) && !is_covered(code))
        });
        // the compiler is only asked about open files
        let checker = self.checkers.get(root).filter(|_| self.open.contains(&file.path) && checks_types(state));
        if let Some(checker) = checker {
            let (path, text) = (&file.path, &file.tree.text);
            if checker.is_active() {
                // the compiler reports them too
                found.retain(|d| !checks::is_type_mismatch(d));
            }
            found.extend(checker.diagnostics(path, text).into_iter().filter(|d| {
                // the compiler calls a service that isn't on unknown or possibly undefined
                !syntax::is_repeated(d) && !without.contains(&d.range)
            }));
            if checker.needs(path, text) || checker.is_waiting() {
                let _ = host::schedule(TYPES, START_DELAY_MS);
            }
        }
        for d in &mut found {
            d.source = Some("Apps Script".into());
        }
        self.publish(root, &file.path, &found);
    }

    fn publish(&mut self, root: &str, path: &str, found: &[Diagnostic]) {
        let published = self.published.entry(root.to_owned()).or_default();
        // what an earlier instance of the plugin published isn't known
        let had_any = published.insert(path.to_owned(), !found.is_empty()).unwrap_or(true);
        if had_any || !found.is_empty() {
            let _ = host::publish_diagnostics(path, found);
        }
    }

    fn clear_problems(&mut self, root: &str, files: Vec<String>) {
        let open: Vec<_> = self.open.iter().filter(|p| !self.projects.contains_key(root) && is_inside(p, root)).cloned().collect();
        for path in files.into_iter().chain(open) {
            self.publish(root, &path, &[]);
        }
    }

    // The TypeScript compiler

    /// Shows the answers of the type checkers, and asks them about the open files they don't know yet.
    fn check_types(&mut self) {
        for root in self.projects.keys().cloned().collect::<Vec<_>>() {
            let Some(checker) = self.checkers.get_mut(&root) else { continue };
            let found = checker.collect();
            // after the last failure its errors go, and the plugin's own checks come back
            let mut has_stopped = found.stopped.is_some();
            if let Some(reason) = found.stopped {
                self.report_types(&root, &reason, false);
            }
            if found.changed {
                self.check(&root);
            }
            if let Err(e) = self.ask_for_types(&root) {
                let checker = self.checkers.entry(root.clone()).or_default();
                let (is_denied, is_missing) = (matches!(e, Error::Denied(_)), is_not_installed(&e));
                if is_denied || is_missing {
                    // trying again doesn't help until something changes
                    while checker.stop(e.to_string()).is_none() {}
                    has_stopped = true;
                    let reason = if is_denied { "the plugin is not allowed to run Node.js" } else { "Node.js was not found" };
                    self.report_types(&root, reason, true);
                } else if let Some(reason) = checker.stop(e.to_string()) {
                    has_stopped = true;
                    self.report_types(&root, &reason, false);
                }
            }
            if has_stopped {
                self.check(&root);
            }
            if self.checkers.get(&root).is_some_and(Checker::is_waiting) {
                let _ = host::schedule(TYPES, START_DELAY_MS);
            }
        }
    }

    /// Asks about one open file, unless an answer is still to come.
    fn ask_for_types(&mut self, root: &str) -> Result<(), Error> {
        let (Some(state), Some(checker)) = (self.projects.get(root), self.checkers.get(root)) else { return Ok(()) };
        if !checks_types(state) || checker.is_waiting() {
            return Ok(());
        }
        let Some(project) = host::project_of(root) else { return Ok(()) };
        let mut open = BTreeMap::new();
        let mut wanted = None;
        // those of the current window first
        let mut paths: Vec<_> = host::open_editors().unwrap_or_default().iter().map(|e| slashes(&e.path)).collect();
        paths.extend(self.open.iter().filter(|p| !paths.contains(p)).cloned().collect::<Vec<_>>());
        for path in paths {
            if !(env::is_script(&path) || path.ends_with(".d.ts")) || self.state_of(&path).is_none_or(|(r, _)| r != root) {
                continue;
            }
            let Ok(text) = project.read_file(&path) else { continue };
            let is_checked = path.ends_with(".js") || path.ends_with(".gs");
            if wanted.is_none() && is_checked && checker.needs(&path, &text) && File::parse(&path, &text).is_some() {
                wanted = Some((path.clone(), text.clone()));
            }
            open.insert(path, text);
        }
        let Some((path, text)) = wanted else { return Ok(()) };
        let folder = slashes(&host::fs::plugin_dir()?);
        let request = type_request(state, &project, root, &folder, &path, open);
        let others = self.checkers.iter().filter(|(r, c)| *r != root && c.is_running()).count();
        if others >= MAX_CHECKERS
            && let Some(other) = self.checkers.iter_mut().find(|(r, c)| *r != root && c.is_running())
        {
            other.1.pause();
        }
        self.checkers.entry(root.to_owned()).or_default().ask(&project, &folder, request, &text)
    }

    /// Lets the type checkers try again, and say again what is missing.
    fn retry_types(&mut self) {
        let _ = host::storage::delete(TOLD_NODE);
        self.checkers.values_mut().for_each(Checker::retry);
    }

    /// Says why types aren't checked. What the user has to set up is only said once.
    fn report_types(&self, root: &str, reason: &str, is_setup: bool) {
        if is_setup {
            if host::storage::get(TOLD_NODE).ok().flatten().is_some_and(|told| told == reason) {
                return;
            }
            let _ = host::storage::set(TOLD_NODE, reason);
        }
        let body = format!("{reason}. Type checking runs the TypeScript compiler in Node.js; it can be switched off in the settings.");
        let body = body[..1].to_uppercase() + &body[1..];
        let actions = [
            NotificationAction::new("Permissions", "show-permissions"),
            NotificationAction::new("Settings", "configure"),
        ];
        let (title, actions) = ("Apps Script types are not checked", &actions[usize::from(!is_setup)..]);
        match host::project_of(root) {
            Some(project) => warn_in(&project, title, &body, actions),
            None => warn(title, &body, actions),
        }
    }

    // Types for the language server

    /// Gives the language server the types of a project whose environment is on.
    fn connect(&self, project: &Project, root: &str, state: &State) -> Result<(), Error> {
        let folder = slashes(&host::fs::plugin_dir()?);
        let Some(empty) = File::parse("", "") else { return Ok(()) };
        let mut files = Vec::new();
        for (name, text) in typings::generate(state.world(&empty), &key_of(root)) {
            let path = format!("{folder}/{name}");
            env::write_changed(&path, &text);
            files.push(path);
        }
        if state.config.has_base() {
            files.push(if env::has_base_types(project) {
                format!("{root}/{}", env::BASE_INDEX)
            } else {
                env::write_bundled(&folder, typings::BUNDLED_NAME, typings::BUNDLED)
            });
        }
        files.push(env::write_bundled(&folder, typings::ES2025_NAME, typings::ES2025));
        let manifest = versions::read_manifest(project).map(|(_, text)| text).unwrap_or_default();
        let path = format!("{folder}/{}.services.d.ts", key_of(root));
        env::write_changed(&path, &services::declarations(&versions::parse_services(&manifest), &state.types));
        files.push(path);
        env::write_changed(&config_base(root)?, &typings::base_config(&files));
        project.set_script_libraries(&ScriptLibraries { files, lib: typings::LIBS.map(String::from).into(), shared_globals: true })
    }

    /// Connects the project again, and says what is left to do. True if it said something.
    fn connect_and_tell(&self, project: &Project, title: &str, body: &str) -> Result<bool, Error> {
        let root = root_of(project)?;
        let Some(state) = self.projects.get(&root) else { return Ok(false) };
        if let Err(e) = self.connect(project, &root, state) {
            warn(title, &format!("{body}\nThe types could not be added: {e}"), &[]);
            return Ok(true);
        }
        let hint = match own_config(project, &root)? {
            None | Some(OwnConfig::Extends) => return Ok(false),
            Some(OwnConfig::Old) => OLD_CONFIG.to_owned(),
            Some(OwnConfig::Other(name)) => format!(
                "{name} is the project's own and was not changed. For types, add to it:\n\"extends\": \"{}\"",
                config_base(&root)?
            ),
        };
        info(title, &format!("{body}\n{hint}"));
        Ok(true)
    }

    // The environment of a project

    fn set_environment(&mut self, project: &Project, config: &ProjectConfig) -> Result<(), Error> {
        env::save_project(&root_of(project)?, config)?;
        self.load(project)?;
        self.show_status(project);
        Ok(())
    }

    fn set_enabled(&mut self, project: &Project, on: bool) -> Result<(), Error> {
        let root = root_of(project)?;
        let mut config = env::project_config(&root);
        if !on {
            let base = config.has_base().then(|| env::base_label(project).to_owned());
            let before: Vec<_> = base.into_iter().chain(std::mem::take(&mut config.active)).collect();
            config.switch(false, Vec::new());
            self.set_environment(project, &config)?;
            let body = if before.is_empty() {
                "All Apps Script libraries are already disabled.".to_owned()
            } else {
                format!("Disabled libraries: {}.", before.join(", "))
            };
            info("Apps Script Environment Disabled", &body);
            return Ok(());
        }
        self.import_listed(&root, &mut config, |_| false)?;
        let mut active = std::mem::take(&mut config.active);
        for library in env::libraries().into_iter().filter(|l| l.auto_enable) {
            // one without files is only what the manifest says it is
            let is_here = config.imported.contains(&library.name) || !library.paths.is_empty();
            if is_here && !active.contains(&library.name) {
                active.push(library.name);
            }
        }
        config.switch(true, active);
        self.set_environment(project, &config)?;
        let config = env::project_config(&root);
        request_versions();
        let title = "Apps Script Environment Enabled";
        let body = format!("Active libraries: {}.", self.active_labels(project, &root, &config).join(", "));
        if self.connect_and_tell(project, title, &body)? {
            return Ok(());
        }
        let is_unlisted = config.active.is_empty() && self.managed(&root).is_empty();
        let hint = if is_unlisted { "\nLibraries are imported once appsscript.json lists them." } else { "" };
        info(title, &format!("{body}{hint}"));
        Ok(())
    }

    /// Switches one library, or with `None` the Apps Script types, and nothing else.
    fn toggle(&mut self, project: &Project, name: Option<&str>) -> Result<(), Error> {
        let root = root_of(project)?;
        let mut config = env::project_config(&root);
        if !config.enabled {
            // else the manifest's libraries are new to the project, and all go on
            self.import_listed(&root, &mut config, |_| false)?;
        }
        let mut base = config.has_base();
        let mut active = std::mem::take(&mut config.active);
        match name {
            None => base = !base,
            Some(name) => match active.iter().position(|n| n == name) {
                Some(at) => drop(active.remove(at)),
                None => active.push(name.to_owned()),
            },
        }
        config.switch(base, active);
        self.set_environment(project, &config)?;
        request_versions();
        Ok(())
    }

    fn show_status(&self, project: &Project) {
        let Ok(root) = root_of(project) else { return };
        let config = env::project_config(&root);
        let _ = host::set_context("enabled", config.enabled);
        let active = self.active_labels(project, &root, &config);
        let (text, tooltip) = if active.is_empty() {
            ("GAS: OFF".into(), "Apps Script Environment: Disabled (click to manage)".into())
        } else {
            let text = if active.len() > 1 { format!("GAS: ON ({})", active.len()) } else { "GAS: ON".into() };
            (text, format!("Apps Script Environment: Enabled\nActive: {}", active.join(", ")))
        };
        let item = StatusItem { text, tooltip: Some(tooltip), command: Some("manage".into()) };
        let _ = host::set_context("versions", !self.managed(&root).is_empty());
        let mut entries = vec![StatusMenuEntry::Header("Apps Script Environment".into())];
        entries.extend(self.entries(project, &root, &config).into_iter().map(|e| match e {
            Entry::Header(text) => StatusMenuEntry::Header(text.into()),
            Entry::Separator => StatusMenuEntry::Separator,
            Entry::Command { label, id, arg: None } => StatusMenuEntry::action(label, id),
            Entry::Command { label, id, arg: Some(arg) } => StatusMenuEntry::action(label, id).with_argument(&arg),
        }));
        if entries.len() > MAX_MENU {
            // the last four are for the whole project
            let end = entries.split_off(entries.len() - 4);
            entries.truncate(MAX_MENU - 1 - end.len());
            entries.push(StatusMenuEntry::action("More...", "manage"));
            entries.extend(end);
        }
        let (shown, hidden) = if config.enabled { (STATUS, STATUS_OFF) } else { (STATUS_OFF, STATUS) };
        let _ = host::remove_window_status_item(hidden);
        let _ = host::set_window_status_item_menu(shown, &item, &entries);
    }

    /// Whether a library of the project is being downloaded, or soon will be.
    fn is_waiting(&self, root: &str) -> bool {
        let Some(state) = self.projects.get(root) else { return false };
        let failed = self.reported.get(root);
        let is_missing = |d: &Dependency| {
            let is_there = self.is_loaded(root, &d.name) || d.version.is_none() && has_files(&d.name);
            let name = format!("{} ", d.name);
            !is_there && failed.is_none_or(|messages| messages.iter().all(|m| !m.starts_with(&name)))
        };
        self.managed(root).iter().any(|d| state.config.active.contains(&d.name) && is_missing(d))
    }

    fn entries(&self, project: &Project, root: &str, config: &ProjectConfig) -> Vec<Entry> {
        let mark = |on: bool| if on { "✓ " } else { "    " };
        let mut out = vec![
            if config.enabled {
                entry("Disable Apps Script Environment", "disable")
            } else {
                entry("Enable Apps Script Environment", "enable")
            },
            Entry::Header("Libraries"),
            entry(format!("{}{}", mark(config.has_base()), env::base_label(project)), "toggle-base"),
        ];
        let libraries = env::libraries();
        for library in &libraries {
            let on = mark(config.active.contains(&library.name));
            let version = self.version_text(root, &library.name).map(|v| format!(" ({v})")).unwrap_or_default();
            let auto = if library.auto_enable { " [auto]" } else { "" };
            out.push(entry_for(format!("{on}{}{version}{auto}", library.name), "toggle-library", &library.name));
        }
        let versioned = self.managed(root);
        if !versioned.is_empty() {
            out.push(Entry::Header("Versions"));
        }
        for library in &versioned {
            out.push(entry_for(format!("Change {} Version...", library.name), "change-version", &library.name));
        }
        out.push(Entry::Separator);
        out.push(entry(IMPORT, "import-library"));
        if !self.on_head(root).is_empty() {
            out.push(entry("Refresh HEAD Libraries", "refresh-head"));
        }
        out.push(entry("Advanced Google Services...", "advanced-services"));
        out.push(entry("Configure Apps Script Environment...", "configure"));
        out
    }

    /// The status item's menu as a picker, for the keyboard and until the menu is set.
    fn manage(&mut self, project: &Project, ctx: &Invocation) -> Result<(), Error> {
        let root = root_of(project)?;
        let mut commands = Vec::new();
        let mut items = Vec::new();
        for entry in self.entries(project, &root, &env::project_config(&root)) {
            if let Entry::Command { label, id, arg } = entry {
                items.push(item(&commands.len().to_string(), label.trim_start()));
                commands.push((id, arg));
            }
        }
        let picked = host::pick("Apps Script Environment", &items)?.and_then(|key| key.parse::<usize>().ok());
        match picked.and_then(|at| commands.get(at)) {
            Some((id, arg)) => self.run(id, ctx, arg.as_deref()),
            None => Ok(()),
        }
    }

    // Library versions

    /// The configured libraries that the project's manifest lists.
    fn managed(&self, root: &str) -> Vec<Dependency> {
        let configs = env::libraries();
        let listed = self.manifests.get(root).into_iter().flatten();
        listed.filter(|d| configs.iter().any(|l| l.name == d.name)).cloned().collect()
    }

    /// The active libraries of the project that are on HEAD, without attached files.
    fn on_head(&self, root: &str) -> Vec<Dependency> {
        let Some(state) = self.projects.get(root) else { return Vec::new() };
        let is_used = |l: &Dependency| l.version.is_none() && state.config.active.contains(&l.name) && !has_files(&l.name);
        self.managed(root).into_iter().filter(is_used).collect()
    }

    /// Downloads the latest code that is too old by now, in the background.
    fn refresh_old(&mut self, root: &str) {
        let is_old = |at: &Instant| at.elapsed() >= HEAD_AGE;
        // this is on every change, so what is cheap comes first
        if !self.fresh.values().any(is_old) || self.refreshed.is_some_and(|at| !is_old(&at)) {
            return;
        }
        // one that was never downloaded has had its message
        let old: Vec<_> =
            self.on_head(root).into_iter().filter(|l| self.fresh.get(&l.script_id).is_some_and(is_old)).collect();
        if !old.is_empty() {
            self.refreshed = Some(Instant::now());
            self.queue_refreshes(root, old);
        }
    }

    /// Downloads the latest code now, because the user asks for it.
    fn refresh_head(&mut self, project: &Project) -> Result<(), Error> {
        let root = root_of(project)?;
        let libraries = self.on_head(&root);
        if libraries.is_empty() {
            let message = "No active library of this project is downloaded from HEAD. Libraries on a numbered version don't change, and those with attached files use these.";
            return Err(Error::Invalid(message.into()));
        }
        if let Some(messages) = self.reported.get_mut(&root) {
            messages.retain(|m| !libraries.iter().any(|l| m.starts_with(&format!("{} HEAD:", l.name))));
        }
        self.asked = Some((root.clone(), Vec::new()));
        self.queue_refreshes(&root, libraries);
        Ok(())
    }

    fn queue_refreshes(&mut self, root: &str, libraries: Vec<Dependency>) {
        for library in libraries {
            let running = self.refreshing.iter().map(|(_, l, _)| l);
            if !running.chain(self.refreshes.iter().map(|(_, l)| l)).any(|l| l.script_id == library.script_id) {
                self.refreshes.push_back((root.to_owned(), library));
            }
        }
        let _ = host::schedule(REFRESH, START_DELAY_MS);
    }

    /// As if this much time went by since the downloads.
    #[cfg(test)]
    pub fn age(&mut self, by: Duration) {
        self.fresh.values_mut().chain(&mut self.refreshed).for_each(|at| *at -= by);
    }

    /// Goes on with the downloads in the background. True if a library changed.
    fn refresh(&mut self) -> bool {
        let mut changed = false;
        if let Some((root, library, mut running)) = self.refreshing.take() {
            match running.poll() {
                None => self.refreshing = Some((root, library, running)),
                Some(result) => changed = self.end_refresh(&root, library, result),
            }
        }
        while self.refreshing.is_none()
            && let Some((root, library)) = self.refreshes.pop_front()
        {
            let Some(project) = host::project_of(&root) else { continue };
            match Refresh::start(&project, &library.script_id) {
                Ok(running) => self.refreshing = Some((root, library, running)),
                Err(problem) => changed |= self.end_refresh(&root, library, Err(problem)),
            }
        }
        if self.refreshing.is_some() {
            let _ = host::schedule(REFRESH, REFRESH_DELAY_MS);
        } else if let Some((root, done)) = self.asked.take()
            && !done.is_empty()
            && let Some(project) = host::project_of(&root)
        {
            info_in(&project, "Apps Script libraries on HEAD", &format!("{}.", done.join(", ")));
        }
        changed
    }

    fn end_refresh(&mut self, root: &str, library: Dependency, result: Result<bool, Problem>) -> bool {
        let message = format!("{} HEAD: ", library.name);
        let changed = match result {
            Ok(changed) => {
                self.fresh.insert(library.script_id.clone(), Instant::now());
                if let Some(messages) = self.reported.get_mut(root) {
                    messages.retain(|m| !m.starts_with(&message));
                }
                if let Some((_, done)) = &mut self.asked {
                    done.push(format!("{} {}", library.name, if changed { "was updated" } else { "is up to date" }));
                }
                changed
            }
            Err(problem) => {
                let message = message + problem.text();
                if self.reported.entry(root.to_owned()).or_default().insert(message.clone())
                    && let Some(project) = host::project_of(root)
                {
                    self.tell_failures(&project, root, &[(library.name.clone(), message, problem)], "refresh-head");
                }
                false
            }
        };
        if changed {
            // other projects may have it under another name
            let key = format!("@{}.", library.script_id);
            self.libraries.retain(|k, _| !k.contains(&key));
            self.load_all();
            for root in self.projects.keys() {
                if let Some(project) = host::project_of(root) {
                    let _ = project.refresh_line_markers(None);
                }
            }
        }
        changed
    }

    /// Downloads the active libraries of the projects' manifests that aren't there yet.
    fn download_versions(&mut self) {
        for root in self.projects.keys().cloned().collect::<Vec<_>>() {
            let Some(project) = host::project_of(&root) else { continue };
            let mut failures = Vec::new();
            let mut downloaded = false;
            let active = env::project_config(&root).active;
            for library in self.managed(&root).into_iter().filter(|l| active.contains(&l.name)) {
                let is_done = match library.version {
                    Some(_) => versions::is_downloaded(&library.script_id, library.version),
                    None => {
                        let is_running = self.refreshing.iter().any(|(_, l, _)| l.script_id == library.script_id);
                        is_running || self.fresh.contains_key(&library.script_id) || has_files(&library.name)
                    }
                };
                if is_done {
                    continue;
                }
                let label = library.version.map_or_else(|| "HEAD".into(), |v| format!("v{v}"));
                let label = format!("{} {label}", library.name);
                let _task = host::begin_task(&format!("Downloading {label}"), false);
                match versions::download(&project, &library.script_id, library.version) {
                    Ok(()) => {
                        downloaded = true;
                        self.forget(&library.name);
                        if library.version.is_none() {
                            self.fresh.insert(library.script_id, Instant::now());
                        }
                    }
                    Err(problem) => failures.push((library.name, format!("{label}: {}", problem.text()), problem)),
                }
            }
            if downloaded {
                self.load_all();
                let _ = project.refresh_line_markers(None);
            }
            self.report(&project, &root, &failures);
        }
    }

    fn report(&mut self, project: &Project, root: &str, failures: &[(String, String, Problem)]) {
        let messages: BTreeSet<String> = failures.iter().map(|(_, message, _)| message.clone()).collect();
        let before = self.reported.insert(root.to_owned(), messages.clone()).unwrap_or_default();
        if !messages.is_subset(&before) {
            self.tell_failures(project, root, failures, "retry-versions");
        }
    }

    fn tell_failures(&self, project: &Project, root: &str, failures: &[(String, String, Problem)], retry: &str) {
        let explain = |(name, message, _): &(String, String, Problem)| {
            format!("{message}. Until it can be downloaded, {}.", self.used_instead(root, name))
        };
        let body = failures.iter().map(explain).collect::<Vec<_>>().join("\n");
        let retry = NotificationAction::new("Retry", retry);
        notify_problem(project, &body, failures.iter().any(|(.., p)| p.needs_setup()), retry);
    }

    /// What the project uses of a library that could not be downloaded.
    fn used_instead(&self, root: &str, name: &str) -> String {
        let used = match self.pin(root, name) {
            Some(Dependency { version: Some(version), .. }) => format!("v{version} is used"),
            Some(_) => "the latest code from an earlier download is used".into(),
            None if has_files(name) => "the library's own files are used".into(),
            None => return "nothing in it is known".into(),
        };
        format!("{used} instead, which may differ from the version Apps Script runs")
    }

    fn change_version(&mut self, project: &Project, ctx: &Invocation, name: Option<&str>) -> Result<(), Error> {
        let root = root_of(project)?;
        let mut libraries = self.managed(&root);
        if let Some(name) = name {
            libraries.retain(|l| l.name == name);
        }
        let library = match &libraries[..] {
            [] => return Err(Error::Invalid("appsscript.json lists none of the configured libraries.".into())),
            [library] => library.clone(),
            many => {
                let items: Vec<_> = many.iter().map(|l| item(&l.name, &l.name)).collect();
                let picked = host::pick("Library", &items)?;
                let Some(library) = many.iter().find(|l| Some(&l.name) == picked.as_ref()) else { return Ok(()) };
                library.clone()
            }
        };
        let retry = NotificationAction::new("Retry", "change-version").argument(&library.name);
        let Some(found) = list_versions(project, &library, retry) else { return Ok(()) };
        let version = match pick_version(&library.name, &found, Some(library.version), false)? {
            Some(Picked::Version(version)) if version != library.version => version,
            _ => return Ok(()),
        };
        if self.write_libraries(project, ctx, &[Dependency { version, ..library }])? {
            self.load(project)?;
            request_versions();
            self.show_status(project);
        }
        Ok(())
    }

    /// Puts libraries in `appsscript.json` on these versions, and adds those it doesn't list. False
    /// if the plugin may not, which the user is told.
    fn write_libraries(&self, project: &Project, ctx: &Invocation, libraries: &[Dependency]) -> Result<bool, Error> {
        // read again: the dialogs may have been open for a while
        let (path, old) = read_valid_manifest(project)?;
        let mut text = old.clone();
        for library in libraries {
            let listed = versions::parse(&text);
            let changed = if listed.iter().any(|d| d.name == library.name) {
                versions::with_version(&text, &library.name, library.version)
            } else {
                if let Some(other) = listed.iter().find(|d| d.script_id == library.script_id) {
                    return Err(Error::Invalid(format!("{path} already lists this library, as {}.", other.name)));
                }
                versions::with_library(&text, library)
            };
            text = changed.ok_or_else(|| {
                Error::Invalid(format!("The entry of {} in appsscript.json could not be changed.", library.name))
            })?;
        }
        if text == old {
            return Ok(true);
        }
        match write_manifest(project, ctx, &path, &text) {
            Ok(()) => Ok(true),
            Err(Error::Denied(_)) => {
                let actions = [NotificationAction::new("Permissions", "show-permissions")];
                warn(VERSIONS_TITLE, MAY_NOT_WRITE, &actions);
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    /// Switches a library on or off for the user. One that `appsscript.json` doesn't list is added to
    /// it, on the version the user chooses.
    fn toggle_library(&mut self, project: &Project, ctx: &Invocation, name: &str) -> Result<(), Error> {
        let root = root_of(project)?;
        let is_active = env::project_config(&root).active.iter().any(|n| n == name);
        if is_active || versions::read_manifest(project).is_none() {
            return self.toggle(project, Some(name));
        }
        let (path, text) = read_valid_manifest(project)?;
        if versions::parse(&text).iter().any(|d| d.name == name) {
            return self.toggle(project, Some(name));
        }
        let library = match self.choose_library(project, name, name)? {
            None => return Ok(()),
            Some(Choice::OnlyHere) => return self.toggle(project, Some(name)),
            Some(Choice::Listed(library)) => library,
        };
        if !self.write_libraries(project, ctx, std::slice::from_ref(&library))? {
            return Ok(());
        }
        self.load(project)?;
        self.switch(project, name, true)?;
        request_versions();
        self.show_status(project);
        let version = library.version.map_or_else(|| "HEAD".into(), |v| format!("v{v}"));
        info("Apps Script Library Added", &format!("{name} {version} was added to {path}."));
        Ok(())
    }

    /// Switches a library on or off, unless it already is.
    fn switch(&mut self, project: &Project, name: &str, on: bool) -> Result<(), Error> {
        let is_active = env::project_config(&root_of(project)?).active.iter().any(|n| n == name);
        if is_active == on { Ok(()) } else { self.toggle(project, Some(name)) }
    }

    /// Asks which script and version of it a library is that `appsscript.json` doesn't list. `saved`
    /// is the name it is known by. `None` if the user cancels.
    fn choose_library(&self, project: &Project, name: &str, saved: &str) -> Result<Option<Choice>, Error> {
        let known = self.known_scripts(project, saved);
        let script_id = match &known[..] {
            [] => match ask_script_id(name)? {
                Some(Some(id)) => id,
                Some(None) => return Ok(Some(Choice::OnlyHere)),
                None => return Ok(None),
            },
            [id] => id.clone(),
            many => {
                let items: Vec<_> = many.iter().map(|id| item(id, id)).collect();
                let Some(id) = host::pick(&format!("Script ID of {name}"), &items)? else { return Ok(None) };
                id
            }
        };
        let library = Dependency { name: name.to_owned(), script_id, version: None };
        let retry = NotificationAction::new("Set up clasp...", "set-up-clasp");
        // without the list, the latest code can still be chosen
        let found = list_versions(project, &library, retry).unwrap_or_default();
        Ok(pick_version(name, &found, None, true)?.map(|picked| match picked {
            Picked::Version(version) => Choice::Listed(Dependency { version, ..library }),
            Picked::OnlyHere => Choice::OnlyHere,
        }))
    }

    /// The scripts a library may be: those projects use under its name, or else the one its attached
    /// files belong to.
    fn known_scripts(&self, project: &Project, name: &str) -> Vec<String> {
        let root = root_of(project).unwrap_or_default();
        let own = project.read_file(versions::CLASP_FILE).ok().and_then(|t| versions::clasp_script_id(&t));
        let listed = self.manifests.values().flatten().filter(|d| d.name == name).map(|d| d.script_id.clone());
        let mut found: Vec<String> = listed.chain(env::used_scripts(&root, name)).collect();
        if found.is_empty() {
            let paths = env::libraries().into_iter().filter(|l| l.name == name).flat_map(|l| l.paths);
            found = paths.filter_map(|path| env::script_of(&path)).collect();
        }
        let mut out = Vec::new();
        for id in found {
            // a script can't be a library of itself
            if Some(&id) != own.as_ref() && !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    /// Watches the folders of the project's libraries that are outside the projects.
    fn watch(&mut self, project: &Project) {
        let Ok(root) = root_of(project) else { return };
        let mut folders = BTreeSet::new();
        for library in self.projects.get(&root).into_iter().flat_map(|s| &s.libraries) {
            let Some(config) = env::libraries().into_iter().find(|l| l.name == library.name) else { continue };
            for path in config.paths.iter().filter(|p| host::project_of(p).is_none()) {
                if host::fs::stat(path).is_err() {
                    continue;
                }
                folders.insert(path.clone());
                let inside = library.files.iter().filter(|f| is_inside(&f.path, path));
                folders.extend(inside.filter_map(|f| f.path.rsplit_once('/')).map(|(folder, _)| folder.to_owned()));
            }
        }
        if self.watched.get(&root).is_none_or(|w| *w != folders) {
            let paths: Vec<&str> = folders.iter().take(MAX_WATCHED).map(String::as_str).collect();
            if (!paths.is_empty() || self.watched.contains_key(&root)) && host::watch_paths(&paths).is_err() {
                return;
            }
            self.watched.insert(root, folders);
        }
    }

    // Libraries

    /// Imports all libraries of `appsscript.json`, also ones that were removed or switched off, and
    /// downloads their latest code again. Turns the environment on.
    fn import_libraries(&mut self, project: &Project) -> Result<(), Error> {
        let (path, text) = read_valid_manifest(project)?;
        let listed = versions::parse(&text);
        if listed.is_empty() {
            return Err(Error::Invalid(format!("{path} lists no libraries.")));
        }
        let root = root_of(project)?;
        let mut config = env::project_config(&root);
        if !config.enabled {
            config.switch(true, Vec::new());
        }
        config.imported.clear();
        for library in &listed {
            self.fresh.remove(&library.script_id);
            // both would write to the same folder
            self.refreshes.retain(|(_, l)| l.script_id != library.script_id);
            self.refreshing.take_if(|(_, l, _)| l.script_id == library.script_id);
        }
        self.manifests.insert(root.clone(), listed);
        self.import_listed(&root, &mut config, |_| true)?;
        self.reported.remove(&root);
        self.set_environment(project, &config)?;
        request_versions();
        let title = "Apps Script Libraries Imported";
        let names: Vec<_> = self.managed(&root).into_iter().map(|l| l.name).collect();
        let body = format!("From {path}: {}.", names.join(", "));
        if !self.connect_and_tell(project, title, &body)? {
            info(title, &body);
        }
        Ok(())
    }

    /// Reads a library again, and says how that went.
    fn reload_library(&mut self, name: &str) {
        self.forget(name);
        if let Some(config) = env::libraries().iter().find(|l| l.name == name && !l.paths.is_empty()) {
            let (library, unreadable) = env::read_library(config, None);
            let title = format!("Apps Script library {name}");
            let known = library.symbols.len();
            match unreadable {
                Some(path) => {
                    let copy = if known > 0 { " Until then the last copy of it is used." } else { "" };
                    let body = format!("{path} is not in an open project.{copy}");
                    let open = NotificationAction::new("Open as Project", "open-folder").argument(folder_of(&path));
                    warn(&title, &body, &[open]);
                }
                None if known == 0 => warn(&title, "No functions, classes or constants were found in its sources.", &[]),
                None => info(&title, &format!("{known} functions, classes and constants are available.")),
            }
            self.libraries.insert(name.to_owned(), Rc::new(library));
        }
    }

    // Editors

    fn optimize_imports(&self, ctx: &Invocation) -> Result<(), Error> {
        let editor = ctx.editor().ok_or("No file is open.")?;
        let document = editor.document()?;
        let path = slashes(&editor.path());
        let (_, state) = self.state_of(&path).ok_or("The Apps Script environment is off in this project.")?;
        let file = File::parse(&path, &document.text).ok_or("The file has syntax errors.")?;
        let optimized = imports::optimize(state.world(&file));
        let message = optimized.message();
        if !optimized.edits.is_empty() {
            editor.apply_edits(document.version, &text_edits(&file, optimized.edits))?;
        }
        info("Optimize Apps Script Imports", &message);
        Ok(())
    }
}

const VERSIONS_TITLE: &str = "Apps Script library versions";
const IMPORT: &str = "Import Libraries from appsscript.json";
const MAY_NOT_WRITE: &str = "Allow the plugin to write project files and to edit open files to change appsscript.json.";
/// The keys of the entries of a version picker that aren't version numbers.
const HEAD_KEY: &str = "0";
const ONLY_HERE_KEY: &str = "only-here";

/// What was chosen in a version picker.
enum Picked {
    /// `None`: HEAD.
    Version(Option<u32>),
    OnlyHere,
}

/// What to do with a library that `appsscript.json` doesn't list.
enum Choice {
    Listed(Dependency),
    /// Only the editor gets to know it.
    OnlyHere,
}

fn read_valid_manifest(project: &Project) -> Result<(String, String), Error> {
    let Some((path, text)) = versions::read_manifest(project) else {
        return Err(Error::Invalid("The project has no appsscript.json.".into()));
    };
    if !versions::is_valid(&text) {
        return Err(Error::Invalid(format!("{path} is not valid JSON.")));
    }
    Ok((path, text))
}

/// The versions of a library, newest first. `None` if they can't be listed, which the user is told.
fn list_versions(project: &Project, library: &Dependency, retry: NotificationAction) -> Option<Vec<versions::Version>> {
    let name = &library.name;
    let found = {
        let _task = host::begin_task(&format!("Reading versions of {name}"), false);
        versions::list(project, &library.script_id)
    };
    found
        .inspect_err(|problem| {
            let body = format!("Cannot list the versions of {name}: {}.", problem.text());
            // the same button isn't needed twice
            let needs_setup = problem.needs_setup() && retry.command != "set-up-clasp";
            notify_problem(project, &body, needs_setup, retry);
        })
        .ok()
}

/// Lets the user choose a version, or HEAD. `current` is the one in use. `None` if the user cancels.
fn pick_version(
    name: &str,
    found: &[versions::Version],
    current: Option<Option<u32>>,
    can_skip: bool,
) -> Result<Option<Picked>, Error> {
    let marks = |marks: &[(&str, bool)]| {
        let on: Vec<&str> = marks.iter().filter(|(_, on)| *on).map(|(m, _)| *m).collect();
        if on.is_empty() { String::new() } else { format!("  ({})", on.join(", ")) }
    };
    let head = format!("HEAD, the latest code{}", marks(&[("current", current == Some(None))]));
    let mut items = vec![item(HEAD_KEY, &head)];
    items.extend(found.iter().enumerate().map(|(i, v)| PickItem {
        key: v.number.to_string(),
        label: format!("{}{}", v.number, marks(&[("current", current == Some(Some(v.number))), ("latest", i == 0)])),
        description: Some(v.description.clone()).filter(|d| !d.trim().is_empty()),
    }));
    if can_skip {
        items.push(item(ONLY_HERE_KEY, "Only switch it on here, without appsscript.json"));
    }
    let picked = host::pick(&format!("{name} Version in appsscript.json"), &items)?;
    Ok(picked.map(|key| match key.as_str() {
        ONLY_HERE_KEY => Picked::OnlyHere,
        key => Picked::Version(key.parse().ok().filter(|v| *v > 0)),
    }))
}

/// Asks until the answer is a script id or the dialog is dismissed. `Some(None)` for an empty answer.
fn ask_script_id(name: &str) -> Result<Option<Option<String>>, Error> {
    let mut prompt = format!("Script ID or URL of {name}, to add it to appsscript.json (empty: only switch it on here):");
    let mut value = String::new();
    loop {
        let Some(answer) = host::input(&prompt, Some(&value))? else { return Ok(None) };
        if answer.trim().is_empty() {
            return Ok(Some(None));
        }
        if let Some(id) = versions::entered_script_id(&answer) {
            return Ok(Some(Some(id)));
        }
        value = answer;
        prompt = "That is not a script ID. It is in the library's Project Settings, under IDs:".into();
    }
}

/// The types of Google's services are needed: without them each use of `SpreadsheetApp` is an error.
fn checks_types(state: &State) -> bool {
    typecheck::mode() != Mode::Off && state.config.has_base()
}

/// Changes the manifest: its file, which an editor without unsaved edits follows as one undoable
/// change, or else the text with the unsaved edits, which the plugin can't save.
fn write_manifest(project: &Project, ctx: &Invocation, path: &str, text: &str) -> Result<(), Error> {
    let refused = match project.write_file(path, text) {
        Err(e @ Error::Invalid(_)) => e,
        done => return done,
    };
    let full = absolute(&root_of(project)?, path);
    let editor = ctx.editor().filter(|e| slashes(&e.path()) == full);
    let document = match &editor {
        Some(editor) => editor.document()?,
        None => project.document(path).map_err(|_| refused)?,
    };
    let edits = [versions::difference(&document.text, text)];
    match editor {
        Some(editor) => editor.apply_edits(document.version, &edits)?,
        None => project.apply_document_edits(path, document.version, &edits)?,
    };
    info(VERSIONS_TITLE, "appsscript.json had unsaved edits, so its new version is not saved yet either.");
    Ok(())
}

fn absolute(root: &str, path: &str) -> String {
    let path = slashes(path);
    if is_inside(&path, root) { path } else { format!("{root}/{path}") }
}

fn is_not_installed(e: &Error) -> bool {
    matches!(e, Error::NotFound(_)) || e.to_string().contains("was not found on PATH")
}

/// The folders of a project that have an `appsscript.json`.
fn script_folders(project: &Project, root: &str) -> Vec<String> {
    let found = project.find_files(&format!("**/{}", versions::MANIFEST), 100).unwrap_or_default();
    let found = found.iter().map(|p| absolute(root, p)).filter(|p| !p.contains("/node_modules/"));
    found.filter_map(|p| Some(p.rsplit_once('/')?.0.to_owned())).collect()
}

/// What the type checker needs to check a file. `open` has the text of the open files.
fn type_request(
    state: &State,
    project: &Project,
    root: &str,
    folder: &str,
    path: &str,
    open: BTreeMap<String, String>,
) -> typecheck::Request {
    let script = state.script_of(root, path);
    let sources = state.files.keys().chain(&state.declarations);
    let mut sources: Vec<String> =
        sources.filter(|p| p.ends_with(".js") || p.ends_with(".gs") || p.ends_with(".d.ts")).cloned().collect();
    // a library's own files are a project like any other, and so is a file that is new
    sources.push(path.to_owned());
    sources.retain(|p| state.script_of(root, p) == script);
    sources.sort();
    sources.dedup();
    let mut overlays = open;
    let mut libraries = Vec::new();
    for library in state.libraries.iter().filter(|l| !l.holds(path)) {
        for file in &library.files {
            // the copy of a folder that isn't open, or files the process may not find
            if !is_inside(&file.path, folder) && !overlays.contains_key(&file.path) {
                overlays.insert(file.path.clone(), file.tree.text.to_string());
            }
        }
        let files = library.files.iter().map(|f| f.path.clone()).collect();
        libraries.push(typecheck::Library { name: library.name.clone(), files });
    }
    let types = if env::has_base_types(project) {
        format!("{root}/{}", env::BASE_INDEX)
    } else {
        format!("{folder}/{}", typings::BUNDLED_NAME)
    };
    let manifest = project.read_file(&format!("{script}/{}", versions::MANIFEST)).unwrap_or_default();
    let services = versions::parse_services(&manifest);
    // those of this script, which the project's own may differ from
    let declared = format!("{folder}/{}.services.d.ts", key_of(script));
    overlays.insert(declared.clone(), services::declarations(&services, &state.types));
    typecheck::Request {
        id: 0,
        file: path.to_owned(),
        project: sources,
        types: vec![types, format!("{folder}/{}", typings::ES2025_NAME), declared],
        libraries,
        retyped: services::retyped(&services, &state.types),
        services: services.into_iter().map(|s| s.symbol).collect(),
        strict: typecheck::mode() == Mode::Strict,
        overlays,
    }
}

/// Whether the library has attached files that can be read now.
fn has_files(name: &str) -> bool {
    env::libraries().iter().any(|l| l.name == name && env::has_readable_files(l))
}

/// Looks for missing versions soon, outside the current call.
fn request_versions() {
    let _ = host::schedule(VERSIONS, START_DELAY_MS);
}

fn notify_problem(project: &Project, body: &str, needs_setup: bool, retry: NotificationAction) {
    let mut actions = Vec::new();
    if needs_setup {
        actions.push(NotificationAction::new("Set up clasp...", "set-up-clasp"));
    }
    actions.push(retry);
    warn_in(project, VERSIONS_TITLE, body, &actions);
}

/// The configuration a project's own one can extend.
fn config_base(root: &str) -> Result<String, Error> {
    Ok(format!("{}/{}", slashes(&host::fs::plugin_dir()?), typings::base_name(&key_of(root))))
}

fn own_config(project: &Project, root: &str) -> Result<Option<OwnConfig>, Error> {
    for name in ["jsconfig.json", "tsconfig.json"] {
        if !project.exists(name)? {
            continue;
        }
        let text = project.read_file(name).unwrap_or_default();
        return Ok(Some(if name == "jsconfig.json" && typings::is_own_jsconfig(&text) {
            OwnConfig::Old
        } else if text.contains(&config_base(root)?) {
            OwnConfig::Extends
        } else {
            OwnConfig::Other(name)
        }));
    }
    Ok(None)
}

fn gets_types(project: &Project, root: &str) -> bool {
    !matches!(own_config(project, root), Ok(Some(OwnConfig::Other(_))))
}

/// Takes the types away from a project whose environment is off.
fn disconnect(project: &Project, root: &str) -> Result<(), Error> {
    let base = config_base(root)?;
    if host::fs::stat(&base).is_err() {
        // it was never on
        return Ok(());
    }
    env::write_changed(&base, &typings::base_config(&[]));
    project.set_script_libraries(&ScriptLibraries::default())
}

fn item(key: &str, label: &str) -> PickItem {
    PickItem { key: key.into(), label: label.into(), description: None }
}

fn folder_of(path: &str) -> String {
    let is_file = env::is_script(path) || path.ends_with(".d.ts");
    let parent = path.rsplit_once('/').map(|(p, _)| p).filter(|_| is_file);
    parent.unwrap_or(path).to_owned()
}

impl Plugin for Main {
    fn activate(&mut self, _ctx: &Context) -> Result<(), Error> {
        for kind in [
            EventKind::FileOpened,
            EventKind::FileClosed,
            EventKind::FilesChanged,
            EventKind::EditorFocused,
            EventKind::SettingsChanged,
            EventKind::ProjectClosed,
        ] {
            let _ = host::subscribe(kind);
        }
        let globs = vec!["**/*.js".into(), "**/*.gs".into()];
        let options = SubscriptionOptions { globs, debounce_ms: Some(TYPE_DELAY_MS) };
        let _ = host::subscribe_paths_with_options("document-changed", &options);
        // reading the projects may take longer than an activation or a provider call has
        let _ = host::schedule(START, START_DELAY_MS);
        Ok(())
    }

    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        if let Some(project) = &ctx.project() {
            self.load_once(project);
        }
        let done = self.run(id, ctx, arg);
        if let Some(project) = &ctx.project() {
            self.watch(project);
        }
        match done {
            Ok(()) | Err(Error::Cancelled) => Ok(None),
            // refused input, rather than a failure of the plugin
            Err(Error::Invalid(message)) => {
                warn("Apps Script", &message, &[]);
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    fn handle_events(&mut self, events: &[Event], ctx: &Invocation) {
        let mut changed: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut recheck = false;
        let mut recheck_all = false;
        let mut saved = false;
        for event in events {
            match event {
                Event::Timer(id) if id == START => {
                    for project in host::projects().unwrap_or_default() {
                        self.load_once(&project);
                    }
                }
                Event::Timer(id) if id == VERSIONS => {
                    self.download_versions();
                    recheck = true;
                }
                Event::Timer(id) if id == REFRESH => recheck |= self.refresh(),
                Event::Timer(id) if id == TYPES => self.check_types(),
                Event::Timer(id) if id == PROBLEMS => self.check_waiting(),
                Event::Timer(id) if id.starts_with(dialogs::CHECK_CLASP) => {
                    if let Some(project) = ctx.project() {
                        self.check_clasp(&project);
                    }
                }
                Event::WatchedFilesChanged(batch) => {
                    let paths = || [&batch.created, &batch.modified, &batch.removed].into_iter().flatten().map(|p| slashes(p));
                    for library in env::libraries() {
                        if library.paths.iter().any(|p| paths().any(|c| is_inside(&c, p))) {
                            self.forget(&library.name);
                        }
                    }
                    self.load_all();
                }
                Event::FileOpened(_) | Event::EditorFocused(_) => recheck = true,
                Event::DocumentChanged(change) => {
                    let root = change.project.clone().or_else(|| ctx.project()?.root().ok());
                    changed.entry(slashes(&root.unwrap_or_default())).or_default().push(change.path.clone());
                }
                Event::FilesChanged(batch) => {
                    let root = batch.project.clone().or_else(|| ctx.project()?.root().ok());
                    let paths = [&batch.created, &batch.modified, &batch.removed].into_iter().flatten().cloned();
                    changed.entry(slashes(&root.unwrap_or_default())).or_default().extend(paths);
                    saved = true;
                }
                Event::ProjectClosed(root) => {
                    self.projects.remove(&slashes(root));
                    self.seen.remove(&slashes(root));
                    self.manifests.remove(&slashes(root));
                    self.watched.remove(&slashes(root));
                    self.checkers.remove(&slashes(root));
                    self.unchecked.remove(&slashes(root));
                    self.published.remove(&slashes(root));
                    self.open.retain(|p| !is_inside(p, &slashes(root)));
                }
                Event::Other { kind, data } if kind == EventKind::FileClosed.name() => {
                    let Ok(path) = serde_json::from_str::<String>(data) else { continue };
                    let path = slashes(&path);
                    self.open.remove(&path);
                    self.hints.remove(&path);
                    let Some((root, state)) = self.state_of(&path) else { continue };
                    let root = root.clone();
                    let Some(file) = state.files.get(&path).cloned() else {
                        self.publish(&root, &path, &[]);
                        continue;
                    };
                    let text = host::project_of(&path).and_then(|p| p.read_file(&path).ok());
                    if text.is_some_and(|text| text == file.tree.text) {
                        // the compiler only checks open files
                        self.check_file(&root, &file);
                    } else {
                        // its unsaved text is gone
                        changed.entry(root).or_default().push(path);
                    }
                }
                Event::Other { kind, .. } if kind == EventKind::SettingsChanged.name() => {
                    self.retry_types();
                    recheck_all = true;
                }
                _ => {}
            }
        }
        let project = ctx.project();
        if let Some(project) = &project {
            self.load_once(project);
        }
        for (root, paths) in changed {
            if paths.iter().any(|p| p.ends_with("jsconfig.json") || p.ends_with("tsconfig.json"))
                && let (Some(state), Some(project)) = (self.projects.get_mut(&root), host::project_of(&root))
            {
                state.typed = gets_types(&project, &root);
            }
            if self.update(&root, &paths) {
                self.check_all(&root);
                if let Some(state) = self.projects.get(&root)
                    && let Some(project) = host::project_of(&root)
                {
                    if saved {
                        let _ = self.connect(&project, &root, state);
                    }
                    let _ = project.refresh_line_markers(None);
                }
            }
        }
        for root in self.projects.keys().cloned().collect::<Vec<_>>() {
            if recheck_all {
                self.check_all(&root);
            } else if recheck {
                self.check(&root);
            }
        }
        let is_used = events.iter().any(|event| match event {
            Event::FileOpened(path) | Event::EditorFocused(Some(path)) => env::is_script(path),
            Event::DocumentChanged(change) => env::is_script(&change.path),
            _ => false,
        });
        if is_used && let Some(root) = project.as_ref().and_then(|p| root_of(p).ok()) {
            self.refresh_old(&root);
        }
        if let Some(project) = &project {
            self.show_status(project);
            self.watch(project);
            // the timer of the downloads may belong to another window, and only this one can show its status
            if let Ok(root) = root_of(project)
                && self.is_waiting(&root)
            {
                let _ = host::schedule(&format!("{STATUS_TIMER}{}", key_of(&root)), STATUS_DELAY_MS);
            }
        }
    }
}

impl Main {
    fn run(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<(), Error> {
        let needed = || ctx.project().ok_or(Error::Failed("No project is open.".into()));
        match (id, arg) {
            ("enable", _) => self.set_enabled(&needed()?, true),
            ("disable", _) => self.set_enabled(&needed()?, false),
            ("toggle-library", Some(name)) => self.toggle_library(&needed()?, ctx, name),
            ("toggle-base", _) => self.toggle(&needed()?, None),
            ("manage", _) => self.manage(&needed()?, ctx),
            ("import-library", _) => self.import_libraries(&needed()?),
            ("refresh-head", _) => self.refresh_head(&needed()?),
            ("configure", _) => self.configure(),
            ("advanced-services", _) => needed().and_then(|project| self.choose_services(&project)),
            ("change-version", name) => self.change_version(&needed()?, ctx, name),
            ("set-up-clasp", _) => needed().and_then(|_| self.set_up_clasp()),
            ("retry-versions", _) => {
                self.reported.clear();
                request_versions();
                Ok(())
            }
            ("environment-menu", _) => self.manage(&needed()?, ctx),
            ("show-targets", Some(place)) => self.show_targets(place),
            ("optimize-imports", _) => self.optimize_imports(ctx),
            ("open-folder", Some(path)) => host::open_project(path, true),
            ("show-permissions", _) => host::open_permissions(),
            ("show-settings", _) => host::open_settings(Some("checks")),
            _ => Err(Error::NotFound(format!("command {id}"))),
        }
    }

    /// The document as a file, and what its project knows. `None` while the environment is off.
    fn document(&self, doc: &Document) -> Option<(File, &State)> {
        let path = slashes(&doc.path);
        let (_, state) = self.state_of(&path)?;
        Some((File::parse(&path, &doc.text)?, state))
    }

    /// The spreadsheet hints of a file. While it doesn't parse, those from before it was broken.
    fn hints_of(&mut self, path: &str, text: &str) -> Vec<ShownHint> {
        let Some((_, state)) = self.state_of(path) else { return Vec::new() };
        let Some(file) = File::parse(path, text) else {
            let Some((old, hints)) = self.hints.get(path) else { return Vec::new() };
            let moved = |hint: &ShownHint| {
                let line = hints::moved_line(old, text, hint.range.start.line)?;
                let at = Position { line, ..hint.range.start };
                Some(ShownHint { range: Range { start: at, end: at }, ..hint.clone() })
            };
            return hints.iter().filter_map(moved).collect();
        };
        // One lens: the editor sorts those of a line by title, which puts the sheet first.
        let shown = |hint: hints::Hint| ShownHint {
            range: file.range(hint.offset, hint.offset),
            title: hint.labels.join("\u{2003}"),
            targets: hint.targets,
        };
        let hints: Vec<_> = hints::find(state.world(&file)).into_iter().map(shown).collect();
        self.hints.insert(path.to_owned(), (text.to_owned(), hints.clone()));
        hints
    }

    /// Lists everything the function at `line:path` opens; the hint above it is cut.
    fn show_targets(&mut self, place: &str) -> Result<(), Error> {
        let Some((line, path)) = place.split_once(':') else { return Ok(()) };
        let project = host::project_of(path).ok_or_else(|| Error::NotFound(path.to_owned()))?;
        let text = project.read_file(path)?;
        let hints = self.hints_of(path, &text);
        let Some(hint) = hints.iter().find(|h| h.range.start.line.to_string() == line) else { return Ok(()) };
        let items: Vec<_> = hint
            .targets
            .iter()
            .enumerate()
            .map(|(at, (spreadsheets, sheets))| {
                let is_both = !spreadsheets.is_empty() && !sheets.is_empty();
                PickItem {
                    key: at.to_string(),
                    label: if spreadsheets.is_empty() { sheets } else { spreadsheets }.clone(),
                    description: is_both.then(|| sheets.clone()),
                }
            })
            .collect();
        host::pick_at("Spreadsheets and Sheets", path, hint.range.start.line, &items)?;
        Ok(())
    }
}

impl HoverProvider for Main {
    fn hover(&mut self, doc: &Document, at: Position) -> Option<Hover> {
        let (_, state) = self.state_of(&slashes(&doc.path))?;
        let offset = text::offset(&doc.text, at)?;
        // most names are not of a library, which is known without parsing
        let word = hover::word_at(&doc.text, offset);
        if state.libraries.iter().all(|l| !l.symbols.contains_key(word)) {
            return None;
        }
        let (file, state) = self.document(doc)?;
        hover::find(state.world(&file), offset as u32)
    }
}

impl Providers for Main {
    fn completion_list(&mut self, doc: &Document, at: Position, _trigger: Option<&str>) -> CompletionList {
        let path = slashes(&doc.path);
        let Some((_, state)) = self.state_of(&path) else { return CompletionList::default() };
        let Some(caret) = text::offset(&doc.text, at) else { return CompletionList::default() };
        let context = completion::Context {
            path: &path,
            project: &state.files,
            libraries: &state.libraries,
            types: &state.types,
            typed: state.typed,
        };
        completion::complete(&context, &doc.text, caret)
    }

    fn definition(&mut self, doc: &Document, at: Position) -> Vec<Location> {
        let Some((file, state)) = self.document(doc) else { return Vec::new() };
        let offset = text::offset(&doc.text, at).unwrap_or_default();
        completion::definition(state.world(&file), offset as u32).into_iter().collect()
    }

    fn code_actions(&mut self, doc: &Document, selection: Range) -> Vec<CodeAction> {
        let Some((file, state)) = self.document(doc) else { return Vec::new() };
        let world = state.world(&file);
        let action = |title: String, kind: &str, edits: Vec<Edit>| CodeAction {
            title,
            kind: Some(kind.into()),
            preferred: true,
            edits: vec![(doc.path.clone(), text_edits(&file, edits))],
            data: None,
        };
        let touches = |r: Range| {
            let key = |p: Position| (p.line, p.character);
            key(r.start) <= key(selection.end) && key(selection.start) <= key(r.end)
        };
        let mut out = Vec::new();
        for missing in imports::missing(world).into_iter().filter(|m| touches(file.node_range(m.node))) {
            for library in &missing.libraries {
                let title = format!("Import '{}' from {library}", missing.name);
                out.push(action(title, "quickfix", vec![imports::add(&file, library, &missing.name)]));
            }
        }
        out.extend(self.service_actions(&file, state, touches));
        let (all, count) = imports::add_all(world);
        if !all.is_empty() {
            const TITLE: &str = "Add all missing imports";
            if count > 1 && !out.is_empty() {
                out.push(CodeAction { preferred: false, ..action(TITLE.into(), "quickfix", all.clone()) });
            }
            // what Code Cleanup runs
            out.push(action(TITLE.into(), "source.fixAll", all));
        }
        let optimized = imports::optimize(world);
        if !optimized.edits.is_empty() {
            let on_import = file.imports.iter().any(|i| touches(file.node_range(i.statement)));
            if on_import && optimized.removed + optimized.merged > 0 {
                out.push(action("Optimize Apps Script imports".into(), "quickfix", optimized.edits.clone()));
            }
            // what Optimize Imports runs
            out.push(action("Optimize Apps Script imports".into(), "source.organizeImports", optimized.edits));
        }
        out
    }
}

impl Main {
    /// Quick fixes that turn on the services used where the caret is.
    fn service_actions(&self, file: &File, state: &State, touches: impl Fn(Range) -> bool) -> Vec<CodeAction> {
        let Some((root, _)) = self.state_of(&file.path) else { return Vec::new() };
        let script = state.script_of(root, &file.path);
        let Some(enabled) = state.services.get(script).filter(|_| state.is_pushed(&file.path)) else { return Vec::new() };
        let mut missing = services::missing(state.world(file), enabled);
        missing.retain(|m| touches(file.node_range(m.node)));
        missing.dedup_by(|a, b| a.service == b.service);
        let path = format!("{script}/{}", versions::MANIFEST);
        let Some(text) = missing.first().and_then(|_| host::project_of(&file.path)?.read_file(&path).ok()) else {
            return Vec::new();
        };
        let fix = |m: services::Missing| {
            let title = services::api_of(&m.service)?.title;
            let title = format!("Enable {title} {} in appsscript.json", m.service.version);
            let changed = versions::with_services(&text, &[(None, Some(m.service))])?;
            let edits = vec![(path.clone(), vec![versions::difference(&text, &changed)])];
            Some(CodeAction { title, kind: Some("quickfix".into()), preferred: true, edits, data: None })
        };
        missing.into_iter().filter_map(fix).collect()
    }
}

impl LanguageFeatures for Main {
    fn code_lenses(&mut self, doc: &Document) -> Vec<CodeLens> {
        if !is_on("spreadsheet-hints") {
            return Vec::new();
        }
        let path = slashes(&doc.path);
        let lens = |hint: ShownHint| CodeLens {
            range: hint.range,
            title: hint.title,
            command: "show-targets".into(),
            argument: Some(format!("{}:{path}", hint.range.start.line)),
        };
        self.hints_of(&path, &doc.text).into_iter().map(lens).collect()
    }
}

register_plugin!(Main, providers, completion_list, hover, language_features, views);
