use openidea_plugin::{Position, Severity};

use crate::typecheck::{Checker, parts};
use crate::services::Service;
use crate::versions::parse_services;

const PATH: &str = "/work/script/Kode.js";

fn answer(checker: &mut Checker, text: &str, start: usize, end: usize) {
    checker.waits_for(7, PATH, text);
    let line = format!(r#"{{"id":7,"diagnostics":[{{"start":{start},"end":{end},"code":2304,"message":"no"}}]}}"#);
    assert_eq!(checker.read(&line), Ok(true));
}

fn places(checker: &Checker, text: &str) -> Vec<(Position, Position)> {
    checker.diagnostics(PATH, text).into_iter().map(|d| (d.range.start, d.range.end)).collect()
}

fn at(line: u32, character: u32) -> Position {
    Position { line, character }
}

#[test]
fn answers_become_problems() {
    let mut checker = Checker::default();
    assert!(!checker.is_active() && checker.needs(PATH, "x"));
    // offsets count UTF-16 units
    let text = "// 😀\r\nmissing()";
    answer(&mut checker, text, 7, 14);
    assert!(checker.is_active() && !checker.is_waiting() && !checker.needs(PATH, text));
    assert_eq!(places(&checker, text), [(at(1, 0), at(1, 7))]);
    assert_eq!(checker.diagnostics(PATH, text)[0].code.as_deref(), Some("TS2304"));
    checker.changed();
    assert!(checker.needs(PATH, text));
}

#[test]
fn warnings_are_not_errors() {
    let mut checker = Checker::default();
    checker.waits_for(1, PATH, "f(a, b)");
    let line = r#"{"id":1,"diagnostics":[{"start":2,"end":3,"code":2345,"message":"no"},{"start":5,"end":6,"code":2345,"message":"cast","warning":true}]}"#;
    assert_eq!(checker.read(line), Ok(true));
    let found: Vec<_> = checker.diagnostics(PATH, "f(a, b)").into_iter().map(|d| d.severity).collect();
    assert_eq!(found, [Severity::Error, Severity::Warning]);
}

#[test]
fn problems_move_with_what_is_typed() {
    let mut checker = Checker::default();
    answer(&mut checker, "a()\nmissing()\nb()", 4, 11);
    assert_eq!(places(&checker, "a(1)\n\nmissing()\nb()"), [(at(2, 0), at(2, 7))]);
    assert_eq!(places(&checker, "a()\nmissing()\nb(1)"), [(at(1, 0), at(1, 7))]);
    // the name itself is changed
    assert_eq!(places(&checker, "a()\nmissin()\nb()"), []);
    assert_eq!(places(&checker, ""), []);
}

#[test]
fn other_lines_and_old_answers_are_ignored() {
    let _host = openidea_plugin::mock::MockHost::install();
    let mut checker = Checker::default();
    checker.waits_for(2, PATH, "x");
    assert_eq!(checker.read("started: node"), Ok(false));
    assert_eq!(checker.read(r#"{"id":1,"diagnostics":[]}"#), Ok(false));
    assert!(checker.is_waiting());
    assert_eq!(checker.read(r#"{"id":2,"error":"broken"}"#), Ok(true));
    // it isn't asked again, and the plugin's own checks stay on
    assert!(!checker.is_active() && !checker.needs(PATH, "x"));
    assert_eq!(checker.read(r#"{"fatal":"no TypeScript"}"#), Err("no TypeScript".into()));
}

#[test]
fn it_gives_up_after_three_failures() {
    let _host = openidea_plugin::mock::MockHost::install();
    let mut checker = Checker::default();
    assert_eq!(checker.stop("a".into()), None);
    assert_eq!(checker.stop("b".into()), None);
    assert_eq!(checker.stop("c".into()), Some("c".into()));
    assert!(!checker.needs(PATH, "x"));
    checker.retry();
    assert!(checker.needs(PATH, "x"));
}

#[test]
fn long_requests_are_cut_at_characters() {
    assert_eq!(parts("aé😀b", 4), ["aé", "😀", "b"]);
    assert_eq!(parts("", 4), Vec::<&str>::new());
}

#[test]
fn services_of_the_manifest() {
    let text = r#"{"dependencies":{"enabledAdvancedServices":[{"userSymbol":"Sheets","serviceId":"sheets"}]}}"#;
    let sheets = Service { symbol: "Sheets".into(), id: "sheets".into(), version: String::new() };
    assert_eq!(parse_services(text), [sheets]);
    assert!(parse_services("{").is_empty());
}
