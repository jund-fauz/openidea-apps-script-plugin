use openidea_plugin::mock::MockHost;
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
const COMMANDS: [&str; 14] = [
    "enable", "disable", "manage", "import-library", "configure", "optimize-imports",
    "toggle-library", "open-folder", "show-permissions", "show-settings",
    "change-version", "set-up-clasp", "toggle-base", "retry-versions",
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

fn titles(host: &MockHost) -> Vec<(NotificationLevel, String, String)> {
    let plain = host.notifications().into_iter().map(|n| (n.level, n.title, n.body));
    let actions = host.notifications_with_actions().into_iter().map(|n| n.notification).map(|n| (n.level, n.title, n.body));
    plain.chain(actions).collect()
}

fn said(host: &MockHost, title: &str, body: &str) -> bool {
    titles(host).iter().any(|(_, t, b)| t == title && b.contains(body))
}

#[test]
fn the_environment_is_toggled_per_project() {
    let host = host();
    let mut main = enabled(&host);
    assert!(said(&host, "Apps Script Environment Enabled", "Active libraries: @types/google-apps-script (from node_modules), MASTER"));
    let status = |h: &MockHost| h.status_items()["environment"].clone();
    assert_eq!(status(&host).text, "GAS: ON (2)");
    assert!(status(&host).tooltip.unwrap().contains("Active: @types/google-apps-script (from node_modules), MASTER"));
    assert_eq!(host.context_keys()["enabled"], ContextValue::Flag(true));
    let menu = host.status_menu("environment");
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
    assert_eq!((set.lib, set.shared_globals), (vec!["ES2020".to_owned()], true));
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
    let text = |h: &MockHost| h.status_items()["environment"].text.clone();
    run(&mut main, &host, "toggle-base", None);
    assert_eq!(text(&host), "GAS: ON");
    assert!(host.status_items()["environment"].tooltip.as_ref().unwrap().ends_with("Active: MASTER"));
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
    host.status_menu("environment").iter().any(|e| matches!(e, StatusMenuEntry::Action { label, .. } if label.contains(text)))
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
    assert!(host.status_items()["environment"].tooltip.as_ref().unwrap().contains("MASTER v57"));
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
    let count = |h: &MockHost| h.notifications_with_actions().len();
    let shown = host.notifications_with_actions().last().unwrap().clone();
    assert!(shown.notification.body.starts_with("MASTER v57: clasp is not logged in. Until it can be downloaded"));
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
    let tooltip = host.status_items()["environment"].tooltip.clone().unwrap();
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
    let told = host.notifications().iter().filter(|n| n.title == "Apps Script types are not checked").count();
    assert_eq!(told, 1);
    assert!(said(&host, "Apps Script types are not checked", "not allowed to run Node.js"));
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
    assert_eq!(host.status_items()["environment"].text, "GAS: OFF");
    let answer = sent(&mut main, &host, "settings", "toggle", json!({ "rows": answer["dialog"]["rows"] }));
    assert_eq!(answer["dialog"]["project"]["active"], 2);
    assert_eq!(host.status_items()["environment"].text, "GAS: ON (2)");
}

#[test]
fn existing_libraries_are_imported_from_the_manifest() {
    let host = host();
    let mut main = Main::default();
    let import = |main: &mut Main, names: Value| sent(main, &host, "settings", "import", json!({ "names": names }));
    assert_eq!(import(&mut main, json!([]))["text"], "The project has no appsscript.json to import libraries from.");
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
    let told = |h: &MockHost| h.notifications().iter().filter(|n| n.title == "Apps Script types are not checked").count();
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
