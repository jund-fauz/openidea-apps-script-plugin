//! Names of libraries that import themselves, values of string enums, and keys of objects passed
//! to flattened rest parameters. The rest of the list comes from the language server.

use std::collections::BTreeMap;
use std::rc::Rc;

use openidea_plugin::{Location, TextEdit};
use openidea_plugin::providers::{CompletionItem, CompletionKind, CompletionList};

use crate::ast::{Id, Kind};
use crate::imports;
use crate::model::{Def, File, Library, Symbol, SymbolKind, World, class_of, function_of};
use crate::types::{Ty, union};

const PLACEHOLDER: &str = "__caret__";
/// Above this many names the list is cut to those that match what is typed.
const MAX_ITEMS: usize = 1000;

/// What completion looks at besides the document.
pub struct Context<'a> {
    pub path: &'a str,
    pub project: &'a BTreeMap<String, Rc<File>>,
    pub libraries: &'a [Rc<Library>],
    pub types: &'a [Rc<File>],
    /// The language server knows the libraries' types (through the plugin's jsconfig.json).
    pub typed: bool,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

pub fn complete(context: &Context<'_>, text: &str, caret: usize) -> CompletionList {
    let start = text[..caret].rfind(|c| !is_word(c)).map_or(0, |i| {
        i + text[i..].chars().next().map_or(1, char::len_utf8)
    });
    let Some((file, exact)) = parse_at(context.path, text, start, caret) else { return CompletionList::default() };
    let world = World {
        file: &file,
        project: context.project,
        libraries: context.libraries,
        types: context.types,
    };
    if file.tree.in_comment(caret as u32) {
        return CompletionList::default();
    }
    let node = innermost(&file, caret as u32);
    let t = &file.tree;
    match t.kind(node) {
        Kind::Str(_) if exact => return enum_values(world, node, context.typed).into(),
        // inside the text of a string, a template, or a regular expression
        Kind::Str(_) | Kind::Template { .. } | Kind::Error => return CompletionList::default(),
        _ => {}
    }
    if let Some(object) = key_position(&file, node, caret as u32) {
        return keys(world, object, start as u32, caret as u32, context.typed, exact).into();
    }
    // after a dot, or where a name is declared
    let before = text[..start].trim_end();
    let after_dot = before.ends_with('.') && !before.ends_with("...");
    let object = before.trim_end_matches('.');
    let object = &object[object.rfind(|c| !is_word(c) && c != '.').map_or(0, |i| i + 1)..];
    if after_dot
        && !context.typed
        && file.lookup(object, node).is_none()
        && let Some(library) = world.library(object)
    {
        let members = library.symbols.iter().map(|(name, symbol)| symbol_item(library, name, symbol));
        return members.collect::<Vec<_>>().into();
    }
    if after_dot || matches!(t.kind(node), Kind::Binding(_) | Kind::Name(_) | Kind::Num(_) | Kind::ObjectPattern { .. })
    {
        return CompletionList::default();
    }
    let mut list = library_names(world, node, text, start, caret);
    if !context.typed && !world.is_library_source() {
        list.items.extend(globals(world, node));
    }
    list
}

/// Names other files of the project declare. Without the plugin's jsconfig.json the language
/// server takes each file for a module of its own.
fn globals(world: World<'_>, at: Id) -> Vec<CompletionItem> {
    let mut names: BTreeMap<&str, CompletionItem> = BTreeMap::new();
    for file in world.others() {
        for (name, id) in file.globals() {
            if world.file.lookup(name, at).is_some() {
                continue;
            }
            let kind = if function_of(&file.tree, id).is_some() {
                CompletionKind::Function
            } else if class_of(&file.tree, id).is_some() {
                CompletionKind::Class
            } else {
                CompletionKind::Variable
            };
            let mut item = CompletionItem::new(name, kind);
            item.detail = file.path.rsplit('/').next().map(str::to_owned);
            names.entry(name).or_insert(item);
        }
    }
    names.into_values().collect()
}

/// Where the library name, or the global of another file, at the offset is declared.
pub fn definition(world: World<'_>, offset: u32) -> Option<Location> {
    let t = &world.file.tree;
    let node = innermost(world.file, offset);
    let parent = t.parent(node)?;
    let at = match (t.kind(node), t.kind(parent)) {
        (Kind::Name(_), Kind::Dot { name, .. }) if *name == node => parent,
        (Kind::Ident(_), _) => node,
        // a name in `const { name } = MASTER`
        (Kind::Name(_) | Kind::Binding(_), Kind::PatternProp { value, .. }) => {
            let (library, name) = world.file.imported(*value)?;
            return Some(location(world.library(library)?.definition(name)?));
        }
        _ => return None,
    };
    let missing = || {
        let name = t.ident(at).filter(|_| world.file.local(at).is_none())?;
        world.libraries.iter().find_map(|l| l.definition(name))
    };
    let found = world.resolve(Def { file: world.file, id: at }).or_else(missing)?;
    (found.file.path != world.file.path).then(|| location(found))
}

fn location(def: Def<'_>) -> Location {
    Location { path: def.file.path.clone(), range: def.file.node_range(def.id) }
}

/// The document as a tree, with a name at the caret if it doesn't parse without one. The flag
/// tells whether it is the text as it is.
fn parse_at(path: &str, text: &str, start: usize, caret: usize) -> Option<(File, bool)> {
    if let Some(file) = File::parse(path, text) {
        return Some((file, true));
    }
    let named = format!("{}{PLACEHOLDER}{}", &text[..caret], &text[caret..]);
    if let Some(file) = File::parse(path, &named) {
        return Some((file, false));
    }
    // the line being typed is broken in some other way: keep only the word in it
    let line_start = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[caret..].find('\n').map_or(text.len(), |i| caret + i);
    let blank = |s: &str| " ".repeat(s.len());
    let line = blank(&text[line_start..start]) + &text[start..caret] + PLACEHOLDER;
    File::parse(path, &format!("{}{line}{}", &text[..line_start], &text[line_end..])).map(|f| (f, false))
}

/// The smallest node around the caret; one that ends or starts at the caret counts if a word does.
fn innermost(file: &File, caret: u32) -> Id {
    let t = &file.tree;
    let word_before = t.text[..caret as usize].ends_with(is_word);
    let word_after = t.text[caret as usize..].starts_with(is_word);
    let mut at = t.root;
    loop {
        let holds = |id: &Id| {
            let n = t.node(*id);
            (n.start < caret || n.start == caret && word_after) && (caret < n.end || caret == n.end && word_before)
        };
        // a shorthand's key and value are at the same place; the last one is the value
        match t.children(at).into_iter().rfind(holds) {
            Some(child) => at = child,
            None => return at,
        }
    }
}

/// The object literal in which a key is being typed at the caret.
fn key_position(file: &File, node: Id, caret: u32) -> Option<Id> {
    let t = &file.tree;
    let mut at = node;
    loop {
        match t.kind(at) {
            Kind::Object(_) if t.node(at).start < caret => return Some(at),
            Kind::Prop { key, shorthand, computed, .. } => {
                let on_key = caret <= t.node(*key).end && !computed;
                return if on_key || *shorthand { t.parent(at) } else { None };
            }
            Kind::Ident(_) | Kind::Name(_) => at = t.parent(at)?,
            _ => return None,
        }
    }
}

/// The strings an enum allows, inside a string passed for it.
fn enum_values(world: World<'_>, node: Id, typed: bool) -> Vec<CompletionItem> {
    let value = Def { file: world.file, id: node };
    let Some((ty, flattened)) = world.expected(value) else { return Vec::new() };
    // the editor lists what the language server and a plugin both offer twice
    if typed && !flattened && !is_own_rest(world, value) {
        return Vec::new();
    }
    let n = world.file.tree.node(node);
    let quoted = world.file.range(n.start + 1, n.end - 1);
    let mut out: Vec<CompletionItem> = Vec::new();
    let t = &world.file.tree;
    // a string where an array belongs is no item of it
    let in_array = t.parent(node).is_some_and(|p| matches!(t.kind(p), Kind::Array(_)));
    let types = if in_array { world.object_types(&ty) } else { ty.members().to_vec() };
    for ty in types {
        if let Ty::Lit(text) = ty {
            let mut item = CompletionItem::new(&text, CompletionKind::EnumMember);
            item.replace = Some(quoted);
            item.sort_text = Some(format!("0{:03}", out.len()));
            out.push(item);
        }
    }
    out
}

/// True if the value is for `...items` of the project's own function with `@param {T} items`. TypeScript reads T as the
/// type of the whole array, which is only corrected in the copies of libraries.
fn is_own_rest(world: World<'_>, value: Def<'_>) -> bool {
    let t = value.tree();
    let mut argument = value.id;
    let call = t.ancestors(value.id).find(|a| match t.kind(*a) {
        Kind::Call { .. } => true,
        _ => {
            argument = *a;
            false
        }
    });
    let Some(call) = call.map(|c| value.at(c)) else { return false };
    let Kind::Call { args, .. } = call.kind() else { return false };
    let Some(parameter) = args.iter().position(|a| *a == argument).and_then(|i| world.parameter(call, i)) else {
        return false;
    };
    let is_library = |f: Def<'_>| world.libraries.iter().any(|l| l.holds(&f.file.path));
    parameter.rest && !matches!(parameter.ty, Ty::Array(_)) && world.called(call, 0).is_some_and(|f| !is_library(f))
}

/// The keys an object may still have. Replaces the key the caret is in.
fn keys(world: World<'_>, object: Id, start: u32, caret: u32, typed: bool, exact: bool) -> Vec<CompletionItem> {
    let t = &world.file.tree;
    let literal = Def { file: world.file, id: object };
    let Some((ty, flattened)) = world.expected(literal) else { return Vec::new() };
    let Kind::Object(props) = t.kind(object) else { return Vec::new() };
    let mut others = Vec::new();
    let mut existing = None;
    for prop in props {
        let Kind::Prop { key, shorthand, .. } = t.kind(*prop) else { continue };
        let k = t.node(*key);
        if k.start <= caret && caret <= k.end {
            existing = (exact && !shorthand && matches!(t.kind(*key), Kind::Name(_))).then_some(k.end);
        } else {
            others.extend(t.key_name(*key));
        }
    }
    if typed && !flattened && existing.is_none() && !is_own_rest(world, literal) {
        return Vec::new();
    }
    let mut out: Vec<CompletionItem> = Vec::new();
    let records: Vec<_> = world.object_types(&ty).iter().filter_map(|o| world.props(o)).collect();
    for (name, ty) in records.iter().flat_map(|r| r.iter()) {
        if others.contains(name) || out.iter().any(|i| i.label == *name) || !name.chars().all(is_word) {
            continue;
        }
        let mut item = CompletionItem::new(name, CompletionKind::Property);
        let some = union(ty.members().iter().filter(|m| !matches!(m, Ty::Nothing)).cloned());
        item.detail = (!ty.is_unknown()).then(|| some.text());
        item.sort_text = Some(format!("0{:03}", out.len()));
        match existing {
            Some(end) => item.replace = Some(world.file.range(start, end)),
            None => item.insert_text = format!("{name}: "),
        }
        out.push(item);
    }
    out
}

/// Names of the active libraries that aren't in scope; choosing one imports it.
fn library_names(world: World<'_>, at: Id, text: &str, start: usize, caret: usize) -> CompletionList {
    let typed = &text[start..caret];
    let in_scope = |name: &str| world.file.lookup(name, at).is_some() || world.is_project_global(name);
    let mut found = Vec::new();
    let t = &world.file.tree;
    // a default value in a pattern: the import would be used before it is there
    if t.ancestors(at).any(|a| matches!(t.kind(a), Kind::ObjectPattern { .. })) {
        return CompletionList::default();
    }
    for library in world.foreign_libraries() {
        let symbols = library.symbols.iter().filter(|(name, _)| !in_scope(name));
        found.extend(symbols.map(|(name, symbol)| (library, name, symbol)));
    }
    let incomplete = found.len() > MAX_ITEMS;
    if incomplete {
        found.retain(|(_, name, _)| matches(name, typed));
        found.truncate(MAX_ITEMS);
    }
    let called = text[caret..].starts_with('(');
    // the edits are for the document, which may differ from what was parsed
    let document = File::parse(&world.file.path, text);
    let items = found.into_iter().map(|(library, name, symbol)| {
        let signature = library.signature(symbol);
        let mut item = symbol_item(library, name, symbol);
        item.detail = Some(format!("{signature}  (auto-import from {})", library.name));
        // below the names already in scope
        item.sort_text = Some(format!("~{name}"));
        if symbol.kind == SymbolKind::Function && !called {
            item.snippet = true;
            let name = name.replace('$', "\\$");
            item.insert_text = if signature == "()" { format!("{name}()$0") } else { format!("{name}($0)") };
        }
        let file = document.as_ref().unwrap_or(world.file);
        let edit = imports::add(file, &library.name, name);
        let range = file.range(edit.start, edit.end);
        item.additional_edits = vec![TextEdit { range, text: edit.text }];
        item
    });
    CompletionList { items: items.collect(), incomplete }
}

fn symbol_item(library: &Library, name: &str, symbol: &Symbol) -> CompletionItem {
    let kind = match symbol.kind {
        SymbolKind::Function => CompletionKind::Function,
        SymbolKind::Class => CompletionKind::Class,
        SymbolKind::Constant => CompletionKind::Constant,
    };
    let mut item = CompletionItem::new(name, kind);
    item.detail = Some(library.signature(symbol));
    item
}

/// True if the typed letters appear in the name in this order.
fn matches(name: &str, typed: &str) -> bool {
    let mut letters = name.chars().flat_map(char::to_lowercase);
    typed.chars().flat_map(char::to_lowercase).all(|c| letters.any(|l| l == c))
}
