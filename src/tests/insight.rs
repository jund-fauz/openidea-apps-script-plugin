//! Hovers, adding all imports, `noinspection`, and hints that follow edits.

use super::{Fixture, apply, file};
use crate::model::Library;
use crate::suppress;
use crate::{checks, hints, hover, imports};

const MASTER: &str = "/**
 * Sends a body.
 * With two lines.
 * @param {string} body - what to send
 *   and how
 * @param {number} [code=200] the status
 * @returns {Response} the answer
 * @example
 * response('a')
 */
function response(body, code) {}
class Box {}
const LIMIT = 5
/** @param {On|Off} mode */
function merge(mode) {}";

fn hovered(text: &str, name: &str) -> Option<String> {
    let offset = text.rfind(name).unwrap() as u32 + 1;
    Fixture::master(MASTER).check(text, |w| hover::find(w, offset)).map(|h| h.markdown)
}

#[test]
fn a_name_that_is_not_imported_is_explained() {
    assert_eq!(
        hovered("response(1)", "response").unwrap(),
        "```javascript\nfunction response(body: string, code?: number): Response\n```\n\nNot imported from MASTER\n\n\
        Sends a body.\nWith two lines.\n\n*@param* `body` — what to send\n  and how\n\n\
        *@param* `[code=200]` — the status\n\n*@returns* — the answer\n\n*@example*\n```javascript\nresponse('a')\n```"
    );
    assert_eq!(hovered("LIMIT", "LIMIT").unwrap(), "```javascript\nconst LIMIT = 5\n```\n\nNot imported from MASTER");
    assert!(hovered("new Box()", "Box").unwrap().contains("class Box"));
    // the language server explains these
    for text in ["const { response } = MASTER\nresponse(1)", "function response() {}\nresponse()", "MASTER.response()"] {
        assert_eq!(hovered(text, "response"), None, "{text}");
    }
}

#[test]
fn the_name_at_an_offset() {
    let text = "a.é_1 (b)";
    for (offset, word) in [(0, "a"), (1, "a"), (2, "é_1"), (4, "é_1"), (6, "é_1"), (7, ""), (8, "b"), (text.len(), "")] {
        assert_eq!(hover::word_at(text, offset), word, "{offset}");
    }
}

fn with_all(f: &Fixture, text: &str) -> (String, usize) {
    f.check(text, |w| {
        let (edits, count) = imports::add_all(w);
        (apply(text, &edits), count)
    })
}

#[test]
fn all_missing_names_are_imported_at_once() {
    let f = Fixture::master(MASTER);
    let cases = [
        ("response(LIMIT, response)", "const { response, LIMIT } = MASTER\n\nresponse(LIMIT, response)", 2),
        (
            "const { Box } = MASTER\nresponse(LIMIT, Box)",
            "const { Box, response, LIMIT } = MASTER\nresponse(LIMIT, Box)",
            2,
        ),
        (
            "const {\n  Box,\n} = MASTER\nresponse(LIMIT, Box)",
            "const {\n  Box,\n  response,\n  LIMIT\n} = MASTER\nresponse(LIMIT, Box)",
            2,
        ),
        ("const {} = MASTER\nresponse(LIMIT)", "const { response, LIMIT } = MASTER\nresponse(LIMIT)", 2),
        ("own()", "own()", 0),
        ("// noinspection AppsScriptMissingLibraryImport\nresponse()", "// noinspection AppsScriptMissingLibraryImport\nresponse()", 0),
    ];
    for (before, after, count) in cases {
        assert_eq!(with_all(&f, before), (after.to_owned(), count));
    }
}

#[test]
fn names_of_several_libraries() {
    let mut f = Fixture::master(MASTER);
    let other = vec![file("/other/a.js", "function other() {}\nfunction merge() {}")];
    f.libraries.push(std::rc::Rc::new(Library::new("OTHER", other)));
    // both have merge
    assert_eq!(
        with_all(&f, "// top\nother(merge(response()));"),
        ("// top\nconst { other } = OTHER;\nconst { response } = MASTER;\n\nother(merge(response()));".to_owned(), 2)
    );
    assert_eq!(
        with_all(&f, "const { Box } = MASTER\nother(response(), Box)"),
        ("const { Box, response } = MASTER\nconst { other } = OTHER\nother(response(), Box)".to_owned(), 2)
    );
}

/// The lines whose problems with this code are suppressed.
fn suppressed(text: &str, code: &str) -> Vec<u32> {
    let file = file("/project/Kode.js", text);
    let found = suppress::find(&file);
    let lines = 0..text.lines().count() as u32;
    lines.filter(|l| found.iter().any(|s| s.covers(code, openidea_plugin::Position::new(*l, 0)))).collect()
}

#[test]
fn a_comment_suppresses_the_problems_of_the_statement_below_it() {
    let missing = "AppsScriptMissingLibraryImport";
    let text = |comment: &str| format!("a()\n{comment}\nfunction f() {{\nb()\n}}\nc()");
    for comment in [
        format!("// noinspection {missing}"),
        format!("//noinspection Other, {missing} why"),
        format!("/* noinspection {missing},Other */"),
        format!("/** @noinspection {missing} */"),
        "// noinspection ALL".into(),
    ] {
        assert_eq!(suppressed(&text(&comment), imports::MISSING), [2, 3, 4], "{comment}");
    }
    assert_eq!(suppressed(&text(&format!("// noinspection {missing}\n/** doc */")), imports::MISSING), [3, 4, 5]);
    for comment in ["// noinspection JSUnresolvedReference", "// noinspectionAppsScriptMissingLibraryImport", "// noinspection"] {
        assert_eq!(suppressed(&text(comment), imports::MISSING), [0_u32; 0], "{comment}");
    }
    assert_eq!(suppressed(&text(&format!("// noinspection {missing}")), checks::ENUM), [0_u32; 0]);
    assert_eq!(suppressed(&text("// noinspection AppsScriptJSDocStringEnum"), checks::ENUM), [2, 3, 4]);
    assert_eq!(suppressed(&text("// noinspection AppsScriptFlattenedRest"), checks::FLATTENED), [2, 3, 4]);
}

#[test]
fn a_comment_at_the_top_suppresses_the_problems_of_the_file() {
    let top = "// noinspection AppsScriptMissingLibraryImport\n";
    assert_eq!(suppressed(&format!("{top}\na()\nb()"), imports::MISSING), [0, 1, 2, 3]);
    assert_eq!(suppressed(&format!("{top}a()\nb()"), imports::MISSING), [1]);
}

#[test]
fn hints_have_all_their_targets() {
    let text = "function run() {\n  createRequest('A', ['1', '3'])\n  createRequest('B')\n  createRequest('A', ['1', '3'])\n  \
        createRequest(null, 'C')\n}";
    let targets = Fixture::master("").check(text, |w| hints::find(w).remove(0).targets);
    let expected = [("A", "1, 3"), ("B", ""), ("(active)", "C")];
    assert_eq!(targets, expected.map(|(a, b)| (a.to_owned(), b.to_owned())));
}

#[test]
fn lines_move_with_what_is_edited_above_them() {
    let old = "a\nb\nc\nd";
    for (new, line, moved) in [
        ("a\nx\ny\nc\nd", 0, Some(0)),
        ("a\nx\ny\nc\nd", 1, None),
        ("a\nx\ny\nc\nd", 2, Some(3)),
        ("a\nx\ny\nc\nd", 3, Some(4)),
        ("a\nd", 3, Some(1)),
        ("a\nd", 1, None),
        ("a\nb\nc\nd\n(", 3, Some(3)),
        ("", 0, None),
    ] {
        assert_eq!(hints::moved_line(old, new, line), moved, "{new:?} {line}");
    }
}
