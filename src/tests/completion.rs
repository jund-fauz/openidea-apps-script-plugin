use openidea_plugin::providers::{CompletionItem, CompletionList};
use openidea_plugin::text;

use super::checks::{request_text, requests};
use super::{Fixture, file};
use crate::completion::{Context, complete};

const LIBRARY: &str = "function initStorage(storage) { return storage }
function response(body) { return initStorage(body) }
function now() {}
const RESP_MAX = 3
class RespBox {}
/** @param {{ withLog?: boolean, withoutRetry?: boolean, batch?: number }} options */
function runWithOptions(options) {}";

/// Completes at `|`.
fn run(f: &Fixture, marked: &str, typed: bool) -> (String, CompletionList) {
    let caret = marked.rfind('|').expect("a caret");
    let text = format!("{}{}", &marked[..caret], &marked[caret + 1..]);
    let context =
        Context { path: "/project/Kode.js", project: &f.project, libraries: &f.libraries, types: &f.types, typed };
    let list = complete(&context, &text, caret);
    (text, list)
}

fn labels(f: &Fixture, marked: &str) -> Vec<String> {
    run(f, marked, false).1.items.into_iter().map(|i| i.label).collect()
}

/// Applies an item as the editor does, `$0` being the caret.
fn accept(text_before: &str, caret: usize, item: &CompletionItem) -> String {
    let word = text_before[..caret].rfind(|c: char| !c.is_alphanumeric() && c != '_').map_or(0, |i| i + 1);
    let at = |p| text::offset(text_before, p).unwrap();
    let (start, end) = item.replace.map_or((word, caret), |r| (at(r.start), at(r.end)));
    let mut out = text_before.to_owned();
    out.replace_range(start..end, &item.insert_text);
    for e in &item.additional_edits {
        assert!(at(e.range.end) <= start, "imports go above");
        out.replace_range(at(e.range.start)..at(e.range.end), &e.text);
    }
    out
}

fn accepted(f: &Fixture, marked: &str, label: &str) -> String {
    let (text, list) = run(f, marked, false);
    let item = list.items.iter().find(|i| i.label == label).unwrap_or_else(|| panic!("{label} in {marked}"));
    accept(&text, marked.rfind('|').unwrap(), item)
}

fn offers(f: &Fixture, marked: &str, label: &str) -> bool {
    labels(f, marked).iter().any(|l| l == label)
}

#[test]
fn missing_members_are_offered_with_their_import() {
    let f = Fixture::master(LIBRARY);
    for (text, name) in [("resp|", "response"), ("RESP_|", "RESP_MAX"), ("new Resp|", "RespBox"), ("x = |", "response")] {
        assert!(offers(&f, text, name), "{text}");
    }
    let (_, list) = run(&f, "resp|", false);
    let detail = |name: &str| list.items.iter().find(|i| i.label == name).unwrap().detail.clone().unwrap();
    assert_eq!(detail("response"), "(body)  (auto-import from MASTER)");
    assert_eq!(detail("RESP_MAX"), " = 3  (auto-import from MASTER)");
    // below what the server offers
    assert!(list.items.iter().all(|i| i.sort_text.as_deref().unwrap().starts_with('~')));
}

#[test]
fn names_in_scope_are_not_offered() {
    let f = Fixture::master(LIBRARY);
    for text in [
        "const { response } = MASTER\nresp|",
        "function f(response) { resp| }",
        "function f() {\n  const response = 1\n  return resp|\n}",
        "a.resp|",
        "const resp| = 1",
        "const { resp| } = MASTER",
        "function resp|() {}",
        "// resp|",
        "f('resp|')",
        "`resp|`",
        "const obj = { resp| }",
        "const obj = { a: 1, resp|: 2 }",
    ] {
        assert!(!offers(&f, text, "response"), "{text}");
    }
    assert!(offers(&f, "const { response: send } = MASTER\nresp|", "response"));
    assert!(offers(&f, "`${resp|}`", "response"));
    let f_imported = Fixture::master(LIBRARY).with("Other.js", "const { response } = MASTER");
    let list = run(&f_imported, "resp|", false).1;
    let found: Vec<_> = list.items.iter().filter(|i| i.label == "response").collect();
    assert!(found.len() == 1 && found[0].additional_edits.is_empty());
    let nested = "function g() {\n  const RESP_MAX = 1\n  function response() {}\n}";
    let f = Fixture::master(LIBRARY).with("Other.js", nested);
    assert!(offers(&f, "g|", "g") && !run(&f, "g|", true).1.items.iter().any(|i| i.label == "g"));
    assert!(offers(&f, "resp|", "response") && offers(&f, "RESP_|", "RESP_MAX"));
}

#[test]
fn accepting_inserts_the_import() {
    let f = Fixture::master(LIBRARY);
    assert_eq!(accepted(&f, "respon|", "response"), "const { response } = MASTER\n\nresponse($0)");
    assert_eq!(accepted(&f, "no|", "now"), "const { now } = MASTER\n\nnow()$0");
    assert_eq!(accepted(&f, "respon|(1)", "response"), "const { response } = MASTER\n\nresponse(1)");
    assert_eq!(
        accepted(&f, "const obj = { handler: initSt| }", "initStorage"),
        "const { initStorage } = MASTER\n\nconst obj = { handler: initStorage($0) }"
    );
    assert_eq!(
        accepted(&f, "const { now } = MASTER\nfoo(resp|", "response"),
        "const { now, response } = MASTER\nfoo(response($0)"
    );
}

#[test]
fn broken_code_still_completes() {
    let f = Fixture::master(LIBRARY);
    for text in ["const a = resp|\nconst b = 1", "const a = |", "if (resp|", "foo(1, |", "foo(((]resp|\nbar()"] {
        assert!(offers(&f, text, "response"), "{text}");
    }
}

#[test]
fn option_keys_are_not_buried_by_imports() {
    let f = Fixture::master(LIBRARY);
    let text = "const { runWithOptions } = MASTER\nrunWithOptions({ withLog: false, | })";
    assert_eq!(labels(&f, text), ["withoutRetry", "batch"]);
    // the language server knows them once the project has the configuration
    assert!(run(&f, text, true).1.items.is_empty());
}

#[test]
fn enum_values_inside_strings() {
    let f = Fixture::master(LIBRARY);
    let text = "/** @param {MergeAll|MergeVertically|MergeHorizontally} mergeType */
function merge(mergeType) { return mergeType }
merge('Merge|')";
    assert_eq!(labels(&f, text), ["MergeAll", "MergeVertically", "MergeHorizontally"]);
    assert!(accepted(&f, text, "MergeAll").ends_with("merge('MergeAll')"));
    assert!(labels(&f, "foo('Merge|')").is_empty());
}

fn request_keys(call: &str) -> Vec<String> {
    labels(&requests(), &request_text(call))
}

#[test]
fn keys_of_flattened_items() {
    for call in [
        "addRequests(prots.map(prot => ({ | })))",
        "addRequests(prots.map(prot => ({\n\n|\n})))",
        "addRequests(prots.map(prot => { return { | } }))",
        "addRequests(mlProts.map(prot => ({ | })))",
        "addRequests([{ | }])",
        "named('a', prots.map(prot => ({ | })))",
        "addRequests(prots.map(prot => ({ |addRange: {} })))",
    ] {
        assert_eq!(request_keys(call), ["addRange", "deleteRange"], "{call}");
    }
    assert_eq!(request_keys("addRequests(prots.map(prot => ({ deleteRange: { | } })))"), ["sheetId", "title"]);
    let inside = "addRequests(prots.map(prot => ({ addRange: { range: { she|etId: 1 } } })))";
    assert_eq!(request_keys(inside)[0], "sheetId");
}

#[test]
fn an_existing_key_is_replaced() {
    let text = request_text("addRequests(prots.map(prot => ({ d|ddRange: { sheetId: 1 } })))");
    let after = accepted(&requests(), &text, "deleteRange");
    assert!(after.contains("({ deleteRange: { sheetId: 1 } })"), "{after}");
}

#[test]
fn members_of_a_library_need_no_import() {
    let f = Fixture::master(LIBRARY);
    assert_eq!(accepted(&f, "MASTER.resp|", "response"), "MASTER.response");
    assert!(run(&f, "MASTER.resp|", true).1.items.is_empty());
    assert!(!offers(&f, "a.MASTER.resp|", "response"));
}

#[test]
fn library_sources_get_nothing() {
    let f = Fixture::master(LIBRARY);
    let own = file("/lib/master.js", "resp");
    let context = Context { path: &own.path, project: &f.project, libraries: &f.libraries, types: &[], typed: false };
    assert!(complete(&context, "resp", 4).items.is_empty());
}

// What follows was read off the original plugin, run on the same code.

#[test]
fn signatures_name_what_a_pattern_binds() {
    let f = Fixture::master(
        "function options({ a, b: { c }, d = 1 }, [e], ...rest) {}\nfunction empty({}) {}\nconst regex = /abc/, big = 10n, minus = -1",
    );
    let (_, list) = run(&f, "x|", false);
    let detail = |name: &str| list.items.iter().find(|i| i.label == name).unwrap().detail.clone().unwrap();
    assert_eq!(detail("options"), "(a, c, d, e, rest)  (auto-import from MASTER)");
    assert_eq!(detail("empty"), "()  (auto-import from MASTER)");
    assert_eq!(detail("regex"), " = /abc/  (auto-import from MASTER)");
    assert_eq!(detail("big"), " = 10n  (auto-import from MASTER)");
    assert_eq!(detail("minus"), "  (auto-import from MASTER)");
}

#[test]
fn defaults_in_patterns_get_no_import() {
    let f = Fixture::master(LIBRARY);
    assert!(!offers(&f, "const { a = resp|, b } = { a: 1 }", "response"));
    assert!(!offers(&f, "function f({ a = resp| }) {}", "response"));
}

#[test]
fn enum_values_wherever_the_type_is_declared() {
    let f = Fixture::master("/** @param {(On|Off)[]} o */\nfunction list(o) {}");
    for text in [
        "/** @type {On|Off} */\nlet v = 'On'\nv = 'O|'",
        "/** @param {On|Off} v */\nfunction f(v = 'O|') {}",
        "class Own {\n  /** @type {On|Off} */\n  mode = 'O|'\n}",
        "/** @param {On|Off} v */\nfunction f(...v) { return v.flat() }\nf('O|')",
    ] {
        assert_eq!(labels(&f, text), ["On", "Off"], "{text}");
    }
    assert!(labels(&f, "MASTER.list('O|')").is_empty());
}

#[test]
fn values_of_options_are_offered_with_their_import() {
    let f = Fixture::master(LIBRARY);
    assert!(offers(&f, "const obj = { handler: resp| }", "response"));
}

/// `tests/typescript.cjs` checks that the language server offers these.
#[test]
fn what_the_language_server_offers_is_not_offered_again() {
    let f = Fixture::master(LIBRARY);
    let typed = |text: &str| run(&f, text, true).1.items.into_iter().map(|i| i.label).collect::<Vec<_>>();
    for text in [
        "/** @param {On|Off} v */\nfunction f(v) {}\nf('|')",
        "/** @param {{mode?: On|Off}} v */\nfunction f(v) {}\nf({ | })",
        "/** @param {{mode?: On|Off}} v */\nfunction f(v) {}\nf({ mode: '|' })",
        "/** @param {(On|Off)[]} v */\nfunction f(...v) {}\nf('|')",
        "/** @type {On|Off} */\nlet v = '|'",
        "class Own {\n  /** @type {On|Off} */\n  mode = '|'\n}",
    ] {
        assert!(!labels(&f, text).is_empty() || text.contains("..."), "{text}");
        assert_eq!(typed(text), Vec::<String>::new(), "{text}");
    }
    // these it doesn't know
    for text in [
        "/** @param {On|Off} v */\nfunction f(...v) {}\nf('|')",
        "/** @param {On|Off} v */\nfunction f(...v) { v.flat() }\nf(['|'])",
    ] {
        assert_eq!(typed(text), ["On", "Off"], "{text}");
    }
    assert_eq!(typed("/** @param {{mode?: On, size?: On}} v */\nfunction f(...v) {}\nf({ | })"), ["mode", "size"]);
    // and an existing key it would not replace
    assert_eq!(typed("/** @param {{mode?: On}} v */\nfunction f(v) {}\nf({ m|: 1 })"), ["mode"]);
}

#[test]
fn keys_after_chains_and_of_extended_interfaces() {
    let types = "interface Named { name?: string }\ninterface Sized<T> extends Named { size?: T }";
    let source = "class Base {\n  /** @return {this} */\n  again() { return this }\n}
class Requests extends Base {\n  /** @param {Sized<number>} items */\n  add(...items) { return items.flat() }\n}
class Holder {\n  /** @type {Requests} */\n  requests\n}";
    let f = Fixture::master(source).with_types(types);
    for object in ["new Requests().again()", "new Holder().requests"] {
        let text = format!("const {{ Requests, Holder }} = MASTER\n{object}.add({{ | }})");
        assert_eq!(labels(&f, &text), ["size", "name"], "{object}");
        let (_, list) = run(&f, &text, true);
        assert_eq!(list.items[0].detail.as_deref(), Some("number"));
    }
}

#[test]
fn a_union_with_an_unknown_part_still_offers_the_rest() {
    let f = Fixture::master("");
    let text = "/** @param {{a?: number}|(A & B)|function(string): void} o */\nfunction f(...o) { return o.flat() }\nf({ | })";
    assert_eq!(labels(&f, text), ["a"]);
}
