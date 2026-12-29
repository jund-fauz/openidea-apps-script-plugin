//! The generated files are also checked with TypeScript itself: `tests/typescript.sh`.

use super::checks::{REQUESTS, requests};
use super::{Fixture, file};
use crate::typings::{BUNDLED, BUNDLED_NAME, ES2025, ES2025_NAME, LIBS, base_config, generate, is_own_jsconfig};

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

/// The comment `MLArray` has in the user's library.
const ML_ARRAY: &str = "/**
 * @typedef {{flatting?: boolean, deleteNull?: boolean, unique?: boolean, withLog?: boolean}} MLArrayOptions
 * @template T
 */
class MLArray";

fn fixture() -> Fixture {
    let requests = REQUESTS.replacen("/** @template T */\nclass MLArray", ML_ARRAY, 1);
    assert_ne!(requests, REQUESTS);
    Fixture::master(&format!("{LIBRARY}\n{requests}"))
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
    assert!(source.contains("return /** @type {const} */ ({ MLArray, Manipulation, PasteFormat, PasteNormal, Storage, createRequest,"));
    assert!(source.contains("@param {...((Schema.Request)|(Schema.Request)[]|(Schema.Request)[][])} array"));
    // typedefs belong to the function around the library, so they are repeated outside of it
    let outside = source.split_once("\n})()\n").unwrap().1;
    assert!(outside.contains("/**\n * @typedef {{ name: string, order?: Ascending|Descending }} Options\n */\n"));
    assert!(outside.contains("withLog?: boolean}} MLArrayOptions\n */\n") && !outside.contains("@template"));
    assert!(source.contains("MLArrayOptions\n * */ /** @template T\n */\nclass MLArray"));
    let globals = &files["p1.globals.d.ts"];
    for line in [
        "type Storage = InstanceType<typeof MASTER.Storage>",
        "type MLArray<T = any> = InstanceType<typeof MASTER.MLArray<T>>",
        "type PasteNormal = \"PASTE_NORMAL\"",
        "type MergeAll = \"MergeAll\"",
        "type Ascending = \"Ascending\"",
    ] {
        assert!(globals.contains(line), "{line} in\n{globals}");
    }
    assert!(!globals.contains("Unknown") && !globals.contains("type string"));
}

/// The copy of a library, and `globals.d.ts`.
fn generated(f: &Fixture) -> (String, String) {
    let any = file("/project/A.js", "");
    let mut files = generate(f.world(&any), "p1");
    (files.remove("p1.MASTER.js").unwrap(), files.remove("p1.globals.d.ts").unwrap())
}

#[test]
fn parameters_are_written_as_they_are_meant() {
    for (code, wanted) in [
        ("/** @param {string} a */ function f(...a) {}", "/** @param {...string} a */ function f(...a) {}"),
        ("/** @param {A|B} a */ function f(...a) {}", "/** @param {...(A|B)} a */ function f(...a) {}"),
        ("/** @param {A[]=} a */ function f(...a) { a.flat() }", "@param {...((A)|(A)[]|(A)[][])} a"),
        ("/** @param {string} a */ function f(a, b, c = 1) {}", "f(a, b = /** @type {any} */ (undefined), c = 1) {}"),
        ("/** @param {string} b */ const f = a => a", "f = (a = /** @type {any} */ (undefined)) => a"),
        ("/** @param a\n * @param {A} b */ function f({ c }, d) {}", "f({ c } = /** @type {any} */ (undefined), d = "),
    ] {
        let (source, _) = generated(&Fixture::master(code));
        assert!(source.contains(wanted), "{wanted} in\n{source}");
    }
    for code in [
        "/** @param {string[]} a */ function f(...a) {}",
        "/** @param {Array<string>} a */ function f(...a) {}",
        "/** @param {...string} a */ function f(...a) {}",
        "/** @param {*} a */ function f(...a) { a.flat() }",
        "function f(a) {}",
        "/** @type {function(string): void} */ const f = a => a",
        "class A { /** @param x */ set b(x) {} }",
    ] {
        let (source, _) = generated(&Fixture::master(code));
        assert!(source.contains(&format!("{{\n{code}\n")), "{source}");
    }
}

#[test]
fn bundled_packages_do_not_make_a_library_a_module() {
    let code = "(function (g) { if (typeof module !== 'undefined' && module.exports) { module.exports = 1 }
Object.defineProperty(exports, 'a', { value: 1 }); exports.b = 1; exports['c'] = 1; g.module = { exports } })(this)
function f() {}";
    let (source, _) = generated(&Fixture::master(code));
    let wanted = "typeof module !== 'undefined' && (module).exports) { (module).exports = 1 }
Object.defineProperty((exports), 'a', { value: 1 }); (exports).b = 1; (exports)['c'] = 1; g.module = { exports } })(this)";
    assert!(source.contains(wanted), "{source}");
}

#[test]
fn unchanged_globals_are_constants() {
    let code = "var A = 'a', B = 'b'\nvar C = 'c'\nvar D = 'd'\nvar E = 'e', F\nvar G = 'g'\nvar H = 'h'
C += 1;\n[D] = [1]\nfunction f(A) { A = 1; if (!G) var I = 1 }";
    let (source, _) = generated(&Fixture::master(code));
    assert!(source.contains("{\nconst A = 'a', B = 'b'\nvar C = 'c'\nvar D = 'd'\nvar E = 'e', F\nconst G = 'g'\nconst H = 'h'\n"), "{source}");
    let mut f = Fixture::master("");
    let files = vec![file("/lib/a.js", "var A = 1, B = 2\nvar C = 1"), file("/lib/b.js", "B = 3\nvar C = 2")];
    f.libraries = vec![std::rc::Rc::new(crate::model::Library::new("MASTER", files))];
    let (source, _) = generated(&f);
    assert!(source.contains("var A = 1, B = 2\nvar C = 1") && source.contains("var C = 2"));
}

#[test]
fn additions_to_prototypes_are_declared_once() {
    let code = "Array.prototype.last = function () {}\nArray.prototype.known = Array.prototype.other = 1
Array.prototype.flat = 1\nMine.prototype.a = 1\nObject.prototype.asList = 1\nString.prototype.x += 1";
    let f = Fixture::master(code)
        .with("Own.js", "Array.prototype.last = 1\nMap.prototype.mine = 1")
        .with("own.d.ts", "interface Array<T> { known(): T }");
    let (_, globals) = generated(&f);
    let found: Vec<&str> = globals.lines().skip(1).collect();
    assert_eq!(
        found,
        [
            "interface Array<T> { last(...args: any[]): any }",
            "interface Array<T> { other(...args: any[]): any }",
            "interface Map<K, V> { mine(...args: any[]): any }",
            "interface Object { asList(...args: any[]): any }",
        ]
    );
}

#[test]
fn types_the_project_declares_are_not_declared_again() {
    let code = "class Storage {}\nclass Box {}\n/** @typedef {string} Name */\n/** @typedef {string} Other */";
    let own = "class Storage {}\nfunction f() { class Box {} }\n/** @typedef {number} Name */";
    let (source, globals) = generated(&Fixture::master(code).with("Own.js", own));
    assert!(globals.contains("type Box =") && !globals.contains("type Storage ="));
    let outside = source.split_once("\n})()\n").unwrap().1;
    assert!(outside.contains("Other") && !outside.contains("Name"));
}

#[test]
fn type_parameters_keep_what_they_are_limited_to() {
    let code = "/**\n * @template {string|number} [K=string]\n * @template T the item\n */\nclass Table {}";
    let (_, globals) = generated(&Fixture::master(code));
    let wanted = "type Table<K extends string | number = string, T = any> = InstanceType<typeof MASTER.Table<K, T>>";
    assert!(globals.contains(wanted), "{globals}");
}

#[test]
fn array_methods_a_class_has_are_kept() {
    let code = "/** @template T @extends Array<T> */\nclass List extends Array {\n  slice() {}\n  static map() {}\n}";
    let (source, _) = generated(&Fixture::master(code));
    assert_eq!(source.matches("slice()").count(), 1);
    assert_eq!(source.matches("map()").count(), 2);
    // without the item type nothing is known about the results
    let (source, _) = generated(&Fixture::master("/** @template T */\nclass List extends Array {}"));
    assert!(source.contains("class List extends Array {}\n"));
    let (_, globals) = generated(&Fixture::master("").with("Own.js", code));
    assert!(globals.contains("interface List<T> {\n  splice(") && globals.contains("\n  reverse(): List<T>\n"));
}

#[test]
fn classes_that_write_any_key_have_members_of_any_name() {
    let added = |code: &str| generated(&Fixture::master(code)).0.contains(";\n[key: string]: any\n}");
    for code in [
        "class A { constructor(o) { o.each((k, v) => { if (!(k in this)) this[k] = v }) } }",
        "class A { set(k) { this.o[k] = this[k] = 1 } }",
        "class A { set = k => { this[k] = 1 } }",
    ] {
        assert!(added(code), "{code}");
    }
    for code in [
        "class A { set(k) { this['a'] = 1; this[0] = 1; this.b = 1; k[k] = 1 } }",
        "class A { set(k) { function f() { this[k] = 1 } } }",
        "class A { set(k) { return { f() { this[k] = 1 } } } }",
        "class A { static set(k) { this[k] = 1 } }",
        "class A extends Array { set(k) { this[k] = 1 } }",
        "function f(k) { this[k] = 1 }",
    ] {
        assert!(!added(code), "{code}");
    }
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
    assert_eq!(config["compilerOptions"]["lib"], serde_json::json!(LIBS));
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

const KIT_TYPES: &str = "interface Array<T> { declaredItem(): T }";

const PROJECT: [(&str, &str); 2] = [
    ("Own.js", include_str!("../../tests/typescript/Own.js")),
    ("Lists.js", include_str!("../../tests/typescript/Lists.js")),
];

/// Writes the files to `$TYPINGS_OUT` for `tests/typescript.sh`.
#[test]
#[ignore = "run by tests/typescript.sh"]
fn write_for_typescript() {
    let out = std::env::var("TYPINGS_OUT").expect("TYPINGS_OUT").replace('\\', "/");
    let mut f = fixture();
    let kit = vec![file("/kit/kit.js", include_str!("../../tests/typescript/library/kit.js")), file("/kit/kit.d.ts", KIT_TYPES)];
    f.libraries.push(std::rc::Rc::new(crate::model::Library::new("KIT", kit)));
    for (name, text) in PROJECT {
        f = f.with(name, text);
    }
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
    std::fs::write(format!("{out}/{ES2025_NAME}"), ES2025).unwrap();
    files.push(format!("{out}/{ES2025_NAME}"));
    std::fs::write(format!("{out}/p1.base.json"), base_config(&files)).unwrap();
}
