//! What the language server needs to know a project is Apps Script: the active libraries as typed
//! globals, and a configuration that a project's own `jsconfig.json` or `tsconfig.json` can extend.
//! All of it is written to the plugin's own folder.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::json;

use crate::ast::{FnKind, Id, Keyword, Kind, Tree};
use crate::jsdoc::{self, Template, TypeExpr};
use crate::model::{Def, File, Library, SymbolKind, World, bound_by, declared_by};
use crate::types::Ty;

/// Generated files by name.
pub type Files = BTreeMap<String, String>;

/// The copy of the types that comes with the plugin (`assets/bundle-types.py`). The versions are in
/// the name, so that a newer copy doesn't have to be compared with an older one.
pub const BUNDLED_NAME: &str = "google-apps-script.2.0.19-0.2.0.d.ts";
pub const BUNDLED_LABEL: &str = "@types/google-apps-script 2.0.19 + @jund-fauz/google-apps-script-types 0.2.0";
pub const BUNDLED: &str = include_str!("../assets/google-apps-script.d.ts");

/// The syntax Apps Script reads.
const TARGET: &str = "ES2020";
/// TypeScript's own libraries that Apps Script has: no DOM. Each has those before it, but an older
/// TypeScript doesn't know the last ones.
pub const LIBS: [&str; 5] = ["ES2020", "ES2021", "ES2022", "ES2023", "ES2024"];
/// What ES2025 adds (`assets/bundle-es2025.py`): only TypeScript 6 has a library for it, and the
/// language server comes with an older one.
pub const ES2025_NAME: &str = "es2025.d.ts";
pub const ES2025: &str = include_str!("../assets/es2025.d.ts");

pub fn base_name(key: &str) -> String {
    format!("{key}.base.json")
}

/// Whether a `jsconfig.json` is one the plugin wrote before 0.8.0 (maybe on another computer), unchanged.
pub fn is_own_jsconfig(text: &str) -> bool {
    let Ok(serde_json::Value::Object(config)) = serde_json::from_str(text) else { return false };
    let base = config.get("extends").and_then(|e| e.as_str()).and_then(|e| e.rsplit('/').next());
    let key = base.and_then(|b| b.strip_suffix(".base.json")).and_then(|b| b.strip_prefix('p'));
    key.is_some_and(|k| k.len() == 16 && k.chars().all(|c| c.is_ascii_hexdigit()))
        && config.keys().all(|k| matches!(k.as_str(), "extends" | "include" | "exclude"))
        && config.get("include") == Some(&json!(["**/*.js"]))
}

/// The sources of a library, without its `.d.ts` files.
fn sources(library: &Library) -> impl Iterator<Item = &File> {
    library.files.iter().map(|f| &**f).filter(|f| !f.path.ends_with(".d.ts"))
}

/// The declarations of the active libraries. `world.file` can be any file.
pub fn generate(world: World<'_>, key: &str) -> Files {
    let mut files = Files::new();
    let mut taken = declared_types(world);
    let mut types = BTreeMap::new();
    for library in world.libraries {
        class_types(world, library, &mut taken, &mut types);
        if sources(library).next().is_some() {
            let text = library_source(world, library) + &typedefs(library, &mut taken);
            files.insert(format!("{key}.{}.js", library.name), text);
        }
        for (i, file) in library.files.iter().filter(|f| f.path.ends_with(".d.ts")).enumerate() {
            if let Some(text) = library_declarations(library, file) {
                files.insert(format!("{key}.{}.{i}.d.ts", library.name), text);
            }
        }
    }
    files.insert(format!("{key}.globals.d.ts"), globals(world, &taken, types));
    files
}

/// The configuration that a project's own one can extend. `files` are the script libraries;
/// without them, the environment is off.
pub fn base_config(files: &[String]) -> String {
    let config = if files.is_empty() {
        json!({})
    } else {
        json!({
            "compilerOptions": {
                "allowJs": true,
                "checkJs": false,
                "noEmit": true,
                "target": TARGET,
                "lib": LIBS,
                "types": [],
                // files without `import` or `export` are scripts that share one global scope
                "moduleDetection": "legacy",
                "module": "ESNext",
                "moduleResolution": "bundler",
                "strict": false
            },
            "files": files
        })
    };
    serde_json::to_string_pretty(&config).unwrap_or_default() + "\n"
}

/// The library as one object, so that its names don't become globals themselves.
fn library_source(world: World<'_>, library: &Library) -> String {
    let constants = constants(library);
    let mut out = format!("// A copy of the library {0}, for its types only.\nvar {0} = (() => {{\n", library.name);
    for file in sources(library) {
        out += &corrected(world, file, &constants);
        out.push('\n');
    }
    let names: Vec<&str> = library
        .symbols
        .iter()
        .filter(|(_, s)| !library.files[s.file].path.ends_with(".d.ts"))
        .map(|(n, _)| n.as_str())
        .collect();
    let members = format!("{{ {} }}", names.join(", "));
    // `const` keeps the values of string constants as their types
    let has_constants = library.symbols.values().any(|s| s.kind == SymbolKind::Constant);
    let members = if has_constants { format!("/** @type {{const}} */ ({members})") } else { members };
    out + &format!("return {members}\n}})()\n")
}

/// Top-level names of a library that are declared once and never assigned again.
fn constants(library: &Library) -> HashSet<&str> {
    let mut declared: HashMap<&str, u32> = HashMap::new();
    let mut written = HashSet::new();
    for file in sources(library) {
        let t = &file.tree;
        let mut names = Vec::new();
        declared_by(t, t.top_level(), "", &mut names);
        names.into_iter().filter_map(|n| t.name(n)).for_each(|n| *declared.entry(n).or_default() += 1);
        for id in t.ids().filter(|id| matches!(t.kind(*id), Kind::Ident(_)) && is_written(file, *id)) {
            let Some(name) = t.name(id) else { continue };
            if file.local(id).is_none_or(|binding| file.global(name) == Some(binding)) {
                written.insert(name);
            }
        }
    }
    declared.into_iter().filter(|(name, count)| *count == 1 && !written.contains(name)).map(|(name, _)| name).collect()
}

/// True for a name that is assigned, also inside of a pattern.
fn is_written(file: &File, ident: Id) -> bool {
    let t = &file.tree;
    file.is_target(ident)
        || t.ancestors(ident)
            .take_while(|a| matches!(t.kind(*a), Kind::ArrayPattern(_) | Kind::WithDefault { .. }))
            .any(|a| matches!(t.kind(a), Kind::ArrayPattern(_)))
}

/// The source with changes that make TypeScript read it as Apps Script developers and WebStorm do, the ones
/// `findEdits` of `assets/checker.cjs` makes:
/// - `{T}` of a rest parameter is the type of each argument, where TypeScript takes it for that of the whole array;
///   arrays of T fit as well if the function flattens them;
/// - `@template` of a class belongs to the class, also after a `@typedef` in the same comment;
/// - a class that writes `this[key]` has members of any name;
/// - a global `var` that is never changed is a constant, whose value is its type;
/// - parameters without a documented type are optional, also next to documented ones;
/// - `module.exports` and `exports` don't make a script a module, whose names nobody else would see. Bundled packages
///   write them for Node.js, after checking that they exist.
///
/// A method that repeats `@template T` of its class means that one, as WebStorm reads it.
/// Classes that extend `Array<T>` also get the methods that return the class itself.
fn corrected(world: World<'_>, file: &File, constants: &HashSet<&str>) -> String {
    let t = &file.tree;
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let open: HashSet<Id> = t.ids().filter_map(|id| class_with_unknown_members(t, id)).collect();
    for id in t.ids() {
        let node = t.node(id);
        match t.kind(id) {
            Kind::Function { .. } => {
                parameter_edits(world, Def { file, id }, &mut edits);
                repeated_templates(Def { file, id }, &mut edits);
            }
            Kind::Class { .. } => {
                if let Some((doc, start)) = t.jsdoc_of(id)
                    && let Some(template) = jsdoc::taken_template(doc)
                {
                    let at = start as usize + template;
                    edits.push((at, at, "*/ /** ".into()));
                }
                if let Some(list) = ArrayClass::of(Def { file, id }) {
                    let end = node.end as usize - 1;
                    edits.push((end, end, list.source()));
                }
                if open.contains(&id) {
                    let end = node.end as usize - 1;
                    edits.push((end, end, ";\n[key: string]: any\n".into()));
                }
            }
            Kind::Variable { keyword: Keyword::Var, declarators } if t.top_level().contains(&id) => {
                let is_constant = |d: &Id| {
                    let Kind::Declarator { target, init: Some(_) } = t.kind(*d) else { return false };
                    bound_by(t, *target).into_iter().all(|b| t.name(b).is_some_and(|n| constants.contains(n)))
                };
                if declarators.iter().all(is_constant) {
                    let start = node.start as usize;
                    edits.push((start, start + "var".len(), "const".into()));
                }
            }
            Kind::Ident(name) if is_common_js(t, id, name) => {
                edits.push((node.start as usize, node.end as usize, format!("({name})")));
            }
            _ => {}
        }
    }
    edits.sort();
    let mut out = t.text.clone();
    for (start, end, text) in edits.into_iter().rev() {
        out.replace_range(start..end, &text);
    }
    out
}

/// True for `module` and `exports` where TypeScript takes them for those of a CommonJS module. It doesn't in parentheses.
fn is_common_js(t: &Tree, ident: Id, name: &str) -> bool {
    matches!(name, "module" | "exports")
        && t.parent(ident).is_some_and(|parent| match t.kind(parent) {
            Kind::Dot { object, .. } | Kind::Index { object, .. } => *object == ident,
            Kind::Call { args, .. } => args.contains(&ident),
            _ => false,
        })
}

/// The class whose objects `assignment` gives a member only known at run time: `this[key] = value`, as wrappers of plain
/// objects do. A class with a base is left out: in a list `this[index]` is an item.
fn class_with_unknown_members(t: &Tree, assignment: Id) -> Option<Id> {
    let Kind::Assign { plain: true, target, .. } = t.kind(assignment) else { return None };
    let Kind::Index { object, index } = t.kind(*target) else { return None };
    let is_known = match t.kind(*index) {
        Kind::Str(_) | Kind::Num(_) => true,
        Kind::Template { exprs, .. } => exprs.is_empty(),
        _ => false,
    };
    if is_known || !matches!(t.kind(*object), Kind::This) {
        return None;
    }
    // whose `this` it is
    let owner = t.ancestors(assignment).find(|a| match t.kind(*a) {
        Kind::Function { kind, .. } => *kind != FnKind::Arrow,
        Kind::Member { .. } => true,
        _ => false,
    })?;
    let member = if t.is_function(owner) { t.parent(owner)? } else { owner };
    let is_static = t.src(member).strip_prefix("static").is_some_and(|rest| rest.starts_with(char::is_whitespace));
    // not a function that is the value of a field, which has a `this` of its own
    let is_method = matches!(t.kind(member), Kind::Member { method, .. } if *method || member == owner);
    let class = t.parent(member)?;
    (is_method && !is_static && matches!(t.kind(class), Kind::Class { base: None, declaration: true, .. })).then_some(class)
}

/// Drops `@template T` of a method if its class has one too and no argument could tell what it is, as in
/// `map(callback)` with `@param {function(T): U} callback`.
fn repeated_templates(method: Def<'_>, edits: &mut Vec<(usize, usize, String)>) {
    let t = method.tree();
    let Some(member) = t.parent(method.id).filter(|m| matches!(t.kind(*m), Kind::Member { method: true, .. })) else {
        return;
    };
    let Some((doc, start)) = t.jsdoc_of(method.id).filter(|(d, _)| d.contains("@template")) else { return };
    let class = t.parent(member).and_then(|c| t.jsdoc_of(c));
    let of_class = class.map(|(doc, _)| jsdoc::templates(&jsdoc::tags(doc))).unwrap_or_default();
    if of_class.is_empty() || t.src(member).starts_with("static") {
        return;
    }
    let tags = jsdoc::tags(doc);
    let params = || tags.iter().filter(|t| t.tag == "param").filter_map(|t| t.ty.as_ref());
    for tag in tags.iter().filter(|t| t.tag == "template" && t.ty.is_none()) {
        let [template] = &jsdoc::type_parameters(std::slice::from_ref(tag))[..] else { continue };
        let is_inferred = params().any(|(ty, _)| jsdoc::parse(ty).names_value(&template.name));
        if of_class.contains(&template.name) && !is_inferred {
            let at = start as usize + tag.start;
            edits.push((at, at + "@template".len(), String::new()));
        }
    }
}

fn parameter_edits(world: World<'_>, function: Def<'_>, edits: &mut Vec<(usize, usize, String)>) {
    let t = function.tree();
    let Kind::Function { kind, params, .. } = function.kind() else { return };
    // without a comment TypeScript takes all of them for optional
    let Some((doc, doc_start)) = t.jsdoc_of(function.id) else { return };
    let tags = jsdoc::tags(doc);
    let documented: Vec<_> = tags.iter().filter(|t| t.tag == "param").collect();
    if documented.is_empty() || tags.iter().any(|t| t.tag == "type") {
        return;
    }
    let parent = t.parent(function.id).map(|p| t.kind(p));
    let is_declared = match kind {
        FnKind::Declaration => true,
        // not a setter
        FnKind::Method => !matches!(parent, Some(Kind::Member { method: false, .. })),
        FnKind::Arrow | FnKind::Expression => matches!(parent, Some(Kind::Declarator { .. })),
    };
    for (index, param) in params.iter().enumerate() {
        let Kind::Param { target, default, rest } = t.kind(*param) else { continue };
        // a pattern has no name, so its place counts
        let tag = match t.name(*target) {
            Some(name) => documented.iter().find(|t| t.name == name),
            None => documented.get(index),
        };
        let written = tag.and_then(|t| t.ty.as_ref());
        match written {
            Some((ty, offset)) if *rest => {
                let flattened = world.flattened_parameter(function).is_some();
                if let Some(item) = rest_type(ty, flattened) {
                    let start = doc_start as usize + offset;
                    edits.push((start, start + ty.len(), item));
                }
            }
            None if !rest && default.is_none() && is_declared => {
                let (start, end) = (t.node(*param).start as usize, t.node(*param).end as usize);
                // `value => …`
                let bare = *kind == FnKind::Arrow
                    && !t.text[t.node(function.id).start as usize..start].contains('(');
                if bare {
                    edits.push((start, start, "(".into()));
                }
                edits.push((end, end, format!(" = /** @type {{any}} */ (undefined){}", if bare { ")" } else { "" })));
            }
            _ => {}
        }
    }
}

/// `{ty}` of a rest parameter as TypeScript understands it, if that is something else.
fn rest_type(ty: &str, flattened: bool) -> Option<String> {
    let item = ty.trim().trim_end_matches('=').trim_end();
    let is_variadic = item.starts_with("...");
    let item = item.trim_start_matches("...");
    let expr = jsdoc::parse(item);
    let is_any = item == "*" || item == "any";
    if !flattened {
        let is_array = matches!(&expr, TypeExpr::Array(_))
            || matches!(&expr, TypeExpr::Name(n, _) if matches!(n.as_str(), "Array" | "ReadonlyArray"));
        let is_name = matches!(expr, TypeExpr::Name(..)) && !item.starts_with(['!', '?']);
        let item = if is_name { item.to_owned() } else { format!("({item})") };
        return (!is_any && !is_array && !is_variadic)
            .then(|| format!("...{item}"));
    }
    let item = match expr {
        // of `T[][]` arrays of arrays fit as well
        TypeExpr::Array(_) => item.strip_suffix("[]").unwrap_or(item),
        _ => item,
    };
    (!is_any).then(|| format!("...(({item})|({item})[]|({item})[][])"))
}

/// A class like `@template T @extends Array<T>`. At run time the methods of `Array` that make a new array make one of the
/// class (`Symbol.species`), which TypeScript's declarations of them don't say.
struct ArrayClass {
    name: String,
    templates: Vec<String>,
    /// The type parameter that is the type of the items.
    item: String,
    /// Methods the class declares itself.
    own: Vec<String>,
}

/// Methods and their types, where `$T` is the type of the items, `$This` the class, and `$Of(U)` the class with items `U`.
const ARRAY_METHODS: [(&str, &str); 10] = [
    ("slice", "(start?: number, end?: number) => $This"),
    ("splice", "(start: number, deleteCount?: number, ...items: $T[]) => $This"),
    ("concat", "(...items: ($T | ConcatArray<$T>)[]) => $This"),
    ("reverse", "() => $This"),
    ("map", "<U>(callbackfn: (value: $T, index: number, array: $This) => U, thisArg?: any) => $Of(U)"),
    ("flatMap", "<U>(callback: (value: $T, index: number, array: $This) => U | ReadonlyArray<U>, thisArg?: any) => $Of(U)"),
    ("flat", "<A, D extends number = 1>(this: A, depth?: D) => $Of(FlatArray<A, D>)"),
    ("forEach", "(callbackfn: (value: $T, index: number, array: $This) => void, thisArg?: any) => void"),
    ("some", "(predicate: (value: $T, index: number, array: $This) => unknown, thisArg?: any) => boolean"),
    ("findIndex", "(predicate: (value: $T, index: number, array: $This) => unknown, thisArg?: any) => number"),
];
const FILTER_SOURCE: &str = "/** @template {$T} S @overload @param {(value: $T, index: number, array: $T[]) => value is S} predicate @param {any} [thisArg] @return {$Of(S)} */ \
    /** @overload @param {(value: $T, index: number, array: $T[]) => unknown} predicate @param {any} [thisArg] @return {$This} */ \
    filter(predicate, thisArg) { return this }";
const FILTER: &str = "filter<S extends $T>(predicate: (value: $T, index: number, array: $T[]) => value is S, thisArg?: any): $Of(S); \
    filter(predicate: (value: $T, index: number, array: $T[]) => unknown, thisArg?: any): $This";

impl ArrayClass {
    fn of(class: Def<'_>) -> Option<ArrayClass> {
        let t = class.tree();
        let Kind::Class { name: Some(name), base: Some(base), members, .. } = class.kind() else { return None };
        if t.ident(*base) != Some("Array") {
            return None;
        }
        let tags = jsdoc::tags(t.jsdoc_of(class.id)?.0);
        let templates = jsdoc::templates(&tags);
        let item = jsdoc::array_element(&tags).filter(|i| templates.contains(i))?;
        let own = members.iter().filter_map(|m| match t.kind(*m) {
            Kind::Member { key, .. } if !t.src(*m).starts_with("static") => t.key_name(*key),
            _ => None,
        });
        Some(ArrayClass { name: t.name(*name)?.to_owned(), own: own.collect(), templates, item })
    }

    fn written(&self, text: &str) -> String {
        let of = |item: &str| {
            let args = self.templates.iter().map(|t| if *t == self.item { item } else { t.as_str() });
            format!("{}<{}>", self.name, args.collect::<Vec<_>>().join(", "))
        };
        let mut out = text.replace("$This", &of(&self.item)).replace("$T", &self.item);
        while let Some((before, (item, after))) = out.split_once("$Of(").and_then(|(b, r)| Some((b, r.split_once(')')?))) {
            out = format!("{before}{}{after}", of(item));
        }
        out
    }

    fn methods(&self) -> impl Iterator<Item = (&str, &str)> {
        ARRAY_METHODS.into_iter().filter(|(name, _)| self.lacks(name))
    }

    fn lacks(&self, method: &str) -> bool {
        !self.own.iter().any(|o| o == method)
    }

    /// The methods as they are added to the source of the class. TypeScript only reads a JSDoc on a line of its own.
    fn source(&self) -> String {
        let mut out = ";\n".to_owned();
        for (name, ty) in self.methods() {
            out += &format!("/** @type {{{}}} */ {name}() {{}}\n", self.written(ty));
        }
        if self.lacks("filter") {
            out += &format!("{}\n", self.written(FILTER_SOURCE));
        }
        out
    }

    /// The methods as an interface that adds to a global class.
    fn interface(&self) -> String {
        let mut out = format!("interface {}<{}> {{\n", self.name, self.templates.join(", "));
        for (name, ty) in self.methods() {
            let ty = self.written(ty);
            let (params, returned) = ty.rsplit_once(" => ").unwrap_or((&ty, "any"));
            out += &format!("  {name}{params}: {returned}\n");
        }
        if self.lacks("filter") {
            out += &format!("  {}\n", self.written(FILTER));
        }
        out + "}\n"
    }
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

/// Names of types the project and the `.d.ts` files of the libraries declare, which aren't declared again.
fn declared_types(world: World<'_>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for file in world.project.values().map(|f| &**f) {
        out.extend(file.typedefs.keys().cloned());
    }
    let declarations = world.libraries.iter().flat_map(|l| l.files.iter()).filter(|f| f.path.ends_with(".d.ts"));
    for file in world.project.values().chain(declarations) {
        // not the classes inside of functions
        let is_global = |id: &Id| match file.tree.kind(*id) {
            Kind::Class { name: Some(name), .. } => file.tree.name(*name).and_then(|n| file.global(n)) == Some(*name),
            _ => true,
        };
        out.extend(file.types.iter().filter(|(_, ids)| ids.iter().any(is_global)).map(|(n, _)| n.clone()));
    }
    out
}

/// The classes of a library by their bare names.
fn class_types(world: World<'_>, library: &Library, taken: &mut BTreeSet<String>, types: &mut BTreeMap<String, String>) {
    for (name, symbol) in &library.symbols {
        if symbol.kind != SymbolKind::Class || !taken.insert(name.clone()) {
            continue;
        }
        let templates = world.class_templates(Def { file: &library.files[symbol.file], id: symbol.binding });
        let class = format!("typeof {}.{name}", library.name);
        let ty = if templates.is_empty() {
            format!("type {name} = InstanceType<{class}>")
        } else {
            let params: Vec<String> = templates.iter().map(parameter).collect();
            let names: Vec<&str> = templates.iter().map(|t| t.name.as_str()).collect();
            format!("type {name}<{}> = InstanceType<{class}<{}>>", params.join(", "), names.join(", "))
        };
        types.insert(name.clone(), ty);
    }
}

/// A type parameter that may be left out, as JSDoc allows.
fn parameter(template: &Template) -> String {
    let written = |ty: &String| text(&jsdoc::parse(ty));
    let constraint = template.constraint.as_ref().map(|c| format!(" extends {}", written(c))).unwrap_or_default();
    format!("{}{constraint} = {}", template.name, template.default.as_ref().map_or("any".into(), written))
}

/// The typedefs of a library, which belong to its function otherwise. They stay JSDoc: a `.d.ts` has no `function(A): B`,
/// `Object<string, T>` or `@property`.
fn typedefs(library: &Library, taken: &mut BTreeSet<String>) -> String {
    let mut out = String::new();
    for file in sources(library) {
        let t = &file.tree;
        let documents = |id: &Id| matches!(t.kind(*id), Kind::Function { .. } | Kind::Class { .. });
        let mut documented: Option<HashSet<u32>> = None;
        for c in t.comments.iter().filter(|c| c.jsdoc) {
            let doc = &t.text[c.start as usize..c.end as usize];
            if !doc.contains("@typedef") && !doc.contains("@callback") {
                continue;
            }
            let documented = documented.get_or_insert_with(|| {
                t.ids().filter(documents).filter_map(|id| Some(t.jsdoc_of(id)?.1)).collect()
            });
            for (name, comment) in jsdoc::aliases(doc, documented.contains(&c.start)) {
                if taken.insert(name) {
                    out += &comment;
                }
            }
        }
    }
    out
}

/// What code adds to the prototypes of built-in types, such as `Array.prototype.last = …`, unless a `.d.ts` declares it.
fn prototypes(world: World<'_>) -> String {
    const OWNERS: [(&str, &str); 10] = [
        ("Array", "Array<T>"),
        ("String", "String"),
        ("Number", "Number"),
        ("Boolean", "Boolean"),
        ("Object", "Object"),
        ("Date", "Date"),
        ("Function", "Function"),
        ("RegExp", "RegExp"),
        ("Map", "Map<K, V>"),
        ("Set", "Set<T>"),
    ];
    let files = || world.project.values().chain(world.libraries.iter().flat_map(|l| &l.files)).map(|f| &**f);
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let is_declared = |owner: &str, name: &str| {
        BUILT_IN_MEMBERS.split_whitespace().any(|n| n == name)
            || owner == "Set" && SET_MEMBERS.split_whitespace().any(|n| n == name)
            || files()
                .filter(|f| f.path.ends_with(".d.ts"))
                .any(|f| f.tree.text.split(|c| !is_word(c)).any(|word| word == name))
    };
    let mut out = BTreeSet::new();
    for file in files().filter(|f| !f.path.ends_with(".d.ts")) {
        let t = &file.tree;
        for id in t.ids() {
            let Kind::Assign { plain: true, target, .. } = t.kind(id) else { continue };
            let Kind::Dot { object, name } = t.kind(*target) else { continue };
            let Kind::Dot { object: owner, name: prototype } = t.kind(*object) else { continue };
            let (Some(owner), Some("prototype"), Some(name)) = (t.ident(*owner), t.name(*prototype), t.name(*name)) else {
                continue;
            };
            if let Some((_, ty)) = OWNERS.iter().find(|(o, _)| *o == owner)
                && !is_declared(owner, name)
            {
                out.insert(format!("interface {ty} {{ {name}(...args: any[]): any }}\n"));
            }
        }
    }
    out.into_iter().collect()
}

/// Members TypeScript's libraries declare up to ES2025, so that a polyfill doesn't make them `any`.
const BUILT_IN_MEMBERS: &str = "constructor toString toLocaleString valueOf hasOwnProperty isPrototypeOf \
    propertyIsEnumerable length pop push concat join reverse shift slice sort splice unshift indexOf lastIndexOf every some \
    forEach map filter reduce reduceRight find findIndex fill copyWithin entries keys values includes flat flatMap charAt \
    charCodeAt localeCompare match replace search split substring toLowerCase toLocaleLowerCase toUpperCase \
    toLocaleUpperCase trim substr codePointAt endsWith normalize repeat startsWith padStart padEnd trimEnd trimStart \
    trimLeft trimRight matchAll toFixed toExponential toPrecision apply call bind exec test compile clear delete get has set \
    add size getTime getFullYear getMonth getDate getDay getHours getMinutes getSeconds getMilliseconds toISOString toJSON \
    replaceAll at findLast findLastIndex toReversed toSorted toSpliced with isWellFormed toWellFormed";
/// Those only sets have, while code may add them to arrays.
const SET_MEMBERS: &str = "union intersection difference symmetricDifference isSubsetOf isSupersetOf isDisjointFrom";

/// Lists the project declares itself. Its files can't be changed, but an interface adds to a global class.
fn array_classes(world: World<'_>) -> String {
    let mut out = BTreeMap::new();
    for file in world.project.values().filter(|f| !f.path.ends_with(".d.ts")) {
        for id in file.tree.top_level() {
            if let Some(class) = ArrayClass::of(Def { file, id: *id }) {
                out.entry(class.name.clone()).or_insert_with(|| class.interface());
            }
        }
    }
    out.into_values().collect()
}

/// Global types: the classes of the libraries, the names of string enums, and what code adds to built-in types.
fn globals(world: World<'_>, taken: &BTreeSet<String>, mut types: BTreeMap<String, String>) -> String {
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
    for (name, value) in enums.into_iter().filter(|(name, _)| !taken.contains(name)) {
        types.insert(name.clone(), format!("type {name} = {}", json!(value)));
    }
    let types: String = types.into_values().map(|t| t + "\n").collect();
    let (prototypes, lists) = (prototypes(world), array_classes(world));
    format!("// Types of the active Apps Script libraries, and the string enums JSDoc names.\n{types}{prototypes}{lists}")
}

fn enum_names(world: World<'_>, file: &File, ty: &TypeExpr, in_union: bool, out: &mut BTreeMap<String, String>) {
    let mut each = |types: &[TypeExpr], in_union| types.iter().for_each(|t| enum_names(world, file, t, in_union, out));
    match ty {
        TypeExpr::Name(name, args) if args.is_empty() && !name.contains('.') => {
            if let Some(value) = world.enum_value(file.path.as_str(), name, in_union) {
                out.insert(name.clone(), value);
            }
        }
        TypeExpr::Name(_, args) | TypeExpr::Function(args) | TypeExpr::Tuple(args) => each(args, false),
        TypeExpr::Union(members) => each(members, true),
        TypeExpr::Array(item) => each(std::slice::from_ref(item), false),
        TypeExpr::Object(props) => props.iter().for_each(|(_, t)| enum_names(world, file, t, false, out)),
        _ => {}
    }
}

/// A JSDoc type as TypeScript writes it, without what isn't known.
fn text(ty: &TypeExpr) -> String {
    let list = |types: &[TypeExpr], separator: &str| types.iter().map(text).collect::<Vec<_>>().join(separator);
    match ty {
        TypeExpr::Unknown | TypeExpr::Function(_) | TypeExpr::Tuple(_) => "any".into(),
        TypeExpr::Number => "number".into(),
        TypeExpr::Text(s) => json!(s).to_string(),
        TypeExpr::Array(item) => format!("({})[]", text(item)),
        TypeExpr::Union(members) => list(members, " | "),
        TypeExpr::Object(props) => {
            let mark = |n: &str| if props.is_optional(n) { "?" } else { "" };
            let props: Vec<String> = props.iter().map(|(n, t)| format!("{}{}: {}", json!(n), mark(n), text(t))).collect();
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
