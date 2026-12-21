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
use crate::{checks, completion, hints, imports};

const STATUS: &str = "environment";
const START: &str = "start";
/// The host refuses shorter timers.
const START_DELAY_MS: u32 = 250;
const TYPE_DELAY_MS: u32 = 300;
/// A status item menu has at most 64 entries.
const MAX_MENU_LIBRARIES: usize = 50;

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
    libraries: BTreeMap<String, Rc<Library>>,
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

    fn library(&mut self, config: &LibraryConfig) -> Rc<Library> {
        if let Some(library) = self.libraries.get(&config.name) {
            return library.clone();
        }
        let library = Rc::new(env::read_library(config).0);
        self.libraries.insert(config.name.clone(), library.clone());
        library
    }

    /// Reads the project again if its environment is on.
    fn load(&mut self, project: &Project) -> Result<(), Error> {
        let root = root_of(project)?;
        self.seen.insert(root.clone());
        let config = env::project_config(&root);
        if !config.enabled {
            if self.projects.remove(&root).is_some() {
                clear_problems(&root);
            }
            if config.typed {
                self.write_typings(project, &root, &State::default());
            }
            return Ok(());
        }
        let _task = host::begin_task("Reading Apps Script files", false);
        let configs = env::libraries();
        let active: Vec<_> = configs.iter().filter(|l| config.active.contains(&l.name)).collect();
        let libraries = active.iter().map(|l| self.library(l)).collect();
        let is_library = |path: &str| active.iter().any(|l| l.paths.iter().any(|p| is_inside(path, p)));
        let files = env::scripts(project, &root, "", false)
            .into_iter()
            .filter(|p| !is_library(&slashes(p)))
            .filter_map(|p| env::read_script(project, &p))
            .map(|f| (f.path.clone(), Rc::new(f)))
            .collect();
        let state = State { config, files, libraries, types: env::read_base_types(project) };
        if state.config.typed {
            self.write_typings(project, &root, &state);
        }
        self.projects.insert(root.clone(), state);
        self.check(&root);
        Ok(())
    }

    fn load_once(&mut self, project: &Project) {
        if root_of(project).is_ok_and(|root| !self.seen.contains(&root)) {
            let _ = self.load(project);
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
        for path in paths {
            let absolute = if is_inside(&slashes(path), root) { slashes(path) } else { format!("{root}/{}", slashes(path)) };
            for library in &configs {
                if library.paths.iter().any(|p| is_inside(&absolute, p) || is_inside(p, &absolute)) {
                    stale |= self.libraries.remove(&library.name).is_some();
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
        if stale {
            self.load_all();
        }
        changed || stale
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

    fn write_typings(&self, project: &Project, root: &str, state: &State) {
        let Ok(folder) = host::fs::plugin_dir().map(|d| slashes(&d)) else { return };
        let Some(empty) = File::parse("", "") else { return };
        let types = if state.config.enabled { base_types(project) } else { BaseTypes::None };
        if types == BaseTypes::Bundled {
            env::write_bundled_types(&folder);
        }
        for (name, text) in typings::generate(state.world(&empty), &key_of(root), &types) {
            env::write_changed(&format!("{folder}/{name}"), &text);
        }
    }

    fn create_jsconfig(&mut self, project: &Project) -> Result<(), Error> {
        let root = root_of(project)?;
        let title = "Apps Script jsconfig.json";
        let Some(state) = self.projects.get(&root) else {
            return Err(Error::Failed("Enable the Apps Script environment first.".into()));
        };
        let base = format!("{}/{}", slashes(&host::fs::plugin_dir()?), typings::base_name(&key_of(&root)));
        let existing = ["jsconfig.json", "tsconfig.json"].into_iter().find(|n| project.exists(n).unwrap_or(false));
        if let Some(name) = existing {
            let line = format!("\"extends\": \"{base}\"");
            if !project.read_file(name).is_ok_and(|t| t.contains(&base)) {
                info(title, &format!("{name} already exists and was not changed. To use the libraries in it, add:\n{line}"));
            } else {
                info(title, &format!("{name} already uses the Apps Script environment."));
            }
        } else {
            let question = format!(
                "Creates {root}/jsconfig.json, so that JavaScript completion and types know Apps Script, the active \
                 libraries and the globals of other files. clasp does not upload it. It names a folder of this \
                 computer, so don't commit it."
            );
            if !host::confirm("Create jsconfig.json?", &question)? {
                return Ok(());
            }
            let inside = |p: &String| Some(p.strip_prefix(&format!("{root}/"))?.to_owned());
            let configs = env::libraries();
            let active = configs.iter().filter(|l| state.config.active.contains(&l.name));
            let exclude: Vec<String> = active.flat_map(|l| l.paths.iter().filter_map(inside)).collect();
            match project.write_file("jsconfig.json", &typings::jsconfig(&base, &exclude)) {
                Ok(()) => info(title, "Created jsconfig.json. Restart the JavaScript language server if nothing changes."),
                Err(Error::Denied(_)) => {
                    let actions = [NotificationAction::new("Permissions", "show-permissions")];
                    warn(title, "Allow the plugin to write project files, then run the command again.", &actions);
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        }
        let mut config = env::project_config(&root);
        config.typed = true;
        env::save_project(&root, &config)?;
        self.load(project)
    }

    // The environment of a project

    fn set_environment(&mut self, project: &Project, config: &ProjectConfig) -> Result<(), Error> {
        env::save_project(&root_of(project)?, config)?;
        self.load(project)?;
        self.show_status(project);
        Ok(())
    }

    fn set_enabled(&mut self, project: &Project, on: bool) -> Result<(), Error> {
        let mut config = env::project_config(&root_of(project)?);
        let before = std::mem::take(&mut config.active);
        config.enabled = on;
        if on {
            config.active = env::libraries().into_iter().filter(|l| l.auto_enable).map(|l| l.name).collect();
        }
        self.set_environment(project, &config)?;
        let (title, label, names) = if on {
            ("Apps Script Environment Enabled", "Active", with_base(&config.active))
        } else {
            ("Apps Script Environment Disabled", "Disabled", with_base(&before))
        };
        let body = format!("{label} libraries: {names}");
        if on && !config.typed {
            // the language server only takes types from a configuration file
            let body = format!("{body}\nFor completion and types of SpreadsheetApp and the like, create a jsconfig.json.");
            let actions = [NotificationAction::new("Create jsconfig.json...", "create-jsconfig")];
            if host::notify_with_actions(NotificationLevel::Info, title, &body, &actions).is_ok() {
                return Ok(());
            }
        }
        info(title, &body);
        Ok(())
    }

    fn toggle_library(&mut self, project: &Project, name: &str) -> Result<(), Error> {
        let mut config = env::project_config(&root_of(project)?);
        match config.active.iter().position(|n| n == name) {
            Some(at) => drop(config.active.remove(at)),
            None => {
                config.active.push(name.to_owned());
                config.enabled = true;
            }
        }
        self.set_environment(project, &config)
    }

    fn show_status(&self, project: &Project) {
        let Ok(root) = root_of(project) else { return };
        let config = env::project_config(&root);
        let _ = host::set_context("enabled", config.enabled);
        let active = config.active.len() + 1;
        let (text, tooltip) = if !config.enabled {
            ("GAS: OFF".into(), "Apps Script Environment: Disabled (click to manage)".into())
        } else {
            let text = if active > 1 { format!("GAS: ON ({active})") } else { "GAS: ON".into() };
            (text, format!("Apps Script Environment: Enabled\nActive: {}", with_base(&config.active)))
        };
        let item = StatusItem { text, tooltip: Some(tooltip), command: Some("manage".into()) };
        let mark = |on: bool| if on { "✓ " } else { "    " };
        let mut menu = vec![
            if config.enabled {
                StatusMenuEntry::action("Disable Apps Script Environment", "disable")
            } else {
                StatusMenuEntry::action("Enable Apps Script Environment", "enable")
            },
            StatusMenuEntry::Header("Libraries".into()),
            StatusMenuEntry::action(
                format!("{}{} [base]", mark(config.enabled), env::BASE),
                if config.enabled { "disable" } else { "enable" },
            ),
        ];
        for library in env::libraries().iter().take(MAX_MENU_LIBRARIES) {
            let on = config.enabled && config.active.contains(&library.name);
            let auto = if library.auto_enable { " [auto]" } else { "" };
            let label = format!("{}{}{auto}", mark(on), library.name);
            menu.push(StatusMenuEntry::action(label, "toggle-library").with_argument(&library.name));
        }
        menu.push(StatusMenuEntry::Separator);
        menu.push(StatusMenuEntry::action("Import Apps Script Library...", "import-library"));
        menu.push(StatusMenuEntry::action("Configure Apps Script Libraries...", "configure"));
        menu.push(StatusMenuEntry::action("Create jsconfig.json for Apps Script...", "create-jsconfig"));
        let _ = host::set_window_status_item_menu(STATUS, &item, &menu);
    }

    /// The status item's menu as a picker, for the keyboard and until the menu is set.
    fn manage(&mut self, project: &Project) -> Result<(), Error> {
        let config = env::project_config(&root_of(project)?);
        let mut items = vec![PickItem {
            key: if config.enabled { "disable" } else { "enable" }.into(),
            label: if config.enabled { "Disable Apps Script Environment" } else { "Enable Apps Script Environment" }.into(),
            description: None,
        }];
        items.extend(env::libraries().into_iter().map(|l| {
            let on = config.enabled && config.active.contains(&l.name);
            PickItem {
                key: format!("library:{}", l.name),
                label: format!("{} {}", if on { "Deactivate" } else { "Activate" }, l.name),
                description: l.auto_enable.then(|| "auto".into()),
            }
        }));
        items.push(item("import", "Import Apps Script Library..."));
        items.push(item("configure", "Configure Apps Script Libraries..."));
        match host::pick("Apps Script Environment", &items)?.as_deref() {
            Some("enable") => self.set_enabled(project, true),
            Some("disable") => self.set_enabled(project, false),
            Some("import") => self.import_library(Some(project)),
            Some("configure") => self.configure(Some(project)),
            Some(key) => self.toggle_library(project, key.trim_start_matches("library:")),
            None => Ok(()),
        }
    }

    // Libraries

    fn import_library(&mut self, project: Option<&Project>) -> Result<(), Error> {
        let mut libraries = env::libraries();
        let Some(name) = ask_name("", None, &libraries)? else { return Ok(()) };
        let Some(path) = ask_source(project)? else { return Ok(()) };
        libraries.push(LibraryConfig { name: name.clone(), paths: vec![path], auto_enable: true, doc_url: String::new() });
        env::save_libraries(&libraries)?;
        if let Some(project) = project
            && let root = root_of(project)?
            && let mut config = env::project_config(&root)
            && config.enabled
        {
            config.active.push(name.clone());
            env::save_project(&root, &config)?;
        }
        self.reload_library(&name);
        if let Some(project) = project {
            self.show_status(project);
        }
        Ok(())
    }

    /// Reads a library again, says how that went, and updates the projects.
    fn reload_library(&mut self, name: &str) {
        self.libraries.remove(name);
        if let Some(config) = env::libraries().iter().find(|l| l.name == name) {
            let (library, unreadable) = env::read_library(config);
            let title = format!("Apps Script library {name}");
            let known = library.symbols.len();
            match unreadable {
                Some(path) => {
                    let copy = if known > 0 { " Until then the last copy of it is used." } else { "" };
                    let body = format!("{path} is not in an open project, and plugins can only read those.{copy}");
                    let action = NotificationAction::new("Open as Project", "open-folder").argument(folder_of(&path));
                    warn(&title, &body, &[action]);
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
        let mut items: Vec<PickItem> = libraries
            .iter()
            .map(|l| PickItem { key: l.name.clone(), label: l.name.clone(), description: Some(l.paths.join(", ")) })
            .collect();
        // no library can have an empty name
        items.push(item("", "Import Apps Script Library..."));
        let Some(name) = host::pick("Configure Apps Script Libraries", &items)? else { return Ok(()) };
        match libraries.iter().position(|l| l.name == name) {
            Some(at) => self.edit_library(project, libraries, at),
            None => self.import_library(project),
        }
    }

    fn edit_library(&mut self, project: Option<&Project>, mut all: Vec<LibraryConfig>, at: usize) -> Result<(), Error> {
        let library = &mut all[at];
        let old = library.name.clone();
        let mut items = vec![
            item("rename", "Rename..."),
            item("add", "Attach File or Folder..."),
            item("detach", "Detach File or Folder..."),
            item("auto", if library.auto_enable { "Don't Enable Automatically" } else { "Enable Automatically" }),
            item("url", "Set Documentation URL..."),
        ];
        if !library.doc_url.is_empty() {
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
                if gone.len() == library.paths.len() {
                    return Err(Error::Invalid("Attach at least one file or directory.".into()));
                }
                library.paths.retain(|p| !gone.contains(p));
            }
            "auto" => library.auto_enable = !library.auto_enable,
            "url" => {
                let Some(url) = host::input("Documentation URL", Some(&library.doc_url))? else { return Ok(()) };
                let url = url.trim();
                if !url.is_empty() && !url.starts_with("https://") && !url.starts_with("http://") {
                    return Err(Error::Invalid("The documentation URL must start with https:// or http://.".into()));
                }
                url.clone_into(&mut library.doc_url);
            }
            "docs" => return host::open_url(&library.doc_url),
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
            self.libraries.remove(&old);
        }
        match new {
            Some(name) if matches!(action.as_str(), "rename" | "add" | "detach") => self.reload_library(&name),
            _ => self.load_all(),
        }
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

fn with_base(active: &[String]) -> String {
    let names: Vec<&str> = std::iter::once(env::BASE).chain(active.iter().map(String::as_str)).collect();
    names.join(", ")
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
        let project = ctx.project();
        let needed = || ctx.project().ok_or(Error::Failed("No project is open.".into()));
        if let Some(project) = &project {
            self.load_once(project);
        }
        let done = match (id, arg) {
            ("enable", _) => self.set_enabled(&needed()?, true),
            ("disable", _) => self.set_enabled(&needed()?, false),
            ("toggle-library", Some(name)) => self.toggle_library(&needed()?, name),
            ("manage", _) => self.manage(&needed()?),
            ("import-library", _) => self.import_library(project.as_ref()),
            ("configure", _) => self.configure(project.as_ref()),
            ("create-jsconfig", _) => self.create_jsconfig(&needed()?),
            ("optimize-imports", _) => self.optimize_imports(ctx),
            ("open-folder", Some(path)) => host::open_project(path, true),
            ("show-permissions", _) => host::open_permissions(),
            ("show-settings", _) => host::open_settings(None),
            _ => Err(Error::NotFound(format!("command {id}"))),
        };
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
                        self.write_typings(&project, &root, state);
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
        }
    }
}

impl Main {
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
