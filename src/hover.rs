//! What the pointer shows on a library name that isn't imported yet. The language server knows
//! nothing of such a name; imported names it explains by itself.

use openidea_plugin::hover::Hover;

use crate::imports;
use crate::jsdoc::{self, Tag};
use crate::model::{Library, Symbol, SymbolKind, World};

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The name around the offset.
pub fn word_at(text: &str, offset: usize) -> &str {
    let start = text[..offset].rfind(|c| !is_word(c)).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let end = text[offset..].find(|c| !is_word(c)).map_or(text.len(), |i| offset + i);
    &text[start..end]
}

pub fn find(world: World<'_>, offset: u32) -> Option<Hover> {
    let t = &world.file.tree;
    let is_here = |id| t.node(id).start <= offset && offset <= t.node(id).end;
    let missing = imports::missing(world).into_iter().find(|m| is_here(m.node))?;
    let libraries = missing.libraries.iter().filter_map(|name| world.foreign_library(name));
    let texts: Vec<String> =
        libraries.filter_map(|l| Some(describe(l, &missing.name, l.symbols.get(&missing.name)?))).collect();
    Some(Hover::new(texts.join("\n\n---\n\n")).range(world.file.node_range(missing.node)))
}

fn describe(library: &Library, name: &str, symbol: &Symbol) -> String {
    let tree = &library.files[symbol.file].tree;
    let declaration = tree.parent(symbol.binding).unwrap_or(symbol.binding);
    let doc = tree.jsdoc_of(declaration).map(|(doc, _)| doc).unwrap_or_default();
    let tags = jsdoc::tags(doc);
    let signature = library.signature(symbol);
    let code = match symbol.kind {
        SymbolKind::Function => format!("function {name}{}", with_types(&signature, &tags)),
        SymbolKind::Class => format!("class {name}"),
        SymbolKind::Constant => format!("const {name}{signature}"),
    };
    let mut out = format!("```javascript\n{code}\n```\n\nNot imported from {}", library.name);
    for part in paragraphs(doc) {
        out += "\n\n";
        out += &part;
    }
    out
}

/// `(a, b)` with the types JSDoc gives them, and that of the result.
fn with_types(signature: &str, tags: &[Tag]) -> String {
    let names = signature.trim_matches(['(', ')']).split(", ").filter(|n| !n.is_empty());
    let typed = names.map(|name| {
        let Some(tag) = tags.iter().find(|t| t.tag == "param" && t.name == name) else { return name.to_owned() };
        let Some((ty, _)) = &tag.ty else { return name.to_owned() };
        let optional = if tag.rest.starts_with('[') || ty.ends_with('=') { "?" } else { "" };
        format!("{name}{optional}: {}", ty.trim_end_matches('='))
    });
    let result = tags.iter().find(|t| matches!(t.tag.as_str(), "return" | "returns")).and_then(|t| t.ty.as_ref());
    let result = result.map(|(ty, _)| format!(": {ty}")).unwrap_or_default();
    format!("({}){result}", typed.collect::<Vec<_>>().join(", "))
}

/// The description and the tags of a JSDoc comment as Markdown.
fn paragraphs(doc: &str) -> Vec<String> {
    let inside = doc.trim_start_matches("/**").trim_end_matches("*/");
    let mut parts = vec![String::new()];
    for line in inside.lines() {
        let line = line.trim_start();
        let line = line.strip_prefix('*').map_or(line, |l| l.strip_prefix(' ').unwrap_or(l)).trim_end();
        if line.trim_start().starts_with('@') {
            parts.push(String::new());
        }
        if let Some(part) = parts.last_mut() {
            part.push_str(line);
            part.push('\n');
        }
    }
    let description = parts.remove(0).trim().to_owned();
    let tags = parts.iter().map(|part| tag_text(part));
    std::iter::once(description).chain(tags).filter(|p| !p.is_empty()).collect()
}

fn tag_text(text: &str) -> String {
    // a tag has something in front of it
    let Some(tag) = jsdoc::tags(&format!(" {text}")).into_iter().next() else { return text.trim().to_owned() };
    let more = text.split_once('\n').map_or("", |(_, more)| more).trim_end();
    if tag.tag == "example" {
        return format!("*@example*\n```javascript\n{}\n```", format!("{}\n{more}", tag.rest).trim_matches('\n'));
    }
    let is_named = matches!(tag.tag.as_str(), "param" | "property" | "prop" | "typedef" | "template");
    let (name, about) = if is_named {
        // `[name=default]` is one word
        let end = if tag.rest.starts_with('[') { tag.rest.find(']').map(|i| i + 1) } else { None };
        let (name, about) = tag.rest.split_at(end.unwrap_or_else(|| tag.name.len().min(tag.rest.len())));
        (format!(" `{name}`"), about)
    } else {
        (String::new(), tag.rest.as_str())
    };
    let about = format!("{}\n{more}", about.trim().trim_start_matches("- "));
    let about = about.trim();
    let about = if about.is_empty() { String::new() } else { format!(" — {about}") };
    format!("*@{}*{name}{about}", tag.tag)
}
