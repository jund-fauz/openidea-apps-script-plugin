//! The plugin itself: events in, published problems and status items out, and the commands.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use openidea_plugin::language_features::{CodeLens, LanguageFeatures};
use openidea_plugin::providers::{CodeAction, CompletionList, Document, Providers};
use openidea_plugin::{
    Context, Error, Event, EventKind, FileDialog, Invocation, Location, NotificationAction, NotificationLevel, PickItem, Plugin,
    Position, Project, Range, StatusItem, StatusMenuEntry, SubscriptionOptions, TextEdit, host, register_plugin, text,
};

use crate::environment::{self as env, LibraryConfig, ProjectConfig, is_inside, slashes};
use crate::model::{Edit, File, Library, World};
use crate::typings::{self, BaseTypes};
use crate::versions::{self, Dependency, Problem};
use crate::{checks, completion, hints, imports};

const STATUS: &str = "environment";
const START: &str = "start";
const VERSIONS: &str = "versions";
/// The host refuses shorter timers.
const START_DELAY_MS: u32 = 250;
const TYPE_DELAY_MS: u32 = 300;
/// A status item menu has at most 64 entries, and a library can have two.
const MAX_MENU_LIBRARIES: usize = 25;
/// The host watches at most 32 paths.
const MAX_WATCHED: usize = 32;
const NODE_URL: &str = "https://nodejs.org/en/download";
const API_URL: &str = "https://script.google.com/home/usersettings";
const INSTALL_CLASP: &str = "npm install -g @google/clasp";
const LOG_IN: &str = "clasp login";

#[derive(Default)]
struct State {
    config: ProjectConfig,
    /// The project's scripts by path, without library sources.
    files: BTreeMap<String, Rc<File>>,
    libraries: Vec<Rc<Library>>,
    types: Vec<Rc<File>>,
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
    /// Script ids whose latest code was downloaded in this session.
    fresh: BTreeSet<String>,
    /// Failed downloads already shown, by project, so that the same one isn't on every change.
    reported: BTreeMap<String, BTreeSet<String>>,
    /// Folders outside the projects that are watched, by project.
    watched: BTreeMap<String, BTreeSet<String>>,
}

/// How a project's scripts are connected to the generated types.
#[derive(Debug, PartialEq, Eq)]
enum Connection {
    Connected,
    /// The project has a configuration of its own, with this name.
    Other(&'static str),
    NotAllowed,
    Missing,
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

    /// The downloaded library the project uses in place of the library's attached files. For the
    /// latest code, those come first while they can be read.
    fn pin(&self, root: &str, name: &str) -> Option<&Dependency> {
        let is_used = |d: &&Dependency| d.version.is_some() || !has_files(name);
        self.dependency(root, name).filter(is_used).filter(|d| versions::is_downloaded(&d.script_id, d.version))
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
            None if self.pin(root, name).is_some() || has_files(name) => "HEAD".into(),
            None => "HEAD, not loaded".into(),
            Some(v) if self.pin(root, name).is_some() => format!("v{v}"),
            Some(v) => format!("v{v}, not loaded"),
        })
    }

    /// What is active, for display.
    fn active_labels(&self, root: &str, config: &ProjectConfig) -> Vec<String> {
        let base = config.has_base().then(|| env::BASE.to_owned());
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
            self.import_listed(&root, &mut config)?;
        }
        if !config.enabled {
            if self.projects.remove(&root).is_some() {
                clear_problems(&root);
            }
            if config.typed {
                self.write_typings(project, &root, &State::default())?;
            }
            return Ok(());
        }
        let _task = host::begin_task("Reading Apps Script files", false);
        let configs = env::libraries();
        let active: Vec<_> = configs.iter().filter(|l| config.active.contains(&l.name)).collect();
        let mut libraries = Vec::new();
        for library in &active {
            let pin = self.pin(&root, &library.name).cloned();
            libraries.push(self.library(library, pin.as_ref()));
        }
        let is_library = |path: &str| active.iter().any(|l| l.paths.iter().any(|p| is_inside(path, p)));
        let files = env::scripts(project, &root, "", false)
            .into_iter()
            .filter(|p| !is_library(&slashes(p)))
            .filter_map(|p| env::read_script(project, &p))
            .map(|f| (f.path.clone(), Rc::new(f)))
            .collect();
        let types = if config.has_base() { env::read_base_types(project) } else { Vec::new() };
        let is_new = !config.typed;
        config.typed = true;
        let mut state = State { config, files, libraries, types };
        let connection = self.connect(project, &root, &state, is_new).unwrap_or_else(|e| {
            host::log(openidea_plugin::LogLevel::Warn, &format!("types of {root}: {e}"));
            Connection::Missing
        });
        state.config.typed = connection == Connection::Connected;
        // a file that was there once and is gone stays away until the environment is enabled again
        if connection != Connection::Missing && state.config.typed == is_new {
            env::save_project(&root, &state.config)?;
        }
        self.projects.insert(root.clone(), state);
        self.check(&root);
        Ok(())
    }

    /// Imports the libraries the manifest lists, unless they already were.
    fn import_listed(&self, root: &str, config: &mut ProjectConfig) -> Result<(), Error> {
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
        if config.import(&listed, &libraries) {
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
        for path in paths {
            let absolute = if is_inside(&slashes(path), root) { slashes(path) } else { format!("{root}/{}", slashes(path)) };
            let name = absolute.rsplit('/').next().unwrap_or_default();
            manifest |= name == versions::MANIFEST || name == versions::CLASP_FILE;
            for library in &configs {
                if library.paths.iter().any(|p| is_inside(&absolute, p) || is_inside(p, &absolute)) {
                    stale |= self.forget(&library.name);
                }
            }
            let Some(state) = self.projects.get_mut(root) else { continue };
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
                Some(file) => drop(state.files.insert(absolute, Rc::new(file))),
                // while a file doesn't parse, what it declared before still counts
                None if project.exists(&absolute).unwrap_or(false) => {}
                None => drop(state.files.remove(&absolute)),
            }
        }
        if manifest {
            let _ = self.load(&project);
            request_versions();
        }
        if stale {
            self.load_all();
        }
        changed || stale || manifest
    }

    // Problems

    /// Publishes the problems of the project's open files.
    fn check(&self, root: &str) {
        let Some(state) = self.projects.get(root) else { return };
        for editor in host::open_editors().unwrap_or_default() {
            let path = slashes(&editor.path);
            if self.state_of(&path).is_none_or(|(r, _)| r != root) || !env::is_script(&path) {
                continue;
            }
            let Some(project) = host::project_of(&path) else { continue };
            // while it doesn't parse, the server reports why
            let Some(file) = env::read_script(&project, &editor.path) else { continue };
            let world = state.world(&file);
            let mut found = imports::diagnostics(world);
            found.extend(checks::diagnostics(world));
            found.retain(|d| d.code.as_deref().is_none_or(is_on));
            for d in &mut found {
                d.source = Some("Apps Script".into());
            }
            let _ = host::publish_diagnostics(&editor.path, &found);
        }
    }

    // Types for the language server

    fn write_typings(&self, project: &Project, root: &str, state: &State) -> Result<(), Error> {
        let folder = slashes(&host::fs::plugin_dir()?);
        let Some(empty) = File::parse("", "") else { return Ok(()) };
        let types = match &state.config {
            c if !c.enabled => BaseTypes::Off,
            c if c.without_base => BaseTypes::None,
            _ => base_types(project),
        };
        if types == BaseTypes::Bundled {
            env::write_bundled_types(&folder);
        }
        for (name, text) in typings::generate(state.world(&empty), &key_of(root), &types) {
            env::write_changed(&format!("{folder}/{name}"), &text);
        }
        Ok(())
    }

    /// Writes the types of a project, and its `jsconfig.json` if it is the plugin's own or, with
    /// `create`, isn't there.
    fn connect(&self, project: &Project, root: &str, state: &State, create: bool) -> Result<Connection, Error> {
        self.write_typings(project, root, state)?;
        let base = config_base(root)?;
        let inside = |p: &String| Some(p.strip_prefix(&format!("{root}/"))?.to_owned());
        let configs = env::libraries();
        let active = configs.iter().filter(|l| state.config.active.contains(&l.name));
        let exclude: Vec<String> = active.flat_map(|l| l.paths.iter().filter_map(inside)).collect();
        let wanted = typings::jsconfig(&base, &exclude);
        for name in ["jsconfig.json", "tsconfig.json"] {
            let Ok(text) = project.read_file(name) else {
                if project.exists(name)? {
                    return Ok(Connection::Other(name));
                }
                continue;
            };
            if name == "jsconfig.json" && typings::is_own_jsconfig(&text) {
                if text.replace("\r\n", "\n") == wanted {
                    return Ok(Connection::Connected);
                }
                return write_config(project, &wanted);
            }
            return Ok(if text.contains(&base) { Connection::Connected } else { Connection::Other(name) });
        }
        if create { write_config(project, &wanted) } else { Ok(Connection::Missing) }
    }

    /// Connects the project, and says what is left to do. True if it said something.
    fn connect_and_tell(&mut self, project: &Project, title: &str, body: &str) -> Result<bool, Error> {
        let root = root_of(project)?;
        let mut config = env::project_config(&root);
        let Some(state) = self.projects.get(&root) else { return Ok(false) };
        let done = self.connect(project, &root, state, true)?;
        let typed = done == Connection::Connected;
        if typed != config.typed {
            config.typed = typed;
            env::save_project(&root, &config)?;
            if let Some(state) = self.projects.get_mut(&root) {
                state.config.typed = typed;
            }
        }
        match done {
            Connection::Connected | Connection::Missing => return Ok(false),
            Connection::Other(name) => {
                let line = format!("\"extends\": \"{}\"", config_base(&root)?);
                info(title, &format!("{body}\n{name} is the project's own and was not changed. For types, add to it:\n{line}"));
            }
            Connection::NotAllowed => {
                let actions = [NotificationAction::new("Permissions", "show-permissions")];
                let text = "For types, allow the plugin to write project files, then enable the environment again.";
                warn(title, &format!("{body}\n{text}"), &actions);
            }
        }
        Ok(true)
    }

    fn create_jsconfig(&mut self, project: &Project) -> Result<(), Error> {
        let title = "Apps Script jsconfig.json";
        if !self.projects.contains_key(&root_of(project)?) {
            return Err(Error::Invalid("Enable the Apps Script environment first.".into()));
        }
        if !self.connect_and_tell(project, title, "")? {
            info(title, "jsconfig.json is up to date. Restart the JavaScript language server if types are missing.");
        }
        Ok(())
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
        let before = self.active_labels(&root, &config);
        let libraries = env::libraries();
        let auto = libraries.iter().filter(|l| on && l.auto_enable).map(|l| l.name.clone()).collect();
        config.switch(on, auto);
        config.imported.clear();
        self.set_environment(project, &config)?;
        let config = env::project_config(&root);
        if !on {
            info("Apps Script Environment Disabled", &format!("Disabled libraries: {}.", before.join(", ")));
            return Ok(());
        }
        request_versions();
        let title = "Apps Script Environment Enabled";
        let body = format!("Active libraries: {}.", self.active_labels(&root, &config).join(", "));
        if self.connect_and_tell(project, title, &body)? {
            return Ok(());
        }
        let hint = if config.active.is_empty() { "\nLibraries are imported once appsscript.json lists them." } else { "" };
        info(title, &format!("{body}{hint}"));
        Ok(())
    }

    /// Switches one library, or with `None` the Apps Script types, and nothing else.
    fn toggle(&mut self, project: &Project, name: Option<&str>) -> Result<(), Error> {
        let mut config = env::project_config(&root_of(project)?);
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
        let active = self.active_labels(&root, &config);
        let (text, tooltip) = if active.is_empty() {
            ("GAS: OFF".into(), "Apps Script Environment: Disabled (click to manage)".into())
        } else {
            let text = if active.len() > 1 { format!("GAS: ON ({})", active.len()) } else { "GAS: ON".into() };
            (text, format!("Apps Script Environment: Enabled\nActive: {}", active.join(", ")))
        };
        let item = StatusItem { text, tooltip: Some(tooltip), command: Some("manage".into()) };
        let entries = self.entries(&root, &config).into_iter().map(|e| match e {
            Entry::Header(text) => StatusMenuEntry::Header(text.into()),
            Entry::Separator => StatusMenuEntry::Separator,
            Entry::Command { label, id, arg: None } => StatusMenuEntry::action(label, id),
            Entry::Command { label, id, arg: Some(arg) } => StatusMenuEntry::action(label, id).with_argument(&arg),
        });
        let _ = host::set_window_status_item_menu(STATUS, &item, &entries.collect::<Vec<_>>());
    }

    fn entries(&self, root: &str, config: &ProjectConfig) -> Vec<Entry> {
        let mark = |on: bool| if on { "✓ " } else { "    " };
        let mut out = vec![
            if config.enabled {
                entry("Disable Apps Script Environment", "disable")
            } else {
                entry("Enable Apps Script Environment", "enable")
            },
            Entry::Header("Libraries"),
            entry(format!("{}{} [base]", mark(config.has_base()), env::BASE), "toggle-base"),
        ];
        let libraries = env::libraries();
        for library in libraries.iter().take(MAX_MENU_LIBRARIES) {
            let on = mark(config.active.contains(&library.name));
            let version = self.version_text(root, &library.name).map(|v| format!(" ({v})")).unwrap_or_default();
            let auto = if library.auto_enable { " [auto]" } else { "" };
            out.push(entry_for(format!("{on}{}{version}{auto}", library.name), "toggle-library", &library.name));
        }
        let versioned = self.managed(root);
        if !versioned.is_empty() {
            out.push(Entry::Header("Versions"));
        }
        for library in versioned.iter().take(MAX_MENU_LIBRARIES) {
            out.push(entry_for(format!("Change {} Version...", library.name), "change-version", &library.name));
        }
        out.push(Entry::Separator);
        out.push(entry(IMPORT, "import-library"));
        out.push(entry("Configure Apps Script Environment...", "configure"));
        out
    }

    /// The status item's menu as a picker, for the keyboard and until the menu is set.
    fn manage(&mut self, project: &Project, ctx: &Invocation) -> Result<(), Error> {
        let root = root_of(project)?;
        let mut commands = Vec::new();
        let mut items = Vec::new();
        for entry in self.entries(&root, &env::project_config(&root)) {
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
                    None => self.fresh.contains(&library.script_id) || has_files(&library.name),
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
                            self.fresh.insert(library.script_id);
                        }
                    }
                    Err(problem) => failures.push((format!("{label}: {}", problem.text()), problem)),
                }
            }
            if downloaded {
                self.load_all();
                let _ = project.refresh_line_markers(None);
            }
            self.report(&root, &failures);
        }
    }

    fn report(&mut self, root: &str, failures: &[(String, Problem)]) {
        let messages: BTreeSet<String> = failures.iter().map(|(m, _)| m.clone()).collect();
        let before = self.reported.insert(root.to_owned(), messages.clone()).unwrap_or_default();
        if messages.is_subset(&before) {
            return;
        }
        let body = format!(
            "{}. Until it can be downloaded, an earlier copy is used if there is one, which may differ from what Apps Script runs.",
            messages.into_iter().collect::<Vec<_>>().join("; ")
        );
        let retry = NotificationAction::new("Retry", "retry-versions");
        notify_problem(&body, failures.iter().any(|(_, p)| p.needs_setup()), retry);
    }

    fn change_version(&mut self, project: &Project, name: Option<&str>) -> Result<(), Error> {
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
        let name = &library.name;
        let found = {
            let _task = host::begin_task(&format!("Reading versions of {name}"), false);
            versions::list(project, &library.script_id)
        };
        let found = match found {
            Ok(found) => found,
            Err(problem) => {
                let body = format!("Cannot list the versions of {name}: {}.", problem.text());
                let retry = NotificationAction::new("Retry", "change-version").argument(name);
                notify_problem(&body, problem.needs_setup(), retry);
                return Ok(());
            }
        };
        let marks = |marks: &[(&str, bool)]| {
            let on: Vec<&str> = marks.iter().filter(|(_, on)| *on).map(|(m, _)| *m).collect();
            if on.is_empty() { String::new() } else { format!("  ({})", on.join(", ")) }
        };
        let head = format!("HEAD, the latest code{}", marks(&[("current", library.version.is_none())]));
        let mut items = vec![item("0", &head)];
        items.extend(found.iter().enumerate().map(|(i, v)| PickItem {
            key: v.number.to_string(),
            label: format!("{}{}", v.number, marks(&[("current", library.version == Some(v.number)), ("latest", i == 0)])),
            description: Some(v.description.clone()).filter(|d| !d.trim().is_empty()),
        }));
        let Some(picked) = host::pick(&format!("{name} Version in appsscript.json"), &items)? else { return Ok(()) };
        let version = picked.parse().ok().filter(|v| *v > 0);
        if version == library.version {
            return Ok(());
        }
        // read again: the dialogs may have been open for a while
        let changed = versions::read_manifest(project)
            .and_then(|(path, text)| Some((path, versions::with_version(&text, name, version)?)));
        let Some((path, text)) = changed else {
            return Err(Error::Invalid(format!("The entry of {name} in appsscript.json could not be changed.")));
        };
        match project.write_file(&path, &text) {
            Ok(()) => {}
            Err(Error::Denied(_)) => {
                let actions = [NotificationAction::new("Permissions", "show-permissions")];
                warn(VERSIONS_TITLE, "Allow the plugin to write project files to change appsscript.json.", &actions);
                return Ok(());
            }
            Err(e) => return Err(e),
        }
        self.load(project)?;
        request_versions();
        self.show_status(project);
        Ok(())
    }

    /// Explains how to install clasp and log in to it, and checks the result.
    fn set_up_clasp(&mut self, project: &Project) -> Result<(), Error> {
        loop {
            let state = {
                let _task = host::begin_task("Checking clasp", false);
                versions::check_setup(project)
            };
            let title = match &state {
                Ok(()) => {
                    self.reported.clear();
                    request_versions();
                    "Set Up clasp: clasp is installed and logged in".to_owned()
                }
                Err(problem) => format!("Set Up clasp: {}", problem.text()),
            };
            let step = |key: &str, label: &str, text: &str| PickItem {
                key: key.into(),
                label: label.into(),
                description: Some(text.into()),
            };
            let items = [
                item("check", "Check Again"),
                step("node", "1. Install Node.js 20 or newer, if you do not have it", "nodejs.org"),
                step("install", "2. Copy the command that installs or updates clasp", INSTALL_CLASP),
                step("allow", "3. Allow the plugin to run clasp", "clear and select it again if clasp was installed later"),
                step("api", "4. Turn on the Google Apps Script API for your account", "script.google.com"),
                step("login", "5. Copy the command that logs in", LOG_IN),
            ];
            match host::pick(&title, &items)?.as_deref() {
                Some("check") => {}
                Some("node") => return host::open_url(NODE_URL),
                Some("api") => return host::open_url(API_URL),
                Some("allow") => return host::open_permissions(),
                Some(key) => {
                    let command = if key == "install" { INSTALL_CLASP } else { LOG_IN };
                    if host::copy_to_clipboard(command).is_ok() {
                        info("Set Up clasp", &format!("Copied. Run it in a terminal: {command}"));
                    } else {
                        info("Set Up clasp", &format!("Run this in a terminal: {command}"));
                    }
                    return Ok(());
                }
                None => return Ok(()),
            }
        }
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
        let Some((path, text)) = versions::read_manifest(project) else {
            return Err(Error::Invalid("The project has no appsscript.json to import libraries from.".into()));
        };
        if !versions::is_valid(&text) {
            return Err(Error::Invalid(format!("{path} is not valid JSON.")));
        }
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
        }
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

    /// Reads a library again, says how that went, and updates the projects.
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
        self.load_all();
    }

    fn configure(&mut self, project: Option<&Project>) -> Result<(), Error> {
        let libraries = env::libraries();
        let root = project.and_then(|p| root_of(p).ok());
        let mut items: Vec<PickItem> = libraries
            .iter()
            .map(|l| {
                let is_active = root.as_ref().is_some_and(|r| env::project_config(r).active.contains(&l.name));
                let version = root.as_ref().and_then(|r| self.version_text(r, &l.name));
                let parts = [
                    if is_active { "Active" } else { "Inactive" }.to_owned(),
                    version.unwrap_or_else(|| "Own files".into()),
                    if l.auto_enable { "auto-enable" } else { "manual" }.to_owned(),
                    l.paths.join(", "),
                ];
                let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
                PickItem { key: l.name.clone(), label: l.name.clone(), description: Some(parts.join(" · ")) }
            })
            .collect();
        // no library can have an empty name
        items.push(item("", IMPORT));
        items.push(item("@clasp", "Set Up clasp..."));
        items.push(item("@settings", "Checks and Hints..."));
        let Some(name) = host::pick("Configure Apps Script Environment", &items)? else { return Ok(()) };
        match name.as_str() {
            "@clasp" => return project.map_or(Ok(()), |p| self.set_up_clasp(p)),
            "@settings" => return host::open_settings(None),
            _ => {}
        }
        match libraries.iter().position(|l| l.name == name) {
            Some(at) => self.edit_library(project, libraries, at),
            None => self.import_libraries(project.ok_or(Error::Failed("No project is open.".into()))?),
        }
    }

    fn edit_library(&mut self, project: Option<&Project>, mut all: Vec<LibraryConfig>, at: usize) -> Result<(), Error> {
        let library = &mut all[at];
        let old = library.name.clone();
        let mut items = vec![
            item("rename", "Rename..."),
            item("add", "Attach File or Folder..."),
            item("auto", if library.auto_enable { "Don't Enable Automatically" } else { "Enable Automatically" }),
            item("url", "Add Documentation URL..."),
        ];
        if !library.paths.is_empty() {
            items.insert(2, item("detach", "Detach File or Folder..."));
        }
        if !library.doc_urls.is_empty() {
            items.push(item("edit-url", "Edit Documentation URL..."));
            items.push(item("docs", "Open Documentation"));
        }
        items.push(item("remove", "Remove..."));
        let Some(action) = host::pick(&format!("Library {old}"), &items)? else { return Ok(()) };
        let mut new = Some(old.clone());
        match action.as_str() {
            "rename" => {
                let others = env::libraries();
                let Some(name) = ask_name(&old, Some(&old), &others)? else { return Ok(()) };
                library.name.clone_from(&name);
                new = Some(name);
            }
            "add" => {
                let Some(path) = ask_source(project)? else { return Ok(()) };
                if !library.paths.contains(&path) {
                    library.paths.push(path);
                }
            }
            "detach" => {
                let paths: Vec<_> = library.paths.iter().map(|p| item(p, p)).collect();
                let Some(gone) = host::pick_many("Detach from the library", &paths)? else { return Ok(()) };
                library.paths.retain(|p| !gone.contains(p));
            }
            "auto" => library.auto_enable = !library.auto_enable,
            "url" => {
                let Some(url) = ask_url("")? else { return Ok(()) };
                if !url.is_empty() && !library.doc_urls.contains(&url) {
                    library.doc_urls.push(url);
                }
            }
            "edit-url" => {
                let Some(at) = pick_url(&library.doc_urls)? else { return Ok(()) };
                let Some(url) = ask_url(&library.doc_urls[at])? else { return Ok(()) };
                if url.is_empty() {
                    library.doc_urls.remove(at);
                } else {
                    library.doc_urls[at] = url;
                }
            }
            "docs" => {
                let Some(at) = pick_url(&library.doc_urls)? else { return Ok(()) };
                return host::open_url(&library.doc_urls[at]);
            }
            _ => {
                let question = "It is removed from every project. Its files stay where they are.";
                if !host::confirm(&format!("Remove the library {old}?"), question)? {
                    return Ok(());
                }
                all.remove(at);
                new = None;
            }
        }
        env::save_libraries(&all)?;
        if new.as_ref() != Some(&old) {
            env::replace_in_projects(&old, new.as_deref())?;
            self.forget(&old);
        }
        match new {
            Some(name) if matches!(action.as_str(), "rename" | "add" | "detach") => self.reload_library(&name),
            _ => self.load_all(),
        }
        request_versions();
        if let Some(project) = project {
            self.show_status(project);
        }
        Ok(())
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

const VERSIONS_TITLE: &str = "Apps Script libraries";
const IMPORT: &str = "Import Libraries from appsscript.json";

/// Whether the library has attached files that can be read now.
fn has_files(name: &str) -> bool {
    env::libraries().iter().any(|l| l.name == name && env::has_readable_files(l))
}

/// Looks for missing versions soon, outside the current call.
fn request_versions() {
    let _ = host::schedule(VERSIONS, START_DELAY_MS);
}

fn notify_problem(body: &str, needs_setup: bool, retry: NotificationAction) {
    let mut actions = Vec::new();
    if needs_setup {
        actions.push(NotificationAction::new("Set up clasp...", "set-up-clasp"));
    }
    actions.push(retry);
    warn(VERSIONS_TITLE, body, &actions);
}

/// The configuration a project's `jsconfig.json` extends.
fn config_base(root: &str) -> Result<String, Error> {
    Ok(format!("{}/{}", slashes(&host::fs::plugin_dir()?), typings::base_name(&key_of(root))))
}

fn write_config(project: &Project, text: &str) -> Result<Connection, Error> {
    match project.write_file("jsconfig.json", text) {
        Ok(()) => Ok(Connection::Connected),
        Err(Error::Denied(_)) => Ok(Connection::NotAllowed),
        Err(e) => Err(e),
    }
}

/// Removes the problems from a project's open files.
fn clear_problems(root: &str) {
    for editor in host::open_editors().unwrap_or_default() {
        if is_inside(&slashes(&editor.path), root) {
            let _ = host::publish_diagnostics(&editor.path, &[]);
        }
    }
}

fn base_types(project: &Project) -> BaseTypes {
    match host::setting_string("baseTypes").map(|p| slashes(p.trim())).filter(|p| !p.is_empty()) {
        Some(path) if path.ends_with(".d.ts") => BaseTypes::File(path),
        Some(folder) => BaseTypes::File(format!("{folder}/index.d.ts")),
        None if env::has_base_types(project) => BaseTypes::Project,
        None => BaseTypes::Bundled,
    }
}

fn item(key: &str, label: &str) -> PickItem {
    PickItem { key: key.into(), label: label.into(), description: None }
}

fn folder_of(path: &str) -> String {
    let is_file = env::is_script(path) || path.ends_with(".d.ts");
    let parent = path.rsplit_once('/').map(|(p, _)| p).filter(|_| is_file);
    parent.unwrap_or(path).to_owned()
}

/// Asks until the name is fine or the dialog is dismissed.
fn ask_name(initial: &str, own: Option<&str>, libraries: &[LibraryConfig]) -> Result<Option<String>, Error> {
    let mut prompt = "Library name, as scripts call it (such as MASTER)".to_owned();
    let mut value = initial.to_owned();
    loop {
        let Some(answer) = host::input(&prompt, Some(&value))? else { return Ok(None) };
        answer.trim().clone_into(&mut value);
        match env::name_problem(&value, own, libraries) {
            Some(problem) => prompt = problem,
            None => return Ok(Some(value)),
        }
    }
}

/// An empty answer removes the URL.
fn ask_url(initial: &str) -> Result<Option<String>, Error> {
    let Some(url) = host::input("Documentation URL", Some(initial))? else { return Ok(None) };
    let url = url.trim();
    if !url.is_empty() && !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(Error::Invalid("The documentation URL must start with https:// or http://.".into()));
    }
    Ok(Some(url.to_owned()))
}

fn pick_url(urls: &[String]) -> Result<Option<usize>, Error> {
    if urls.len() == 1 {
        return Ok(Some(0));
    }
    let items: Vec<_> = urls.iter().map(|u| item(u, u)).collect();
    let picked = host::pick("Documentation", &items)?;
    Ok(urls.iter().position(|u| Some(u) == picked.as_ref()))
}

fn ask_source(project: Option<&Project>) -> Result<Option<String>, Error> {
    let kinds = [item("folder", "Folder..."), item("file", "File...")];
    let path = match host::pick("Attach the library's sources", &kinds)?.as_deref() {
        Some("folder") => {
            let root = project.and_then(|p| p.root().ok());
            host::pick_directory("Library Folder", root.as_deref())?
        }
        Some(_) => host::pick_file("Library File", &FileDialog::default())?,
        None => None,
    };
    let path = path.map(|p| slashes(&p));
    if let Some(path) = &path
        && path.rsplit('/').next().is_some_and(|name| name.contains('.'))
        && host::project_of(path).is_some_and(|p| p.read_file(path).is_ok())
        && !env::is_script(path)
        && !path.ends_with(".d.ts")
    {
        return Err(Error::Invalid("Choose a .js, .gs or .d.ts file.".into()));
    }
    Ok(path)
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
                }
                Event::Other { kind, data } if kind == EventKind::FileClosed.name() => {
                    if let Ok(path) = serde_json::from_str::<String>(data)
                        && self.state_of(&slashes(&path)).is_some()
                    {
                        let _ = host::publish_diagnostics(&path, &[]);
                    }
                }
                Event::Other { kind, data } if kind == EventKind::SettingsChanged.name() => {
                    if data.contains("baseTypes") {
                        self.load_all();
                    }
                    recheck = true;
                }
                _ => {}
            }
        }
        let project = ctx.project();
        if let Some(project) = &project {
            self.load_once(project);
        }
        for (root, paths) in changed {
            if self.update(&root, &paths) {
                self.check(&root);
                if let Some(state) = self.projects.get(&root)
                    && let Some(project) = host::project_of(&root)
                {
                    if saved && state.config.typed {
                        let _ = self.write_typings(&project, &root, state);
                    }
                    let _ = project.refresh_line_markers(None);
                }
            }
        }
        if recheck {
            for root in self.projects.keys() {
                self.check(root);
            }
        }
        if let Some(project) = &project {
            self.show_status(project);
            self.watch(project);
        }
    }
}

impl Main {
    fn run(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<(), Error> {
        let project = ctx.project();
        let needed = || ctx.project().ok_or(Error::Failed("No project is open.".into()));
        match (id, arg) {
            ("enable", _) => self.set_enabled(&needed()?, true),
            ("disable", _) => self.set_enabled(&needed()?, false),
            ("toggle-library", Some(name)) => self.toggle(&needed()?, Some(name)),
            ("toggle-base", _) => self.toggle(&needed()?, None),
            ("manage", _) => self.manage(&needed()?, ctx),
            ("import-library", _) => self.import_libraries(&needed()?),
            ("configure", _) => self.configure(project.as_ref()),
            ("change-version", name) => self.change_version(&needed()?, name),
            ("set-up-clasp", _) => self.set_up_clasp(&needed()?),
            ("retry-versions", _) => {
                self.reported.clear();
                request_versions();
                Ok(())
            }
            ("create-jsconfig", _) => self.create_jsconfig(&needed()?),
            ("optimize-imports", _) => self.optimize_imports(ctx),
            ("open-folder", Some(path)) => host::open_project(path, true),
            ("show-permissions", _) => host::open_permissions(),
            ("show-settings", _) => host::open_settings(None),
            _ => Err(Error::NotFound(format!("command {id}"))),
        }
    }

    /// The document as a file, and what its project knows. `None` while the environment is off.
    fn document(&self, doc: &Document) -> Option<(File, &State)> {
        let path = slashes(&doc.path);
        let (_, state) = self.state_of(&path)?;
        Some((File::parse(&path, &doc.text)?, state))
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
            typed: state.config.typed,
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

impl LanguageFeatures for Main {
    fn code_lenses(&mut self, doc: &Document) -> Vec<CodeLens> {
        if !is_on("spreadsheet-hints") {
            return Vec::new();
        }
        let Some((file, state)) = self.document(doc) else { return Vec::new() };
        let mut out = Vec::new();
        for hint in hints::find(state.world(&file)) {
            let range = file.range(hint.offset, hint.offset);
            out.extend(hint.labels.into_iter().map(|title| CodeLens {
                range,
                title,
                command: "show-settings".into(),
                argument: None,
            }));
        }
        out
    }
}

register_plugin!(Main, providers, completion_list, language_features);
