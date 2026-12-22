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
            "const {\n  a,\n  b,\n  response\n} = MASTER\nresponse()",
        ),
        ("const {\n  a\n} = MASTER\nresponse()", "const {\n  a,\n  response\n} = MASTER\nresponse()"),
        (
            "/* Licence */\n\n/** Doc */\nfunction f() { response() }",
            "/* Licence */\nconst { response } = MASTER\n\n/** Doc */\nfunction f() { response() }",
        ),
        (
            "/** Doc */\nfunction f() { response() }",
            "const { response } = MASTER\n\n/** Doc */\nfunction f() { response() }",
        ),
        ("'use strict'\nresponse()", "'use strict'\nconst { response } = MASTER\n\nresponse()"),
        ("'use strict';\nresponse()", "'use strict';\nconst { response } = MASTER\n\nresponse()"),
        ("// a\n'use strict'\n// b\n\nresponse()", "// a\n'use strict'\n// b\nconst { response } = MASTER\n\nresponse()"),
        ("// note\nresponse(1)", "// note\nconst { response } = MASTER\n\nresponse(1)"),
        ("/** Doc */\n\nresponse()", "const { response } = MASTER\n\n/** Doc */\n\nresponse()"),
        (
            "/** File */\n\n/** Doc */\nfunction f() { response() }",
            "/** File */\nconst { response } = MASTER\n\n/** Doc */\nfunction f() { response() }",
        ),
        ("\nresponse()", "const { response } = MASTER\n\nresponse()"),
        (
            "const x = 1\nconst { a } = OTHER\nresponse()",
            "const { response } = MASTER\n\nconst x = 1\nconst { a } = OTHER\nresponse()",
        ),
        (
            "const { a } = foo.bar // c\n// d\nconst { b } = OTHER\nresponse()",
            "const { a } = foo.bar // c\n// d\nconst { b } = OTHER\nconst { response } = MASTER\nresponse()",
        ),
        (
            "const { a,\n  b, c } = MASTER\nresponse()",
            "const { a,\n  b, c,\n  response } = MASTER\nresponse()",
        ),
        ("foo();\nfunction f() { response() }", "const { response } = MASTER;\n\nfoo();\nfunction f() { response() }"),
        ("function f() { a(); response(); }", "const { response } = MASTER\n\nfunction f() { a(); response(); }"),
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

// What follows was read off the original plugin, run on the same code.

const KINDS: &str = "function initStorage(storage) {}
function response(body) {}
function flip(side) {}
function paste(type) {}
class Storage {}
var PasteNormal = 'PASTE_NORMAL'
const { fromPattern } = something, [fromArray] = something
const Klass = class {}
var twice = 1
function twice(z) {}
class Later {}
function Later(z) {}
function Date() {}
function Logger() {}";

#[test]
fn kinds_of_library_names() {
    let text = "Klass\nfromPattern\nfromArray\ntwice\nLater\nnew Date()";
    let expected = [
        error("Constant", "Klass"),
        error("Constant", "fromPattern"),
        error("Constant", "fromArray"),
        error("Function", "twice"),
        error("Class", "Later"),
    ];
    assert_eq!(missing(&Fixture::master(KINDS), text), expected);
}

#[test]
fn names_of_the_runtime_need_no_import() {
    let f = Fixture::master(KINDS);
    assert_eq!(missing(&f, "Logger.log(1)"), [error("Function", "Logger")]);
    assert_eq!(missing(&f.with_types("declare var Logger: any"), "Logger.log(1)"), NONE);
}

#[test]
fn only_assignments_declare_a_name() {
    let f = Fixture::master(KINDS);
    for text in ["response += 1", "for (response in xs) {}", "response = 1\nresponse()"] {
        assert_eq!(missing(&f, text), NONE, "{text}");
    }
    for text in ["response++", "for (response of xs) {}", "[response] = xs", "function f() { response = 1 }\nresponse()"] {
        assert_eq!(missing(&f, text), [error("Function", "response")], "{text}");
    }
}

#[test]
fn a_source_of_one_library_may_miss_another() {
    let mut f = Fixture::master(KINDS);
    let other = vec![super::file("/other/a.js", "function other() {}")];
    f.libraries.push(std::rc::Rc::new(crate::model::Library::new("OTHER", other)));
    let own = super::file("/other/a.js", "function other() { response(other()) }");
    let found: Vec<String> = imports::missing(f.world(&own)).into_iter().map(|m| m.name).collect();
    assert_eq!(found, ["response"]);
}

#[test]
fn declarations_of_a_library_may_have_more_than_its_name() {
    let dts = "declare global {\n  const MASTER: typeof globalThis\n}\nexport function fromDts(a: string): void";
    let library = crate::model::Library::new("MASTER", vec![super::file("/lib/index.d.ts", dts)]);
    assert_eq!(library.symbols.keys().collect::<Vec<_>>(), ["fromDts"]);
}

#[test]
fn unused_names_in_patterns_and_other_declarations() {
    let f = Fixture::master(KINDS);
    let text = "const { paste: { nested }, flip: [el] } = MASTER\nlet { response } = MASTER";
    assert_eq!(messages(&f, text), ["Unused constant nested", "Unused constant el", "Unused variable response"]);
}

#[test]
fn optimizing_like_the_original() {
    let f = Fixture::master(KINDS);
    let cases = [
        // JSDoc uses classes, but not constants
        (
            "const { Storage, PasteNormal, flip } = MASTER\n/** @param {Storage|PasteNormal} s */\nfunction f(s) {}",
            "const { Storage } = MASTER\n/** @param {Storage|PasteNormal} s */\nfunction f(s) {}",
        ),
        ("const { response } = MASTER\nresponse = 1", "const { response } = MASTER\nresponse = 1"),
        ("const {response,flip}=MASTER\nresponse(flip)", "const { flip, response } = MASTER\nresponse(flip)"),
        (
            "const { [key]: x, response: { b }, flip: [c], paste = 1 } = MASTER\npaste(x)",
            "const { [key]: x, paste = 1 } = MASTER\npaste(x)",
        ),
        (
            "const {\n  response,\n  flip } = MASTER\nresponse(flip)",
            "const {\n  flip,\n  response\n} = MASTER\nresponse(flip)",
        ),
        (
            "const { response,\n  flip,\n} = MASTER;\nresponse(flip)",
            "const {\nflip,\nresponse,\n} = MASTER;\nresponse(flip)",
        ),
        (
            "const { response } = MASTER\nvar { flip } = MASTER\nconst { paste } = MASTER\npaste(flip(response))",
            "const { paste, response } = MASTER\nvar { flip } = MASTER\npaste(flip(response))",
        ),
        ("const { response } = MASTER\n\n\nconst { flip } = MASTER\n\nconst a = 1", "\n\nconst a = 1"),
        ("const { response } = MASTER // why\nconst a = 1", " // why\nconst a = 1"),
        ("const { response: b, flip: a } = MASTER\na(b)", "const { flip: a, response: b } = MASTER\na(b)"),
    ];
    for (before, after) in cases {
        assert_eq!(optimized(&f, before).0, after);
    }
}
