//! The generated files are also checked with TypeScript itself: `tests/typescript.sh`.

use super::checks::{REQUESTS, requests};
use super::{Fixture, file};
use crate::typings::{BUNDLED, BUNDLED_NAME, base_config, generate, is_own_jsconfig};

const LIBRARY: &str = "class Storage {
  /**
   * @param {string} key
   * @return {string|null}
   */
  get(key) { return null }
}
/** @typedef {{ name: string, order?: Ascending|Descending }} Options */
/**
 * @param {Object} storage
 * @return {Storage}
 */
function initStorage(storage) { return new Storage() }
var PasteNormal = 'PASTE_NORMAL', PasteFormat = 'PASTE_FORMAT'
/** @param {PasteNormal|PasteFormat} type */
function paste(type) { return type }
/** @param {{ withLog?: boolean, batch?: number }} options */
function runWithOptions(options) {}";

fn fixture() -> Fixture {
    Fixture::master(&format!("{LIBRARY}\n{REQUESTS}"))
        .with("Imports.js", "const { initStorage, paste, createRequest, MLArray, runWithOptions } = MASTER")
        .with("Merge.js", "/** @param {MergeAll|MergeVertically|Unknown[]} m */\nfunction merge(m) { return m }")
}

#[test]
fn libraries_become_typed_globals() {
    let f = fixture();
    let any = file("/project/A.js", "");
    let files = generate(f.world(&any), "p1");
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    // `index.d.ts` only declares MASTER, which the copy does
    assert_eq!(names, ["p1.MASTER.js", "p1.globals.d.ts"]);
    let source = &files["p1.MASTER.js"];
    assert!(source.contains("var MASTER = (() => {\n"));
    assert!(source.contains("return { MLArray, Manipulation, PasteFormat, PasteNormal, Storage, createRequest,"));
    assert!(source.contains("@param {...((Schema.Request)|(Schema.Request)[]|(Schema.Request)[][])} array"));
    let globals = &files["p1.globals.d.ts"];
    for line in [
        "type Storage = InstanceType<typeof MASTER.Storage>",
        "type MLArray<T = any> = InstanceType<typeof MASTER.MLArray<T>>",
        "type Options = { \"name\"?: string; \"order\"?: Ascending | Descending }",
        "type PasteNormal = \"PASTE_NORMAL\"",
        "type MergeAll = \"MergeAll\"",
        "type Ascending = \"Ascending\"",
    ] {
        assert!(globals.contains(line), "{line} in\n{globals}");
    }
    assert!(!globals.contains("Unknown") && !globals.contains("type string"));
}

#[test]
fn other_declarations_of_a_library_are_kept() {
    let mut f = requests();
    let dts = "declare global {\n  const MASTER: typeof globalThis\n  interface Extra { a: string }\n}\nexport {}";
    let files = vec![file("/lib/a.js", "function a() {}"), file("/lib/index.d.ts", dts)];
    f.libraries = vec![std::rc::Rc::new(crate::model::Library::new("MASTER", files))];
    let any = file("/project/A.js", "");
    let files = generate(f.world(&any), "p1");
    assert!(files["p1.MASTER.0.d.ts"].contains("interface Extra"));
    assert!(!files["p1.MASTER.0.d.ts"].contains("typeof globalThis"));
}

#[test]
fn the_configuration_to_extend_lists_the_libraries() {
    let config: serde_json::Value = serde_json::from_str(&base_config(&["C:/data/p1.MASTER.js".into()])).unwrap();
    assert_eq!(config["files"], serde_json::json!(["C:/data/p1.MASTER.js"]));
    assert_eq!(config["compilerOptions"]["lib"], serde_json::json!(["ES2020"]));
    assert_eq!(base_config(&[]), "{}\n");
}

#[test]
fn a_jsconfig_of_an_earlier_version_is_known() {
    let old = |base: &str, more: &str| format!(r#"{{"extends":"{base}","include":["**/*.js"],"exclude":["node_modules"]{more}}}"#);
    assert!(is_own_jsconfig(&old("C:/Users/other/p0123456789abcdef.base.json", "")));
    assert!(!is_own_jsconfig(&old("C:/Users/other/p0123456789abcdef.base.json", r#","compilerOptions":{}"#)));
    assert!(!is_own_jsconfig(&old("./my.base.json", "")));
}

/// `@types/google-apps-script` alone lacks these.
#[test]
fn the_types_of_the_plugin_have_the_newer_schemas() {
    let f = Fixture::master(
        "/** @param {GoogleAppsScript.Sheets.Schema.Request} requests */
        function send(...requests) { return requests.flat() }",
    )
    .with_types(BUNDLED);
    let problems = |request: &str| -> Vec<String> {
        f.check(&format!("const {{ send }} = MASTER\nsend({request})"), |w| {
            crate::checks::diagnostics(w).into_iter().map(|d| d.message).collect()
        })
    };
    assert_eq!(problems("{ trimWhitespace: {}, deleteDuplicates: {}, updateCells: {} }"), Vec::<String>::new());
    assert_eq!(
        problems("{ bad: 1 }"),
        ["Unknown key 'bad' in an object for parameter type GoogleAppsScript.Sheets.Schema.Request"]
    );
}

/// Writes the files to `$TYPINGS_OUT` for `tests/typescript.sh`.
#[test]
#[ignore = "run by tests/typescript.sh"]
fn write_for_typescript() {
    let out = std::env::var("TYPINGS_OUT").expect("TYPINGS_OUT").replace('\\', "/");
    let f = fixture();
    let any = file("/project/A.js", "");
    let mut files = Vec::new();
    for (name, text) in generate(f.world(&any), "p1") {
        std::fs::write(format!("{out}/{name}"), text).unwrap();
        files.push(format!("{out}/{name}"));
    }
    if std::env::var("TYPINGS_BUNDLED").is_ok() {
        std::fs::write(format!("{out}/{BUNDLED_NAME}"), BUNDLED).unwrap();
        files.push(format!("{out}/{BUNDLED_NAME}"));
    } else {
        files.push(format!("{out}/{}", crate::environment::BASE_INDEX));
    }
    std::fs::write(format!("{out}/p1.base.json"), base_config(&files)).unwrap();
}
