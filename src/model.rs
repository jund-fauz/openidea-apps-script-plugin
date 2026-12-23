//! What a file declares and imports, and how names resolve across the files of a project and the
//! active Apps Script libraries, which all share one global scope.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use openidea_plugin::{Position, Range};

use crate::ast::{FnKind, Id, Keyword, Kind, Tree};
use crate::jsdoc::{self, TypeExpr};
use crate::parse;

/// Replaces the bytes `start..end`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: u32,
    pub end: u32,
    pub text: String,
}

/// `const { a, b: c } = LIBRARY`
#[derive(Clone, Debug)]
pub struct Import {
    pub library: String,
    /// The `const …` statement.
    pub statement: Id,
    pub keyword: Keyword,
    pub props: Vec<ImportedName>,
    pub rest: Option<Id>,
    pub pattern: Id,
}

#[derive(Clone, Debug)]
pub struct ImportedName {
    pub node: Id,
    pub name: String,
    /// The local name's node; `None` for a nested pattern.
    pub binding: Option<Id>,
}

#[derive(Debug)]
pub struct File {
    pub path: String,
    pub tree: Tree,
    /// Declared names by the node that is their scope.
    scopes: HashMap<Id, HashMap<String, Id>>,
    pub imports: Vec<Import>,
    /// Names read in this file that it doesn't declare.
    pub free: HashSet<String>,
    /// Bindings assigned after their declaration.
    pub reassigned: HashSet<Id>,
    /// Classes, interfaces and type aliases by name, with the namespaces around it.
    pub types: HashMap<String, Vec<Id>>,
    pub typedefs: HashMap<String, TypeExpr>,
    /// Each `this.name = …` by the name.
    fields: HashMap<String, Vec<Id>>,
    lines: Vec<u32>,
}

impl File {
    pub fn parse(path: &str, text: &str) -> Option<File> {
        let tree = parse::parse(text, path.ends_with(".d.ts"))?;
        let mut file = File {
            path: path.to_owned(),
            lines: std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i as u32 + 1)).collect(),
            tree,
            scopes: HashMap::new(),
            imports: Vec::new(),
            free: HashSet::new(),
            reassigned: HashSet::new(),
            types: HashMap::new(),
            typedefs: HashMap::new(),
            fields: HashMap::new(),
        };
        for id in file.tree.ids() {
            if let Kind::Binding(name) = file.tree.kind(id) {
                let scope = file.scope_of_binding(id);
                file.scopes.entry(scope).or_default().entry(name.clone()).or_insert(id);
            }
        }
        for id in file.tree.ids() {
            if let Kind::Assign { target, .. } = file.tree.kind(id)
                && let Kind::Dot { object, name } = file.tree.kind(*target)
                && matches!(file.tree.kind(*object), Kind::This)
                && let Some(name) = file.tree.name(*name)
            {
                file.fields.entry(name.to_owned()).or_default().push(id);
            }
            let Kind::Ident(name) = file.tree.kind(id) else { continue };
            match file.local(id) {
                None => _ = file.free.insert(name.clone()),
                Some(binding) if file.is_target(id) => _ = file.reassigned.insert(binding),
                Some(_) => {}
            }
        }
        file.imports = file.find_imports();
        file.find_types();
        Some(file)
    }

    fn scope_of_binding(&self, id: Id) -> Id {
        let t = &self.tree;
        let mut function_scope = false;
        let mut at = id;
        for up in t.ancestors(id) {
            match t.kind(up) {
                Kind::Function { name, kind, .. } if *name == Some(at) => {
                    if *kind == FnKind::Expression {
                        return up;
                    }
                }
                Kind::Class { name, declaration, .. } if *name == Some(at) => {
                    if !declaration {
                        return up;
                    }
                }
                Kind::Variable { keyword, .. } => function_scope = *keyword == Keyword::Var,
                Kind::Function { .. } | Kind::Program(_) | Kind::Namespace { .. } => return up,
                // `declare global { … }` declares into the global scope
                Kind::Global(_) => return t.root,
                Kind::Block(_) | Kind::For(_) | Kind::Catch { .. } if !function_scope => return up,
                _ => {}
            }
            at = up;
        }
        t.root
    }

    /// The binding a name node resolves to within this file.
    pub fn local(&self, ident: Id) -> Option<Id> {
        self.lookup(self.tree.name(ident)?, ident)
    }

    /// The binding `name` has at the place of the node `at`.
    pub fn lookup(&self, name: &str, at: Id) -> Option<Id> {
        std::iter::once(at).chain(self.tree.ancestors(at)).find_map(|s| self.scopes.get(&s)?.get(name).copied())
    }

    /// Top-level declarations by name.
    pub fn globals(&self) -> impl Iterator<Item = (&str, Id)> {
        self.scopes.get(&self.tree.root).into_iter().flatten().map(|(n, id)| (n.as_str(), *id))
    }

    pub fn global(&self, name: &str) -> Option<Id> {
        self.scopes.get(&self.tree.root)?.get(name).copied()
    }

    /// True for a name that is assigned: by `=`, also in a pattern, by `++`, or by a loop.
    pub fn is_target(&self, ident: Id) -> bool {
        match self.tree.parent(ident).map(|p| self.tree.kind(p)) {
            Some(Kind::Assign { target, .. } | Kind::WithDefault { target, .. }) => *target == ident,
            Some(Kind::ArrayPattern(_)) => true,
            Some(Kind::For(parts)) => parts.first() == Some(&ident),
            Some(Kind::Unary { op, .. }) => matches!(*op, "++" | "--"),
            _ => false,
        }
    }

    /// Each `this.name = …` in the file.
    pub fn assigned_fields(&self, name: &str) -> &[Id] {
        self.fields.get(name).map_or(&[], Vec::as_slice)
    }

    fn find_types(&mut self) {
        let t = &self.tree;
        for id in t.ids() {
            let name = match t.kind(id) {
                Kind::Interface { name, .. } | Kind::TypeAlias { name, .. } => name.clone(),
                Kind::Class { name: Some(name), .. } => t.name(*name).unwrap_or_default().to_owned(),
                _ => continue,
            };
            let mut full = name;
            for up in t.ancestors(id) {
                if let Kind::Namespace { name, .. } = t.kind(up) {
                    full = format!("{name}.{full}");
                }
            }
            self.types.entry(full).or_default().push(id);
        }
        for c in t.comments.iter().filter(|c| c.jsdoc) {
            let doc = &t.text[c.start as usize..c.end as usize];
            if doc.contains("@typedef") || doc.contains("@callback") {
                self.typedefs.extend(jsdoc::typedefs(doc));
            }
        }
    }

    fn find_imports(&self) -> Vec<Import> {
        let t = &self.tree;
        let mut out = Vec::new();
        for &statement in t.top_level() {
            let Kind::Variable { keyword, declarators } = t.kind(statement) else { continue };
            for &declarator in declarators {
                let Kind::Declarator { target, init: Some(init) } = t.kind(declarator) else { continue };
                let (Kind::ObjectPattern { props, rest }, Kind::Ident(library)) = (t.kind(*target), t.kind(*init)) else {
                    continue;
                };
                let props = props
                    .iter()
                    .filter_map(|&node| {
                        let Kind::PatternProp { key, value, .. } = t.kind(node) else { return None };
                        let value = match t.kind(*value) {
                            Kind::WithDefault { target, .. } => *target,
                            _ => *value,
                        };
                        let binding = matches!(t.kind(value), Kind::Binding(_)).then_some(value);
                        // a computed key names nothing, but the property has to survive an edit
                        let source = t.src(node);
                        let name = if source.starts_with('[') { source.to_owned() } else { t.key_name(*key)? };
                        Some(ImportedName { node, name, binding })
                    })
                    .collect();
                out.push(Import {
                    library: library.clone(),
                    statement,
                    keyword: *keyword,
                    props,
                    rest: *rest,
                    pattern: *target,
                });
            }
        }
        out
    }

    /// The library and member name a binding of an import stands for.
    pub fn imported(&self, binding: Id) -> Option<(&str, &str)> {
        self.imports.iter().find_map(|i| {
            let prop = i.props.iter().find(|p| p.binding == Some(binding))?;
            Some((i.library.as_str(), prop.name.as_str()))
        })
    }

    pub fn position(&self, offset: u32) -> Position {
        let line = self.lines.partition_point(|l| *l <= offset) - 1;
        let before = &self.tree.text[self.lines[line] as usize..offset as usize];
        Position::new(line as u32, before.encode_utf16().count() as u32)
    }

    pub fn range(&self, start: u32, end: u32) -> Range {
        Range { start: self.position(start), end: self.position(end) }
    }

    pub fn node_range(&self, id: Id) -> Range {
        let n = self.tree.node(id);
        self.range(n.start, n.end)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SymbolKind {
    Function,
    Class,
    Constant,
}

impl SymbolKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Function => "Function",
            Self::Class => "Class",
            Self::Constant => "Constant",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub kind: SymbolKind,
    pub file: usize,
    pub binding: Id,
}

/// An active library with what it declares at the top level.
#[derive(Debug)]
pub struct Library {
    pub name: String,
    pub files: Vec<Rc<File>>,
    pub symbols: BTreeMap<String, Symbol>,
}

impl Library {
    pub fn new(name: &str, files: Vec<Rc<File>>) -> Library {
        let mut symbols: BTreeMap<String, Symbol> = BTreeMap::new();
        for (index, file) in files.iter().enumerate() {
            let mut bindings = Vec::new();
            declared_by(&file.tree, file.tree.top_level(), name, &mut bindings);
            for binding in bindings {
                let symbol = file.tree.name(binding).unwrap_or_default();
                let Some(kind) = symbol_kind(&file.tree, binding).filter(|_| symbol != name) else { continue };
                // the first declaration counts, but anything is better than a plain variable
                match symbols.get(symbol) {
                    Some(known) if known.kind != SymbolKind::Constant || kind == SymbolKind::Constant => {}
                    _ => _ = symbols.insert(symbol.to_owned(), Symbol { kind, file: index, binding }),
                }
            }
        }
        Library { name: name.to_owned(), files, symbols }
    }

    pub fn definition(&self, name: &str) -> Option<Def<'_>> {
        let s = self.symbols.get(name)?;
        Some(Def { file: &self.files[s.file], id: s.binding })
    }

    pub fn holds(&self, path: &str) -> bool {
        self.files.iter().any(|f| f.path == path)
    }

    /// `(a, b)` of a function, ` = value` of a constant.
    pub fn signature(&self, symbol: &Symbol) -> String {
        const MAX_VALUE: usize = 24;
        let t = &self.files[symbol.file].tree;
        if let Some(function) = function_of(t, symbol.binding) {
            let Kind::Function { params, .. } = t.kind(function) else { return String::new() };
            // the names a pattern binds stand for it
            let mut names = Vec::new();
            for p in params {
                if let Kind::Param { target, .. } = t.kind(*p) {
                    names.extend(bound_by(t, *target).into_iter().filter_map(|b| t.name(b)));
                }
            }
            return format!("({})", names.join(", "));
        }
        match declared_value(t, symbol.binding).map(|v| (v, t.kind(v))) {
            Some((v, Kind::Str(_) | Kind::Num(_) | Kind::Bool | Kind::Null | Kind::Template { .. })) => {
                format!(" = {}", t.src(v).chars().take(MAX_VALUE).collect::<String>())
            }
            // a regular expression or a big integer, which the tree doesn't tell apart
            Some((v, Kind::Error)) if t.src(v).starts_with(|c: char| c == '/' || c.is_ascii_digit()) => {
                format!(" = {}", t.src(v).chars().take(MAX_VALUE).collect::<String>())
            }
            _ => String::new(),
        }
    }
}

/// The names statements declare, and those of the namespace of the library among them. What a
/// `.d.ts` declares globally is `const LIBRARY: typeof globalThis`, not a member.
pub fn declared_by(t: &Tree, statements: &[Id], library: &str, out: &mut Vec<Id>) {
    for &statement in statements {
        match t.kind(statement) {
            Kind::Function { name, .. } | Kind::Class { name, .. } => out.extend(name),
            Kind::Variable { declarators, .. } => {
                for d in declarators {
                    if let Kind::Declarator { target, .. } = t.kind(*d) {
                        out.extend(bound_by(t, *target));
                    }
                }
            }
            Kind::Namespace { name, body } if name == library => declared_by(t, body, library, out),
            _ => {}
        }
    }
}

/// The names a pattern, or a plain name, declares.
pub fn bound_by(t: &Tree, pattern: Id) -> Vec<Id> {
    let mut out = vec![pattern];
    out.extend(t.descendants(pattern));
    // not the parameters of functions in default values
    let is_inner = |a: Id| t.is_function(a) || matches!(t.kind(a), Kind::Class { .. });
    let own = |id: &Id| !t.ancestors(*id).take_while(|a| *a != pattern).any(is_inner);
    out.retain(|id| matches!(t.kind(*id), Kind::Binding(_)) && (*id == pattern || own(id)));
    out
}

fn symbol_kind(t: &Tree, binding: Id) -> Option<SymbolKind> {
    if function_of(t, binding).is_some() {
        return Some(SymbolKind::Function);
    }
    match t.kind(t.parent(binding)?) {
        Kind::Class { .. } => Some(SymbolKind::Class),
        Kind::Declarator { init, .. } => {
            let class = init.is_some_and(|i| matches!(t.kind(t.strip_parens(i)), Kind::Class { .. }));
            Some(if class { SymbolKind::Class } else { SymbolKind::Constant })
        }
        // `const { name } = …`
        _ => Some(SymbolKind::Constant),
    }
}

/// The initializer of a plain `const name = value`.
pub fn declared_value(t: &Tree, binding: Id) -> Option<Id> {
    match t.kind(t.parent(binding)?) {
        Kind::Declarator { target, init } if *target == binding => init.map(|i| t.strip_parens(i)),
        _ => None,
    }
}

/// The function a name stands for: its declaration, or the function assigned to the variable.
pub fn function_of(t: &Tree, binding: Id) -> Option<Id> {
    let parent = t.parent(binding)?;
    if let Kind::Function { name, .. } = t.kind(parent)
        && *name == Some(binding)
    {
        return Some(parent);
    }
    declared_value(t, binding).filter(|v| t.is_function(*v))
}

/// The class a name stands for.
pub fn class_of(t: &Tree, binding: Id) -> Option<Id> {
    let parent = t.parent(binding)?;
    if let Kind::Class { name, .. } = t.kind(parent)
        && *name == Some(binding)
    {
        return Some(parent);
    }
    declared_value(t, binding).filter(|v| matches!(t.kind(*v), Kind::Class { .. }))
}

/// A node with the file it is in.
#[derive(Clone, Copy, Debug)]
pub struct Def<'a> {
    pub file: &'a File,
    pub id: Id,
}

impl<'a> Def<'a> {
    pub fn at(self, id: Id) -> Def<'a> {
        Def { file: self.file, id }
    }

    pub fn tree(self) -> &'a Tree {
        &self.file.tree
    }

    pub fn kind(self) -> &'a Kind {
        self.file.tree.kind(self.id)
    }

    pub fn same(self, other: Def<'_>) -> bool {
        std::ptr::eq(self.file, other.file) && self.id == other.id
    }
}

/// Everything a check of one file looks at.
#[derive(Clone, Copy)]
pub struct World<'a> {
    pub file: &'a File,
    /// The project's files by path, without library sources. `file` itself may be an older text here.
    pub project: &'a BTreeMap<String, Rc<File>>,
    /// The active libraries.
    pub libraries: &'a [Rc<Library>],
    /// Files that only declare types (`@types/google-apps-script`).
    pub types: &'a [Rc<File>],
}

impl<'a> World<'a> {
    pub fn others(self) -> impl Iterator<Item = &'a File> {
        self.project.values().map(|f| &**f).filter(move |f| f.path != self.file.path)
    }

    /// True when the file is one of a library's own sources.
    pub fn is_library_source(self) -> bool {
        self.library_of(&self.file.path).is_some()
    }

    /// The active libraries the file isn't a source of.
    pub fn foreign_libraries(self) -> impl Iterator<Item = &'a Library> {
        self.libraries.iter().map(|l| &**l).filter(move |l| !l.holds(&self.file.path))
    }

    /// An active library by its name, unless the file is one of its sources.
    pub fn foreign_library(self, name: &str) -> Option<&'a Library> {
        self.foreign_libraries().find(|l| l.name == name)
    }

    fn library_of(self, path: &str) -> Option<&'a Library> {
        self.libraries.iter().map(|l| &**l).find(|l| l.holds(path))
    }

    pub fn library(self, name: &str) -> Option<&'a Library> {
        self.libraries.iter().map(|l| &**l).find(|l| l.name == name)
    }

    /// True if another project file declares or imports the name at its top level.
    pub fn is_project_global(self, name: &str) -> bool {
        self.others().any(|f| f.global(name).is_some())
    }

    /// True if another project file reads the name from the shared global scope.
    pub fn is_used_elsewhere(self, name: &str) -> bool {
        self.others().any(|f| f.free.contains(name))
    }

    /// The declaration of a global seen from `from`.
    pub fn global(self, from: &'a File, name: &str) -> Option<Def<'a>> {
        if let Some(library) = self.library_of(&from.path) {
            let found = library.definition(name)?;
            // the text being edited is newer than the library's copy of it
            let is_current = found.file.path == self.file.path;
            let current = is_current.then(|| self.file.global(name).map(|id| Def { file: self.file, id })).flatten();
            return Some(current.unwrap_or(found));
        }
        std::iter::once(self.file)
            .chain(self.others())
            .find_map(|file| file.global(name).map(|id| Def { file, id }))
            .map(|d| self.through_import(d))
    }

    /// `const { x } = MASTER` followed to `x` in MASTER.
    fn through_import(self, def: Def<'a>) -> Def<'a> {
        def.file
            .imported(def.id)
            .and_then(|(library, name)| self.library(library)?.definition(name))
            .unwrap_or(def)
    }

    /// What a name, or `LIBRARY.name`, refers to: the node of the declared name.
    pub fn resolve(self, at: Def<'a>) -> Option<Def<'a>> {
        match at.kind() {
            Kind::Ident(name) => match at.file.local(at.id) {
                Some(id) => Some(self.through_import(at.at(id))),
                None => self.global(at.file, name),
            },
            Kind::Dot { object, name } => {
                let library = at.tree().ident(*object).filter(|_| at.file.local(*object).is_none())?;
                self.library(library)?.definition(at.tree().name(*name)?)
            }
            _ => None,
        }
    }
}
