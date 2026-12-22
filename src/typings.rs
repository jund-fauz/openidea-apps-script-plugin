//! What the language server needs to know a project is Apps Script: a base for its
//! `jsconfig.json`, and the active libraries as typed globals. All of it is written to the
//! plugin's own folder; the project only gets the `jsconfig.json` that extends it.

use std::collections::BTreeMap;

use serde_json::json;

use crate::ast::{Id, Kind};
use crate::jsdoc::{self, TypeExpr};
use crate::model::{Def, File, Library, SymbolKind, World};
use crate::types::Ty;

/// Generated files by name.
pub type Files = BTreeMap<String, String>;

/// The copy of the types that comes with the plugin (`assets/bundle-types.py`). The version is in
/// the name, so that a newer copy doesn't have to be compared with an older one.
pub const BUNDLED_NAME: &str = "google-apps-script.2.0.19.d.ts";
pub const BUNDLED: &str = include_str!("../assets/google-apps-script.d.ts");

/// Where TypeScript finds the types of Apps Script itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BaseTypes {
    /// `node_modules/@types/google-apps-script` of the project.
    Project,
    /// The `index.d.ts` of a copy elsewhere.
    File(String),
    /// The copy that comes with the plugin, next to the generated files.
    Bundled,
    /// The project uses libraries without them.
    None,
    /// The environment is off: what the IDE assumes for a project without a configuration.
    Off,
}

pub fn base_name(key: &str) -> String {
    format!("{key}.base.json")
}

/// The `jsconfig.json` of a project. `exclude` are folders of library sources in it.
pub fn jsconfig(base_path: &str, exclude: &[String]) -> String {
    let exclude: Vec<&str> = std::iter::once("node_modules").chain(exclude.iter().map(String::as_str)).collect();
    let config = json!({ "extends": base_path, "include": ["**/*.js"], "exclude": exclude });
    serde_json::to_string_pretty(&config).unwrap_or_default() + "\n"
}

/// Whether a `jsconfig.json` is one the plugin wrote (maybe on another computer), unchanged.
pub fn is_own_jsconfig(text: &str) -> bool {
    let Ok(serde_json::Value::Object(config)) = serde_json::from_str(text) else { return false };
    let base = config.get("extends").and_then(|e| e.as_str()).and_then(|e| e.rsplit('/').next());
    let key = base.and_then(|b| b.strip_suffix(".base.json")).and_then(|b| b.strip_prefix('p'));
    key.is_some_and(|k| k.len() == 16 && k.chars().all(|c| c.is_ascii_hexdigit()))
        && config.keys().all(|k| matches!(k.as_str(), "extends" | "include" | "exclude"))
        && config.get("include") == Some(&json!(["**/*.js"]))
}

/// The files a project's `jsconfig.json` extends. `world.file` can be any file.
pub fn generate(world: World<'_>, key: &str, types: &BaseTypes) -> Files {
    let mut files = Files::new();
    for library in world.libraries {
        if library.files.iter().any(|f| !f.path.ends_with(".d.ts")) {
            files.insert(format!("{key}.{}.js", library.name), library_source(world, library));
        }
        for (i, file) in library.files.iter().filter(|f| f.path.ends_with(".d.ts")).enumerate() {
            if let Some(text) = library_declarations(library, file) {
                files.insert(format!("{key}.{}.{i}.d.ts", library.name), text);
            }
        }
    }
    files.insert(format!("{key}.globals.d.ts"), globals(world));
    let mut names: Vec<&str> = files.keys().map(String::as_str).collect();
    match types {
        BaseTypes::File(path) => names.push(path),
        BaseTypes::Bundled => names.push(BUNDLED_NAME),
        BaseTypes::Project | BaseTypes::None | BaseTypes::Off => {}
    }
    let packages: &[&str] = if *types == BaseTypes::Project { &["google-apps-script"] } else { &[] };
    let options = if *types == BaseTypes::Off {
        json!({
            "allowJs": true,
            "checkJs": false,
            "noEmit": true,
            "target": "ES2022",
            "moduleDetection": "force",
            "module": "ESNext",
            "moduleResolution": "bundler",
            "jsx": "preserve"
        })
    } else {
        json!({
            "allowJs": true,
            "checkJs": false,
            "noEmit": true,
            "target": "ES2020",
            "lib": ["ES2020"],
            "types": packages,
            // files without `import` or `export` are scripts that share one global scope
            "moduleDetection": "legacy",
            "module": "ESNext",
            "moduleResolution": "bundler",
            "strict": false
        })
    };
    let base = json!({ "compilerOptions": options, "files": names });
    files.insert(base_name(key), serde_json::to_string_pretty(&base).unwrap_or_default() + "\n");
    files
}

/// The library as one object, so that its names don't become globals themselves.
fn library_source(world: World<'_>, library: &Library) -> String {
    let mut out = format!("// A copy of the library {0}, for its types only.\nvar {0} = (() => {{\n", library.name);
    for file in library.files.iter().filter(|f| !f.path.ends_with(".d.ts")) {
        out += &with_flattened_parameters(world, file);
        out.push('\n');
    }
    let names: Vec<&str> = library
        .symbols
        .iter()
        .filter(|(_, s)| !library.files[s.file].path.ends_with(".d.ts"))
        .map(|(n, _)| n.as_str())
        .collect();
    out += &format!("return {{ {} }}\n}})()\n", names.join(", "));
    out
}

/// The source with `{T}` of flattened rest parameters written as what they take.
fn with_flattened_parameters(world: World<'_>, file: &File) -> String {
    let t = &file.tree;
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for id in t.ids() {
        let Some(name) = world.flattened_parameter(Def { file, id }) else { continue };
        let Some((doc, start)) = t.jsdoc_of(id) else { continue };
        let tag = jsdoc::tags(doc).into_iter().find(|t| t.tag == "param" && t.name == name);
        let Some((ty, offset)) = tag.and_then(|t| t.ty) else { continue };
        let start = start as usize + offset;
        let item = ty.trim_start_matches("...").to_owned();
        edits.push((start, start + ty.len(), format!("...(({item})|({item})[]|({item})[][])")));
    }
    edits.sort();
    let mut out = t.text.clone();
    for (start, end, text) in edits.into_iter().rev() {
        out.replace_range(start..end, &text);
    }
    out
}

/// A `.d.ts` of the library without its `const LIBRARY: typeof globalThis`, which the copy of the
/// sources declares better. `None` if nothing else is in it.
fn library_declarations(library: &Library, file: &File) -> Option<String> {
    let t = &file.tree;
    let has_sources = library.files.iter().any(|f| !f.path.ends_with(".d.ts"));
    let own = |id: &Id| {
        let Kind::Variable { declarators, .. } = t.kind(*id) else { return false };
        declarators.iter().any(|d| matches!(t.kind(*d), Kind::Declarator { target, .. } if t.name(*target) == Some(&library.name)))
    };
    let statements: Vec<Id> = t.ids().filter(|id| own(id)).collect();
    if !has_sources || statements.is_empty() {
        return Some(t.text.clone());
    }
    let declares = t.ids().any(|id| match t.kind(id) {
        Kind::Variable { .. } => !own(&id),
        Kind::Interface { .. } | Kind::TypeAlias { .. } | Kind::Function { .. } | Kind::Class { .. } => true,
        _ => false,
    });
    let mut out = t.text.clone();
    for id in statements.into_iter().rev() {
        let n = t.node(id);
        out.replace_range(n.start as usize..n.end as usize, "");
    }
    declares.then_some(out)
}

/// Global types: classes and typedefs of the libraries, and the names of string enums.
fn globals(world: World<'_>) -> String {
    let mut types: BTreeMap<String, String> = BTreeMap::new();
    for library in world.libraries {
        for (name, symbol) in &library.symbols {
            if symbol.kind != SymbolKind::Class {
                continue;
            }
            let templates = world.class_templates(Def { file: &library.files[symbol.file], id: symbol.binding });
            let class = format!("typeof {}.{name}", library.name);
            let ty = if templates.is_empty() {
                format!("type {name} = InstanceType<{class}>")
            } else {
                let params: Vec<String> = templates.iter().map(|t| format!("{t} = any")).collect();
                format!("type {name}<{}> = InstanceType<{class}<{}>>", params.join(", "), templates.join(", "))
            };
            types.entry(name.clone()).or_insert(ty);
        }
        for file in &library.files {
            for (name, ty) in &file.typedefs {
                types.entry(name.clone()).or_insert_with(|| format!("type {name} = {}", text(ty)));
            }
        }
    }
    let mut enums = BTreeMap::new();
    let libraries = world.libraries.iter().flat_map(|l| l.files.iter().map(|f| &**f));
    for file in world.project.values().map(|f| &**f).chain(libraries) {
        let docs = file.tree.comments.iter().filter(|c| c.jsdoc);
        for tag in docs.flat_map(|c| jsdoc::tags(&file.tree.text[c.start as usize..c.end as usize])) {
            if let Some((ty, _)) = &tag.ty {
                enum_names(world, file, &jsdoc::parse(ty), false, &mut enums);
            }
        }
    }
    for (name, value) in enums {
        types.entry(name.clone()).or_insert_with(|| format!("type {name} = {}", json!(value)));
    }
    let types: String = types.into_values().map(|t| t + "\n").collect();
    format!("// Types of the active Apps Script libraries, and the string enums JSDoc names.\n{types}")
}

fn enum_names(world: World<'_>, file: &File, ty: &TypeExpr, in_union: bool, out: &mut BTreeMap<String, String>) {
    let mut each = |types: &[TypeExpr], in_union| types.iter().for_each(|t| enum_names(world, file, t, in_union, out));
    match ty {
        TypeExpr::Name(name, args) if args.is_empty() && !name.contains('.') => {
            if let Some(value) = world.enum_value(file.path.as_str(), name, in_union) {
                out.insert(name.clone(), value);
            }
        }
        TypeExpr::Name(_, args) => each(args, false),
        TypeExpr::Union(members) => each(members, true),
        TypeExpr::Array(item) => each(std::slice::from_ref(item), false),
        TypeExpr::Object(props) => props.iter().for_each(|(_, t)| enum_names(world, file, t, false, out)),
        _ => {}
    }
}

/// A JSDoc type as TypeScript writes it.
fn text(ty: &TypeExpr) -> String {
    let list = |types: &[TypeExpr], separator: &str| types.iter().map(text).collect::<Vec<_>>().join(separator);
    match ty {
        TypeExpr::Unknown => "any".into(),
        TypeExpr::Number => "number".into(),
        TypeExpr::Text(s) => json!(s).to_string(),
        TypeExpr::Array(item) => format!("({})[]", text(item)),
        TypeExpr::Union(members) => list(members, " | "),
        TypeExpr::Object(props) => {
            let props: Vec<String> = props.iter().map(|(n, t)| format!("{}?: {}", json!(n), text(t))).collect();
            format!("{{ {} }}", props.join("; "))
        }
        TypeExpr::Name(name, args) => match (name.as_str(), &args[..]) {
            ("Object" | "object" | "Function", _) => "any".into(),
            ("Array", []) => "any[]".into(),
            (_, []) => name.clone(),
            _ => format!("{name}<{}>", list(args, ", ")),
        },
    }
}

impl<'a> World<'a> {
    /// The string a bare JSDoc name stands for, if it is no type.
    fn enum_value(self, path: &str, name: &str, in_union: bool) -> Option<String> {
        let files = || self.project.values().chain(self.libraries.iter().flat_map(|l| &l.files));
        let file = files().find(|f| f.path == path)?;
        match self.written_name(file, name, in_union) {
            Ty::Lit(value) => Some(value),
            _ => None,
        }
    }
}
