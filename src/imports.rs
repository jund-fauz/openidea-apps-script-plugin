//! `const { name } = LIBRARY`: names that miss it, adding it, and tidying it.

use std::collections::BTreeMap;

use openidea_plugin::{Diagnostic, Severity};

use crate::ast::{Id, Kind};
use crate::model::{Edit, File, Import, SymbolKind, World};

pub const MISSING: &str = "missing-library-import";
pub const UNUSED: &str = "unused-library-import";

/// A name of a library that is used without being imported.
pub struct Missing {
    pub node: Id,
    pub name: String,
    pub kind: SymbolKind,
    pub libraries: Vec<String>,
}

pub fn missing(world: World<'_>) -> Vec<Missing> {
    if world.is_library_source() {
        return Vec::new();
    }
    let t = &world.file.tree;
    let mut out = Vec::new();
    for node in t.ids() {
        let Kind::Ident(name) = t.kind(node) else { continue };
        if !world.file.free.contains(name) || world.file.local(node).is_some() || world.file.is_target(node) {
            continue;
        }
        if matches!(t.parent(node).map(|p| t.kind(p)), Some(Kind::Unary { op: "typeof", .. })) {
            continue;
        }
        let found: Vec<_> = world.libraries.iter().filter_map(|l| Some((l, l.symbols.get(name)?))).collect();
        let Some((_, first)) = found.first() else { continue };
        if world.library(name).is_some() || world.is_project_global(name) {
            continue;
        }
        let libraries = found.iter().map(|(l, _)| l.name.clone()).collect();
        out.push(Missing { node, name: name.clone(), kind: first.kind, libraries });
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
    for (_, unused) in unused(world) {
        let name = world.file.tree.name(unused).unwrap_or_default();
        let message = format!("Unused constant {name}");
        let mut d = Diagnostic::new(world.file.node_range(unused), Severity::Warning, message).code(UNUSED);
        d.unnecessary = true;
        out.push(d);
    }
    out
}

fn is_used(world: World<'_>, binding: Id) -> bool {
    let f = world.file;
    let name = f.tree.name(binding).unwrap_or_default();
    f.tree.ids().any(|id| matches!(f.tree.kind(id), Kind::Ident(n) if n == name) && f.local(id) == f.global(name))
        || world.is_used_elsewhere(name)
}

/// The imports of active libraries nothing in the project uses: the property and its local name.
fn unused(world: World<'_>) -> Vec<(Id, Id)> {
    let imports = world.file.imports.iter().filter(|i| i.rest.is_none() && world.library(&i.library).is_some());
    imports
        .flat_map(|i| &i.props)
        .filter_map(|p| Some((p.node, p.binding?)))
        .filter(|(_, binding)| !is_used(world, *binding))
        .collect()
}

/// The edit that imports `name`: into an existing import of the library, or as a new statement.
pub fn add(file: &File, library: &str, name: &str) -> Edit {
    match file.imports.iter().find(|i| i.library == library) {
        Some(import) => add_to(file, import, name),
        None => new_statement(file, library, name),
    }
}

fn insert(at: u32, text: String) -> Edit {
    Edit { start: at, end: at, text }
}

fn add_to(file: &File, import: &Import, name: &str) -> Edit {
    let t = &file.tree;
    let pattern = t.node(import.pattern);
    if let Some(rest) = import.rest {
        return insert(t.node(rest).start, format!("{name}, "));
    }
    let Some(last) = import.props.last() else {
        return Edit { start: pattern.start, end: pattern.end, text: format!("{{ {name} }}") };
    };
    let last = t.node(last.node);
    let src = &t.text;
    let line_start = src[..last.start as usize].rfind('\n').map_or(0, |i| i + 1);
    let before = &src[line_start..last.start as usize];
    if src[pattern.start as usize..pattern.end as usize].contains('\n') && before.trim().is_empty() {
        // with a trailing comma the new line gets one too
        let comma = src[last.end as usize..].find(',').map(|i| last.end + i as u32);
        return match comma.filter(|c| *c < pattern.end && src[last.end as usize..*c as usize].trim().is_empty()) {
            Some(comma) => insert(comma + 1, format!("\n{before}{name},")),
            None => insert(last.end, format!(",\n{before}{name}")),
        };
    }
    insert(last.end, format!(", {name}"))
}

fn new_statement(file: &File, library: &str, name: &str) -> Edit {
    let t = &file.tree;
    let semicolon = if uses_semicolons(file) { ";" } else { "" };
    let statement = format!("const {{ {name} }} = {library}{semicolon}");
    // below the imports of other libraries
    if let Some(import) = file.imports.last() {
        return insert(t.node(import.statement).end, format!("\n{statement}"));
    }
    let src = &t.text;
    let prologue = t.prologue_end as usize;
    let mut at = prologue;
    // comments at the top stay there, but a comment right above a declaration belongs to it
    let first = t.top_level().first().map_or(src.len(), |s| t.node(*s).start as usize);
    let mut end = at;
    for c in t.comments.iter().filter(|c| c.start as usize >= prologue && c.end as usize <= first) {
        if !src[end..c.start as usize].trim().is_empty() {
            break;
        }
        end = c.end as usize;
        let gap = &src[end..src.len() - src[end..].trim_start().len()];
        if gap.matches('\n').count() > 1 || first == src.len() {
            at = end;
        }
    }
    if at > 0 {
        let gap = if src[at..].trim().is_empty() { "\n" } else { "" };
        return insert(at as u32, format!("\n\n{statement}{gap}"));
    }
    let lead = src.len() - src.trim_start().len();
    let gap = if src.trim().is_empty() { "\n" } else { "\n\n" };
    insert(lead as u32, format!("{statement}{gap}"))
}

/// True if most of the first statements end with a semicolon.
fn uses_semicolons(file: &File) -> bool {
    const SAMPLE: usize = 15;
    let t = &file.tree;
    let ends = t
        .ids()
        .filter(|id| match t.kind(*id) {
            Kind::ExprStmt(_) => true,
            Kind::Variable { .. } => !matches!(t.parent(*id).map(|p| t.kind(p)), Some(Kind::For(_))),
            _ => false,
        })
        .take(SAMPLE)
        .map(|id| t.src(id).ends_with(';'));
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
    if world.is_library_source() {
        return out;
    }
    let unused: Vec<Id> = unused(world).into_iter().map(|(prop, _)| prop).collect();
    let mut groups: BTreeMap<(String, u8), Vec<&Import>> = BTreeMap::new();
    for import in &f.imports {
        // a statement that declares more, and one with a rest, which holds what isn't listed, stay as they are
        let alone = matches!(t.kind(import.statement), Kind::Variable { declarators, .. } if declarators.len() == 1);
        if alone && import.rest.is_none() && world.library(&import.library).is_some() {
            groups.entry((import.library.clone(), import.keyword as u8)).or_default().push(import);
        }
    }
    for imports in groups.values() {
        let mut names: Vec<(String, String)> = Vec::new();
        for prop in imports.iter().flat_map(|i| &i.props) {
            if unused.contains(&prop.node) {
                out.removed += 1;
                continue;
            }
            let item = (prop.name.to_lowercase(), t.src(prop.node).to_owned());
            if !names.contains(&item) {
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
        let pattern = t.node(first.pattern);
        let text = pattern_text(t.src(first.pattern), &names);
        if text != t.src(first.pattern) {
            out.edits.push(Edit { start: pattern.start, end: pattern.end, text });
        }
    }
    out.edits.sort_by_key(|e| e.start);
    out
}

/// The pattern with these names, one per line if it was.
fn pattern_text(old: &str, names: &[String]) -> String {
    let Some(first_line) = old.split('\n').nth(1) else { return format!("{{ {} }}", names.join(", ")) };
    let indent: String = first_line.chars().take_while(|c| c.is_whitespace()).collect();
    let close: String = old.rsplit('\n').next().unwrap_or("}").to_owned();
    let trailing = old.trim_end_matches('}').trim_end().ends_with(',');
    let body = names.iter().map(|n| format!("{indent}{n}")).collect::<Vec<_>>().join(",\n");
    format!("{{\n{body}{}\n{close}", if trailing { "," } else { "" })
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
        if src[..start].trim().is_empty() {
            let blank = src[end..].find('\n').map_or(src.len(), |i| end + i + 1);
            if src[end..blank].trim().is_empty() {
                end = blank;
            }
        }
    }
    Edit { start: start as u32, end: end as u32, text: String::new() }
}
