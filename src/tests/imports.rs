use super::{Fixture, apply};
use crate::imports;

const INSPECTION: &str = "class Storage {}
const MAX_RETRY = 3
/** @return {Storage} */
function initStorage(storage) { return new Storage() }
function response(body) { return initStorage(MAX_RETRY) }";

const CROSS_FILE: &str = "function initStorage(storage) { return storage }
function response(body) { return initStorage(body) }
function getFileIdByName(name) { return name }
const
  PasteNormal = 'PASTE_NORMAL',
  longMonths = []";

fn messages(f: &Fixture, text: &str) -> Vec<String> {
    f.check(text, |w| imports::diagnostics(w).into_iter().map(|d| d.message).collect())
}

fn missing(f: &Fixture, text: &str) -> Vec<String> {
    messages(f, text).into_iter().filter(|m| m.contains("not imported")).collect()
}

fn error(kind: &str, name: &str) -> String {
    format!("{kind} '{name}' is not imported from library MASTER")
}

const NONE: Vec<String> = Vec::new();

#[test]
fn missing_imports_are_errors() {
    let text = "function run() {
  initStorage({})
  const obj = { response }
  return new Storage(MAX_RETRY, obj)
}";
    let expected = [
        error("Function", "initStorage"),
        error("Function", "response"),
        error("Class", "Storage"),
        error("Constant", "MAX_RETRY"),
    ];
    assert_eq!(missing(&Fixture::master(INSPECTION), text), expected);
}

#[test]
fn imported_qualified_and_local_names_are_not_reported() {
    let text = "const { initStorage, MAX_RETRY: retry } = MASTER
/**
 * @param {Storage} store
 * @param {Function} response
 */
function run(store, response) {
  const MAX_RETRY = retry
  const obj = { response: 1, initStorage }
  if (typeof Storage === 'undefined') return obj.response
  return response(initStorage(MAX_RETRY), MASTER.response(1))
}";
    assert_eq!(messages(&Fixture::master(INSPECTION), text), NONE);
}

#[test]
fn an_aliased_import_does_not_cover_the_original_name() {
    let text = "const { response: send } = MASTER\nsend(1)\nresponse(1)";
    assert_eq!(missing(&Fixture::master(INSPECTION), text), [error("Function", "response")]);
}

#[test]
fn globals_of_other_project_files_are_not_reported() {
    let f = Fixture::master(INSPECTION)
        .with("Imports.js", "const { response } = MASTER\nfunction initStorage() {}\nconst MAX_RETRY = 5");
    assert_eq!(missing(&f, "response(1)\ninitStorage(MAX_RETRY)"), NONE);
}

#[test]
fn nested_declarations_of_other_project_files_do_not_count() {
    let f = Fixture::master(INSPECTION)
        .with("Other.js", "function other() {\n  const MAX_RETRY = 5\n  function response() {}\n}");
    assert_eq!(missing(&f, "response(MAX_RETRY)"), [error("Function", "response"), error("Constant", "MAX_RETRY")]);
}

#[test]
fn library_sources_are_not_reported() {
    let f = Fixture::master(INSPECTION);
    let own = super::file("/lib/master.js", INSPECTION);
    assert!(imports::diagnostics(f.world(&own)).is_empty());
}

#[test]
fn assignment_targets_are_not_reported() {
    assert_eq!(missing(&Fixture::master(INSPECTION), "response = 1"), NONE);
}

fn fixed(before: &str) -> String {
    Fixture::master(INSPECTION).check(before, |w| {
        assert!(imports::missing(w).iter().any(|m| m.name == "response"), "{before}");
        apply(before, &[imports::add(w.file, "MASTER", "response")])
    })
}

#[test]
fn the_fix_creates_or_extends_the_import() {
    let cases = [
        ("response(1)", "const { response } = MASTER\n\nresponse(1)"),
        ("response(1);", "const { response } = MASTER;\n\nresponse(1);"),
        (
            "const { initStorage } = MASTER\ninitStorage(response(1))",
            "const { initStorage, response } = MASTER\ninitStorage(response(1))",
        ),
        (
            "const { response: send, ...rest } = MASTER\nresponse(send, rest)",
            "const { response: send, response, ...rest } = MASTER\nresponse(send, rest)",
        ),
        ("const {} = MASTER\nresponse()", "const { response } = MASTER\nresponse()"),
        (
            "const {\n  a,\n  b,\n} = MASTER\nresponse()",
            "const {\n  a,\n  b,\n  response,\n} = MASTER\nresponse()",
        ),
        ("const {\n  a\n} = MASTER\nresponse()", "const {\n  a,\n  response\n} = MASTER\nresponse()"),
        (
            "/* Licence */\n\n/** Doc */\nfunction f() { response() }",
            "/* Licence */\n\nconst { response } = MASTER\n\n/** Doc */\nfunction f() { response() }",
        ),
        (
            "/** Doc */\nfunction f() { response() }",
            "const { response } = MASTER\n\n/** Doc */\nfunction f() { response() }",
        ),
        ("'use strict'\nresponse()", "'use strict'\n\nconst { response } = MASTER\nresponse()"),
        (
            "const { a } = OTHER\nresponse()",
            "const { a } = OTHER\nconst { response } = MASTER\nresponse()",
        ),
    ];
    for (before, after) in cases {
        assert_eq!(fixed(before), after);
    }
}

fn optimized(f: &Fixture, before: &str) -> (String, String) {
    f.check(before, |w| {
        let done = imports::optimize(w);
        (apply(before, &done.edits), done.message())
    })
}

#[test]
fn optimizing_removes_unused_merges_and_sorts() {
    let source = format!("{CROSS_FILE}\nfunction getPayload(e) {{}}");
    let before = "const { response, initStorage, getPayload } = MASTER
const { response } = MASTER

const storage = initStorage({})
function run() {
  return response(storage)
}";
    let after = "const { initStorage, response } = MASTER

const storage = initStorage({})
function run() {
  return response(storage)
}";
    let (text, message) = optimized(&Fixture::master(&source), before);
    assert_eq!(text, after);
    assert_eq!(message, "Removed 1 unused Apps Script import, merged 1 Apps Script import statement");
}

#[test]
fn optimizing_deletes_an_unused_statement() {
    let rest = "function run() {\n  return 42\n}";
    let before = format!("const {{ initStorage, response }} = MASTER\n\n{rest}");
    assert_eq!(optimized(&Fixture::master(CROSS_FILE), &before).0, rest);
}

#[test]
fn optimizing_keeps_the_format() {
    let before = "const {\n  response,\n  initStorage: init,\n} = MASTER;\nresponse(init);\n";
    let after = "const {\n  initStorage: init,\n  response,\n} = MASTER;\nresponse(init);\n";
    let (text, message) = optimized(&Fixture::master(CROSS_FILE), before);
    assert_eq!((text.as_str(), message.as_str()), (after, "Sorted Apps Script imports"));
    let with_rest = "const { response, ...rest } = MASTER\n";
    assert_eq!(optimized(&Fixture::master(CROSS_FILE), with_rest).0, with_rest);
}

fn check_optimize(other: &str, before: &str, after: &str) {
    assert_eq!(optimized(&Fixture::master(CROSS_FILE).with("Other.js", other), before).0, after);
}

#[test]
fn imports_used_in_other_files_are_kept() {
    check_optimize(
        "function run() {\n  return response(1)\n}",
        "const { response, initStorage } = MASTER\n",
        "const { response } = MASTER\n",
    );
    let alias = "const { initStorage, response: send } = MASTER\n";
    check_optimize("function run() {\n  return { send, initStorage }\n}", alias, alias);
}

#[test]
fn unrelated_same_names_in_other_files_do_not_count() {
    check_optimize(
        "// response\nfunction run(response) {\n  return response(MASTER.initStorage('initStorage'))\n}",
        "const { initStorage, response } = MASTER\n",
        "",
    );
    check_optimize("const { response } = MASTER\nresponse(1)", "const { response } = MASTER\n", "");
}

#[test]
fn unused_is_reported_only_if_no_file_uses_it() {
    let f = Fixture::master(CROSS_FILE)
        .with("Other.js", "function run() {\n  return send(response(1))\n}\nrun()");
    assert_eq!(messages(&f, "const { response, response: send } = MASTER\n"), NONE);
    let alone = "const { response: send } = MASTER\n";
    assert_eq!(messages(&Fixture::master(CROSS_FILE), alone), ["Unused constant send"]);

    let nested = "function run() {
  [1].forEach(n => {
    request.copyPaste({ pasteType: PasteNormal })
    return getFileIdByName(longMonths.get(n))
  })
}
run()";
    let f = Fixture::master(CROSS_FILE).with("Other.js", nested);
    assert_eq!(messages(&f, "const { getFileIdByName, longMonths, PasteNormal } = MASTER\n"), NONE);
    assert_eq!(messages(&f, "const { initStorage } = MASTER\n"), ["Unused constant initStorage"]);
}
