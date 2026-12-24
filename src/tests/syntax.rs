use super::{file, marked};
use crate::syntax::diagnostics;

/// The marked parts are what is reported.
fn check(text: &str, messages: &[&str]) {
    let (text, marks) = marked(text);
    let file = file("/project/Kode.js", &text);
    let found: Vec<_> = file.tree.newer.iter().map(|n| text[n.start as usize..n.end as usize].to_owned()).collect();
    assert_eq!(found, marks, "{text}");
    let found: Vec<_> = diagnostics(&file).into_iter().map(|d| d.message).collect();
    let wanted: Vec<_> = messages.iter().map(|m| format!("{m}: Apps Script only supports syntax up to ES2020")).collect();
    assert_eq!(found, wanted, "{text}");
}

#[test]
fn syntax_up_to_es2020_is_fine() {
    check(
        "class A extends B { static get a() { return super.a } constructor() { super(); this.x = 1 } async *b() { yield* await c } }
        const { a, ...rest } = d?.e ?? 10n ** 2n
        try { a.b = `${a}_1_000` } catch { a += 1 }
        async function f() { for await (const x of y) await x }
        const g = async () => await f(), h = /(?<=a)(?<n>b)[(?i:](?:c)\\(?i:d)/dgimsuy.source, i = { d: 1, _: x_1, async *[a]() {} }
        const j = 'a ??= b', k = [1].at(-1), l = Object.groupBy([], x => x)"
            .replace("/dgimsuy", "/gimsuy")
            .as_str(),
        &[],
    );
}

#[test]
fn newer_syntax_is_reported() {
    check("a [[??=]] b; a.b [[||=]] c; a[0] /* x */ [[&&=]] d", &["Logical assignment (ES2021)"; 3]);
    check("f([[1_000]], [[0xFF_FF]], [[1_0n]])", &["Numeric separators (ES2021)"; 3]);
    check(
        "class A { [[a]] = 1; static [[b]]; [[#c]] = 2; [[#d]]() { return [[#c]] in this } [[static]] { f() } e() { return this.#c } }",
        &[
            "Class fields (ES2022)",
            "Class fields (ES2022)",
            "Private class members (ES2022)",
            "Private class members (ES2022)",
            "Checks for private members (ES2022)",
            "Static blocks (ES2022)",
        ],
    );
    check(
        "/a/g[[d]]; /[a&&b]/[[v]]; [[/(?i:a)b/]]; [[/(?<y>a)|(?<y>b)/]]",
        &[
            "The regular expression flag 'd' (ES2022)",
            "The regular expression flag 'v' (ES2024)",
            "Modifiers in a regular expression (ES2025)",
            "Groups with the same name (ES2025)",
        ],
    );
    check("[[await]] f()\nfor [[await]] (const x of y) {}", &["Top-level await (ES2022)"; 2]);
    check("[[#!/usr/bin/env node]]\nf()", &["Hashbang comments (ES2023)"]);
    check("function f() { [[using a = b();]] }", &["'using' declarations"]);
    check("import('a', [[{ with: { type: 'json' } }]])", &["Import attributes (ES2025)"]);
}

#[test]
fn modules_are_left_to_their_build_tool() {
    check("import a from 'b'\na ??= 1", &[]);
    check("export class A { b = 1 }", &[]);
}
