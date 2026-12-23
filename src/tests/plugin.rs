use openidea_plugin::mock::MockHost;
use openidea_plugin::providers::Providers;
use openidea_plugin::language_features::LanguageFeatures;
use openidea_plugin::ProcessOutput;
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
    for answer in [name, "add", "folder", folder] {
        host.answer_next_prompt(Some(&[answer]));
    }
    run(main, host, "configure", None);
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
    for answer in ["MASTER", "rename", "@types/google-apps-script", "MAIN"] {
        host.answer_next_prompt(Some(&[answer]));
    }
    run(&mut main, &host, "configure", None);
    assert!(host.status_items()["environment"].tooltip.as_ref().unwrap().contains("Active: @types/google-apps-script (from node_modules), MAIN"));
    for answer in ["MAIN", "remove", "true"] {
        host.answer_next_prompt(Some(&[answer]));
    }
    run(&mut main, &host, "configure", None);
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
    assert_eq!(host.status_items()["environment"].text, "GAS: OFF");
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
    for answer in ["MASTER", "remove", "true"] {
        host.answer_next_prompt(Some(&[answer]));
    }
    run(&mut main, &host, "configure", None);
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
