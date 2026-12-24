//! `const { name } = LIBRARY`: names that miss it, adding it, and tidying it.

use std::collections::{BTreeMap, HashSet};

use openidea_plugin::{Diagnostic, Severity};

use crate::ast::{Id, Keyword, Kind, Tree};
use crate::jsdoc;
use crate::model::{Edit, File, Import, ImportedName, SymbolKind, World, bound_by};
use crate::suppress;

pub const MISSING: &str = "missing-library-import";
pub const UNUSED: &str = "unused-library-import";

/// A name of a library that is used without being imported.
pub struct Missing {
    pub node: Id,
    pub name: String,
    pub kind: SymbolKind,
    pub libraries: Vec<String>,
}

/// Values of ECMAScript 2025. A library may have a name of its own for one of them, but without an
/// import the name still works.
const BUILT_IN: [&str; 62] = [
    "Array", "ArrayBuffer", "Atomics", "BigInt", "BigInt64Array", "BigUint64Array", "Boolean", "DataView", "Date",
    "Error", "EvalError", "Float32Array", "Float64Array", "Function", "Infinity", "Int16Array", "Int32Array",
    "Int8Array", "Intl", "JSON", "Map", "Math", "NaN", "Number", "Object", "Promise", "Proxy", "RangeError",
    "ReferenceError", "Reflect", "RegExp", "Set", "SharedArrayBuffer", "String", "Symbol", "SyntaxError",
    "TypeError", "URIError", "Uint16Array", "Uint32Array", "Uint8Array", "Uint8ClampedArray", "WeakMap", "WeakSet",
    "arguments", "decodeURI", "decodeURIComponent", "encodeURI", "encodeURIComponent", "escape", "eval",
    "globalThis", "isFinite", "isNaN", "parseFloat", "parseInt", "undefined", "AggregateError", "FinalizationRegistry",
    "Float16Array", "Iterator", "WeakRef",
];

/// True for the name a `=` or a `for (name in …)` assigns, which declares it.
fn is_defined(t: &Tree, ident: Id) -> bool {
    match t.parent(ident).map(|p| t.kind(p)) {
        Some(Kind::Assign { target, .. }) => *target == ident,
        Some(Kind::For(parts)) if parts[0] == ident => {
            parts.get(1).is_some_and(|of| t.text[t.node(ident).end as usize..t.node(*of).start as usize].trim() == "in")
        }
        _ => false,
    }
}

/// Whether the file declares a global with `name = 1` outside of functions.
pub fn is_defined_globally(file: &File, name: &str) -> bool {
    let t = &file.tree;
    t.ids().any(|id| t.ident(id) == Some(name) && is_defined(t, id) && t.enclosing_function(id).is_none())
}

pub fn missing(world: World<'_>) -> Vec<Missing> {
    let t = &world.file.tree;
    let idents = || t.ids().filter_map(|id| Some((id, t.ident(id)?)));
    // `name = 1` outside of functions declares a global
    let defined: HashSet<&str> = idents()
        .filter(|(id, _)| is_defined(t, *id) && t.enclosing_function(*id).is_none())
        .map(|(_, name)| name)
        .collect();
    let mut out = Vec::new();
    for (node, name) in idents() {
        if !world.file.free.contains(name) || world.file.local(node).is_some() || is_defined(t, node) {
            continue;
        }
        if matches!(t.parent(node).map(|p| t.kind(p)), Some(Kind::Unary { op: "typeof", .. })) {
            continue;
        }
        let found: Vec<_> = world.foreign_libraries().filter_map(|l| Some((l, l.symbols.get(name)?))).collect();
        let Some((library, first)) = found.first() else { continue };
        if world.foreign_library(name).is_some() || world.is_project_global(name) || defined.contains(name) {
            continue;
        }
        if BUILT_IN.contains(&name) || world.types.iter().any(|f| f.global(name).is_some()) {
            continue;
        }
        // `const Name = class {}` is a constant
        let declared = &library.files[first.file].tree;
        let is_variable = matches!(declared.parent(first.binding).map(|p| declared.kind(p)), Some(Kind::Declarator { .. }));
        let kind = if first.kind == SymbolKind::Class && is_variable { SymbolKind::Constant } else { first.kind };
        let libraries = found.iter().map(|(l, _)| l.name.clone()).collect();
        out.push(Missing { node, name: name.to_owned(), kind, libraries });
    }
    out
}

pub fn diagnostics(world: World<'_>) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = missing(world)
        .into_iter()
        .map(|m| {
            let message =
                format!("{} '{}' is not imported from library {}", m.kind.label(), m.name, m.libraries.join(" or "));
            Diagnostic::new(world.file.node_range(m.node), Severity::Error, message).code(MISSING)
        })
        .collect();
    for (keyword, unused) in unused(world) {
        let name = world.file.tree.name(unused).unwrap_or_default();
        let kind = if keyword == Keyword::Const { "constant" } else { "variable" };
        let message = format!("Unused {kind} {name}");
        let mut d = Diagnostic::new(world.file.node_range(unused), Severity::Warning, message).code(UNUSED);
        d.unnecessary = true;
        out.push(d);
    }
    out
}

fn is_used(world: World<'_>, import: &Import, prop: &ImportedName, binding: Id) -> bool {
    let f = world.file;
    let t = &f.tree;
    let name = t.name(binding).unwrap_or_default();
    let own = t.node(prop.node);
    let is_use = |id: Id| {
        t.ident(id) == Some(name)
            && f.local(id) == f.global(name)
            && !(own.start <= t.node(id).start && t.node(id).end <= own.end)
    };
    if t.ids().any(is_use) || world.is_used_elsewhere(name) {
        return true;
    }
    // JSDoc names classes, but it only needs the values of constants
    let symbol = world.library(&import.library).and_then(|l| l.symbols.get(&prop.name));
    symbol.is_some_and(|s| s.kind == SymbolKind::Class) && is_documented(t, name)
}

/// True if a JSDoc type of the file has the name in it.
fn is_documented(t: &Tree, name: &str) -> bool {
    let docs = t.comments.iter().filter(|c| c.jsdoc).map(|c| &t.text[c.start as usize..c.end as usize]);
    docs.filter(|d| d.contains(name)).flat_map(jsdoc::tags).filter_map(|tag| tag.ty).any(|(ty, _)| {
        ty.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).any(|word| word == name)
    })
}

/// The names bound by imports of active libraries that nothing in the project uses.
fn unused(world: World<'_>) -> Vec<(Keyword, Id)> {
    let mut out = Vec::new();
    let imports = world.file.imports.iter();
    for import in imports.filter(|i| i.rest.is_none() && world.foreign_library(&i.library).is_some()) {
        for prop in &import.props {
            let bindings = bound_by(&world.file.tree, prop.node).into_iter();
            out.extend(bindings.filter(|b| !is_used(world, import, prop, *b)).map(|b| (import.keyword, b)));
        }
    }
    out
}

/// The edit that imports `name`: into an existing import of the library, or as a new statement.
pub fn add(file: &File, library: &str, name: &str) -> Edit {
    match file.imports.iter().find(|i| i.library == library) {
        Some(import) => add_to(file, import, &[name]),
        None => new_statements(file, &[(library, vec![name])]),
    }
}

/// The edits that import every missing name that only one library has, and the number of names.
pub fn add_all(world: World<'_>) -> (Vec<Edit>, usize) {
    let missing = missing(world);
    let suppressed = suppress::find(world.file);
    // by library, in the order of the file
    let mut wanted: Vec<(&str, Vec<&str>)> = Vec::new();
    for m in &missing {
        let [library] = &m.libraries[..] else { continue };
        let at = world.file.node_range(m.node).start;
        if suppressed.iter().any(|s| s.covers(MISSING, at)) {
            continue;
        }
        let known = wanted.iter().position(|(l, _)| l == library).unwrap_or_else(|| {
            wanted.push((library, Vec::new()));
            wanted.len() - 1
        });
        if !wanted[known].1.contains(&m.name.as_str()) {
            wanted[known].1.push(&m.name);
        }
    }
    let count = wanted.iter().map(|(_, names)| names.len()).sum();
    let mut edits = Vec::new();
    wanted.retain(|(library, names)| match world.file.imports.iter().find(|i| i.library == *library) {
        Some(import) => {
            edits.push(add_to(world.file, import, names));
            false
        }
        None => true,
    });
    if !wanted.is_empty() {
        edits.push(new_statements(world.file, &wanted));
    }
    edits.sort_by_key(|e| e.start);
    (edits, count)
}

fn insert(at: u32, text: String) -> Edit {
    Edit { start: at, end: at, text }
}

fn add_to(file: &File, import: &Import, names: &[&str]) -> Edit {
    let t = &file.tree;
    let pattern = t.node(import.pattern);
    if let Some(rest) = import.rest {
        return insert(t.node(rest).start, format!("{}, ", names.join(", ")));
    }
    let Some(last) = import.props.last() else {
        return Edit { start: pattern.start, end: pattern.end, text: format!("{{ {} }}", names.join(", ")) };
    };
    let last = t.node(last.node);
    let src = &t.text;
    let line_start = src[..last.start as usize].rfind('\n').map_or(0, |i| i + 1);
    let before = &src[line_start..last.start as usize];
    if src[pattern.start as usize..pattern.end as usize].contains('\n') {
        let indent = indent_of(before);
        let lines = names.join(&format!(",\n{indent}"));
        let comma = src[last.end as usize..].find(',').map(|i| last.end + i as u32);
        return match comma.filter(|c| *c < pattern.end && src[last.end as usize..*c as usize].trim().is_empty()) {
            Some(comma) => insert(comma + 1, format!("\n{indent}{lines}")),
            None => insert(last.end, format!(",\n{indent}{lines}")),
        };
    }
    insert(last.end, format!(", {}", names.join(", ")))
}

fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// The start of the line after the offset, or the end of the text.
fn next_line(src: &str, offset: u32) -> usize {
    src[offset as usize..].find('\n').map_or(src.len(), |i| offset as usize + i + 1)
}

/// One statement per library.
fn new_statements(file: &File, imports: &[(&str, Vec<&str>)]) -> Edit {
    let t = &file.tree;
    let src = &t.text;
    let semicolon = if uses_semicolons(file) { ";" } else { "" };
    let (at, below_import) = insertion_point(file);
    let before = if at > 0 && !src[..at].ends_with('\n') { "\n" } else { "" };
    let rest = &src[at..];
    let after = if below_import || rest.is_empty() || rest.starts_with(['\n', '\r']) { "\n" } else { "\n\n" };
    let statement =
        |(library, names): &(&str, Vec<&str>)| format!("const {{ {} }} = {library}{semicolon}", names.join(", "));
    let statements = imports.iter().map(statement).collect::<Vec<_>>().join("\n");
    insert(at as u32, format!("{before}{statements}{after}"))
}

/// Below the imports at the top of the file, else below its comments and `"use strict"`. The flag
/// tells which.
fn insertion_point(file: &File) -> (usize, bool) {
    let t = &file.tree;
    let src = &t.text;
    let mut import_end = None;
    let mut first = src.len() as u32;
    for &statement in t.top_level() {
        let is_import = match t.kind(statement) {
            Kind::Variable { declarators, .. } => matches!(declarators[..], [d] if is_import(t, d)),
            _ => false,
        };
        if !is_import {
            first = t.node(statement).start;
            break;
        }
        import_end = Some(t.node(statement).end);
    }
    if let Some(end) = import_end {
        return (next_line(src, end), true);
    }
    let mut end = (t.prologue_end > 0).then_some(t.prologue_end);
    for c in t.comments.iter().filter(|c| c.end <= first) {
        // JSDoc right above a statement belongs to it
        let is_doc = c.jsdoc && (first as usize) < src.len() && src[c.end as usize..first as usize].trim().is_empty();
        if !is_doc {
            end = end.max(Some(c.end));
        }
    }
    (end.map_or(0, |e| next_line(src, e)), false)
}

/// `{ … } = name`, also `= some.name`.
fn is_import(t: &Tree, declarator: Id) -> bool {
    let Kind::Declarator { target, init: Some(init) } = t.kind(declarator) else { return false };
    matches!(t.kind(*target), Kind::ObjectPattern { .. }) && matches!(t.kind(*init), Kind::Ident(_) | Kind::Dot { .. })
}

/// True if most of the first statements end with a semicolon.
fn uses_semicolons(file: &File) -> bool {
    const SAMPLE: usize = 15;
    let t = &file.tree;
    let directive = Some(&t.text[..t.prologue_end as usize]).filter(|d| !d.is_empty() && !d.starts_with("#!"));
    let statements = t.top_level().iter().take(SAMPLE);
    let statements = statements.filter(|s| matches!(t.kind(**s), Kind::ExprStmt(_) | Kind::Variable { .. }));
    let ends = directive.into_iter().chain(statements.map(|s| t.src(*s))).map(|s| s.ends_with(';'));
    let (with, without): (Vec<bool>, Vec<bool>) = ends.partition(|e| *e);
    with.len() > without.len()
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Optimized {
    pub edits: Vec<Edit>,
    pub removed: usize,
    pub merged: usize,
}

impl Optimized {
    pub fn message(&self) -> String {
        let mut parts = Vec::new();
        if self.removed > 0 {
            parts.push(format!("removed {} unused Apps Script import{}", self.removed, plural(self.removed)));
        }
        if self.merged > 0 {
            parts.push(format!("merged {} Apps Script import statement{}", self.merged, plural(self.merged)));
        }
        if self.edits.is_empty() {
            return "No Apps Script imports to optimize".into();
        }
        if parts.is_empty() {
            return "Sorted Apps Script imports".into();
        }
        let text = parts.join(", ");
        text[..1].to_uppercase() + &text[1..]
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// Removes unused names, merges the imports of a library, and sorts their names.
pub fn optimize(world: World<'_>) -> Optimized {
    let f = world.file;
    let t = &f.tree;
    let mut out = Optimized::default();
    let unused: HashSet<Id> = unused(world).into_iter().map(|(_, binding)| binding).collect();
    let is_unused = |prop: Id| {
        let bindings = bound_by(t, prop);
        !bindings.is_empty() && bindings.iter().all(|b| unused.contains(b))
    };
    let mut groups: BTreeMap<(String, u8), Vec<&Import>> = BTreeMap::new();
    for import in &f.imports {
        // a statement that declares more, and one with a rest, which holds what isn't listed, stay as they are
        let alone = matches!(t.kind(import.statement), Kind::Variable { declarators, .. } if declarators.len() == 1);
        if alone && import.rest.is_none() && world.foreign_library(&import.library).is_some() {
            groups.entry((import.library.clone(), import.keyword as u8)).or_default().push(import);
        }
    }
    for imports in groups.values() {
        let mut names: Vec<(String, String)> = Vec::new();
        for prop in imports.iter().flat_map(|i| &i.props) {
            if is_unused(prop.node) {
                out.removed += 1;
                continue;
            }
            let item = (prop.name.to_lowercase(), t.src(prop.node).to_owned());
            let same = |other: &(String, String)| {
                let letters = |s: &str| s.split_whitespace().collect::<String>();
                letters(&other.1) == letters(&item.1)
            };
            if !names.iter().any(same) {
                names.push(item);
            }
        }
        names.sort();
        let names: Vec<String> = names.into_iter().map(|(_, text)| text).collect();
        for import in &imports[1..] {
            out.edits.push(delete_statement(f, import.statement));
            out.merged += 1;
        }
        let first = imports[0];
        if names.is_empty() {
            out.edits.push(delete_statement(f, first.statement));
            continue;
        }
        let text = statement_text(f, first, &names);
        if text != t.src(first.statement) {
            let n = t.node(first.statement);
            out.edits.push(Edit { start: n.start, end: n.end, text });
        }
    }
    out.edits.sort_by_key(|e| e.start);
    out
}

/// The import with these names, one per line if it had several lines.
fn statement_text(file: &File, import: &Import, names: &[String]) -> String {
    let t = &file.tree;
    let src = &t.text;
    let keyword = match import.keyword {
        Keyword::Const => "const",
        Keyword::Let => "let",
        Keyword::Var => "var",
    };
    let library = &import.library;
    let semicolon = if t.src(import.statement).ends_with(';') { ";" } else { "" };
    let (Some(first), Some(last)) = (import.props.first(), import.props.last()) else { return String::new() };
    if !t.src(import.pattern).contains('\n') {
        return format!("{keyword} {{ {} }} = {library}{semicolon}", names.join(", "));
    }
    let indent = |id: Id| {
        let start = t.node(id).start as usize;
        indent_of(&src[src[..start].rfind('\n').map_or(0, |i| i + 1)..start])
    };
    let trailing = src[t.node(last.node).end as usize..t.node(import.pattern).end as usize].trim_start().starts_with(',');
    let names: Vec<String> = names.iter().map(|n| format!("{}{n}", indent(first.node))).collect();
    let comma = if trailing { "," } else { "" };
    format!("{keyword} {{\n{}{comma}\n{}}} = {library}{semicolon}", names.join(",\n"), indent(import.statement))
}

/// Deletes a statement with its line, and the blank line after it at the top of the file.
fn delete_statement(file: &File, statement: Id) -> Edit {
    let t = &file.tree;
    let n = t.node(statement);
    let src = &t.text;
    let start = src[..n.start as usize].rfind('\n').map_or(0, |i| i + 1);
    let start = if src[start..n.start as usize].trim().is_empty() { start } else { n.start as usize };
    let mut end = n.end as usize;
    let line_end = src[end..].find('\n').map_or(src.len(), |i| end + i + 1);
    if src[end..line_end].trim().is_empty() {
        end = line_end;
        if start == 0 {
            let blank = src[end..].find('\n').map_or(src.len(), |i| end + i + 1);
            if src[end..blank].trim().is_empty() {
                end = blank;
            }
        }
    }
    Edit { start: start as u32, end: end as u32, text: String::new() }
}
