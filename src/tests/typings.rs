//! The generated files are also checked with TypeScript itself: `tests/typescript.sh`.

use super::checks::{REQUESTS, requests};
use super::{Fixture, file};
use crate::typings::{BUNDLED, BUNDLED_NAME, BaseTypes, generate, jsconfig};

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
    let files = generate(f.world(&any), "p1", &BaseTypes::File("D:/types/index.d.ts".into()));
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    // `index.d.ts` only declares MASTER, which the copy does
    assert_eq!(names, ["p1.MASTER.js", "p1.base.json", "p1.globals.d.ts"]);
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
    assert!(files["p1.base.json"].contains("\"D:/types/index.d.ts\""));
}

#[test]
fn other_declarations_of_a_library_are_kept() {
    let mut f = requests();
    let dts = "declare global {\n  const MASTER: typeof globalThis\n  interface Extra { a: string }\n}\nexport {}";
    let files = vec![file("/lib/a.js", "function a() {}"), file("/lib/index.d.ts", dts)];
    f.libraries = vec![std::rc::Rc::new(crate::model::Library::new("MASTER", files))];
    let any = file("/project/A.js", "");
    let files = generate(f.world(&any), "p1", &BaseTypes::None);
    assert!(files["p1.MASTER.0.d.ts"].contains("interface Extra"));
    assert!(!files["p1.MASTER.0.d.ts"].contains("typeof globalThis"));
}

#[test]
fn the_project_file_only_extends() {
    let text = jsconfig("C:/data/p1.base.json", &["lib".into()]);
    let config: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(config["extends"], "C:/data/p1.base.json");
    assert_eq!(config["include"], serde_json::json!(["**/*.js"]));
    assert_eq!(config["exclude"], serde_json::json!(["node_modules", "lib"]));
}

/// Writes the files to `$TYPINGS_OUT` for `tests/typescript.sh`.
#[test]
#[ignore = "run by tests/typescript.sh"]
fn write_for_typescript() {
    let out = std::env::var("TYPINGS_OUT").expect("TYPINGS_OUT");
    let f = fixture();
    let any = file("/project/A.js", "");
    let types = if std::env::var("TYPINGS_BUNDLED").is_ok() { BaseTypes::Bundled } else { BaseTypes::Project };
    std::fs::write(format!("{out}/{BUNDLED_NAME}"), BUNDLED).unwrap();
    for (name, text) in generate(f.world(&any), "p1", &types) {
        std::fs::write(format!("{out}/{name}"), text).unwrap();
    }
    std::fs::write(format!("{out}/jsconfig.json"), jsconfig(&format!("{out}/p1.base.json"), &[])).unwrap();
}
