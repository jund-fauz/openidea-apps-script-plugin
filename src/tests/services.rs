use std::collections::BTreeSet;

use super::{Fixture, file};
use crate::services::{APIS, Service, api_of, declarations, diagnostics, problem, retyped};
use crate::typings::BUNDLED;
use crate::versions::{ServiceChange, parse_services, with_services};

fn service(symbol: &str, id: &str, version: &str) -> Service {
    Service { symbol: symbol.into(), id: id.into(), version: version.into() }
}

fn manifest(entries: &str) -> String {
    format!("{{\n  \"timeZone\": \"Asia/Jakarta\",\n  \"dependencies\": {{\n    \"enabledAdvancedServices\": [{entries}]\n  }}\n}}")
}

fn entry(symbol: &str, version: &str, id: &str) -> String {
    format!(
        "{{\n        \"userSymbol\": \"{symbol}\",\n        \"version\": \"{version}\",\n        \"serviceId\": \"{id}\"\n      }}"
    )
}

fn list(entries: &[String]) -> String {
    manifest(&format!("\n      {}\n    ", entries.join(",\n      ")))
}

fn put(from: Option<&str>, to: Option<Service>) -> ServiceChange {
    (from.map(str::to_owned), to)
}

#[test]
fn services_are_added_changed_and_removed() {
    let (drive, sheets, docs) = (entry("Drive", "v3", "drive"), entry("Sheets", "v4", "sheets"), entry("Docs", "v1", "docs"));
    let all = list(&[drive.clone(), sheets.clone(), docs.clone()]);
    let change = |text: &str, changes: &[ServiceChange]| with_services(text, changes).unwrap();
    let add = |s: &Service| put(None, Some(s.clone()));
    let new = service("Docs", "docs", "v1");
    assert_eq!(change(&list(&[drive.clone(), sheets.clone()]), &[add(&new)]), all);
    let first = change("{\n  \"timeZone\": \"Asia/Jakarta\"\n}", &[add(&service("Drive", "drive", "v3"))]);
    assert_eq!(first, list(std::slice::from_ref(&drive)));

    assert_eq!(change(&all, &[put(Some("Drive"), None)]), list(&[sheets.clone(), docs.clone()]));
    assert_eq!(change(&all, &[put(Some("Sheets"), None)]), list(&[drive.clone(), docs.clone()]));
    assert_eq!(change(&all, &[put(Some("Docs"), None)]), list(&[drive.clone(), sheets.clone()]));
    let gone = [put(Some("Drive"), None), put(Some("Docs"), None), put(Some("Sheets"), None)];
    assert_eq!(change(&all, &gone), manifest(""));
    assert_eq!(change(&manifest(""), &[add(&new)]), list(std::slice::from_ref(&docs)));

    // everything at once
    let old_drive = service("DriveV2", "drive", "v2");
    let changes = [put(Some("Sheets"), None), put(Some("Drive"), Some(old_drive)), add(&service("Chat", "chat", "v1"))];
    let wanted = [entry("DriveV2", "v2", "drive"), docs.clone(), entry("Chat", "v1", "chat")];
    assert_eq!(change(&all, &changes), list(&wanted));
    // names can be swapped, and one that is removed can be used again
    let swap = [put(Some("Drive"), Some(service("Sheets", "drive", "v3"))), put(Some("Sheets"), Some(service("Drive", "sheets", "v4")))];
    assert_eq!(change(&all, &swap), list(&[entry("Sheets", "v3", "drive"), entry("Drive", "v4", "sheets"), docs]));
    let reused = change(&all, &[put(Some("Drive"), None), add(&service("Drive", "drivelabels", "v2"))]);
    assert_eq!(parse_services(&reused).last(), Some(&service("Drive", "drivelabels", "v2")));

    assert_eq!(with_services(&all, &[put(Some("Gmail"), None)]), None);
    assert_eq!(with_services("{", &[add(&new)]), None);
}

#[test]
fn services_on_one_line_stay_there() {
    let text = r#"{"dependencies":{"enabledAdvancedServices":[{"userSymbol":"Drive","version":"v3","serviceId":"drive"},{"userSymbol":"Docs","version":"v1","serviceId":"docs"}]}}"#;
    let without = with_services(text, &[put(Some("Drive"), None)]).unwrap();
    assert_eq!(without, r#"{"dependencies":{"enabledAdvancedServices":[{"userSymbol":"Docs","version":"v1","serviceId":"docs"}]}}"#);
    let with = with_services(&without, &[put(None, Some(service("Chat", "chat", "v1")))]).unwrap();
    assert_eq!(parse_services(&with), [service("Docs", "docs", "v1"), service("Chat", "chat", "v1")]);
    assert!(!with.contains('\n'));
}

#[test]
fn the_list_of_apis_is_consistent() {
    let symbols: BTreeSet<_> = APIS.iter().map(|a| a.symbol).collect();
    assert_eq!(symbols.len(), APIS.len());
    for api in &APIS {
        assert!(crate::environment::is_identifier(api.symbol), "{}", api.symbol);
        assert!(api.versions.contains(&api.default), "{}", api.symbol);
        assert!(std::ptr::eq(api_of(&service("X", api.id, "")).unwrap(), api), "{}", api.symbol);
    }
}

#[test]
fn names_are_checked() {
    let of = |symbols: &[&str]| symbols.iter().map(|s| service(s, "drive", "v3")).collect::<Vec<_>>();
    assert_eq!(problem(&of(&["Drive", "Docs"]), &["MASTER".into()]), None);
    assert!(problem(&of(&["my drive"]), &[]).unwrap().contains("not a JavaScript name"));
    assert!(problem(&of(&["Drive", "Drive"]), &[]).unwrap().contains("used twice"));
    assert!(problem(&of(&["MASTER"]), &["MASTER".into()]).unwrap().contains("used twice"));
}

#[test]
fn services_without_types_are_declared() {
    let types = [file("/types.d.ts", BUNDLED)];
    let declared = |services: &[Service]| {
        let text = declarations(services, &types);
        text.lines().skip(1).map(str::to_owned).collect::<Vec<_>>()
    };
    assert!(declared(&[service("Drive", "drive", "v3"), service("Sheets", "sheets", "v4")]).is_empty());
    assert_eq!(
        declared(&[
            service("Chat", "chat", "v1"),
            service("MyDrive", "drive", "v3"),
            service("OldLabels", "drivelabels", "v2"),
            service("YouTubeContentId", "youtubePartner", "v1"),
            service("not a name", "drive", "v3"),
        ]),
        [
            "declare var Chat: any;",
            "declare var MyDrive: GoogleAppsScript.Drive;",
            "declare var OldLabels: any;",
            "declare var YouTubeContentId: GoogleAppsScript.YoutubePartner;",
        ]
    );
}

#[test]
fn services_have_the_types_of_their_version() {
    let types = [file("/types.d.ts", BUNDLED)];
    let of = |symbol: &str, id: &str, version: &str| retyped(&[service(symbol, id, version)], &types).remove(symbol);
    for api in &APIS {
        assert_eq!(of(api.symbol, api.id, api.default), None, "{}", api.symbol);
    }
    assert_eq!(of("AdminReports", "admin", "reports_v1"), None);
    assert_eq!(of("AdminDirectory", "admin", "reports_v1").as_deref(), Some("GoogleAppsScript.AdminReports"));
    assert_eq!(of("Drive", "drive", "v2").as_deref(), Some("GoogleAppsScript.Drive_v2"));
    assert_eq!(of("Drive", "drivelabels", "v2").as_deref(), Some("any"));
    assert_eq!(of("Sheets", "sheets", ""), None);
}

#[test]
fn services_that_are_not_enabled_are_reported() {
    let lines = |fixture: &Fixture, text: &str, enabled: &[Service]| {
        fixture.check(text, |w| diagnostics(w, enabled).iter().map(|d| d.range.start.line).collect::<Vec<_>>())
    };
    let fixture = Fixture::master("class Tasks {}\nvar other = 1").with("Other.js", "const Docs = { a: 1 }");
    let text = "Drive.Files.list()\nfunction f() { return Chat?.Spaces }\nAdminReports.Activities.list()\nDriveApp.getFiles()";
    assert_eq!(lines(&fixture, text, &[]), [0, 1, 2]);
    assert_eq!(lines(&fixture, text, &[service("Drive", "drive", "v3"), service("Chat", "chat", "v1")]), [2]);
    // the names of the project and its libraries, and what only mentions one
    let own = "Docs.a\nTasks.b\nfunction f(Sheets) { Sheets.c }\nPeople = {}\nPeople.d\ntypeof Gmail\nfoo.Calendar.e\nx[Slides]";
    assert_eq!(lines(&fixture, own, &[]), [0_u32; 0]);
}
