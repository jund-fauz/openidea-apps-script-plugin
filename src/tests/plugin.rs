use openidea_plugin::mock::MockHost;
use openidea_plugin::providers::Providers;
use openidea_plugin::language_features::LanguageFeatures;
use openidea_plugin::{ContextValue, Event, NotificationLevel, Plugin, Position, Range, StatusMenuEntry};

use crate::plugin::Main;

const ROOT: &str = "/work/script";
const LIB: &str = "/work/master";
const CAPABILITIES: [&str; 6] =
    ["project.read", "editor.read", "storage", "events", "editor.write", "project.write"];
const TYPES: &str = "node_modules/@types/google-apps-script";
const COMMANDS: [&str; 11] = [
    "enable", "disable", "manage", "import-library", "configure", "create-jsconfig", "optimize-imports",
    "toggle-library", "open-folder", "show-permissions", "show-settings",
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

/// Imports MASTER and enables the environment.
fn enabled(host: &MockHost) -> Main {
    let mut main = Main::default();
    for answer in ["MASTER", "folder", LIB] {
        host.answer_next_prompt(Some(&[answer]));
    }
    run(&mut main, host, "import-library", None);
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
    assert!(said(&host, "Apps Script Environment Enabled", "Active libraries: google-apps-script, MASTER"));
    let status = |h: &MockHost| h.status_items()["environment"].clone();
    assert_eq!(status(&host).text, "GAS: ON (2)");
    assert!(status(&host).tooltip.unwrap().contains("Active: google-apps-script, MASTER"));
    assert_eq!(host.context_keys()["enabled"], ContextValue::Flag(true));
    let menu = host.status_menu("environment");
    assert!(menu.iter().any(|e| matches!(e, StatusMenuEntry::Action { label, argument: Some(a), .. }
        if label == "✓ MASTER [auto]" && a == "MASTER")));

    run(&mut main, &host, "toggle-library", Some("MASTER"));
    assert_eq!(status(&host).text, "GAS: ON");
    run(&mut main, &host, "toggle-library", Some("MASTER"));
    run(&mut main, &host, "disable", None);
    assert!(said(&host, "Apps Script Environment Disabled", "Disabled libraries: google-apps-script, MASTER"));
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
    assert!(!lenses.is_empty() && lenses.iter().all(|l| l.range.start.line == 0), "{lenses:?}");
}

#[test]
fn a_new_instance_picks_up_where_the_last_one_stopped() {
    let host = host();
    drop(enabled(&host));
    let mut main = Main::default();
    main.activate(&host.context("internal-tools.apps-script")).unwrap();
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
    for answer in ["OTHER", "folder", "D:/elsewhere/lib"] {
        host.answer_next_prompt(Some(&[answer]));
    }
    run(&mut main, &host, "import-library", None);
    assert!(said(&host, "Apps Script library OTHER", "is not in an open project"));
    let action = host.notifications_with_actions().last().unwrap().actions[0].clone();
    run(&mut main, &host, &action.command, action.argument.as_deref());
    assert_eq!(host.opened_projects(), [("D:/elsewhere/lib".to_owned(), true)]);
}

#[test]
fn libraries_are_renamed_and_removed_everywhere() {
    let host = host();
    let mut main = enabled(&host);
    for answer in ["MASTER", "rename", "google-apps-script", "MAIN"] {
        host.answer_next_prompt(Some(&[answer]));
    }
    run(&mut main, &host, "configure", None);
    assert!(host.status_items()["environment"].tooltip.as_ref().unwrap().contains("Active: google-apps-script, MAIN"));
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
    assert!(name_problem("google-apps-script", None, &all).unwrap().contains("is reserved"));
    assert_eq!(name_problem("MASTER", None, &all).unwrap(), "A library named 'MASTER' is already configured.");
    assert!(name_problem("a b", None, &all).is_some());
    assert_eq!(name_problem("MASTER", Some("MASTER"), &all), None);
}

fn read(host: &MockHost, path: &str) -> Option<String> {
    let _ = host;
    openidea_plugin::host::project_of(ROOT)?.read_file(path).ok()
}

#[test]
fn jsconfig_is_only_written_after_a_yes() {
    let host = host();
    let mut main = enabled(&host);
    host.answer_next_prompt(None);
    run(&mut main, &host, "create-jsconfig", None);
    assert_eq!(read(&host, "jsconfig.json"), None);

    host.answer_next_prompt(Some(&["true"]));
    run(&mut main, &host, "create-jsconfig", None);
    let config: serde_json::Value = serde_json::from_str(&read(&host, "jsconfig.json").unwrap()).unwrap();
    let base = config["extends"].as_str().unwrap().to_owned();
    let generated = |name: &str| openidea_plugin::host::fs::read_file(name).unwrap();
    assert!(generated(&base).contains("MASTER.js"));
    let library = base.replace("base.json", "MASTER.js");
    assert!(generated(&library).contains("return { Box, response }"));

    // turning the environment off takes the types away
    run(&mut main, &host, "disable", None);
    assert!(!generated(&base).contains("MASTER.js"));
}

#[test]
fn types_come_with_the_plugin() {
    let host = MockHost::install().with_capabilities(&CAPABILITIES);
    host.set_declared_commands(&COMMANDS);
    host.set_project_root(Some(ROOT));
    let mut main = Main::default();
    run(&mut main, &host, "enable", None);
    // nothing is missing: the only offer is to connect the types to the editor
    assert!(titles(&host).iter().all(|(level, ..)| *level == NotificationLevel::Info));
    let action = host.notifications_with_actions().last().unwrap().actions[0].clone();
    host.answer_next_prompt(Some(&["true"]));
    run(&mut main, &host, &action.command, action.argument.as_deref());
    let config: serde_json::Value = serde_json::from_str(&read(&host, "jsconfig.json").unwrap()).unwrap();
    let base = config["extends"].as_str().unwrap().to_owned();
    let generated: serde_json::Value =
        serde_json::from_str(&openidea_plugin::host::fs::read_file(&base).unwrap()).unwrap();
    let name = crate::typings::BUNDLED_NAME;
    assert!(generated["files"].as_array().unwrap().iter().any(|f| f == name), "{generated}");
    let copy = format!("{}/{name}", base.rsplit_once('/').unwrap().0);
    assert!(openidea_plugin::host::fs::read_file(&copy).unwrap().contains("declare var SpreadsheetApp"));

    // once connected, there is nothing left to offer
    let offers = host.notifications_with_actions().len();
    run(&mut main, &host, "disable", None);
    run(&mut main, &host, "enable", None);
    assert_eq!(host.notifications_with_actions().len(), offers);
}

#[test]
fn an_existing_configuration_is_left_alone() {
    let host = host();
    let mut main = enabled(&host);
    host.add_file("tsconfig.json", "{}");
    run(&mut main, &host, "create-jsconfig", None);
    assert_eq!(read(&host, "tsconfig.json").unwrap(), "{}");
    assert_eq!(read(&host, "jsconfig.json"), None);
    assert!(said(&host, "Apps Script jsconfig.json", "\"extends\": "));
}

#[test]
fn without_the_permission_nothing_is_written() {
    let host = host_with(&CAPABILITIES[..5]);
    let mut main = enabled(&host);
    host.answer_next_prompt(Some(&["true"]));
    run(&mut main, &host, "create-jsconfig", None);
    assert_eq!(host.notifications_with_actions().last().unwrap().actions[0].command, "show-permissions");
    assert_eq!(read(&host, "jsconfig.json"), None);
}
