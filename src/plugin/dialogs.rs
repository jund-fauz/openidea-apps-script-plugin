//! The dialogs of the JetBrains plugin, as web pages in dialogs of the IDE. One page
//! (`web/dialog.html`) draws them all from what the code here says.
//!
//! The page keeps what is entered and sends all of it back, so nothing is lost when the IDE unloads
//! an idle plugin, and nothing is saved before OK.

use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{Error, FileDialog, FileFilter, Invocation, NotificationAction, NotificationLevel, Project, host};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    API_URL, Choice, INSTALL_CLASP, LOG_IN, MAY_NOT_WRITE, Main, NODE_URL, Picked, key_of, list_versions, pick_version,
    read_valid_manifest, request_versions, root_of, write_manifest,
};
use crate::environment::{self as env, LibraryConfig, slashes};
use crate::services::{self, APIS, Service};
use crate::typecheck::{self, Mode};
use crate::versions::{self, Dependency};

pub const SETTINGS: &str = "settings";
const CLASP: &str = "clasp";
const ADD: &str = "add-library";
const EDIT: &str = "edit-library";
const IMPORT: &str = "import-libraries";
const FILES: &str = "attach-files";
const FOLDERS: &str = "attach-folders";
const SERVICES: &str = "services";
/// Starts the timer that checks clasp, which would take too long while the page waits.
pub const CHECK_CLASP: &str = "clasp:";
const START_DELAY_MS: u32 = 250;
const SERVICES_URL: &str = "https://developers.google.com/apps-script/guides/services/advanced";
const OWN_FILES: &str = "Own files";
const NOT_A_SCRIPT: &str = "Choose a .js, .gs or .d.ts file.";

/// An attached file or folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Entry {
    path: String,
    name: String,
    dir: bool,
}

impl Entry {
    fn new(path: &str) -> Entry {
        let name = path.rsplit('/').next().unwrap_or_default().to_owned();
        Entry { path: path.to_owned(), name, dir: !is_source(path) }
    }
}

/// A library as the pages have it. `from` is its saved name, and `active` and `version` are for
/// display.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Row {
    from: Option<String>,
    name: String,
    entries: Vec<Entry>,
    files: String,
    auto: bool,
    urls: Vec<String>,
    /// Chosen from `appsscript.json`, so the project uses it.
    imported: bool,
    active: bool,
    version: String,
    /// The user switched it on or off in the project.
    #[serde(skip_serializing_if = "Option::is_none")]
    switched: Option<bool>,
    /// What `appsscript.json` is to say about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pin: Option<Pin>,
}

/// A script and its version, or HEAD.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Pin {
    script_id: String,
    version: Option<u32>,
}

impl Row {
    fn config(&self) -> LibraryConfig {
        LibraryConfig {
            name: self.name.trim().to_owned(),
            paths: self.entries.iter().map(|e| e.path.clone()).collect(),
            auto_enable: self.auto,
            doc_urls: self.urls.clone(),
            doc_url: String::new(),
        }
    }

    fn set_pin(&mut self, library: Dependency) {
        self.version = library.version.map_or_else(|| "HEAD".into(), |v| format!("v{v}"));
        self.pin = Some(Pin { script_id: library.script_id, version: library.version });
    }
}

/// An advanced service as the page has it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct ServiceRow {
    /// Its name in the manifest, if that has it.
    from: Option<String>,
    title: String,
    on: bool,
    #[serde(flatten)]
    service: Service,
    versions: Vec<String>,
}

/// All services that can be chosen, with those of a manifest switched on. Like in the Apps Script
/// editor, one that is on can be added again in its other versions.
fn service_rows(manifest: &str) -> Vec<ServiceRow> {
    let mut enabled = versions::parse_services(manifest);
    let mut rows = Vec::new();
    for api in &APIS {
        let on: Vec<_> = enabled.extract_if(.., |s| s.id == api.id).collect();
        let is_free = |v: &&str| on.iter().all(|s| s.version != *v);
        let free: Vec<_> = api.versions.iter().copied().filter(is_free).collect();
        for service in &on {
            // one that isn't offered any more can stay
            let is_own = api.versions.contains(&&*service.version);
            let own = (!is_own).then_some(&*service.version);
            let choices = api.versions.iter().copied().filter(|v| *v == service.version || free.contains(v));
            rows.push(ServiceRow {
                from: Some(service.symbol.clone()),
                title: api.title.to_owned(),
                on: true,
                versions: choices.chain(own).map(str::to_owned).collect(),
                service: service.clone(),
            });
        }
        if let Some(version) = free.iter().find(|v| **v == api.default).or(free.last()) {
            rows.push(ServiceRow {
                title: api.title.to_owned(),
                service: Service { symbol: api.symbol.into(), id: api.id.into(), version: (*version).into() },
                versions: free.iter().map(|v| (*v).to_owned()).collect(),
                ..ServiceRow::default()
            });
        }
    }
    rows.extend(enabled.into_iter().map(|service| ServiceRow {
        from: Some(service.symbol.clone()),
        title: if service.id.is_empty() { service.symbol.clone() } else { service.id.clone() },
        on: true,
        versions: vec![service.version.clone()],
        service,
    }));
    rows
}

/// What a page sends. Which fields are there depends on `op`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Message {
    op: String,
    rows: Vec<Row>,
    row: Row,
    services: Vec<ServiceRow>,
    index: Option<usize>,
    names: Vec<String>,
    removed: Vec<String>,
    urls: Vec<String>,
    text: String,
    parent: String,
    auto: bool,
    on: bool,
    types: Option<Mode>,
}

fn is_source(path: &str) -> bool {
    env::is_script(path) || path.ends_with(".d.ts")
}

/// Such as `1 dir, 2 files`.
fn count(entries: &[Entry]) -> String {
    let dirs = entries.iter().filter(|e| e.dir).count();
    let part = |n: usize, what: &str| (n > 0).then(|| format!("{n} {what}{}", if n == 1 { "" } else { "s" }));
    let parts: Vec<_> = [part(dirs, "dir"), part(entries.len() - dirs, "file")].into_iter().flatten().collect();
    if parts.is_empty() { "Empty".into() } else { parts.join(", ") }
}

/// The entries with more of them, each once: folders first, by name.
fn with_entries(mut entries: Vec<Entry>, paths: &[String]) -> Vec<Entry> {
    for path in paths {
        if entries.iter().all(|e| e.path != *path) {
            entries.push(Entry::new(path));
        }
    }
    entries.sort_by_key(|e| (!e.dir, e.name.to_lowercase()));
    entries
}

fn post(view: &str, message: &Value) {
    let _ = host::post_view_message(view, &message.to_string());
}

/// Asks until the URL is one or the dialog is dismissed. An empty answer changes nothing.
fn ask_url(prompt: &str, initial: &str) -> Result<Option<String>, Error> {
    let mut prompt = prompt.to_owned();
    let mut value = initial.to_owned();
    loop {
        let Some(answer) = host::input(&prompt, Some(&value))? else { return Ok(None) };
        answer.trim().clone_into(&mut value);
        if value.is_empty() {
            return Ok(None);
        }
        if value.starts_with("https://") || value.starts_with("http://") {
            return Ok(Some(value));
        }
        prompt = "The documentation URL must start with https:// or http://.".into();
    }
}

/// The libraries with the rows in place of the saved ones they came from. Libraries added while the
/// dialog was open stay.
fn merge(saved: &[LibraryConfig], rows: &[Row], removed: &[String]) -> Vec<LibraryConfig> {
    let is_known = |name: &String| removed.contains(name) || rows.iter().any(|r| r.from.as_ref() == Some(name));
    let others = saved.iter().filter(|l| !is_known(&l.name)).cloned();
    rows.iter().map(Row::config).chain(others).collect()
}

/// Renames libraries in every project. They may swap their names.
fn rename_in_projects(renamed: &[(String, String)]) -> Result<(), Error> {
    // no library can have such a name
    let parked = |at: usize| format!("@{at}");
    for (at, (old, _)) in renamed.iter().enumerate() {
        env::replace_in_projects(old, Some(&parked(at)))?;
    }
    for (at, (_, new)) in renamed.iter().enumerate() {
        env::replace_in_projects(&parked(at), Some(new))?;
    }
    Ok(())
}

impl Main {
    /// Opens the settings: the project's status, and the table of libraries.
    pub(super) fn configure(&mut self) -> Result<(), Error> {
        host::reveal_view(SETTINGS)
    }

    /// Opens the steps that install clasp and log in to it, and checks the result.
    pub(super) fn set_up_clasp(&mut self) -> Result<(), Error> {
        host::reveal_view(CLASP)
    }

    /// Opens the advanced services of the project's manifest.
    pub(super) fn choose_services(&mut self, project: &Project) -> Result<(), Error> {
        let (_, text) = read_valid_manifest(project)?;
        let content = json!({ "kind": SERVICES, "services": service_rows(&text) });
        self.open_with(&root_of(project)?, SERVICES, content)
    }

    /// Writes the chosen advanced services to the manifest.
    fn save_services(&mut self, project: &Project, ctx: &Invocation, rows: Vec<ServiceRow>) -> Result<(), Error> {
        // read again: the dialog may have been open for a while
        let (path, text) = read_valid_manifest(project)?;
        let before = versions::parse_services(&text);
        let mut changes = Vec::new();
        for mut row in rows {
            row.service.symbol = row.service.symbol.trim().to_owned();
            let to = row.on.then_some(row.service);
            let is_same = row.from.is_some() && to.as_ref().is_some_and(|s| before.contains(s) && Some(&s.symbol) == row.from.as_ref());
            if !is_same && (row.from.is_some() || to.is_some()) {
                changes.push((row.from, to));
            }
        }
        if changes.is_empty() {
            return Ok(());
        }
        let is_changed = |s: &&Service| changes.iter().any(|(from, _)| from.as_ref() == Some(&s.symbol));
        let kept = before.iter().filter(|s| !is_changed(s)).cloned();
        let after: Vec<_> = kept.chain(changes.iter().filter_map(|(_, to)| to.clone())).collect();
        let libraries: Vec<_> = versions::parse(&text).into_iter().map(|d| d.name).collect();
        if let Some(problem) = services::problem(&after, &libraries) {
            return Err(Error::Invalid(problem));
        }
        let text = versions::with_services(&text, &changes)
            .ok_or_else(|| Error::Invalid(format!("The advanced services in {path} could not be changed.")))?;
        match write_manifest(project, ctx, &path, &text) {
            Err(Error::Denied(_)) => return Err(Error::Invalid(MAY_NOT_WRITE.into())),
            done => done?,
        }
        self.load(project)?;
        self.show_status(project);
        Ok(())
    }

    /// Opens a dialog that is about something the settings page sent.
    fn open_with(&mut self, root: &str, view: &'static str, content: Value) -> Result<(), Error> {
        self.dialogs.insert((root.to_owned(), view), content);
        host::reveal_view(view)
    }

    fn row(&self, root: &str, config: &LibraryConfig, from: Option<String>, active: &[String]) -> Row {
        let entries: Vec<_> = config.paths.iter().map(|p| Entry::new(p)).collect();
        let shown = from.as_ref().unwrap_or(&config.name);
        Row {
            active: from.as_ref().is_some_and(|n| active.contains(n)),
            version: self.version_text(root, shown).unwrap_or_else(|| OWN_FILES.into()),
            name: config.name.clone(),
            files: count(&entries),
            entries,
            auto: config.auto_enable,
            urls: config.doc_urls.clone(),
            imported: false,
            switched: None,
            pin: None,
            from,
        }
    }

    /// Switches a library of the settings on or off. One that `appsscript.json` doesn't list is to be
    /// added to it, on the version the user chooses. Nothing is saved yet.
    fn switch_row(&self, project: &Project, mut row: Row, on: bool) -> Result<Row, Error> {
        let root = root_of(project)?;
        let name = row.config().name;
        let is_listed = self.dependency(&root, &name).is_some();
        if on && !is_listed && versions::read_manifest(project).is_some() {
            read_valid_manifest(project)?;
            match self.choose_library(project, &name, row.from.as_deref().unwrap_or(&name))? {
                None => return Ok(row),
                Some(Choice::OnlyHere) => {}
                Some(Choice::Listed(library)) => row.set_pin(library),
            }
        } else if !on && !is_listed && row.pin.take().is_some() {
            row.version = self.version_text(&root, &name).unwrap_or_else(|| OWN_FILES.into());
        }
        row.active = on;
        row.switched = Some(on);
        Ok(row)
    }

    /// Lets the user choose the version of a library of the settings.
    fn change_row_version(&self, project: &Project, mut row: Row) -> Result<Row, Error> {
        let root = root_of(project)?;
        read_valid_manifest(project)?;
        let name = row.config().name;
        let pinned = row.pin.clone().map(|p| Dependency { name: name.clone(), script_id: p.script_id, version: p.version });
        let Some(library) = pinned.or_else(|| self.dependency(&root, &name).cloned()) else {
            return self.switch_row(project, row, true);
        };
        let set_up = NotificationAction::new("Set up clasp...", "set-up-clasp");
        let found = list_versions(project, &library, set_up).unwrap_or_default();
        if let Some(Picked::Version(version)) = pick_version(&name, &found, Some(library.version), false)?
            && version != library.version
        {
            row.set_pin(Dependency { version, ..library });
        }
        Ok(row)
    }

    /// What the settings show. Without a project, only the libraries.
    fn settings_content(&self, project: Option<&Project>) -> Value {
        let root = project.and_then(|p| root_of(p).ok()).unwrap_or_default();
        let config = env::project_config(&root);
        let rows = env::libraries().into_iter().map(|l| self.row(&root, &l, Some(l.name.clone()), &config.active));
        json!({
            "kind": SETTINGS,
            "project": project.map(|p| json!({
                "enabled": config.enabled,
                "active": self.active_labels(p, &root, &config).len(),
                "base": env::base_label(p),
            })),
            "types": typecheck::mode(),
            "rows": rows.collect::<Vec<_>>(),
        })
    }

    /// Why a library can't be saved like this, next to libraries with the other `names`.
    fn row_problem(&self, row: &Row, names: &[String]) -> Option<String> {
        let name = row.name.trim();
        let others: Vec<_> = names.iter().map(|n| LibraryConfig { name: n.clone(), ..LibraryConfig::default() }).collect();
        if let Some(problem) = env::name_problem(name, None, &others) {
            return Some(problem);
        }
        // clasp has the files of the ones an appsscript.json lists
        let is_listed = self.manifests.values().flatten().any(|d| d.name == name)
            || env::libraries().iter().any(|l| Some(&l.name) == row.from.as_ref() && l.paths.is_empty());
        (row.entries.is_empty() && !is_listed).then(|| "Attach at least one file or directory.".into())
    }

    /// Saves the libraries of the settings, and updates the projects.
    fn save_rows(
        &mut self,
        project: Option<&Project>,
        ctx: &Invocation,
        rows: &[Row],
        removed: &[String],
    ) -> Result<(), Error> {
        let saved = env::libraries();
        let all = merge(&saved, rows, removed);
        for (at, row) in rows.iter().enumerate() {
            let old = saved.iter().find(|l| Some(&l.name) == row.from.as_ref());
            if old.is_none_or(|l| *l != row.config()) {
                let others = all.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, l)| l.name.clone());
                if let Some(problem) = self.row_problem(row, &others.collect::<Vec<_>>()) {
                    return Err(Error::Invalid(problem));
                }
            }
        }
        let imported: Vec<String> = rows.iter().filter(|r| r.imported).map(|r| r.config().name).collect();
        let pinned = |r: &Row| {
            let pin = r.pin.clone()?;
            Some(Dependency { name: r.config().name, script_id: pin.script_id, version: pin.version })
        };
        let pinned: Vec<_> = rows.iter().filter_map(pinned).collect();
        if let Some(project) = project.filter(|_| !pinned.is_empty())
            && !self.write_libraries(project, ctx, &pinned)?
        {
            return Err(Error::Invalid(MAY_NOT_WRITE.into()));
        }
        if all == saved && imported.is_empty() && pinned.is_empty() {
            return self.switch_rows(project, rows);
        }
        let _task = host::begin_task("Saving Apps Script libraries", false);
        env::save_libraries(&all)?;
        for name in removed.iter().filter(|n| saved.iter().any(|l| l.name == **n)) {
            env::replace_in_projects(name, None)?;
            self.forget(name);
        }
        let is_renamed = |r: &Row| Some((r.from.clone()?, r.config().name)).filter(|(old, new)| old != new);
        let renamed: Vec<_> = rows.iter().filter_map(is_renamed).collect();
        rename_in_projects(&renamed)?;
        for (old, _) in &renamed {
            self.forget(old);
        }
        if let Some(root) = project.and_then(|p| root_of(p).ok()).filter(|_| !imported.is_empty()) {
            let mut config = env::project_config(&root);
            config.imported.retain(|n| !imported.contains(n));
            env::save_project(&root, &config)?;
        }
        for row in rows {
            let config = row.config();
            let old = saved.iter().find(|l| Some(&l.name) == row.from.as_ref());
            if old.is_none_or(|l| l.name != config.name || l.paths != config.paths) {
                self.reload_library(&config.name);
            }
        }
        self.load_all();
        self.switch_rows(project, rows)?;
        request_versions();
        if let Some(project) = project {
            self.show_status(project);
            self.watch(project);
        }
        Ok(())
    }

    /// Switches the libraries on or off that the user did in the settings.
    fn switch_rows(&mut self, project: Option<&Project>, rows: &[Row]) -> Result<(), Error> {
        let Some(project) = project else { return Ok(()) };
        for row in rows {
            if let Some(on) = row.switched {
                self.switch(project, &row.config().name, on)?;
            }
        }
        Ok(())
    }

    /// Saves everything in the settings.
    fn save(&mut self, project: Option<&Project>, ctx: &Invocation, message: &Message) -> Result<(), Error> {
        self.save_rows(project, ctx, &message.rows, &message.removed)?;
        if let Some(mode) = message.types.filter(|m| *m != typecheck::mode()) {
            typecheck::set_mode(mode)?;
            self.retry_types();
            for root in self.projects.keys().cloned().collect::<Vec<_>>() {
                self.check(&root);
            }
        }
        Ok(())
    }

    /// The libraries of the project's `appsscript.json` that aren't in the settings yet.
    fn importable(&self, project: &Project, names: &[String]) -> Result<Vec<Row>, Error> {
        let (_, text) = read_valid_manifest(project)?;
        let root = root_of(project)?;
        let new = versions::parse(&text).into_iter().filter(|d| !names.contains(&d.name));
        let new = new.filter(|d| env::name_problem(&d.name, None, &[]).is_none());
        let row = |name: String| {
            let row = self.row(&root, &LibraryConfig { name, ..LibraryConfig::default() }, None, &[]);
            Row { imported: true, ..row }
        };
        Ok(new.map(|d| row(d.name)).collect())
    }

    /// The sources of the open projects, by their paths in the project. The window's own comes first.
    fn sources(&self, project: Option<&Project>) -> Result<Vec<Value>, Error> {
        let _task = host::begin_task("Reading the open projects", false);
        let own = project.and_then(|p| root_of(p).ok());
        let mut out = Vec::new();
        for project in host::projects()? {
            let Ok(root) = root_of(&project) else { continue };
            let found = env::scripts(&project, &root, "", true);
            let files = found.iter().map(|p| slashes(p));
            let files: Vec<_> = files.filter_map(|p| Some(p.strip_prefix(&root)?.trim_start_matches('/').to_owned())).collect();
            if !files.is_empty() {
                out.push((Some(&root) != own.as_ref(), json!({ "path": root, "name": Entry::new(&root).name, "files": files })));
            }
        }
        out.sort_by_key(|(is_other, _)| *is_other);
        Ok(out.into_iter().map(|(_, sources)| sources).collect())
    }

    /// Lets the user choose a file or folder anywhere. The IDE's chooser gives one at a time.
    fn browse(&self, project: Option<&Project>, folder: bool) -> Result<Option<Entry>, Error> {
        let path = if folder {
            let root = project.and_then(|p| p.root().ok());
            host::pick_directory("Attach Library Directories", root.as_deref())?
        } else {
            let extensions = ["js", "gs", "mjs", "cjs", "ts"].map(String::from).into();
            let filters = vec![FileFilter { name: "Apps Script library files".into(), extensions }];
            host::pick_file("Attach Library Files", &FileDialog { filters, ..FileDialog::default() })?
        };
        let Some(path) = path.map(|p| slashes(&p)) else { return Ok(None) };
        if !folder && !is_source(&path) {
            host::message(NotificationLevel::Warning, "Attach Library Files", NOT_A_SCRIPT)?;
            return Ok(None);
        }
        Ok(Some(Entry::new(&path)))
    }

    /// Runs what a page asks for.
    fn answer(&mut self, view: &str, message: Message, ctx: &Invocation) -> Result<(), Error> {
        let project = ctx.project();
        let project = project.as_ref();
        let root = project.and_then(|p| root_of(p).ok()).unwrap_or_default();
        let needed = || project.ok_or(Error::Failed("No project is open.".into()));
        let close = || post(view, &json!({ "op": "close" }));
        match message.op.as_str() {
            "get" => {
                let content = match view {
                    SETTINGS => Some(self.settings_content(project)),
                    CLASP => Some(json!({ "kind": CLASP, "install": INSTALL_CLASP, "login": LOG_IN })),
                    _ => self.dialogs.iter().find(|((r, v), _)| *r == root && *v == view).map(|(_, c)| c.clone()),
                };
                match content {
                    Some(content) => post(view, &json!({ "op": "show", "dialog": content })),
                    // nothing to show after the plugin was reloaded
                    None => close(),
                }
            }
            // Settings
            "save" => {
                self.save(project, ctx, &message)?;
                close();
            }
            "apply" => {
                self.save(project, ctx, &message)?;
                post(view, &json!({ "op": "show", "dialog": self.settings_content(project) }));
            }
            "toggle" => {
                let project = needed()?;
                // what the button said, whatever is switched by saving
                let on = !env::project_config(&root).enabled;
                self.save(Some(project), ctx, &message)?;
                let done = self.set_enabled(project, on);
                self.watch(project);
                // the libraries are saved now, also when switching failed
                post(view, &json!({ "op": "show", "dialog": self.settings_content(Some(project)) }));
                done?;
            }
            "add" => {
                let row = Row { auto: true, ..Row::default() };
                self.open_with(&root, ADD, json!({ "kind": "library", "row": row, "names": message.names }))?;
            }
            "edit" => {
                let content = json!({
                    "kind": "library", "row": message.row, "index": message.index, "names": message.names,
                });
                self.open_with(&root, EDIT, content)?;
            }
            "import" => {
                let rows = self.importable(needed()?, &message.names)?;
                if rows.is_empty() {
                    let body = "No unmanaged libraries were found in appsscript.json.";
                    return host::message(NotificationLevel::Info, "Import Existing Libraries", body);
                }
                self.open_with(&root, IMPORT, json!({ "kind": "import", "rows": rows }))?;
            }
            "remove" => {
                let body = format!(
                    "Remove '{}' from Apps Script Environment?\n\nIt is removed from every project. Its files stay where they are.",
                    message.row.name
                );
                if host::confirm("Remove Apps Script Library", &body)? {
                    post(view, &json!({ "op": "removed", "index": message.index }));
                }
            }
            "switch" | "version" => {
                let project = needed()?;
                let old = message.row.clone();
                let done = if message.op == "switch" {
                    self.switch_row(project, message.row, message.on)
                } else {
                    self.change_row_version(project, message.row)
                };
                // also when nothing was chosen: the page has the box checked already
                let row = done.as_ref().unwrap_or(&old);
                post(view, &json!({ "op": "library", "index": message.index, "row": row }));
                done?;
            }
            "clasp" => self.set_up_clasp()?,
            "services" => self.choose_services(needed()?)?,
            // Advanced services
            "save-services" => {
                self.save_services(needed()?, ctx, message.services)?;
                close();
            }
            "checks" => host::open_settings(Some("checks"))?,
            // A library
            "attach-file" | "attach-folder" => {
                let folder = message.op == "attach-folder";
                let content = json!({
                    "kind": "attach", "folder": folder, "parent": view, "entries": message.row.entries,
                    "projects": self.sources(project)?,
                });
                self.open_with(&root, if folder { FOLDERS } else { FILES }, content)?;
            }
            // Choosing files or folders
            "browse" => {
                if let Some(entry) = self.browse(project, view == FOLDERS)? {
                    post(view, &json!({ "op": "chosen", "entry": entry }));
                }
            }
            "attached" => {
                let parent = if message.parent == ADD { ADD } else { EDIT };
                post(parent, &json!({ "op": "entries", "entries": with_entries(message.row.entries, &message.names) }));
                close();
            }
            "add-url" => {
                if let Some(url) = ask_url("Enter documentation URL:", "")? {
                    let mut urls = message.urls;
                    if !urls.contains(&url) {
                        urls.push(url);
                    }
                    post(view, &json!({ "op": "urls", "urls": urls }));
                }
            }
            "edit-url" => {
                let mut urls = message.urls;
                if let Some(old) = message.index.and_then(|at| urls.get_mut(at))
                    && let Some(url) = ask_url("Edit documentation URL:", old)?
                {
                    *old = url;
                    post(view, &json!({ "op": "urls", "urls": urls }));
                }
            }
            "check" | "done" => {
                let problem = self.row_problem(&message.row, &message.names);
                if message.op == "done" && problem.is_none() {
                    let active = env::project_config(&root).active;
                    let row = self.row(&root, &message.row.config(), message.row.from.clone(), &active);
                    let edited = message.row;
                    let mut row = Row { imported: edited.imported, ..row };
                    if edited.switched.is_some() {
                        (row.active, row.switched) = (edited.active, edited.switched);
                    }
                    if edited.pin.is_some() {
                        (row.version, row.pin) = (edited.version, edited.pin);
                    }
                    post(SETTINGS, &json!({ "op": "library", "index": message.index, "row": row }));
                    close();
                } else {
                    post(view, &json!({ "op": "problem", "text": problem }));
                }
            }
            "imported" => {
                let rows: Vec<_> = message.rows.into_iter().map(|r| Row { auto: message.auto, ..r }).collect();
                post(SETTINGS, &json!({ "op": "libraries", "rows": rows }));
                close();
            }
            // clasp
            "check-clasp" => {
                needed()?;
                host::schedule(&format!("{CHECK_CLASP}{}", key_of(&root)), START_DELAY_MS)?;
            }
            "copy" => {
                let is_copied = host::copy_to_clipboard(&message.text).is_ok();
                post(view, &json!({ "op": "copied", "text": message.text, "ok": is_copied }));
            }
            "permissions" => host::open_permissions()?,
            "node" => host::open_url(NODE_URL)?,
            "api" => host::open_url(API_URL)?,
            "open" => host::open_url(&message.text)?,
            "about-services" => host::open_url(SERVICES_URL)?,
            other => return Err(Error::NotFound(format!("message {other}"))),
        }
        Ok(())
    }

    /// Checks clasp and shows the result in the setup dialog.
    pub(super) fn check_clasp(&mut self, project: &Project) {
        let state = {
            let _task = host::begin_task("Checking clasp", false);
            versions::check_setup(project)
        };
        let text = match &state {
            Ok(()) => {
                self.reported.clear();
                request_versions();
                "clasp is installed and logged in"
            }
            Err(problem) => problem.text(),
        };
        post(CLASP, &json!({ "op": "status", "text": text, "ok": state.is_ok() }));
    }
}

impl Views for Main {
    fn render(&mut self, view: &str, _viewport: Option<Viewport>, _ctx: &Invocation) -> Result<View, Error> {
        // every view is a web page
        Err(Error::NotFound(view.into()))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if event.closed() {
            let root = ctx.project().and_then(|p| root_of(&p).ok()).unwrap_or_default();
            self.dialogs.retain(|(r, v), _| *r != root || *v != view);
            return Ok(());
        }
        let ViewEvent::Message(text) = event else { return Ok(()) };
        if let Some(project) = &ctx.project() {
            // the plugin may have been unloaded since the dialog was opened
            self.load_once(project);
        }
        let done = serde_json::from_str(&text).map_err(|e| Error::Invalid(e.to_string()));
        match done.and_then(|message| self.answer(view, message, ctx)) {
            Ok(()) | Err(Error::Cancelled) => {}
            Err(Error::Invalid(text)) => post(view, &json!({ "op": "problem", "text": text })),
            Err(e) => post(view, &json!({ "op": "problem", "text": e.to_string() })),
        }
        Ok(())
    }
}
