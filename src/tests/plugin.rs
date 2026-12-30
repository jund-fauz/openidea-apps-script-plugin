use openidea_plugin::mock::MockHost;
use openidea_plugin::hover::HoverProvider;
use openidea_plugin::providers::Providers;
use openidea_plugin::language_features::LanguageFeatures;
use openidea_plugin::ProcessOutput;
use openidea_plugin::views::{ViewEvent, Views};
use serde_json::{Value, json};
use openidea_plugin::{ContextValue, Event, NotificationLevel, Plugin, Position, Range, StatusMenuEntry};

use crate::plugin::Main;

const ROOT: &str = "/work/script";
const LIB: &str = "/work/master";
const CAPABILITIES: [&str; 9] = [
    "project.read", "editor.read", "storage", "events", "editor.write", "process:clasp", "clipboard", "project.write",
    "project.structure",
];
const TYPES: &str = "node_modules/@types/google-apps-script";
const COMMANDS: [&str; 17] = [
    "advanced-services", "refresh-head",
    "enable", "disable", "manage", "import-library", "configure", "optimize-imports",
    "toggle-library", "open-folder", "show-permissions", "show-settings",
    "change-version", "set-up-clasp", "toggle-base", "retry-versions", "show-targets",
];

fn host_with(capabilities: &[&str]) -> MockHost {
    let host = MockHost::install().with_capabilities(capabilities);
    host.set_declared_commands(&COMMANDS);
    host.set_project_root(Some(ROOT));
    host.add_project(LIB);
    host.add_file(&format!("{LIB}/src/Code.js"), "function response(body) { return body }\nclass Box {}");
    host.add_file(&format!("{LIB}/node_modules/x/index.js"), "function hidden() {}");
    host.add_file(&format!("{TYPES}/index.d.ts"), "/// <reference path=\"google-apps-script.base.d.ts\" />");
    host.add_file(&format!("{TYPES}/google-apps-script.base.d.ts"), "declare namespace GoogleAppsScript {}");
    host
}

fn host() -> MockHost {
    host_with(&CAPABILITIES)
}

fn run(main: &mut Main, host: &MockHost, id: &str, arg: Option<&str>) {
    assert_eq!(main.run_command(id, &host.invocation(), arg), Ok(None), "{id}");
}

fn event(main: &mut Main, host: &MockHost, event: Event) {
    main.handle_events(&[event], &host.invocation());
}

/// Attaches a folder to a library that is already configured, with the given answers.
fn attach(main: &mut Main, host: &MockHost, name: &str, folder: &str) {
    let mut page = Settings::open(main, host);
    page.edit(main, host, name);
    let mut library = shown(main, host, "edit-library");
    host.answer_next_prompt(Some(&[folder]));
    attach_to(main, host, "edit-library", &mut library, "attach-folder", &[]);
    page.done(main, host, "edit-library", library);
    page.ok(main, host);
}

/// Sends a page's message, and returns what the page gets back.
fn sent(main: &mut Main, host: &MockHost, view: &str, op: &str, mut values: Value) -> Value {
    let before = host.view_messages().len();
    values["op"] = json!(op);
    main.handle(view, ViewEvent::Message(values.to_string()), &host.invocation()).unwrap();
    let messages = host.view_messages().split_off(before);
    let answer = messages.iter().rev().find(|(to, _)| to == view);
    answer.map(|(_, text)| serde_json::from_str(text).unwrap()).unwrap_or_default()
}

/// The dialog a page was told to draw.
fn shown(main: &mut Main, host: &MockHost, view: &str) -> Value {
    assert_eq!(host.revealed_views().last().map(String::as_str), Some(view));
    sent(main, host, view, "get", json!({}))["dialog"].clone()
}

/// Attaches paths to the library of a page, and one the IDE's own chooser was told to give.
fn attach_to(main: &mut Main, host: &MockHost, view: &str, library: &mut Value, op: &str, paths: &[&str]) {
    sent(main, host, view, op, library.clone());
    let chooser = if op == "attach-folder" { "attach-folders" } else { "attach-files" };
    let content = shown(main, host, chooser);
    let mut names: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
    if names.is_empty() {
        names.push(sent(main, host, chooser, "browse", json!({}))["entry"]["path"].as_str().unwrap().to_owned());
    }
    let answer = json!({ "parent": content["parent"], "row": { "entries": content["entries"] }, "names": names });
    assert_eq!(sent(main, host, chooser, "attached", answer)["op"], "close");
    let (_, text) = host.view_messages().into_iter().rev().find(|(to, _)| to == view).unwrap();
    let message: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(message["op"], "entries");
    library["row"]["entries"] = message["entries"].clone();
}

/// The settings page, which keeps the changes until OK.
struct Settings {
    rows: Vec<Value>,
    removed: Vec<String>,
}

impl Settings {
    fn open(main: &mut Main, host: &MockHost) -> Settings {
        run(main, host, "configure", None);
        let content = shown(main, host, "settings");
        Settings { rows: content["rows"].as_array().unwrap().clone(), removed: Vec::new() }
    }

    fn names(&self) -> Vec<&str> {
        self.rows.iter().map(|r| r["name"].as_str().unwrap()).collect()
    }

    fn at(&self, name: &str) -> usize {
        self.names().iter().position(|n| *n == name).unwrap()
    }

    /// Opens the dialog of a library.
    fn edit(&self, main: &mut Main, host: &MockHost, name: &str) {
        let at = self.at(name);
        let mut names = self.names();
        names.remove(at);
        sent(main, host, "settings", "edit", json!({ "index": at, "row": self.rows[at], "names": names }));
    }

    /// Presses OK in the dialog of a library.
    fn done(&mut self, main: &mut Main, host: &MockHost, view: &str, library: Value) {
        assert_eq!(sent(main, host, view, "done", library)["op"], "close");
        let (_, text) = host.view_messages().into_iter().rev().find(|(to, _)| to == "settings").unwrap();
        let message: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(message["op"], "library");
        match message["index"].as_u64() {
            Some(at) => self.rows[at as usize] = message["row"].clone(),
            None => self.rows.push(message["row"].clone()),
        }
    }

    fn rename(&mut self, main: &mut Main, host: &MockHost, old: &str, new: &str) {
        self.edit(main, host, old);
        let mut library = shown(main, host, "edit-library");
        library["row"]["name"] = json!(new);
        self.done(main, host, "edit-library", library);
    }

    fn remove(&mut self, main: &mut Main, host: &MockHost, name: &str) {
        let at = self.at(name);
        host.answer_next_prompt(Some(&["true"]));
        let answer = sent(main, host, "settings", "remove", json!({ "index": at, "row": self.rows[at] }));
        assert_eq!(answer, json!({ "op": "removed", "index": at }));
        let gone = self.rows.remove(at);
        self.removed.extend(gone["from"].as_str().map(str::to_owned));
    }

    fn save(&self, main: &mut Main, host: &MockHost) -> Value {
        sent(main, host, "settings", "save", json!({ "rows": self.rows, "removed": self.removed }))
    }

    fn ok(&self, main: &mut Main, host: &MockHost) {
        assert_eq!(self.save(main, host), json!({ "op": "close" }));
    }
}

fn configured(json: &str) {
    openidea_plugin::host::storage::set("libraries", json).unwrap();
}

/// Enables the environment with MASTER, which has its files attached.
fn enabled(host: &MockHost) -> Main {
    let mut main = Main::default();
    configured(&format!(r#"[{{"name":"MASTER","paths":["{LIB}"],"auto_enable":true}}]"#));
    run(&mut main, host, "enable", None);
    main
}

fn open(main: &mut Main, host: &MockHost, name: &str, text: &str) -> String {
    let path = format!("{ROOT}/{name}");
    host.open_editor(&path, "javascript", text, &[(0, 0, 0, 0)]);
    event(main, host, Event::FileOpened(path.clone()));
    path
}

/// The id of the status item that is shown: there is one for each state.
fn shown_status(host: &MockHost) -> String {
    let ids: Vec<_> = host.status_items().into_keys().collect();
    assert_eq!(ids.len(), 1, "{ids:?}");
    ids[0].clone()
}

fn status(host: &MockHost) -> openidea_plugin::StatusItem {
    host.status_items()[&shown_status(host)].clone()
}

fn menu(host: &MockHost) -> Vec<StatusMenuEntry> {
    host.status_menu(&shown_status(host))
}

fn titles(host: &MockHost) -> Vec<(NotificationLevel, String, String)> {
    let plain = host.notifications().into_iter();
    let actions = host.notifications_with_actions().into_iter().map(|n| n.notification);
    let in_project = host.project_notifications().into_iter().map(|(_, n)| n.notification);
    plain.chain(actions).chain(in_project).map(|n| (n.level, n.title, n.body)).collect()
}

/// The last notification for the project, with its buttons.
fn last_in_project(host: &MockHost) -> openidea_plugin::mock::ActionNotification {
    let (root, notification) = host.project_notifications().last().unwrap().clone();
    assert_eq!(root, ROOT);
    notification
}

fn said(host: &MockHost, title: &str, body: &str) -> bool {
    titles(host).iter().any(|(_, t, b)| t == title && b.contains(body))
}

#[test]
fn the_environment_is_toggled_per_project() {
    let host = host();
    let mut main = enabled(&host);
    assert!(said(&host, "Apps Script Environment Enabled", "Active libraries: @types/google-apps-script (from node_modules), MASTER"));
        assert_eq!(status(&host).text, "GAS: ON (2)");
    assert!(status(&host).tooltip.unwrap().contains("Active: @types/google-apps-script (from node_modules), MASTER"));
    assert_eq!(host.context_keys()["enabled"], ContextValue::Flag(true));
    let menu = menu(&host);
    assert!(menu.iter().any(|e| matches!(e, StatusMenuEntry::Action { label, argument: Some(a), .. }
        if label == "✓ MASTER [auto]" && a == "MASTER")));

    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert_eq!(status(&host).text, "GAS: ON");
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    run(&mut main, &host, "disable", None);
    assert!(said(&host, "Apps Script Environment Disabled", "Disabled libraries: @types/google-apps-script (from node_modules), MASTER"));
    assert_eq!(status(&host).text, "GAS: OFF");
    assert_eq!(host.context_keys()["enabled"], ContextValue::Flag(false));
}

#[test]
fn problems_follow_the_open_files() {
    let host = host();
    let mut main = enabled(&host);
    let path = open(&mut main, &host, "Kode.js", "response(1)");
    let messages = |h: &MockHost| -> Vec<String> {
        h.diagnostics().get(&path).into_iter().flatten().map(|d| d.message.clone()).collect()
    };
    assert_eq!(messages(&host), ["Function 'response' is not imported from library MASTER"]);

    // another file imports it for all
    host.add_file(&format!("{ROOT}/Imports.js"), "const { response } = MASTER");
    let data = format!(r#"{{"project":"{ROOT}","created":["{ROOT}/Imports.js"],"modified":[],"removed":[]}}"#);
    event(&mut main, &host, Event::from_other("files-changed".into(), data));
    assert_eq!(messages(&host), Vec::<String>::new());

    // unsaved text counts
    host.open_editor(&path, "javascript", "merge('x')\n/** @param {On|Off} m */\nfunction merge(m) { return m }", &[]);
    let data = format!(r#"{{"project":"{ROOT}","path":"Kode.js","baseVersion":1,"version":2,"changes":[]}}"#);
    event(&mut main, &host, Event::from_other("document-changed".into(), data));
    assert_eq!(messages(&host).len(), 1, "{:?}", messages(&host));
    host.set_setting("jsdoc-string-enum", "false");
    event(&mut main, &host, Event::Other { kind: "settings-changed".into(), data: "[\"jsdoc-string-enum\"]".into() });
    assert!(messages(&host).is_empty());

    host.set_setting("jsdoc-string-enum", "true");
    event(&mut main, &host, Event::EditorFocused(Some(path.clone())));
    assert_eq!(messages(&host).len(), 1);
    run(&mut main, &host, "disable", None);
    assert!(messages(&host).is_empty());
}

#[test]
fn a_disabled_project_gets_nothing() {
    let host = host();
    let mut main = enabled(&host);
    run(&mut main, &host, "disable", None);
    open(&mut main, &host, "Kode.js", "response(1)");
    assert!(host.diagnostics().is_empty());
    let doc = host.provider_document().unwrap();
    assert!(main.completion_list(&doc, Position { line: 0, character: 4 }, None).items.is_empty());
    assert!(main.code_actions(&doc, Range::default()).is_empty());
    assert!(main.code_lenses(&doc).is_empty());
}

#[test]
fn providers_answer_for_the_document() {
    let host = host();
    let mut main = enabled(&host);
    open(&mut main, &host, "Kode.js", "const { Box } = MASTER\nresponse(1)");
    let doc = host.provider_document().unwrap();
    let at = Position { line: 1, character: 4 };
    let items = main.completion_list(&doc, at, None).items;
    assert_eq!(items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["response"]);
    for (line, character) in [(1, 4), (0, 9)] {
        let found = main.definition(&doc, Position { line, character });
        assert_eq!(found[0].path, format!("{LIB}/src/Code.js"), "{line}");
    }
    let actions = main.code_actions(&doc, Range { start: at, end: at });
    let titles: Vec<_> = actions.iter().map(|a| (a.title.as_str(), a.kind.as_deref().unwrap())).collect();
    assert_eq!(titles, [
        ("Import 'response' from MASTER", "quickfix"),
        ("Add all missing imports", "source.fixAll"),
        ("Optimize Apps Script imports", "source.organizeImports"),
    ]);
    assert_eq!(actions[0].edits[0].0, doc.path);

    run(&mut main, &host, "optimize-imports", None);
    assert!(said(&host, "Optimize Apps Script Imports", "Removed 1 unused Apps Script import"));

    open(&mut main, &host, "Hint.js", "function run() {\n  createRequest('Report', 'JAN')\n}");
    let lenses = main.code_lenses(&host.provider_document().unwrap());
    let shown: Vec<_> = lenses.iter().map(|l| (l.range.start.line, l.title.as_str())).collect();
    assert_eq!(shown, [(0, "Spreadsheet: Report\u{2003}Sheet: JAN")]);
}

#[test]
fn a_new_instance_picks_up_where_the_last_one_stopped() {
    let host = host();
    drop(enabled(&host));
    let mut main = Main::default();
    main.activate(&host.context("jund-fauz.apps-script")).unwrap();
    assert!(host.timers().contains_key("start"));
    event(&mut main, &host, Event::Timer("start".into()));
    let path = open(&mut main, &host, "Kode.js", "response(1)");
    assert_eq!(host.diagnostics()[&path].len(), 1);
}

#[test]
fn library_changes_are_noticed_and_a_closed_library_uses_its_copy() {
    let host = host();
    let mut main = enabled(&host);
    let path = open(&mut main, &host, "Kode.js", "added(1)");
    assert!(!host.diagnostics().contains_key(&path));
    host.add_file(&format!("{LIB}/src/Code.js"), "function added() {}");
    let data = format!(r#"{{"project":"{LIB}","created":[],"modified":["{LIB}/src/Code.js"],"removed":[]}}"#);
    event(&mut main, &host, Event::from_other("files-changed".into(), data));
    assert_eq!(host.diagnostics()[&path].len(), 1);

    host.project_closed(LIB);
    let mut main = Main::default();
    event(&mut main, &host, Event::EditorFocused(Some(path.clone())));
    assert_eq!(host.diagnostics()[&path].len(), 1);
}

#[test]
fn a_library_outside_open_projects_can_be_opened() {
    let host = host();
    let mut main = Main::default();
    configured(r#"[{"name":"OTHER"}]"#);
    attach(&mut main, &host, "OTHER", "D:/elsewhere/lib");
    assert!(said(&host, "Apps Script library OTHER", "is not in an open project."));
    let action = host.notifications_with_actions().last().unwrap().actions[0].clone();
    run(&mut main, &host, &action.command, action.argument.as_deref());
    assert_eq!(host.opened_projects(), [("D:/elsewhere/lib".to_owned(), true)]);
}

#[test]
fn libraries_are_renamed_and_removed_everywhere() {
    let host = host();
    let mut main = enabled(&host);
    let mut page = Settings::open(&mut main, &host);
    page.edit(&mut main, &host, "MASTER");
    let mut library = shown(&mut main, &host, "edit-library");
    library["row"]["name"] = json!("@types/google-apps-script");
    let answer = sent(&mut main, &host, "edit-library", "done", library.clone());
    assert_eq!(answer, json!({ "op": "problem", "text": "'@types/google-apps-script' is reserved as the base Apps Script types library." }));
    library["row"]["name"] = json!(" MAIN ");
    page.done(&mut main, &host, "edit-library", library);
    // nothing is saved before OK
    assert!(host.storage()["libraries"].contains("MASTER"));
    page.ok(&mut main, &host);
    assert!(host.status_items()["environment"].tooltip.as_ref().unwrap().contains("Active: @types/google-apps-script (from node_modules), MAIN"));
    let mut page = Settings::open(&mut main, &host);
    page.remove(&mut main, &host, "MAIN");
    assert_eq!(host.status_items()["environment"].text, "GAS: ON (2)");
    page.ok(&mut main, &host);
    assert_eq!(host.status_items()["environment"].text, "GAS: ON");
    assert_eq!(host.storage()["libraries"], "[]");
}

#[test]
fn names_are_checked() {
    use crate::environment::{LibraryConfig, name_problem};
    let all = [LibraryConfig { name: "MASTER".into(), ..LibraryConfig::default() }];
    assert_eq!(name_problem("", None, &all).unwrap(), "Library name cannot be empty.");
    assert!(name_problem("@types/google-apps-script", None, &all).unwrap().contains("is reserved"));
    assert_eq!(name_problem("MASTER", None, &all).unwrap(), "A library named 'MASTER' is already configured.");
    assert!(name_problem("a b", None, &all).is_some());
    assert_eq!(name_problem("MASTER", Some("MASTER"), &all), None);
}

fn read(host: &MockHost, path: &str) -> Option<String> {
    let _ = host;
    openidea_plugin::host::project_of(ROOT)?.read_file(path).ok()
}

fn generated(name: &str) -> String {
    openidea_plugin::host::fs::read_file(name).unwrap()
}

/// The one script library whose path ends with this.
fn library(host: &MockHost, end: &str) -> Option<String> {
    let files = host.script_libraries()?.files;
    files.iter().find(|f| f.ends_with(end)).map(|f| generated(f))
}

#[test]
fn enabling_gives_the_types_to_the_language_server() {
    let host = host();
    let mut main = enabled(&host);
    let set = host.script_libraries().unwrap();
    assert_eq!((set.lib, set.shared_globals), (crate::typings::LIBS.map(String::from).to_vec(), true));
    assert!(library(&host, "/es2025.d.ts").unwrap().contains("symmetricDifference"));
    assert!(library(&host, ".MASTER.js").unwrap().contains("return { Box, response }"));
    // the project's own copy of the types comes first
    assert!(set.files.contains(&format!("{ROOT}/{TYPES}/index.d.ts")));
    assert_eq!(read(&host, "jsconfig.json"), None);
    // nothing is left to do
    assert!(host.notifications_with_actions().is_empty(), "{:?}", titles(&host));

    run(&mut main, &host, "disable", None);
    assert_eq!(host.script_libraries(), None);
}

#[test]
fn a_project_enabled_before_gets_them_when_it_is_read() {
    let host = host();
    openidea_plugin::host::storage::set(&format!("project:{ROOT}"), r#"{"enabled":true,"active":[]}"#).unwrap();
    let mut main = Main::default();
    event(&mut main, &host, Event::EditorFocused(None));
    assert!(host.script_libraries().is_some());
}

#[test]
fn a_file_of_an_earlier_version_is_mentioned_once() {
    let host = host();
    let old = r#"{"extends":"C:/x/p0123456789abcdef.base.json","include":["**/*.js"],"exclude":["node_modules"]}"#;
    host.add_file("jsconfig.json", old);
    openidea_plugin::host::storage::set(&format!("project:{ROOT}"), r#"{"enabled":true,"active":[],"typed":true}"#).unwrap();
    let told = |h: &MockHost| titles(h).iter().filter(|(.., body)| body.contains("Delete it")).count();
    for _ in 0..2 {
        event(&mut Main::default(), &host, Event::EditorFocused(None));
        assert_eq!(told(&host), 1);
    }
    assert_eq!(read(&host, "jsconfig.json").unwrap(), old);
}

#[test]
fn types_come_with_the_plugin() {
    let host = MockHost::install().with_capabilities(&CAPABILITIES);
    host.set_declared_commands(&COMMANDS);
    host.set_project_root(Some(ROOT));
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    assert!(titles(&host).iter().all(|(level, ..)| *level == NotificationLevel::Info));
    assert!(said(&host, "Apps Script Environment Enabled", "Libraries are imported once appsscript.json lists them."));
    assert!(library(&host, crate::typings::BUNDLED_NAME).unwrap().contains("declare var SpreadsheetApp"));
}

#[test]
fn the_menu_says_which_types_are_used() {
    use crate::typings::{BUNDLED_LABEL, BUNDLED_NAME};
    let host = MockHost::install().with_capabilities(&CAPABILITIES);
    host.set_declared_commands(&COMMANDS);
    host.set_project_root(Some(ROOT));
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    assert!(menu_has(&host, &format!("✓ {BUNDLED_LABEL}")));
    // both versions are those of the file
    let versions: Vec<_> = BUNDLED_LABEL.split(" + ").filter_map(|p| p.rsplit(' ').next()).collect();
    assert_eq!(BUNDLED_NAME, format!("google-apps-script.{}.d.ts", versions.join("-")));

    host.add_file(&format!("{TYPES}/index.d.ts"), "");
    run(&mut main, &host, "toggle-base", None);
    run(&mut main, &host, "toggle-base", None);
    assert!(menu_has(&host, "✓ @types/google-apps-script (from node_modules)"));
}

#[test]
fn an_existing_configuration_is_left_alone() {
    let host = host();
    host.add_file("tsconfig.json", "{}");
    enabled(&host);
    assert_eq!(read(&host, "tsconfig.json").unwrap(), "{}");
    assert_eq!(read(&host, "jsconfig.json"), None);
    assert!(said(&host, "Apps Script Environment Enabled", "\"extends\": "));
    // what it can extend has the libraries
    let base = titles(&host).iter().find_map(|(.., b)| Some(b.split_once("\"extends\": \"")?.1.trim_end_matches('"').to_owned()));
    assert!(generated(&base.unwrap()).contains("MASTER.js"));
}

#[test]
fn a_refusal_is_shown() {
    let host = host_with(&CAPABILITIES[..8]);
    enabled(&host);
    assert!(said(&host, "Apps Script Environment Enabled", "The types could not be added"));
}

#[test]
fn the_types_and_each_library_are_switched_on_their_own() {
    let host = host();
    let mut main = enabled(&host);
    let text = |h: &MockHost| status(h).text.clone();
    run(&mut main, &host, "toggle-base", None);
    assert_eq!(text(&host), "GAS: ON");
    assert!(status(&host).tooltip.as_ref().unwrap().ends_with("Active: MASTER"));
    let files = host.script_libraries().unwrap().files;
    assert!(!files.iter().any(|f| f.contains("google-apps-script")), "{files:?}");
    // the environment is off once nothing of it is on
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert_eq!(text(&host), "GAS: OFF");
    // and on again with just that library
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert_eq!(text(&host), "GAS: ON");
    run(&mut main, &host, "disable", None);
    run(&mut main, &host, "enable", None);
    assert_eq!(text(&host), "GAS: ON (2)");
}

#[test]
fn a_library_in_an_allowed_folder_needs_no_open_project() {
    let mut capabilities = CAPABILITIES.to_vec();
    capabilities.push("fs.read:/shared");
    let host = host_with(&capabilities);
    host.add_external_file("/shared/lib/src/Code.js", "function remote() {}");
    host.add_external_file("/shared/lib/node_modules/x.js", "function hidden() {}");
    let mut main = Main::default();
    configured(r#"[{"name":"REMOTE","auto_enable":true}]"#);
    attach(&mut main, &host, "REMOTE", "/shared/lib");
    assert!(said(&host, "Apps Script library REMOTE", "1 functions, classes and constants are available."));
    run(&mut main, &host, "enable", None);
    let path = open(&mut main, &host, "Kode.js", "later()");
    assert!(!host.diagnostics().contains_key(&path) || host.diagnostics()[&path].is_empty());
    host.add_external_file("/shared/lib/src/Code.js", "function later() {}");
    let data = r#"{"created":[],"modified":["/shared/lib/src/Code.js"],"removed":[]}"#;
    event(&mut main, &host, Event::from_other("watched-files-changed".into(), data.into()));
    assert_eq!(host.diagnostics()[&path].len(), 1);
}

#[test]
fn an_older_documentation_url_is_kept() {
    let _host = host();
    openidea_plugin::host::storage::set("libraries", r#"[{"name":"A","paths":["/a"],"auto_enable":true,"doc_url":"https://a.test"}]"#).unwrap();
    assert_eq!(crate::environment::libraries()[0].doc_urls, ["https://a.test"]);
}

// Library versions

const MANIFEST: &str = r#"{
  "dependencies": {
    "libraries": [{
      "userSymbol": "MASTER",
      "libraryId": "1abc_D-e",
      "version": "57",
      "developmentMode": false
    }]
  }
}"#;
const PLUGIN_DIR: &str = "/openidea/plugin-data/mock/files";

/// A clasp with the versions 56 to 58. What it downloads is put there beforehand, as the mock's
/// process can't write files.
fn with_clasp(host: &MockHost) {
    host.add_file("appsscript.json", MANIFEST);
    for version in 56..=58 {
        let path = format!("{PLUGIN_DIR}/versions/1abc_D-e/{version}/Code.js");
        host.add_external_file(&path, &format!("function only{version}() {{}}"));
    }
    host.on_process("clasp", |args, _| {
        let list = r#"[{"versionNumber":56,"description":"old"},{"versionNumber":58},{"versionNumber":57}]"#;
        let stdout = if args[0] == "list-versions" { list } else { "{}" };
        Ok(ProcessOutput { status: Some(0), stdout: stdout.into(), stderr: String::new() })
    });
}

fn download(main: &mut Main, host: &MockHost) {
    assert!(host.timers().contains_key("versions"));
    event(main, host, Event::Timer("versions".into()));
}

fn menu_has(host: &MockHost, text: &str) -> bool {
    menu(host).iter().any(|e| matches!(e, StatusMenuEntry::Action { label, .. } if label.contains(text)))
}

#[test]
fn a_library_uses_the_version_of_the_manifest() {
    let host = host();
    with_clasp(&host);
    host.add_file(&format!("{LIB}/index.d.ts"), "interface Extra { a: string }");
    let mut main = enabled(&host);
    assert!(menu_has(&host, "MASTER (v57, not loaded) [auto]"));
    download(&mut main, &host);
    assert!(menu_has(&host, "✓ MASTER (v57) [auto]"));
    assert!(status(&host).tooltip.as_ref().unwrap().contains("MASTER v57"));
    let path = open(&mut main, &host, "Kode.js", "only57()\nresponse()");
    let found: Vec<_> = host.diagnostics()[&path].iter().map(|d| d.message.clone()).collect();
    assert_eq!(found, ["Function 'only57' is not imported from library MASTER"]);
    assert!(library(&host, ".MASTER.js").unwrap().contains("only57"));
    // clasp doesn't store declarations: they stay the library's own
    assert!(library(&host, ".MASTER.0.d.ts").unwrap().contains("interface Extra"));

    // a version never changes, so it is downloaded once
    let runs = host.process_runs().len();
    event(&mut main, &host, Event::Timer("versions".into()));
    assert_eq!(host.process_runs().len(), runs);
}

#[test]
fn the_version_is_changed_in_the_manifest() {
    let host = host();
    with_clasp(&host);
    let mut main = enabled(&host);
    download(&mut main, &host);
    host.answer_next_prompt(Some(&["56"]));
    run(&mut main, &host, "change-version", Some("MASTER"));
    assert_eq!(read(&host, "appsscript.json").unwrap(), MANIFEST.replace("57", "56"));
    download(&mut main, &host);
    assert!(menu_has(&host, "MASTER (v56)"));
    host.answer_next_prompt(Some(&["0"]));
    run(&mut main, &host, "change-version", None);
    assert!(menu_has(&host, "MASTER (HEAD)"));
    let path = open(&mut main, &host, "Kode.js", "response()");
    assert_eq!(host.diagnostics()[&path].len(), 1);
}

#[test]
fn a_changed_manifest_is_noticed() {
    let host = host();
    with_clasp(&host);
    let mut main = enabled(&host);
    download(&mut main, &host);
    host.add_file("appsscript.json", &MANIFEST.replace("57", "58"));
    let data = format!(r#"{{"project":"{ROOT}","created":[],"modified":["{ROOT}/appsscript.json"],"removed":[]}}"#);
    event(&mut main, &host, Event::from_other("files-changed".into(), data));
    download(&mut main, &host);
    assert!(menu_has(&host, "MASTER (v58)"));
}

#[test]
fn a_failed_download_is_reported_once_and_uses_the_attached_files() {
    let host = host();
    with_clasp(&host);
    host.on_process("clasp", |_, _| {
        Ok(ProcessOutput { status: Some(1), stdout: String::new(), stderr: "No credentials found.".into() })
    });
    let mut main = enabled(&host);
    download(&mut main, &host);
    let count = |h: &MockHost| h.project_notifications().len();
    let shown = last_in_project(&host);
    assert_eq!(shown.notification.title, "Apps Script library versions");
    assert!(shown.notification.body.starts_with("MASTER v57: clasp is not logged in. Until it can be downloaded"));
    assert!(shown.notification.body.contains("the library's own files are used"), "{shown:?}");
    assert_eq!(shown.actions.iter().map(|a| a.command.as_str()).collect::<Vec<_>>(), ["set-up-clasp", "retry-versions"]);
    let path = open(&mut main, &host, "Kode.js", "response()");
    assert_eq!(host.diagnostics()[&path].len(), 1);
    let before = count(&host);
    event(&mut main, &host, Event::Timer("versions".into()));
    assert_eq!(count(&host), before);
    run(&mut main, &host, "retry-versions", None);
    download(&mut main, &host);
    assert_eq!(count(&host), before + 1);
}

fn with_broken_clasp(host: &MockHost) {
    host.on_process("clasp", |_, _| {
        Ok(ProcessOutput { status: Some(1), stdout: String::new(), stderr: "User has not enabled the Apps Script API.".into() })
    });
}

fn library_has(host: &MockHost, name: &str) -> bool {
    library(host, ".MASTER.js").unwrap().contains(name)
}

#[test]
fn the_last_version_is_used_until_the_new_one_is_downloaded() {
    let host = host();
    with_clasp(&host);
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    download(&mut main, &host);
    assert!(library_has(&host, "only57"));

    change_manifest(&mut main, &host, &MANIFEST.replace("57", "58"));
    assert!(menu_has(&host, "MASTER (v58, not loaded)"));
    assert!(library_has(&host, "only57"));
    download(&mut main, &host);
    assert!(menu_has(&host, "MASTER (v58)") && library_has(&host, "only58"));

    with_broken_clasp(&host);
    change_manifest(&mut main, &host, &MANIFEST.replace("57", "56"));
    download(&mut main, &host);
    let body = last_in_project(&host).notification.body;
    assert_eq!(body, "MASTER v56: The Apps Script API is turned off for your account. Until it can be downloaded, \
        v58 is used instead, which may differ from the version Apps Script runs.");
    assert!(library_has(&host, "only58"));
    assert!(active(&host).ends_with("MASTER v58"));

    // also in the next session
    let mut main = Main::default();
    event(&mut main, &host, Event::EditorFocused(None));
    assert!(library_has(&host, "only58"));
}

#[test]
fn the_latest_code_is_used_when_no_version_was() {
    let host = host();
    with_clasp(&host);
    host.add_external_file(&format!("{PLUGIN_DIR}/versions/1abc_D-e/head/Code.js"), "function newest() {}");
    host.add_file("appsscript.json", &head_manifest());
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    download(&mut main, &host);
    openidea_plugin::host::storage::set(&format!("project:{ROOT}"), r#"{"enabled":true,"active":["MASTER"]}"#).unwrap();
    with_broken_clasp(&host);
    change_manifest(&mut main, &host, MANIFEST);
    assert!(library_has(&host, "newest"));
    download(&mut main, &host);
    assert!(last_in_project(&host).notification.body.contains("the latest code from an earlier download is used"));
}

#[test]
fn the_version_is_changed_in_a_manifest_with_unsaved_edits() {
    let host = host();
    with_clasp(&host);
    let mut main = enabled(&host);
    download(&mut main, &host);
    let unsaved = MANIFEST.replacen("{", "{\n  \"timeZone\": \"Asia/Jakarta\",", 1);
    host.open_editor(&format!("{ROOT}/appsscript.json"), "json", &unsaved, &[]);
    host.answer_next_prompt(Some(&["56"]));
    run(&mut main, &host, "change-version", Some("MASTER"));
    assert_eq!(host.editor_text(), unsaved.replace("57", "56"));
    assert_eq!(host.editor_version(), 2);
    assert!(said(&host, "Apps Script library versions", "not saved yet"));
    download(&mut main, &host);
    assert!(menu_has(&host, "MASTER (v56)"));
}

#[test]
fn changing_the_version_needs_permission() {
    let capabilities: Vec<&str> = CAPABILITIES.into_iter().filter(|c| *c != "project.write").collect();
    let host = host_with(&capabilities);
    with_clasp(&host);
    let mut main = enabled(&host);
    host.answer_next_prompt(Some(&["56"]));
    run(&mut main, &host, "change-version", Some("MASTER"));
    assert!(said(&host, "Apps Script library versions", "Allow the plugin to write project files"));
    assert_eq!(read(&host, "appsscript.json").unwrap(), MANIFEST);
}

/// A second library in the manifest.
fn two_libraries() -> String {
    MANIFEST.replace("    }]", "    }, {\n      \"userSymbol\": \"OTHER\",\n      \"libraryId\": \"2xyz\",\n      \"version\": \"3\"\n    }]")
}

#[test]
fn a_library_not_enabled_automatically_stays_off() {
    let host = host();
    with_clasp(&host);
    host.add_file("appsscript.json", &two_libraries());
    configured(r#"[]"#);
    crate::environment::save_libraries(&[crate::environment::LibraryConfig {
        name: "MASTER".into(),
        auto_enable: false,
        ..Default::default()
    }])
    .unwrap();
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    let other = "@types/google-apps-script (from node_modules), OTHER";
    assert_eq!(active(&host), other);
    // nor does a change of the manifest switch it on
    change_manifest(&mut main, &host, &two_libraries().replace("57", "58"));
    assert_eq!(active(&host), other);
    // what the user switches on stays on
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    run(&mut main, &host, "enable", None);
    assert_eq!(active(&host), format!("{other}, MASTER"));
    run(&mut main, &host, "disable", None);
    run(&mut main, &host, "enable", None);
    assert_eq!(active(&host), other);
    // importing is asking for all of them
    run(&mut main, &host, "import-library", None);
    assert_eq!(active(&host), format!("{other}, MASTER"));
}

#[test]
fn one_item_is_switched_on_while_the_environment_is_off() {
    let host = host();
    with_clasp(&host);
    host.add_file("appsscript.json", &two_libraries());
    let mut main = Main::default();
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert_eq!(active(&host), "MASTER");
    // the other one is known, but off
    assert!(menu_has(&host, "    OTHER (v3, not loaded) [auto]"));
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert_eq!(status(&host).text, "GAS: OFF");
    run(&mut main, &host, "toggle-base", None);
    assert_eq!(active(&host), "@types/google-apps-script (from node_modules)");
}

#[test]
fn libraries_of_other_projects_stay_out() {
    let host = host();
    configured(&format!(r#"[{{"name":"ELSEWHERE"}},{{"name":"MASTER","paths":["{LIB}"]}}]"#));
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    assert_eq!(active(&host), MASTER_ONLY);
}

#[test]
fn imported_libraries_of_an_earlier_version_are_enabled_automatically() {
    let host = host();
    with_clasp(&host);
    configured(&format!(r#"[{{"name":"MASTER","auto_enable":false}},{{"name":"MINE","paths":["{LIB}"],"auto_enable":false}}]"#));
    run(&mut Main::default(), &host, "enable", None);
    assert_eq!(active(&host), MASTER_ONLY);
}

#[test]
fn disabling_twice_says_so() {
    let host = host();
    let mut main = Main::default();
    run(&mut main, &host, "disable", None);
    assert!(said(&host, "Apps Script Environment Disabled", "All Apps Script libraries are already disabled."));
    with_clasp(&host);
    run(&mut main, &host, "enable", None);
    download(&mut main, &host);
    run(&mut main, &host, "disable", None);
    assert!(said(&host, "Apps Script Environment Disabled", &format!("Disabled libraries: {MASTER_ONLY}.")));
}

// Libraries that only appsscript.json names

const MASTER_ONLY: &str = "@types/google-apps-script (from node_modules), MASTER";

fn head_manifest() -> String {
    MANIFEST.replace("false", "true")
}

fn change_manifest(main: &mut Main, host: &MockHost, text: &str) {
    host.add_file("appsscript.json", text);
    let data = format!(r#"{{"project":"{ROOT}","created":[],"modified":["{ROOT}/appsscript.json"],"removed":[]}}"#);
    event(main, host, Event::from_other("files-changed".into(), data));
}

fn active(host: &MockHost) -> String {
    let tooltip = status(host).tooltip.unwrap();
    tooltip.split_once("Active: ").map(|(_, names)| names.to_owned()).unwrap_or_default()
}

fn messages(host: &MockHost, path: &str) -> Vec<String> {
    host.diagnostics().get(path).into_iter().flatten().map(|d| d.message.clone()).collect()
}

#[test]
fn enabling_imports_the_libraries_of_the_manifest() {
    let host = host();
    with_clasp(&host);
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    assert_eq!(active(&host), MASTER_ONLY);
    download(&mut main, &host);
    assert_eq!(active(&host), format!("{MASTER_ONLY} v57"));
    let path = open(&mut main, &host, "Kode.js", "only57()");
    assert_eq!(messages(&host, &path), ["Function 'only57' is not imported from library MASTER"]);
}

#[test]
fn the_latest_code_is_downloaded_once_per_session_and_on_import() {
    let host = host();
    with_clasp(&host);
    host.add_file("appsscript.json", &head_manifest());
    let code = format!("{PLUGIN_DIR}/versions/1abc_D-e/head/Code.js");
    host.add_external_file(&code, "function first() {}");
    let mut main = Main::default();
    run(&mut main, &host, "import-library", None);
    assert!(said(&host, "Apps Script Libraries Imported", "From appsscript.json: MASTER."));
    assert!(menu_has(&host, "MASTER (HEAD, not loaded)"));
    download(&mut main, &host);
    assert!(menu_has(&host, "✓ MASTER (HEAD)"));
    let args = host.process_runs().last().unwrap().args.clone();
    assert!(args.contains(&"--deleteUnusedFiles".to_owned()) && !args.contains(&"--versionNumber".to_owned()), "{args:?}");
    let path = open(&mut main, &host, "Kode.js", "first()\nsecond()");
    assert_eq!(messages(&host, &path), ["Function 'first' is not imported from library MASTER"]);

    host.add_external_file(&code, "function second() {}");
    let runs = host.process_runs().len();
    event(&mut main, &host, Event::Timer("versions".into()));
    assert_eq!(host.process_runs().len(), runs);
    run(&mut main, &host, "import-library", None);
    download(&mut main, &host);
    assert_eq!(messages(&host, &path), ["Function 'second' is not imported from library MASTER"]);

    // the next session starts with the copy, and renews it
    let mut main = Main::default();
    event(&mut main, &host, Event::EditorFocused(Some(path.clone())));
    assert_eq!(messages(&host, &path), ["Function 'second' is not imported from library MASTER"]);
    let runs = host.process_runs().len();
    download(&mut main, &host);
    assert_eq!(host.process_runs().len(), runs + 1);
}

const HEAD_CODE: &str = "/openidea/plugin-data/mock/files/versions/1abc_D-e/head/Code.js";

/// A project with MASTER on HEAD, downloaded, and a script that calls what its code has now and later.
fn on_head(host: &MockHost) -> (Main, String) {
    with_clasp(host);
    host.add_file("appsscript.json", &head_manifest());
    host.add_external_file(HEAD_CODE, "function first() {}");
    let mut main = Main::default();
    run(&mut main, host, "enable", None);
    download(&mut main, host);
    let path = open(&mut main, host, "Kode.js", "first()\nsecond()");
    assert_eq!(messages(host, &path), ["Function 'first' is not imported from library MASTER"]);
    (main, path)
}

fn minutes(count: u64) -> std::time::Duration {
    std::time::Duration::from_secs(count * 60)
}

#[test]
fn old_head_code_is_downloaded_again_while_scripts_are_used() {
    let host = host();
    let (mut main, path) = on_head(&host);
    host.add_external_file(HEAD_CODE, "function second() {}");
    main.age(minutes(4));
    event(&mut main, &host, Event::EditorFocused(Some(path.clone())));
    assert!(!host.timers().contains_key("refresh"));
    main.age(minutes(1));
    event(&mut main, &host, Event::EditorFocused(Some(format!("{ROOT}/notes.md"))));
    assert!(!host.timers().contains_key("refresh"));
    event(&mut main, &host, Event::EditorFocused(Some(path.clone())));
    assert!(host.timers().contains_key("refresh"));

    let runs = host.process_runs().len();
    let told = titles(&host).len();
    event(&mut main, &host, Event::Timer("refresh".into()));
    // clasp runs, and the old code is used meanwhile
    assert_eq!(messages(&host, &path), ["Function 'first' is not imported from library MASTER"]);
    event(&mut main, &host, Event::Timer("refresh".into()));
    assert_eq!(messages(&host, &path), ["Function 'second' is not imported from library MASTER"]);
    // not the call that waits for clasp, and nothing to read for the user
    assert_eq!(host.process_runs().len(), runs);
    assert_eq!(titles(&host).len(), told);
    assert!(library_has(&host, "second"));
}

#[test]
fn head_code_is_refreshed_on_request() {
    let host = host();
    let (mut main, path) = on_head(&host);
    assert!(menu_has(&host, "Refresh HEAD Libraries"));
    let refresh = |main: &mut Main| {
        run(main, &host, "refresh-head", None);
        event(main, &host, Event::Timer("refresh".into()));
        event(main, &host, Event::Timer("refresh".into()));
        last_in_project(&host).notification.body
    };
    assert_eq!(refresh(&mut main), "MASTER is up to date.");
    host.add_external_file(HEAD_CODE, "function second() {}");
    assert_eq!(refresh(&mut main), "MASTER was updated.");
    assert_eq!(messages(&host, &path), ["Function 'second' is not imported from library MASTER"]);
}

#[test]
fn a_failed_refresh_is_told_once_and_keeps_the_code() {
    let host = host();
    let (mut main, path) = on_head(&host);
    let host = host.with_capabilities(&["project.read", "editor.read", "storage", "events", "project.structure"]);
    let told = host.project_notifications().len();
    for _ in 0..2 {
        main.age(minutes(5));
        event(&mut main, &host, Event::EditorFocused(Some(path.clone())));
        event(&mut main, &host, Event::Timer("refresh".into()));
    }
    assert_eq!(host.project_notifications().len(), told + 1);
    let body = last_in_project(&host).notification.body;
    assert!(body.starts_with("MASTER HEAD: the plugin is not allowed to run clasp."), "{body}");
    assert_eq!(messages(&host, &path), ["Function 'first' is not imported from library MASTER"]);
}

#[test]
fn only_head_libraries_are_refreshed() {
    let host = host();
    with_clasp(&host);
    let mut main = enabled(&host);
    download(&mut main, &host);
    assert!(!menu_has(&host, "Refresh HEAD Libraries"));
    run(&mut main, &host, "refresh-head", None);
    assert!(said(&host, "Apps Script", "No active library of this project is downloaded from HEAD"));
    assert!(!host.timers().contains_key("refresh"));
}

#[test]
fn imported_libraries_follow_the_manifest() {
    let host = host();
    with_clasp(&host);
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    // switched off, it stays off when the manifest changes
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    change_manifest(&mut main, &host, &MANIFEST.replace("57", "58"));
    assert_eq!(active(&host), "@types/google-apps-script (from node_modules)");
    run(&mut main, &host, "import-library", None);
    assert_eq!(active(&host), MASTER_ONLY);
    // broken while it is edited
    change_manifest(&mut main, &host, "{ \"dependencies\": ");
    assert_eq!(active(&host), MASTER_ONLY);
    change_manifest(&mut main, &host, "{}");
    assert_eq!(active(&host), "@types/google-apps-script (from node_modules)");
    change_manifest(&mut main, &host, MANIFEST);
    assert_eq!(active(&host), MASTER_ONLY);
}

#[test]
fn a_removed_library_stays_away_until_it_is_imported() {
    let host = host();
    with_clasp(&host);
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    let mut page = Settings::open(&mut main, &host);
    page.remove(&mut main, &host, "MASTER");
    page.ok(&mut main, &host);
    change_manifest(&mut main, &host, &MANIFEST.replace("57", "58"));
    assert_eq!(active(&host), "@types/google-apps-script (from node_modules)");
    assert_eq!(host.storage()["libraries"], "[]");
    run(&mut main, &host, "import-library", None);
    assert_eq!(active(&host), MASTER_ONLY);
}

#[test]
fn importing_needs_a_manifest_with_libraries() {
    let host = host();
    let mut main = Main::default();
    run(&mut main, &host, "import-library", None);
    assert!(said(&host, "Apps Script", "has no appsscript.json"));
    host.add_file("appsscript.json", "{}");
    run(&mut main, &host, "import-library", None);
    assert!(said(&host, "Apps Script", "lists no libraries"));
}

fn with_node() -> MockHost {
    let mut capabilities = CAPABILITIES.to_vec();
    capabilities.push("process:node");
    host_with(&capabilities)
}

#[test]
fn types_are_checked_by_a_timer() {
    let host = with_node();
    let mut main = enabled(&host);
    open(&mut main, &host, "Kode.js", "missing()");
    assert!(host.timers().contains_key("types"));
    event(&mut main, &host, Event::Timer("types".into()));
    assert!(!said(&host, "Apps Script types are not checked", ""));
    // the answer is still to come
    assert!(host.timers().contains_key("types"));
}

#[test]
fn a_refusal_to_run_node_is_said_once() {
    let host = host();
    let mut main = enabled(&host);
    open(&mut main, &host, "Kode.js", "missing()");
    event(&mut main, &host, Event::Timer("types".into()));
    open(&mut main, &host, "Other.js", "missing()");
    event(&mut main, &host, Event::Timer("types".into()));
    let told = titles(&host).iter().filter(|(_, title, _)| title == "Apps Script types are not checked").count();
    assert_eq!(told, 1);
    assert!(said(&host, "Apps Script types are not checked", "not allowed to run Node.js"));
}

// Problems, hints and several windows

fn edited(main: &mut Main, host: &MockHost, path: &str, text: &str) {
    host.open_editor(path, "javascript", text, &[]);
    let data = format!(r#"{{"project":"{ROOT}","path":"{path}","baseVersion":1,"version":2,"changes":[]}}"#);
    event(main, host, Event::from_other("document-changed".into(), data));
}

fn closed(main: &mut Main, host: &MockHost, path: &str) {
    // the mock has one editor
    host.open_editor("/elsewhere.txt", "text", "", &[]);
    event(main, host, Event::Other { kind: "file-closed".into(), data: format!("{path:?}") });
}

const RESPONSE: &str = "Function 'response' is not imported from library MASTER";

#[test]
fn files_that_are_not_open_have_problems_too() {
    let host = host();
    let (one, two) = (format!("{ROOT}/One.js"), format!("{ROOT}/Two.js"));
    host.add_file(&one, "response(1)");
    host.add_file(&two, "function own() {}");
    let mut main = enabled(&host);
    assert!(host.timers().contains_key("problems"));
    event(&mut main, &host, Event::Timer("problems".into()));
    assert_eq!(messages(&host, &one), [RESPONSE]);

    // what another file declares counts
    edited(&mut main, &host, &two, "function response() {}");
    event(&mut main, &host, Event::Timer("problems".into()));
    assert!(messages(&host, &one).is_empty());

    // closed without saving, it declares nothing
    closed(&mut main, &host, &two);
    event(&mut main, &host, Event::Timer("problems".into()));
    assert_eq!(messages(&host, &one), [RESPONSE]);

    run(&mut main, &host, "disable", None);
    assert!(host.diagnostics().is_empty());
}

#[test]
fn a_closed_file_keeps_its_problems_and_a_deleted_one_does_not() {
    let host = host();
    let mut main = enabled(&host);
    let path = format!("{ROOT}/Kode.js");
    host.add_file(&path, "response(1)");
    open(&mut main, &host, "Kode.js", "response(1)");
    change(&mut main, &host, "created", &path);
    closed(&mut main, &host, &path);
    assert_eq!(messages(&host, &path), [RESPONSE]);

    // the mock can't delete a file, but one that only the editor had is gone when it is closed
    let gone = open(&mut main, &host, "Gone.js", "response(1)");
    edited(&mut main, &host, &gone, "response(1)");
    assert_eq!(messages(&host, &gone), [RESPONSE]);
    closed(&mut main, &host, &gone);
    assert!(messages(&host, &gone).is_empty());
}

fn change(main: &mut Main, host: &MockHost, kind: &str, path: &str) {
    let list = |k: &str| if k == kind { format!("[{path:?}]") } else { "[]".into() };
    let (created, modified, removed) = (list("created"), list("modified"), list("removed"));
    let data = format!(r#"{{"project":"{ROOT}","created":{created},"modified":{modified},"removed":{removed}}}"#);
    event(main, host, Event::from_other("files-changed".into(), data));
}

#[test]
fn a_syntax_error_keeps_the_hints_and_problems() {
    let host = host();
    let mut main = enabled(&host);
    let text = "response(1)\nfunction run() {\n  createRequest('Report', 'JAN')\n}";
    let path = open(&mut main, &host, "Kode.js", text);
    let lenses = |main: &mut Main| -> Vec<(u32, String)> {
        let lenses = main.code_lenses(&host.provider_document().unwrap());
        lenses.into_iter().map(|l| (l.range.start.line, l.title)).collect()
    };
    let title = "Spreadsheet: Report\u{2003}Sheet: JAN".to_owned();
    assert_eq!(lenses(&mut main), [(1, title.clone())]);
    edited(&mut main, &host, &path, &format!("response(1)\nif (\n{}", &text[12..]));
    assert_eq!(messages(&host, &path), [RESPONSE]);
    assert_eq!(lenses(&mut main), [(2, title)]);
    // also when everything is read again
    change_manifest(&mut main, &host, "{}");
    event(&mut main, &host, Event::Timer("problems".into()));
    assert_eq!(messages(&host, &path), [RESPONSE]);
    edited(&mut main, &host, &path, "let own");
    assert!(messages(&host, &path).is_empty());
    assert!(lenses(&mut main).is_empty());
}

#[test]
fn a_hint_lists_all_its_targets() {
    let host = host();
    let mut main = enabled(&host);
    let path = open(&mut main, &host, "Kode.js", "\nfunction run() {\n  createRequest('Report', 'JAN')\n  createRequest('Other')\n}");
    let lens = main.code_lenses(&host.provider_document().unwrap()).remove(0);
    // the mock keeps what was chosen, not what was offered
    host.answer_next_prompt(Some(&["1"]));
    run(&mut main, &host, &lens.command, lens.argument.as_deref());
    let shown = host.pick_at_calls().remove(0);
    assert_eq!((shown.title.as_str(), shown.path, shown.line), ("Spreadsheets and Sheets", path, 1));
    assert_eq!(shown.keys, ["1"]);
}

#[test]
fn problems_are_suppressed_by_comments() {
    let host = host();
    let mut main = enabled(&host);
    let path = open(&mut main, &host, "Kode.js", "// noinspection AppsScriptMissingLibraryImport\nresponse(1)\nresponse(2)");
    let lines: Vec<_> = host.diagnostics()[&path].iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, [2]);
}

#[test]
fn only_missing_names_have_a_hover() {
    let host = host();
    let mut main = enabled(&host);
    open(&mut main, &host, "Kode.js", "const { Box } = MASTER\nresponse(Box, own)");
    let doc = host.provider_document().unwrap();
    let mut at = |character| main.hover(&doc, Position { line: 1, character });
    assert!(at(3).unwrap().markdown.contains("function response(body)"));
    assert_eq!(at(10), None);
    assert_eq!(at(15), None);
}

#[test]
fn several_missing_names_are_fixed_together() {
    let host = host();
    let mut main = enabled(&host);
    open(&mut main, &host, "Kode.js", "response(Box)");
    let actions = main.code_actions(&host.provider_document().unwrap(), Range::default());
    let all: Vec<_> = actions.iter().filter(|a| a.title == "Add all missing imports").collect();
    assert_eq!(all.iter().map(|a| (a.kind.as_deref().unwrap(), a.preferred)).collect::<Vec<_>>(), [("quickfix", false), ("source.fixAll", true)]);
    assert_eq!(all[0].edits[0].1[0].text, "const { response, Box } = MASTER\n\n");
}

#[test]
fn the_menu_fits_what_the_host_takes() {
    let host = host();
    let names = |n: usize| (0..n).map(|i| format!(r#"{{"name":"L{i}"}}"#)).collect::<Vec<_>>().join(",");
    configured(&format!("[{}]", names(30)));
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    assert!(menu_has(&host, "L29 [auto]"));
    assert!(matches!(&menu(&host)[0], StatusMenuEntry::Header(title) if title == "Apps Script Environment"));
    configured(&format!("[{}]", names(100)));
    run(&mut main, &host, "enable", None);
    assert_eq!(menu(&host).len(), 64);
    assert!(menu_has(&host, "More...") && menu_has(&host, "Configure Apps Script Environment..."));
}

#[test]
fn each_state_has_its_own_status_item() {
    let host = host();
    let mut main = enabled(&host);
    assert_eq!(shown_status(&host), "environment");
    run(&mut main, &host, "disable", None);
    assert_eq!(shown_status(&host), "environment-off");
    assert_eq!(status(&host).text, "GAS: OFF");
}

#[test]
fn change_version_is_only_offered_for_a_manifest_with_libraries() {
    let host = host();
    let mut main = enabled(&host);
    assert_eq!(host.context_keys()["versions"], ContextValue::Flag(false));
    with_clasp(&host);
    change_manifest(&mut main, &host, MANIFEST);
    assert_eq!(host.context_keys()["versions"], ContextValue::Flag(true));
}

#[test]
fn two_projects_are_kept_apart() {
    const SECOND: &str = "/work/second";
    let host = host();
    with_clasp(&host);
    host.add_project(SECOND);
    host.add_file(&format!("{SECOND}/Kode.js"), "only57()");
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    host.set_project_root(Some(SECOND));
    host.add_project(ROOT);
    run(&mut main, &host, "enable", None);
    with_broken_clasp(&host);

    // the timer of the second window downloads for both, and each project hears of its own failure
    download(&mut main, &host);
    let told: Vec<_> = host.project_notifications().into_iter().map(|(root, _)| root).collect();
    assert_eq!(told, [ROOT, SECOND]);

    with_clasp(&host);
    run(&mut main, &host, "retry-versions", None);
    // the first window asks for its status until the download is there
    host.set_project_root(Some(ROOT));
    event(&mut main, &host, Event::EditorFocused(None));
    let timer = host.timers().into_keys().find(|id| id.starts_with("status.")).unwrap();
    assert!(menu_has(&host, "MASTER (v57, not loaded)"));
    host.set_project_root(Some(SECOND));
    download(&mut main, &host);
    host.set_project_root(Some(ROOT));
    event(&mut main, &host, Event::Timer(timer));
    assert!(menu_has(&host, "MASTER (v57)"));

    // problems of the other project need no window of it
    event(&mut main, &host, Event::Timer("problems".into()));
    assert_eq!(messages(&host, &format!("{SECOND}/Kode.js")), ["Function 'only57' is not imported from library MASTER"]);

    // off in one is off in one
    run(&mut main, &host, "disable", None);
    assert_eq!(status(&host).text, "GAS: OFF");
    host.set_project_root(Some(SECOND));
    event(&mut main, &host, Event::EditorFocused(None));
    assert_eq!(status(&host).text, "GAS: ON (2)");
    assert_eq!(messages(&host, &format!("{SECOND}/Kode.js")).len(), 1);
}

// The dialogs

fn stored() -> Vec<crate::environment::LibraryConfig> {
    crate::environment::libraries()
}

#[test]
fn the_settings_show_the_project_and_its_libraries() {
    let host = host();
    with_clasp(&host);
    let mut main = enabled(&host);
    download(&mut main, &host);
    run(&mut main, &host, "configure", None);
    let content = shown(&mut main, &host, "settings");
    let base = "@types/google-apps-script (from node_modules)";
    assert_eq!(content["project"], json!({ "enabled": true, "active": 2, "base": base }));
    assert_eq!(content["types"], "on");
    assert_eq!(content["rows"], json!([{
        "from": "MASTER", "name": "MASTER", "entries": [{ "path": LIB, "name": "master", "dir": true }],
        "files": "1 dir", "auto": true, "urls": [], "imported": false, "active": true, "version": "v57",
    }]));
}

#[test]
fn cancelled_dialogs_change_nothing() {
    let host = host();
    let mut main = enabled(&host);
    let before = host.storage();
    let mut page = Settings::open(&mut main, &host);
    page.rename(&mut main, &host, "MASTER", "MAIN");
    page.remove(&mut main, &host, "MAIN");
    sent(&mut main, &host, "settings", "add", json!({ "names": page.names() }));
    for view in ["add-library", "settings"] {
        let closed = ViewEvent::Other { kind: "closed".into(), data: "null".into() };
        main.handle(view, closed, &host.invocation()).unwrap();
    }
    assert_eq!(host.storage(), before);
    assert_eq!(Settings::open(&mut main, &host).names(), ["MASTER"]);
    // a page that is still open after its dialog is gone has nothing to show
    assert_eq!(sent(&mut main, &host, "add-library", "get", json!({}))["op"], "close");
}

#[test]
fn a_dismissed_question_keeps_the_library() {
    let host = host();
    let mut main = enabled(&host);
    let page = Settings::open(&mut main, &host);
    host.answer_next_prompt(None);
    assert_eq!(sent(&mut main, &host, "settings", "remove", json!({ "index": 0, "row": page.rows[0] })), Value::Null);
}

#[test]
fn a_library_is_added_with_its_files_and_urls() {
    let host = host();
    let mut main = enabled(&host);
    let mut page = Settings::open(&mut main, &host);
    sent(&mut main, &host, "settings", "add", json!({ "names": page.names() }));
    let mut library = shown(&mut main, &host, "add-library");
    assert_eq!(library["row"]["auto"], true);
    let problem = |main: &mut Main, library: &Value| sent(main, &host, "add-library", "done", library.clone())["text"].clone();
    assert_eq!(problem(&mut main, &library), "Library name cannot be empty.");
    library["row"]["name"] = json!("MASTER");
    assert_eq!(problem(&mut main, &library), "A library named 'MASTER' is already configured.");
    library["row"]["name"] = json!("a b");
    assert_eq!(problem(&mut main, &library), "'a b' is not a JavaScript name. Use the library's identifier in the script, such as MASTER.");
    library["row"]["name"] = json!("OTHER");
    assert_eq!(problem(&mut main, &library), "Attach at least one file or directory.");

    // folders come first, and nothing is attached twice
    let files = ["/work/other/b.js", "/work/other/A.d.ts"];
    attach_to(&mut main, &host, "add-library", &mut library, "attach-file", &files);
    host.answer_next_prompt(Some(&["/work/other/src"]));
    attach_to(&mut main, &host, "add-library", &mut library, "attach-folder", &[]);
    host.answer_next_prompt(Some(&["/work/other/b.js"]));
    attach_to(&mut main, &host, "add-library", &mut library, "attach-file", &[]);
    let names: Vec<_> = library["row"]["entries"].as_array().unwrap().iter().map(|e| e["name"].clone()).collect();
    assert_eq!(names, ["src", "A.d.ts", "b.js"]);
    // another kind of file is refused
    for path in ["/work/other/notes.txt", "/work/other/types.ts"] {
        host.answer_next_prompt(Some(&[path]));
        assert_eq!(sent(&mut main, &host, "attach-files", "browse", json!({})), Value::Null);
        assert_eq!(host.message_calls().last().unwrap().body, "Choose a .js, .gs or .d.ts file.");
    }
    assert_eq!(sent(&mut main, &host, "add-library", "check", library.clone()), json!({ "op": "problem", "text": null }));

    // asks again until it is a URL
    for answer in ["a.test", " https://a.test "] {
        host.answer_next_prompt(Some(&[answer]));
    }
    let answer = sent(&mut main, &host, "add-library", "add-url", json!({ "urls": [] }));
    assert_eq!(answer["urls"], json!(["https://a.test"]));
    host.answer_next_prompt(Some(&["http://b.test"]));
    let answer = sent(&mut main, &host, "add-library", "edit-url", json!({ "urls": answer["urls"], "index": 0 }));
    assert_eq!(answer["urls"], json!(["http://b.test"]));
    host.answer_next_prompt(Some(&[" "]));
    assert_eq!(sent(&mut main, &host, "add-library", "edit-url", answer.clone()), Value::Null);
    sent(&mut main, &host, "add-library", "open", json!({ "text": "http://b.test" }));
    assert_eq!(host.opened_urls(), ["http://b.test"]);

    library["row"]["urls"] = answer["urls"].clone();
    page.done(&mut main, &host, "add-library", library);
    assert_eq!(page.rows[1]["files"], "1 dir, 2 files");
    assert_eq!(page.rows[1]["version"], "Own files");
    assert_eq!(stored().len(), 1);
    page.ok(&mut main, &host);
    let added = stored()[1].clone();
    assert_eq!((added.name.as_str(), added.auto_enable), ("OTHER", true));
    assert_eq!(added.paths, ["/work/other/src", "/work/other/A.d.ts", "/work/other/b.js"]);
    assert_eq!(added.doc_urls, ["http://b.test"]);
    // as in the JetBrains plugin, it is switched on with the environment or in the menu
    assert_eq!(active(&host), MASTER_ONLY);
}

#[test]
fn the_open_projects_offer_their_sources() {
    let host = host();
    for file in ["types/index.d.ts", "notes.txt", "other.ts", ".hidden/a.js"] {
        host.add_file(&format!("{LIB}/{file}"), "");
    }
    host.add_file(&format!("{ROOT}/Kode.js"), "");
    let mut main = enabled(&host);
    sent(&mut main, &host, "settings", "add", json!({ "names": [] }));
    let library = shown(&mut main, &host, "add-library");
    sent(&mut main, &host, "add-library", "attach-file", library);
    let content = shown(&mut main, &host, "attach-files");
    assert_eq!((&content["folder"], &content["parent"]), (&json!(false), &json!("add-library")));
    // the window's project comes first; dependencies and other kinds of files are left out
    assert_eq!(content["projects"], json!([
        { "path": ROOT, "name": "script", "files": ["Kode.js"] },
        { "path": LIB, "name": "master", "files": ["src/Code.js", "types/index.d.ts"] },
    ]));
}

#[test]
fn files_are_detached_and_auto_enable_is_switched() {
    let host = host();
    let mut main = enabled(&host);
    let mut page = Settings::open(&mut main, &host);
    page.edit(&mut main, &host, "MASTER");
    let mut library = shown(&mut main, &host, "edit-library");
    let entries = library["row"]["entries"].as_array().unwrap().clone();
    library["row"]["entries"] = json!([]);
    let answer = sent(&mut main, &host, "edit-library", "done", library.clone());
    assert_eq!(answer["text"], "Attach at least one file or directory.");
    library["row"]["entries"] = json!([{ "path": format!("{LIB}/src/Code.js") }, entries[0]]);
    page.done(&mut main, &host, "edit-library", library);
    page.rows[0]["entries"].as_array_mut().unwrap().pop();
    page.rows[0]["auto"] = json!(false);
    page.ok(&mut main, &host);
    assert_eq!(stored()[0].paths, [format!("{LIB}/src/Code.js")]);
    assert!(!stored()[0].auto_enable);
    assert!(said(&host, "Apps Script library MASTER", "2 functions, classes and constants are available."));
}

#[test]
fn only_a_library_clasp_has_needs_no_files() {
    let host = host();
    with_clasp(&host);
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    let mut page = Settings::open(&mut main, &host);
    page.edit(&mut main, &host, "MASTER");
    let library = shown(&mut main, &host, "edit-library");
    page.done(&mut main, &host, "edit-library", library);
    assert_eq!(page.rows[0]["files"], "Empty");
    page.ok(&mut main, &host);
    assert_eq!(active(&host), MASTER_ONLY);
}

#[test]
fn libraries_can_swap_their_names() {
    let host = host();
    configured(r#"[{"name":"A","paths":["/a"]},{"name":"B","paths":["/b"]}]"#);
    openidea_plugin::host::storage::set("project:/other", r#"{"enabled":true,"active":["A"]}"#).unwrap();
    let mut main = Main::default();
    let mut page = Settings::open(&mut main, &host);
    for (from, to) in [("A", "C"), ("B", "A"), ("C", "B")] {
        page.rename(&mut main, &host, from, to);
    }
    page.ok(&mut main, &host);
    let saved: Vec<_> = stored().into_iter().map(|l| (l.name, l.paths[0].clone())).collect();
    assert_eq!(saved, [("B".to_owned(), "/a".to_owned()), ("A".to_owned(), "/b".to_owned())]);
    assert_eq!(crate::environment::project_config("/other").active, ["B"]);
}

#[test]
fn what_changed_while_the_settings_were_open_is_kept() {
    let host = host();
    let mut main = enabled(&host);
    let mut page = Settings::open(&mut main, &host);
    page.rename(&mut main, &host, "MASTER", "MAIN");
    // the manifest of a project brought another library
    configured(&format!(r#"[{{"name":"MASTER","paths":["{LIB}"],"auto_enable":true}},{{"name":"NEW"}}]"#));
    page.ok(&mut main, &host);
    assert_eq!(stored().iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["MAIN", "NEW"]);

    let mut page = Settings::open(&mut main, &host);
    page.rename(&mut main, &host, "MAIN", "LATER");
    configured(&format!(r#"[{{"name":"MAIN","paths":["{LIB}"]}},{{"name":"LATER"}}]"#));
    let before = host.storage();
    let answer = page.save(&mut main, &host);
    assert_eq!(answer, json!({ "op": "problem", "text": "A library named 'LATER' is already configured." }));
    assert_eq!(host.storage(), before);
}

#[test]
fn the_environment_is_switched_in_the_settings() {
    let host = host();
    let mut main = enabled(&host);
    let mut page = Settings::open(&mut main, &host);
    page.rename(&mut main, &host, "MASTER", "MAIN");
    let values = json!({ "rows": page.rows, "removed": [] });
    let answer = sent(&mut main, &host, "settings", "toggle", values);
    // the changes are saved first
    assert_eq!(stored()[0].name, "MAIN");
    assert_eq!(answer["dialog"]["project"]["enabled"], false);
    assert_eq!(status(&host).text, "GAS: OFF");
    let answer = sent(&mut main, &host, "settings", "toggle", json!({ "rows": answer["dialog"]["rows"] }));
    assert_eq!(answer["dialog"]["project"]["active"], 2);
    assert_eq!(host.status_items()["environment"].text, "GAS: ON (2)");
}

#[test]
fn existing_libraries_are_imported_from_the_manifest() {
    let host = host();
    let mut main = Main::default();
    let import = |main: &mut Main, names: Value| sent(main, &host, "settings", "import", json!({ "names": names }));
    assert_eq!(import(&mut main, json!([]))["text"], "The project has no appsscript.json.");
    with_clasp(&host);
    run(&mut main, &host, "enable", None);
    let mut page = Settings::open(&mut main, &host);
    page.remove(&mut main, &host, "MASTER");
    page.ok(&mut main, &host);
    assert!(stored().is_empty());

    let page = Settings::open(&mut main, &host);
    import(&mut main, json!(page.names()));
    let rows = shown(&mut main, &host, "import-libraries")["rows"].clone();
    assert_eq!((&rows[0]["name"], &rows[0]["version"]), (&json!("MASTER"), &json!("v57, not loaded")));
    assert_eq!(sent(&mut main, &host, "import-libraries", "imported", json!({ "rows": rows, "auto": true }))["op"], "close");
    let messages = host.view_messages();
    let (_, text) = messages.iter().rev().find(|(to, _)| to == "settings").unwrap();
    let message: Value = serde_json::from_str(text).unwrap();
    assert_eq!(message["op"], "libraries");
    assert!(stored().is_empty());
    Settings { rows: message["rows"].as_array().unwrap().clone(), removed: Vec::new() }.ok(&mut main, &host);
    assert!(stored()[0].auto_enable);
    assert_eq!(active(&host), MASTER_ONLY);

    assert_eq!(import(&mut main, json!(["MASTER"])), Value::Null);
    assert_eq!(host.message_calls().last().unwrap().body, "No unmanaged libraries were found in appsscript.json.");
}

#[test]
fn settings_work_without_a_project() {
    let host = host();
    let mut main = Main::default();
    configured(r#"[{"name":"MASTER","paths":["/work/master"]}]"#);
    host.set_project_root(None);
    let mut page = Settings::open(&mut main, &host);
    page.rename(&mut main, &host, "MASTER", "MAIN");
    page.ok(&mut main, &host);
    assert_eq!(stored()[0].name, "MAIN");
    assert_eq!(sent(&mut main, &host, "settings", "toggle", json!({}))["text"], "No project is open.");
}

fn check_clasp(main: &mut Main, host: &MockHost) -> Value {
    assert_eq!(sent(main, host, "clasp", "check-clasp", json!({})), Value::Null);
    let timer = host.timers().keys().find(|id| id.starts_with("clasp:")).unwrap().clone();
    event(main, host, Event::Timer(timer));
    let (view, text) = host.view_messages().pop().unwrap();
    assert_eq!(view, "clasp");
    serde_json::from_str(&text).unwrap()
}

#[test]
fn clasp_is_checked_while_its_dialog_stays_open() {
    let host = host();
    let answer_with = |version: &'static str, user: &'static str| {
        host.on_process("clasp", move |args, _| {
            let stdout = if args[0] == "--version" { version } else { user };
            Ok(ProcessOutput { status: Some(0), stdout: stdout.into(), stderr: String::new() })
        });
    };
    let mut main = Main::default();
    run(&mut main, &host, "set-up-clasp", None);
    let content = shown(&mut main, &host, "clasp");
    assert_eq!(content, json!({ "kind": "clasp", "install": "npm install -g @google/clasp", "login": "clasp login" }));
    answer_with("2.4.2", "{}");
    assert_eq!(check_clasp(&mut main, &host), json!({ "op": "status", "text": "clasp is older than version 3", "ok": false }));
    answer_with("3.1.0", r#"{"loggedIn":false}"#);
    assert_eq!(check_clasp(&mut main, &host)["text"], "clasp is not logged in");
    answer_with("3.1.0", r#"{"loggedIn":true}"#);
    assert_eq!(check_clasp(&mut main, &host), json!({ "op": "status", "text": "clasp is installed and logged in", "ok": true }));
    // the libraries are tried again
    assert!(host.timers().contains_key("versions"));

    let answer = sent(&mut main, &host, "clasp", "copy", json!({ "text": "clasp login" }));
    assert_eq!((answer["ok"].clone(), host.clipboard().as_deref()), (json!(true), Some("clasp login")));
    for op in ["node", "api"] {
        sent(&mut main, &host, "clasp", op, json!({}));
    }
    assert_eq!(host.opened_urls(), ["https://nodejs.org/en/download", "https://script.google.com/home/usersettings"]);
}

#[test]
fn what_is_not_allowed_is_said_in_the_clasp_dialog() {
    let host = host_with(&["project.read", "editor.read", "storage", "events", "project.structure"]);
    let mut main = Main::default();
    assert_eq!(check_clasp(&mut main, &host)["text"], "the plugin is not allowed to run clasp");
    let answer = sent(&mut main, &host, "clasp", "copy", json!({ "text": "clasp login" }));
    assert_eq!((answer["ok"].clone(), host.clipboard()), (json!(false), None));
}

#[test]
fn every_dialog_is_declared() {
    let manifest = include_str!("../../plugin.toml").replace("\r\n", "\n");
    for view in [
        "settings", "add-library", "edit-library", "import-libraries", "attach-files", "attach-folders", "clasp",
        "services",
    ] {
        assert!(manifest.contains(&format!("[[contributes.dialogs]]\nid = \"{view}\"\n")), "{view}");
    }
}

#[test]
fn the_type_check_mode_is_chosen_in_the_settings() {
    let host = with_node();
    let mut main = enabled(&host);
    let path = open(&mut main, &host, "Kode.js", "missing()");
    event(&mut main, &host, Event::Timer("types".into()));
    let page = Settings::open(&mut main, &host);
    let choose = |main: &mut Main, op: &str, mode: &str| {
        sent(main, &host, "settings", op, json!({ "rows": page.rows, "types": mode }))
    };
    let shown = choose(&mut main, "apply", "strict");
    assert_eq!(shown["dialog"]["types"], "strict");
    assert_eq!(crate::typecheck::mode(), crate::typecheck::Mode::Strict);
    // it is for all projects, and there is no second place for it
    assert_eq!(host.storage()["type-check"], "\"strict\"");
    assert!(!include_str!("../../settings.schema.json").contains("type-check"));
    assert_eq!(choose(&mut main, "save", "off")["op"], "close");
    assert_eq!(crate::typecheck::mode(), crate::typecheck::Mode::Off);
    assert!(messages(&host, &path).is_empty());
    // a page that doesn't name it keeps it
    sent(&mut main, &host, "settings", "save", json!({ "rows": page.rows }));
    assert_eq!(crate::typecheck::mode(), crate::typecheck::Mode::Off);
}

#[test]
fn a_changed_mode_checks_the_open_files_again() {
    let host = host();
    let mut main = enabled(&host);
    open(&mut main, &host, "Kode.js", "missing()");
    event(&mut main, &host, Event::Timer("types".into()));
    let told = |h: &MockHost| h.project_notifications().iter().filter(|(_, n)| n.notification.title == "Apps Script types are not checked").count();
    assert_eq!(told(&host), 1);
    openidea_plugin::host::cancel_schedule("types");
    let page = Settings::open(&mut main, &host);
    let save = |main: &mut Main, mode: &str| sent(main, &host, "settings", "save", json!({ "rows": page.rows, "types": mode }));
    // the same mode does nothing
    save(&mut main, "on");
    assert!(!host.timers().contains_key("types"));
    save(&mut main, "strict");
    event(&mut main, &host, Event::Timer("types".into()));
    assert_eq!(told(&host), 2);
}

#[test]
fn apply_saves_and_keeps_the_settings_open() {
    let host = host();
    let mut main = enabled(&host);
    let mut page = Settings::open(&mut main, &host);
    page.rename(&mut main, &host, "MASTER", "MAIN");
    let apply = |main: &mut Main, page: &Settings| {
        sent(main, &host, "settings", "apply", json!({ "rows": page.rows, "removed": page.removed }))
    };
    let answer = apply(&mut main, &page);
    assert_eq!((&answer["op"], stored()[0].name.as_str()), (&json!("show"), "MAIN"));
    // what is shown next starts from what was saved
    page = Settings { rows: answer["dialog"]["rows"].as_array().unwrap().clone(), removed: Vec::new() };
    assert_eq!(page.rows[0]["from"], "MAIN");
    page.rename(&mut main, &host, "MAIN", "LATER");
    apply(&mut main, &page);
    assert_eq!(stored().iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["LATER"]);
    assert!(active(&host).ends_with("LATER"));
    // a refusal saves nothing
    page.rows[0]["name"] = json!("a b");
    assert_eq!(apply(&mut main, &page)["op"], "problem");
    assert_eq!(stored()[0].name, "LATER");
}

// Libraries that appsscript.json doesn't list yet

const EMPTY: &str = "{\n  \"timeZone\": \"Asia/Jakarta\"\n}";
const NEW_ID: &str = "1abcDEF_ghi-jklMNOpqrstu";

/// A project whose manifest lists nothing, and MASTER with the folder of its script attached.
fn unlisted(host: &MockHost) -> Main {
    with_clasp(host);
    host.add_file("appsscript.json", EMPTY);
    host.add_file(&format!("{LIB}/.clasp.json"), r#"{"scriptId":"1abc_D-e"}"#);
    configured(&format!(r#"[{{"name":"MASTER","paths":["{LIB}"],"auto_enable":false}}]"#));
    let mut main = Main::default();
    run(&mut main, host, "enable", None);
    assert!(!active(host).contains("MASTER"));
    main
}

fn listed(host: &MockHost) -> Vec<(String, String, Option<u32>)> {
    let found = crate::versions::parse(&read(host, "appsscript.json").unwrap());
    found.into_iter().map(|d| (d.name, d.script_id, d.version)).collect()
}

fn one(name: &str, id: &str, version: Option<u32>) -> Vec<(String, String, Option<u32>)> {
    vec![(name.into(), id.into(), version)]
}

#[test]
fn switching_a_library_on_adds_it_to_the_manifest() {
    let host = host();
    let mut main = unlisted(&host);
    host.answer_next_prompt(Some(&["56"]));
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert_eq!(listed(&host), one("MASTER", "1abc_D-e", Some(56)));
    assert!(said(&host, "Apps Script Library Added", "MASTER v56 was added to appsscript.json."));
    download(&mut main, &host);
    assert!(menu_has(&host, "✓ MASTER (v56)"));
    // off and on again leaves the manifest alone, and asks nothing
    let text = read(&host, "appsscript.json");
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert!(menu_has(&host, "    MASTER (v56)"));
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert!(menu_has(&host, "✓ MASTER (v56)"));
    assert_eq!(read(&host, "appsscript.json"), text);
}

#[test]
fn a_library_can_be_left_out_of_the_manifest() {
    let host = host();
    let mut main = unlisted(&host);
    host.answer_next_prompt(None);
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert!(!active(&host).contains("MASTER"));
    host.answer_next_prompt(Some(&["only-here"]));
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert!(active(&host).contains("MASTER"));
    assert_eq!(read(&host, "appsscript.json").unwrap(), EMPTY);
}

#[test]
fn an_unknown_script_id_is_asked_for() {
    let host = host();
    let mut main = unlisted(&host);
    configured(r#"[{"name":"FAR","auto_enable":false}]"#);
    host.answer_next_prompt(Some(&["oops"]));
    host.answer_next_prompt(Some(&[&format!("https://script.google.com/home/projects/{NEW_ID}/edit")]));
    host.answer_next_prompt(Some(&["0"]));
    run(&mut main, &host, "toggle-library", Some("FAR"));
    assert_eq!(listed(&host), one("FAR", NEW_ID, None));
    assert!(active(&host).contains("FAR"));
}

#[test]
fn the_script_id_is_known_from_other_projects() {
    let host = host();
    let mut main = unlisted(&host);
    configured(r#"[{"name":"FAR","auto_enable":false}]"#);
    let used = r#"{"used":{"FAR":{"script_id":"9far","version":3}}}"#;
    openidea_plugin::host::storage::set("project:/work/closed", used).unwrap();
    host.answer_next_prompt(Some(&["58"]));
    run(&mut main, &host, "toggle-library", Some("FAR"));
    assert_eq!(listed(&host), one("FAR", "9far", Some(58)));
}

#[test]
fn without_clasp_the_latest_code_can_be_chosen() {
    let host = host();
    let mut main = unlisted(&host);
    with_broken_clasp(&host);
    host.answer_next_prompt(Some(&["0"]));
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert!(said(&host, "Apps Script library versions", "Cannot list the versions of MASTER"));
    assert_eq!(listed(&host), one("MASTER", "1abc_D-e", None));
}

#[test]
fn a_script_is_not_listed_twice() {
    let host = host();
    let mut main = unlisted(&host);
    host.add_file("appsscript.json", &MANIFEST.replace("MASTER", "MAIN"));
    host.answer_next_prompt(Some(&["56"]));
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert!(said(&host, "Apps Script", "already lists this library, as MAIN."));
    assert_eq!(listed(&host), one("MAIN", "1abc_D-e", Some(57)));
}

/// Presses a control of a library in the settings, and puts the answer in the table.
fn press(main: &mut Main, host: &MockHost, page: &mut Settings, op: &str, on: bool) {
    let answer = sent(main, host, "settings", op, json!({ "index": 0, "row": page.rows[0], "on": on }));
    assert_eq!((&answer["op"], &answer["index"]), (&json!("library"), &json!(0)));
    page.rows[0] = answer["row"].clone();
}

#[test]
fn the_settings_add_a_library_to_the_manifest_on_ok() {
    let host = host();
    let mut main = unlisted(&host);
    let mut page = Settings::open(&mut main, &host);
    // a dismissed picker leaves it off
    host.answer_next_prompt(None);
    press(&mut main, &host, &mut page, "switch", true);
    assert_eq!(page.rows[0]["active"], false);
    host.answer_next_prompt(Some(&["56"]));
    press(&mut main, &host, &mut page, "switch", true);
    assert_eq!((&page.rows[0]["active"], &page.rows[0]["version"]), (&json!(true), &json!("v56")));
    // the choice can be changed, and outlives the library's own dialog
    host.answer_next_prompt(Some(&["58"]));
    press(&mut main, &host, &mut page, "version", false);
    page.rename(&mut main, &host, "MASTER", "MAIN");
    assert_eq!((&page.rows[0]["active"], &page.rows[0]["version"]), (&json!(true), &json!("v58")));
    assert_eq!(read(&host, "appsscript.json").unwrap(), EMPTY);
    page.ok(&mut main, &host);
    assert_eq!(listed(&host), one("MAIN", "1abc_D-e", Some(58)));
    assert!(active(&host).contains("MAIN"));

    // now it is listed: its version changes, and it is switched off without a question
    let mut page = Settings::open(&mut main, &host);
    host.answer_next_prompt(Some(&["57"]));
    press(&mut main, &host, &mut page, "version", false);
    press(&mut main, &host, &mut page, "switch", false);
    page.ok(&mut main, &host);
    assert_eq!(listed(&host), one("MAIN", "1abc_D-e", Some(57)));
    assert!(!active(&host).contains("MAIN"));
}

#[test]
fn a_library_switched_off_again_is_not_added() {
    let host = host();
    let mut main = unlisted(&host);
    let mut page = Settings::open(&mut main, &host);
    host.answer_next_prompt(Some(&["56"]));
    press(&mut main, &host, &mut page, "switch", true);
    press(&mut main, &host, &mut page, "switch", false);
    page.ok(&mut main, &host);
    assert_eq!(read(&host, "appsscript.json").unwrap(), EMPTY);
    assert!(!active(&host).contains("MASTER"));
}

#[test]
fn enabling_in_the_settings_keeps_what_was_switched_on() {
    let host = host();
    let mut main = unlisted(&host);
    run(&mut main, &host, "disable", None);
    let mut page = Settings::open(&mut main, &host);
    host.answer_next_prompt(Some(&["56"]));
    press(&mut main, &host, &mut page, "switch", true);
    let answer = sent(&mut main, &host, "settings", "toggle", json!({ "rows": page.rows }));
    assert_eq!(answer["dialog"]["project"]["enabled"], true);
    assert!(active(&host).contains("MASTER"));
}

#[test]
fn a_manifest_that_may_not_be_written_keeps_the_settings_open() {
    let capabilities: Vec<&str> = CAPABILITIES.into_iter().filter(|c| *c != "project.write").collect();
    let host = host_with(&capabilities);
    let mut main = unlisted(&host);
    let mut page = Settings::open(&mut main, &host);
    host.answer_next_prompt(Some(&["56"]));
    press(&mut main, &host, &mut page, "switch", true);
    page.rename(&mut main, &host, "MASTER", "MAIN");
    assert_eq!(page.save(&mut main, &host)["op"], "problem");
    // nothing is saved by halves
    assert_eq!(stored()[0].name, "MASTER");
}

#[test]
fn newer_syntax_is_a_problem_in_files_apps_script_gets() {
    let host = host();
    let mut main = enabled(&host);
    let found = |h: &MockHost, path: &str| messages(h, path).iter().any(|m| m.contains("up to ES2020"));
    let path = open(&mut main, &host, "Kode.js", "let a\na ??= 1");
    assert!(found(&host, &path));
    // the environment's own switch is the only one
    run(&mut main, &host, "disable", None);
    assert!(!found(&host, &path));
    // tools next to the script's folder are not pushed
    host.add_file(&format!("{ROOT}/src/appsscript.json"), "{}");
    run(&mut main, &host, "enable", None);
    let tool = open(&mut main, &host, "tools/build.js", "let a\na ??= 1");
    let code = open(&mut main, &host, "src/Kode.js", "let b\nb ??= 1");
    assert!(!found(&host, &tool));
    assert!(found(&host, &code));
}

// Advanced services

/// Opens the dialog, and returns its rows.
fn services(main: &mut Main, host: &MockHost) -> Vec<Value> {
    run(main, host, "advanced-services", None);
    shown(main, host, "services")["services"].as_array().unwrap().clone()
}

fn row_of<'a>(rows: &'a mut [Value], symbol: &str) -> &'a mut Value {
    rows.iter_mut().find(|r| r["symbol"] == symbol).unwrap()
}

#[test]
fn advanced_services_are_chosen_in_a_dialog() {
    let host = host();
    let mut main = unlisted(&host);
    let mut rows = services(&mut main, &host);
    assert!(rows.iter().all(|r| r["on"] == false));
    let drive = row_of(&mut rows, "Drive");
    assert_eq!((&drive["version"], &drive["versions"]), (&json!("v3"), &json!(["v2", "v3"])));
    drive["on"] = json!(true);
    let chat = row_of(&mut rows, "Chat");
    chat["on"] = json!(true);
    chat["symbol"] = json!("MASTER 1");
    let answer = sent(&mut main, &host, "services", "save-services", json!({ "services": rows }));
    assert!(answer["text"].as_str().unwrap().contains("not a JavaScript name"));
    assert_eq!(read(&host, "appsscript.json").unwrap(), EMPTY);
    row_of(&mut rows, "MASTER 1")["symbol"] = json!(" Talk ");
    assert_eq!(sent(&mut main, &host, "services", "save-services", json!({ "services": rows }))["op"], "close");
    let found = |host: &MockHost| -> Vec<String> {
        let found = crate::versions::parse_services(&read(host, "appsscript.json").unwrap());
        found.into_iter().map(|s| format!("{} {} {}", s.symbol, s.id, s.version)).collect()
    };
    assert_eq!(found(&host), ["Drive drive v3", "Talk chat v1"]);
    // the editor knows the name at once
    assert!(library(&host, ".services.d.ts").unwrap().contains("declare var Talk: any"));

    // the same dialog changes and removes them
    let mut rows = services(&mut main, &host);
    assert_eq!(rows.iter().filter(|r| r["on"] == true).count(), 2);
    // the other version can be added too
    let others: Vec<_> = rows.iter().filter(|r| r["id"] == "drive" && r["on"] == false).collect();
    assert_eq!((others.len(), &others[0]["versions"]), (1, &json!(["v2"])));
    row_of(&mut rows, "Talk")["on"] = json!(false);
    row_of(&mut rows, "Drive")["version"] = json!("v2");
    assert_eq!(sent(&mut main, &host, "services", "save-services", json!({ "services": rows }))["op"], "close");
    assert_eq!(found(&host), ["Drive drive v2"]);
    assert!(!library(&host, ".services.d.ts").unwrap().contains("Talk"));
}

#[test]
fn unknown_services_of_the_manifest_are_kept() {
    let host = host();
    let mut main = unlisted(&host);
    let text = r#"{"dependencies":{"enabledAdvancedServices":[{"userSymbol":"Old","version":"v3","serviceId":"analytics"}]}}"#;
    host.add_file("appsscript.json", text);
    let mut rows = services(&mut main, &host);
    let old = rows.last().unwrap();
    assert_eq!((&old["title"], &old["on"], &old["versions"]), (&json!("analytics"), &json!(true), &json!(["v3"])));
    assert_eq!(sent(&mut main, &host, "services", "save-services", json!({ "services": rows }))["op"], "close");
    assert_eq!(read(&host, "appsscript.json").unwrap(), text);
    row_of(&mut rows, "Sheets")["on"] = json!(true);
    sent(&mut main, &host, "services", "save-services", json!({ "services": rows }));
    assert_eq!(crate::versions::parse_services(&read(&host, "appsscript.json").unwrap()).len(), 2);
}

#[test]
fn advanced_services_need_a_manifest_that_may_be_written() {
    let capabilities: Vec<&str> = CAPABILITIES.into_iter().filter(|c| *c != "project.write").collect();
    let host = host_with(&capabilities);
    let mut main = Main::default();
    run(&mut main, &host, "advanced-services", None);
    assert!(said(&host, "Apps Script", "The project has no appsscript.json."));
    host.add_file("appsscript.json", EMPTY);
    let mut rows = services(&mut main, &host);
    row_of(&mut rows, "Docs")["on"] = json!(true);
    let answer = sent(&mut main, &host, "services", "save-services", json!({ "services": rows }));
    assert!(answer["text"].as_str().unwrap().starts_with("Allow the plugin to write project files"));
}

#[test]
fn a_service_that_is_not_enabled_has_a_fix() {
    let host = host();
    let mut main = unlisted(&host);
    let text = "Drive.Files.list()\n// noinspection AppsScriptMissingAdvancedService\nSheets.Spreadsheets.get('a')";
    let path = open(&mut main, &host, "Kode.js", text);
    let messages = |h: &MockHost| -> Vec<String> {
        h.diagnostics().get(&path).into_iter().flatten().map(|d| d.message.clone()).collect()
    };
    assert_eq!(messages(&host), ["Advanced service 'Drive' (Drive API) is not enabled in appsscript.json"]);
    let actions = main.code_actions(&host.provider_document().unwrap(), Range::default());
    let fix = actions.iter().find(|a| a.title == "Enable Drive API v3 in appsscript.json").unwrap();
    assert_eq!(fix.edits[0].0, format!("{ROOT}/appsscript.json"));

    let mut rows = services(&mut main, &host);
    row_of(&mut rows, "Drive")["on"] = json!(true);
    sent(&mut main, &host, "services", "save-services", json!({ "services": rows }));
    assert_eq!(messages(&host), Vec::<String>::new());
    // while the manifest isn't JSON, what it said before still counts
    host.add_file("appsscript.json", "{");
    let data = json!({ "project": ROOT, "created": [], "modified": ["appsscript.json"], "removed": [] }).to_string();
    event(&mut main, &host, Event::from_other("files-changed".into(), data));
    assert_eq!(messages(&host), Vec::<String>::new());
}
