//! A deliberately small idea of types, for the two JSDoc rules TypeScript doesn't know: string
//! enums and flattened rest parameters. Whatever isn't obvious is [`Ty::Unknown`], which fits
//! everything: a missing report is better than a wrong one.

use crate::ast::{FnKind, Id, Kind};
use crate::jsdoc::{self, Props, Tag, Template, TypeExpr};
use crate::model::{Def, File, World, class_of, declared_value, function_of};

const MAX_DEPTH: u32 = 8;
const FLATTEN: [&str; 2] = ["flat", "lazyFlat"];

#[derive(Clone, Debug)]
pub enum Ty<'a> {
    Unknown,
    Str,
    Num,
    Bool,
    /// `null` or `undefined`.
    Nothing,
    Lit(String),
    Array(Box<Ty<'a>>),
    /// An instance of the class with this node, and its type arguments.
    Class(Def<'a>, Vec<Ty<'a>>),
    /// The interface with this node, and its type arguments.
    Interface(Def<'a>, Vec<Ty<'a>>),
    Object(Props<Ty<'a>>),
    Union(Vec<Ty<'a>>),
}

/// Built-in types this module doesn't look into. Anything else that has no declaration is a
/// member of a string enum.
const BUILT_IN: [&str; 34] = [
    "Object", "object", "any", "unknown", "never", "Function", "function", "Date", "RegExp", "Error", "Map", "Set",
    "WeakMap", "WeakSet", "Promise", "Symbol", "symbol", "BigInt", "bigint", "Iterator", "Iterable", "Generator",
    "Record", "Partial", "Required", "Readonly", "Pick", "Omit", "Uint8Array", "ArrayBuffer", "JSON", "Math",
    "Proxy", "array",
];

/// A parameter an argument is passed for.
pub struct Parameter<'a> {
    pub ty: Ty<'a>,
    pub rest: bool,
    /// A rest parameter its function flattens, so arrays of the type are fine too.
    pub flattened: bool,
}

/// Where a type is written.
struct Place<'a> {
    file: &'a File,
    /// The namespaces around it, `A.B`.
    namespace: String,
    templates: Vec<String>,
    /// Type parameters whose types are known.
    args: Vec<(String, Ty<'a>)>,
    /// What `this` means there.
    this: Option<Ty<'a>>,
}

impl<'a> Place<'a> {
    fn new(file: &'a File, namespace: String) -> Place<'a> {
        Place { file, namespace, templates: Vec::new(), args: Vec::new(), this: None }
    }

    fn arg(&self, name: &str) -> Option<&Ty<'a>> {
        self.args.iter().find(|(n, _)| n == name).map(|(_, ty)| ty)
    }
}

/// Members an interface has from one of its declarations, or from a type it extends.
enum Part<'a> {
    Written(Props<TypeExpr>, Place<'a>),
    Known(Props<Ty<'a>>),
}

fn is_type_parameter(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && (chars.as_str().is_empty() || chars.as_str().len() == 1 && chars.all(|c| c.is_ascii_digit()))
}

pub fn union<'a>(members: impl IntoIterator<Item = Ty<'a>>) -> Ty<'a> {
    let mut out: Vec<Ty<'a>> = Vec::new();
    for member in members {
        match member {
            Ty::Union(inner) => out.extend(inner),
            Ty::Str | Ty::Num | Ty::Bool | Ty::Nothing | Ty::Unknown
                if out.iter().any(|o| std::mem::discriminant(o) == std::mem::discriminant(&member)) => {}
            other => out.push(other),
        }
    }
    if out.len() == 1 { out.remove(0) } else { Ty::Union(out) }
}

impl<'a> Ty<'a> {
    pub fn members(&self) -> &[Ty<'a>] {
        match self {
            Ty::Union(members) => members,
            other => std::slice::from_ref(other),
        }
    }

    pub fn is_unknown(&self) -> bool {
        self.members().iter().any(|m| matches!(m, Ty::Unknown))
    }

    /// True if `null` itself may be passed: only strings, numbers, booleans and object types
    /// written in place refuse it.
    pub fn takes_null(&self) -> bool {
        let refuses = |m: &Ty<'a>| matches!(m, Ty::Str | Ty::Num | Ty::Bool | Ty::Lit(_) | Ty::Object(_));
        !self.members().iter().all(refuses)
    }

    /// The type as it is shown for a value: literals inside of it are strings.
    pub fn shown(&self) -> Ty<'a> {
        match self {
            Ty::Object(props) => Ty::Object(props.map(|t| widen(t.shown()))),
            Ty::Array(item) => Ty::Array(Box::new(union(item.members().iter().map(|m| widen(m.shown()))))),
            other => other.clone(),
        }
    }

    /// True if a string literal is somewhere in the type, as in an enum.
    pub fn has_enum(&self) -> bool {
        match self {
            Ty::Lit(_) => true,
            Ty::Array(item) => item.has_enum(),
            Ty::Object(props) => props.iter().any(|(_, t)| t.has_enum()),
            Ty::Union(members) => members.iter().any(Ty::has_enum),
            _ => false,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Ty::Unknown => "any".into(),
            Ty::Str => "string".into(),
            Ty::Num => "number".into(),
            Ty::Bool => "boolean".into(),
            Ty::Nothing => "null".into(),
            Ty::Lit(s) => format!("'{s}'"),
            Ty::Array(item) if matches!(**item, Ty::Union(_)) => format!("({})[]", item.text()),
            Ty::Array(item) => format!("{}[]", item.text()),
            Ty::Class(def, args) | Ty::Interface(def, args) => {
                let name = declared_name(*def);
                if args.is_empty() {
                    return name;
                }
                format!("{name}<{}>", args.iter().map(Ty::text).collect::<Vec<_>>().join(", "))
            }
            Ty::Object(props) => {
                let text = |(n, t): &(String, Ty<'a>)| {
                    let mark = if props.is_optional(n) { "?" } else { "" };
                    let ty = if matches!(t, Ty::Union(_)) { format!("({})", t.text()) } else { t.text() };
                    format!("{n}{mark}: {ty}")
                };
                format!("{{{}}}", props.iter().map(text).collect::<Vec<_>>().join(", "))
            }
            Ty::Union(members) => {
                let mut texts: Vec<String> = Vec::new();
                for text in members.iter().map(Ty::text) {
                    if !texts.contains(&text) {
                        texts.push(text);
                    }
                }
                texts.join(" | ")
            }
        }
    }
}

fn declared_name(def: Def<'_>) -> String {
    match def.kind() {
        Kind::Interface { name, .. } => {
            let namespace = namespace_of(def);
            if namespace.is_empty() { name.clone() } else { format!("{namespace}.{name}") }
        }
        Kind::Class { name: Some(name), .. } => def.tree().name(*name).unwrap_or_default().to_owned(),
        _ => "class".into(),
    }
}

/// The namespaces around a declaration, `A.B`.
fn namespace_of(def: Def<'_>) -> String {
    let names = def.tree().ancestors(def.id).filter_map(|a| match def.tree().kind(a) {
        Kind::Namespace { name, .. } => Some(name.as_str()),
        _ => None,
    });
    let names: Vec<&str> = names.collect();
    names.into_iter().rev().collect::<Vec<_>>().join(".")
}

fn tags_of(def: Def<'_>) -> Vec<Tag> {
    def.tree().jsdoc_of(def.id).map(|(doc, _)| jsdoc::tags(doc)).unwrap_or_default()
}

fn enclosing_class<'a>(def: Def<'a>) -> Option<Def<'a>> {
    def.tree().ancestors(def.id).map(|a| def.at(a)).find(|a| matches!(a.kind(), Kind::Class { .. }))
}

impl<'a> World<'a> {
    // Written types

    fn place(self, def: Def<'a>, tags: &[Tag]) -> Place<'a> {
        let mut templates = jsdoc::templates(tags);
        templates.extend(enclosing_class(def).map(|c| jsdoc::templates(&tags_of(c))).unwrap_or_default());
        let function = def.tree().enclosing_function(def.id);
        templates.extend(function.map(|f| jsdoc::templates(&tags_of(def.at(f)))).unwrap_or_default());
        let this = enclosing_class(def).filter(|_| !is_static(def)).map(|c| Ty::Class(c, Vec::new()));
        Place { templates, this, ..Place::new(def.file, String::new()) }
    }

    fn tag_type(self, def: Def<'a>, tag: &str, name: Option<&str>) -> Option<Ty<'a>> {
        self.tag_type_of(def, tag, name, None)
    }

    /// The type a tag writes, for a method called on `this`.
    fn tag_type_of(self, def: Def<'a>, tag: &str, name: Option<&str>, this: Option<Ty<'a>>) -> Option<Ty<'a>> {
        let tags = tags_of(def);
        let found = tags.iter().find(|t| {
            (t.tag == tag || tag == "return" && t.tag == "returns") && name.is_none_or(|n| t.name == n)
        })?;
        let expr = jsdoc::parse(&found.ty.as_ref()?.0);
        let mut place = self.place(def, &tags);
        place.this = this.or(place.this);
        Some(self.resolve_type(&expr, &place, 0))
    }

    /// The `@type` of a declarator.
    pub fn written_type(self, declarator: Def<'a>) -> Option<Ty<'a>> {
        self.tag_type(declarator, "type", None)
    }

    /// What JSDoc says about a parameter. A pattern has no name, so its place counts.
    pub fn parameter_type(self, param: Def<'a>) -> Option<Ty<'a>> {
        let t = param.tree();
        let Kind::Param { target, .. } = param.kind() else { return None };
        let function = param.at(t.parent(param.id)?);
        if let Some(name) = t.name(*target) {
            return self.tag_type(function, "param", Some(name));
        }
        let Kind::Function { params, .. } = function.kind() else { return None };
        let tags = tags_of(function);
        let names: Vec<&str> =
            tags.iter().filter(|t| t.tag == "param" && !t.name.contains('.')).map(|t| t.name.as_str()).collect();
        let index = params.iter().position(|p| *p == param.id)?;
        if names.len() != params.len() {
            return None;
        }
        self.tag_type(function, "param", Some(names[index]))
    }

    /// The type declared for what an assignment changes: a variable or parameter of the file, or
    /// a field of a class.
    pub fn target_type(self, target: Def<'a>) -> Option<Ty<'a>> {
        let t = target.tree();
        match target.kind() {
            Kind::Ident(_) => {
                let parent = target.at(t.parent(target.file.local(target.id)?)?);
                match parent.kind() {
                    Kind::Declarator { .. } => self.written_type(parent),
                    Kind::Param { rest: false, .. } => self.parameter_type(parent),
                    _ => None,
                }
            }
            Kind::Dot { object, name } => {
                let Ty::Class(class, _) = self.infer(target.at(*object), 0) else { return None };
                self.fields(class, t.name(*name)?).next()?.into_iter().find_map(|field| self.written_type(field))
            }
            _ => None,
        }
    }

    /// Where each class, from this one up to its bases, declares a field, if it does: the member, and `this.name = …`.
    fn fields(self, class: Def<'a>, name: &str) -> impl Iterator<Item = Vec<Def<'a>>> {
        let bases = std::iter::successors(Some(class), move |c| self.base(*c)).take(MAX_DEPTH as usize);
        let declared = bases.map(move |class| {
            let Kind::Class { members, .. } = class.kind() else { return Vec::new() };
            let members = members.iter().copied().filter(|m| match class.tree().kind(*m) {
                Kind::Member { key, method: false, .. } => class.tree().key_name(*key).as_deref() == Some(name),
                _ => false,
            });
            let assigned = class.file.assigned_fields(name).iter().copied();
            let own = assigned.filter(|a| enclosing_class(class.at(*a)).is_some_and(|c| c.id == class.id));
            members.chain(own).map(|id| class.at(id)).collect()
        });
        declared.filter(|places| !places.is_empty())
    }

    /// The type of a field: what JSDoc says, or the class of the only value it gets there.
    fn field_type(self, class: Def<'a>, name: &str, depth: u32) -> Option<Ty<'a>> {
        let places = self.fields(class, name).next()?;
        if let Some(ty) = places.iter().find_map(|p| self.written_type(*p)) {
            return Some(ty);
        }
        let mut values = places.iter().filter_map(|p| match p.kind() {
            Kind::Member { value, .. } => value.map(|v| p.at(v)),
            Kind::Assign { value, .. } => Some(p.at(*value)),
            _ => None,
        });
        let (value, None) = (values.next()?, values.next()) else { return None };
        if matches!(value.kind(), Kind::Function { kind: FnKind::Method, .. }) {
            // `get name() { … }`
            return self.return_type(value);
        }
        Some(self.infer(value, depth + 1)).filter(|ty| matches!(ty, Ty::Class(..)))
    }

    pub fn return_type(self, function: Def<'a>) -> Option<Ty<'a>> {
        self.tag_type(function, "return", None)
    }

    /// A bare name as JSDoc of `file` means it.
    pub fn written_name(self, file: &'a File, name: &str, in_union: bool) -> Ty<'a> {
        let name = TypeExpr::Name(name.to_owned(), Vec::new());
        let expr = if in_union { TypeExpr::Union(vec![name]) } else { name };
        self.resolve_type(&expr, &Place::new(file, String::new()), 0)
    }

    pub fn class_templates(self, binding: Def<'a>) -> Vec<Template> {
        let class = class_of(binding.tree(), binding.id);
        class.map(|c| jsdoc::type_parameters(&tags_of(binding.at(c)))).unwrap_or_default()
    }

    /// The name of the function's rest parameter, if the function flattens it.
    pub fn flattened_parameter(self, function: Def<'a>) -> Option<&'a str> {
        let Kind::Function { params, .. } = function.kind() else { return None };
        let Kind::Param { target, rest: true, .. } = function.tree().kind(*params.last()?) else { return None };
        is_flattened(function, *target).then(|| function.tree().name(*target))?
    }

    fn type_files(self, first: &'a File) -> impl Iterator<Item = &'a File> {
        let libraries = self.libraries.iter().flat_map(|l| l.files.iter().map(|f| &**f));
        std::iter::once(first)
            .chain(std::iter::once(self.file))
            .chain(self.others())
            .chain(libraries)
            .chain(self.types.iter().map(|f| &**f))
    }

    fn resolve_type(self, expr: &TypeExpr, place: &Place<'a>, depth: u32) -> Ty<'a> {
        if depth > MAX_DEPTH {
            return Ty::Unknown;
        }
        match expr {
            TypeExpr::Unknown | TypeExpr::Function(_) | TypeExpr::Tuple(_) => Ty::Unknown,
            TypeExpr::Text(s) => Ty::Lit(s.clone()),
            TypeExpr::Number => Ty::Num,
            TypeExpr::Array(item) => Ty::Array(Box::new(self.resolve_type(item, place, depth + 1))),
            TypeExpr::Object(props) if props.is_empty() => Ty::Unknown,
            TypeExpr::Object(props) => {
                Ty::Object(props.map(|t| self.resolve_type(t, place, depth + 1)))
            }
            TypeExpr::Union(members) => {
                let bare = |m: &TypeExpr| match m {
                    TypeExpr::Name(name, args) if args.is_empty() && !name.contains('.') => Some(name.clone()),
                    _ => None,
                };
                let mut types: Vec<Ty<'a>> = Vec::new();
                for m in members {
                    types.push(match bare(m) {
                        // without a declaration: a member of a string enum
                        Some(name) => self.named(&name, &[], place, depth).unwrap_or(Ty::Lit(name)),
                        None => self.resolve_type(m, place, depth + 1),
                    });
                }
                // next to other enum members a constant counts more than a type of the same name, but
                // `object` and `array` stay types
                if types.iter().any(|t| matches!(t, Ty::Lit(_))) {
                    for (m, ty) in members.iter().zip(&mut types) {
                        if !matches!(ty, Ty::Lit(_))
                            && let Some(name) = bare(m).filter(|n| n.starts_with(char::is_uppercase))
                            && !is_type_parameter(&name)
                            && !place.templates.contains(&name)
                            && place.arg(&name).is_none()
                            && let Some(text) = self.global(place.file, &name).and_then(|d| self.text_value(d, 0))
                        {
                            *ty = Ty::Lit(text);
                        }
                    }
                }
                union(types)
            }
            TypeExpr::Name(name, args) => self.named(name, args, place, depth).unwrap_or(Ty::Unknown),
        }
    }

    /// `None` for a name nothing declares.
    fn named(self, name: &str, args: &[TypeExpr], place: &Place<'a>, depth: u32) -> Option<Ty<'a>> {
        let resolved = || args.iter().map(|a| self.resolve_type(a, place, depth + 1)).collect::<Vec<_>>();
        if let Some(ty) = place.arg(name) {
            return Some(ty.clone());
        }
        match name {
            "this" => return Some(place.this.clone().unwrap_or(Ty::Unknown)),
            "string" | "String" => return Some(Ty::Str),
            "number" | "Number" => return Some(Ty::Num),
            "boolean" | "Boolean" | "true" | "false" => return Some(Ty::Bool),
            "null" | "undefined" | "void" => return Some(Ty::Nothing),
            "Array" | "ReadonlyArray" => {
                return Some(Ty::Array(Box::new(resolved().into_iter().next().unwrap_or(Ty::Unknown))));
            }
            _ if BUILT_IN.contains(&name) || is_type_parameter(name) => return Some(Ty::Unknown),
            _ if place.templates.iter().any(|t| t == name) => return Some(Ty::Unknown),
            _ => {}
        }
        // from the innermost namespace outwards
        let mut namespace = place.namespace.as_str();
        loop {
            let full = if namespace.is_empty() { name.to_owned() } else { format!("{namespace}.{name}") };
            if let Some(ty) = self.type_files(place.file).find_map(|f| self.declared(f, &full, resolved, depth)) {
                return Some(ty);
            }
            if namespace.is_empty() {
                break;
            }
            namespace = namespace.rsplit_once('.').map_or("", |(outer, _)| outer);
        }
        // the name of a string constant stands for its value, also when only a library has it
        let in_library = || self.libraries.iter().find_map(|l| l.definition(name));
        let constant = self.global(place.file, name).or_else(in_library)?;
        Some(self.text_value(constant, 0).map_or(Ty::Unknown, Ty::Lit))
    }

    fn declared(self, file: &'a File, full: &str, args: impl Fn() -> Vec<Ty<'a>>, depth: u32) -> Option<Ty<'a>> {
        if let Some(expr) = file.typedefs.get(full) {
            return Some(self.resolve_type(expr, &Place::new(file, String::new()), depth + 1));
        }
        let ids = file.types.get(full)?;
        let def = Def { file, id: ids[0] };
        Some(match def.kind() {
            Kind::Class { .. } => Ty::Class(def, args()),
            Kind::Interface { params, .. } => {
                let mut args = args();
                args.truncate(params.len());
                if self.interface_parts(def, &args, depth).is_some() { Ty::Interface(def, args) } else { Ty::Unknown }
            }
            Kind::TypeAlias { value, params, .. } if params.is_empty() => {
                let expr = jsdoc::parse(&def.tree().text[value.0 as usize..value.1 as usize]);
                let namespace = full.rsplit_once('.').map_or("", |(n, _)| n).to_owned();
                // a missing name here is a mistake, not an enum member
                match expr {
                    TypeExpr::Union(_) => Ty::Unknown,
                    _ => self.resolve_type(&expr, &Place::new(file, namespace), depth + 1),
                }
            }
            _ => Ty::Unknown,
        })
    }

    /// The members of an interface by where they are written: all of its declarations, and what they extend. `None` if
    /// other keys are allowed, or something in it isn't known.
    fn interface_parts(self, def: Def<'a>, args: &[Ty<'a>], depth: u32) -> Option<Vec<Part<'a>>> {
        let mut out = Vec::new();
        self.add_parts(def, args, depth, &mut out)?;
        Some(out)
    }

    fn add_parts(self, def: Def<'a>, args: &[Ty<'a>], depth: u32, out: &mut Vec<Part<'a>>) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        let namespace = namespace_of(def);
        let full = declared_name(def);
        let mut seen: Vec<*const File> = Vec::new();
        for file in self.type_files(def.file) {
            let Some(ids) = file.types.get(&full).filter(|_| !seen.contains(&std::ptr::from_ref(file))) else { continue };
            seen.push(file);
            for id in ids {
                let t = &file.tree;
                let Kind::Interface { body, params, .. } = t.kind(*id) else { return None };
                let TypeExpr::Object(props) = jsdoc::parse(&t.text[body.0 as usize..body.1 as usize]) else { return None };
                let given = params.iter().enumerate();
                let given = given.map(|(i, p)| (p.clone(), args.get(i).cloned().unwrap_or(Ty::Unknown))).collect();
                let place = Place { args: given, ..Place::new(file, namespace.clone()) };
                let head = &t.text[t.node(*id).start as usize..body.0 as usize];
                let bases = jsdoc::heritage(head);
                let bases: Vec<_> = bases.iter().map(|b| self.resolve_type(b, &place, depth + 1)).collect();
                out.push(Part::Written(props, place));
                for base in bases {
                    match base {
                        Ty::Interface(base, args) => self.add_parts(base, &args, depth + 1, out)?,
                        Ty::Object(props) => out.push(Part::Known(props)),
                        _ => return None,
                    }
                }
            }
        }
        Some(())
    }

    /// The members of an object type; `None` if they aren't known.
    pub fn props(self, ty: &Ty<'a>) -> Option<Props<Ty<'a>>> {
        match ty {
            Ty::Object(props) => Some(props.clone()),
            Ty::Interface(def, args) => {
                let mut parts = self.interface_parts(*def, args, 0)?.into_iter().map(|part| match part {
                    Part::Written(props, place) => props.map(|t| self.resolve_type(t, &place, 1)),
                    Part::Known(props) => props,
                });
                let mut out = parts.next()?;
                // what an interface declares itself counts more than what it extends
                parts.for_each(|p| out.add_missing(p));
                Some(out)
            }
            _ => None,
        }
    }

    // Values

    /// The text of a string constant, also through other constants and templates of them.
    fn text_value(self, binding: Def<'a>, depth: u32) -> Option<String> {
        let value = declared_value(binding.tree(), binding.id)?;
        (!binding.file.reassigned.contains(&binding.id)).then(|| self.text_of(binding.at(value), depth))?
    }

    fn text_of(self, value: Def<'a>, depth: u32) -> Option<String> {
        match value.kind() {
            _ if depth > MAX_DEPTH => None,
            Kind::Str(s) => Some(s.clone()),
            Kind::Ident(_) | Kind::Dot { .. } => self.text_value(self.resolve(value)?, depth + 1),
            Kind::Template { texts, exprs } if texts.iter().all(|t| !t.contains('\\')) => {
                let mut out = texts[0].clone();
                for (expr, text) in exprs.iter().zip(&texts[1..]) {
                    out += &self.text_of(value.at(*expr), depth + 1)?;
                    out += text;
                }
                Some(out)
            }
            _ => None,
        }
    }

    pub fn infer(self, value: Def<'a>, depth: u32) -> Ty<'a> {
        if depth > MAX_DEPTH {
            return Ty::Unknown;
        }
        let next = |id: Id| self.infer(value.at(id), depth + 1);
        match value.kind() {
            Kind::Str(s) => Ty::Lit(s.clone()),
            Kind::Num(_) => Ty::Num,
            Kind::Bool => Ty::Bool,
            Kind::Null => Ty::Nothing,
            Kind::Template { .. } => self.text_of(value, 0).map_or(Ty::Str, Ty::Lit),
            Kind::Paren(inner) => next(*inner),
            Kind::This => enclosing_class(value).map_or(Ty::Unknown, |c| Ty::Class(c, Vec::new())),
            Kind::Ident(n) if n == "undefined" => Ty::Nothing,
            Kind::Ident(_) => self.resolve(value).map_or(Ty::Unknown, |d| self.declared_type(d, depth)),
            Kind::Dot { object, name } => match self.resolve(value) {
                Some(d) => self.declared_type(d, depth),
                None => {
                    let name = value.tree().name(*name).unwrap_or_default();
                    let object = next(*object);
                    if let Ty::Class(class, _) = object {
                        return self.field_type(class, name, depth).unwrap_or(Ty::Unknown);
                    }
                    let props = self.props(&object);
                    let found = props.iter().flat_map(|p| p.iter()).find(|(n, _)| n == name);
                    found.map_or(Ty::Unknown, |(_, t)| t.clone())
                }
            },
            Kind::Cond { yes, no, .. } => union([next(*yes), next(*no)]),
            Kind::Logical { or: true, left, right } => union([next(*left), next(*right)]),
            Kind::Binary { op, left, right } => match *op {
                "+" => match (next(*left), next(*right)) {
                    (Ty::Str | Ty::Lit(_), _) | (_, Ty::Str | Ty::Lit(_)) => Ty::Str,
                    (Ty::Num, Ty::Num) => Ty::Num,
                    _ => Ty::Unknown,
                },
                "-" | "*" | "/" | "%" => Ty::Num,
                "==" | "!=" | "===" | "!==" | "<" | ">" | "<=" | ">=" | "in" | "instanceof" => Ty::Bool,
                _ => Ty::Unknown,
            },
            Kind::Unary { op: "!", .. } => Ty::Bool,
            Kind::Unary { op: "typeof", .. } => Ty::Str,
            Kind::Unary { op: "-" | "+", .. } => Ty::Num,
            Kind::Array(items) => {
                let items = items.iter().map(|i| match value.tree().kind(*i) {
                    Kind::Spread(inner) => match next(*inner) {
                        Ty::Array(item) => *item,
                        _ => Ty::Unknown,
                    },
                    _ => widen(next(*i)),
                });
                let items: Vec<_> = items.collect();
                Ty::Array(Box::new(if items.is_empty() { Ty::Unknown } else { union(items) }))
            }
            Kind::Object(props) => {
                let props = props.iter().map(|p| match value.tree().kind(*p) {
                    Kind::Prop { key, value: v, computed: false, .. } => Some((value.tree().key_name(*key)?, next(*v))),
                    _ => None,
                });
                props.collect::<Option<Vec<_>>>().map_or(Ty::Unknown, |p| Ty::Object(Props::new(p)))
            }
            Kind::Call { .. } => self.call_type(value, depth),
            _ => Ty::Unknown,
        }
    }

    /// The type of a declared name.
    fn declared_type(self, binding: Def<'a>, depth: u32) -> Ty<'a> {
        let t = binding.tree();
        let Some(parent) = t.parent(binding.id) else { return Ty::Unknown };
        match t.kind(parent) {
            Kind::Param { target, rest, .. } if *target == binding.id => {
                let name = t.name(binding.id);
                let ty = t.parent(parent).and_then(|f| self.tag_type(binding.at(f), "param", name));
                match ty.unwrap_or(Ty::Unknown) {
                    ty if *rest => Ty::Array(Box::new(ty)),
                    ty => ty,
                }
            }
            Kind::Declarator { target, init } if *target == binding.id => {
                if let Some(ty) = self.tag_type(binding.at(parent), "type", None) {
                    return ty;
                }
                match init {
                    Some(init) if !binding.file.reassigned.contains(&binding.id) => {
                        self.infer(binding.at(*init), depth + 1)
                    }
                    _ => Ty::Unknown,
                }
            }
            _ => Ty::Unknown,
        }
    }

    fn call_type(self, call: Def<'a>, depth: u32) -> Ty<'a> {
        let Kind::Call { callee, args, is_new } = call.kind() else { return Ty::Unknown };
        if *is_new {
            let class = self.resolve(call.at(*callee)).and_then(|d| Some(d.at(class_of(d.tree(), d.id)?)));
            return class.map_or(Ty::Unknown, |c| Ty::Class(c, Vec::new()));
        }
        let mut this = None;
        if let Kind::Dot { object, name } = call.tree().kind(call.tree().strip_parens(*callee)) {
            let receiver = self.infer(call.at(*object), depth + 1);
            if self.array_item(&receiver).is_some() {
                match call.tree().name(*name) {
                    Some("map") => {
                        let returned = args.first().and_then(|a| self.returned_type(call.at(*a), depth));
                        return Ty::Array(Box::new(returned.unwrap_or(Ty::Unknown)));
                    }
                    Some("filter" | "slice" | "splice" | "reverse" | "sort") => return receiver,
                    _ => {}
                }
            }
            this = Some(receiver).filter(|r| matches!(r, Ty::Class(..)));
        }
        let Some(function) = self.called(call, depth) else { return Ty::Unknown };
        if let Some(ty) = self.tag_type_of(function, "return", None, this.clone()) {
            return ty;
        }
        // `return this` of a base class is what the method was called on
        let t = function.tree();
        let returned = t.returned(function.id);
        let returns_this = !returned.is_empty()
            && returned.iter().all(|r| matches!(t.kind(t.strip_parens(*r)), Kind::This))
            && matches!(function.kind(), Kind::Function { plain: true, .. });
        if let Some(this) = this.filter(|_| returns_this) {
            return this;
        }
        // of what isn't documented only an instance is certain enough
        match self.returned_type(function, depth) {
            Some(ty @ Ty::Class(..)) => ty,
            _ => Ty::Unknown,
        }
    }

    fn returned_type(self, callback: Def<'a>, depth: u32) -> Option<Ty<'a>> {
        let Kind::Function { plain: true, .. } = callback.kind() else { return None };
        let returned = callback.tree().returned(callback.id);
        (!returned.is_empty()).then(|| union(returned.into_iter().map(|r| self.infer(callback.at(r), depth + 1))))
    }

    /// The function a call runs: a function, a constructor, or a method of a known class.
    pub fn called(self, call: Def<'a>, depth: u32) -> Option<Def<'a>> {
        let Kind::Call { callee, is_new, .. } = call.kind() else { return None };
        let callee = call.at(call.tree().strip_parens(*callee));
        if let Some(d) = self.resolve(callee) {
            if *is_new {
                return self.method(d.at(class_of(d.tree(), d.id)?), "constructor", 0);
            }
            return function_of(d.tree(), d.id).map(|f| d.at(f));
        }
        let t = callee.tree();
        let Kind::Dot { object, name } = callee.kind() else { return None };
        let (object, name) = (callee.at(*object), t.name(*name)?);
        match object.kind() {
            Kind::This => {
                if let Some(literal) = this_object(object) {
                    return function_in(literal, name);
                }
            }
            Kind::Error if t.src(object.id) == "super" => {
                return self.method(self.base(enclosing_class(object)?)?, name, 0);
            }
            Kind::Ident(_) => {
                let class = self.resolve(object).and_then(|d| Some(d.at(class_of(d.tree(), d.id)?)));
                if let Some(class) = class {
                    return self.method(class, name, 0).filter(|m| is_static(*m));
                }
            }
            _ => {}
        }
        match self.infer(object, depth + 1) {
            Ty::Class(class, _) => {
                let is_this = matches!(object.kind(), Kind::This);
                self.method(class, name, 0).filter(|m| is_this || !is_static(*m))
            }
            _ => None,
        }
    }

    /// Like [`World::called`], also for functions held by a field or by a constant object.
    pub fn called_value(self, call: Def<'a>) -> Option<Def<'a>> {
        if let Some(function) = self.called(call, 0) {
            return Some(function);
        }
        let t = call.tree();
        let Kind::Call { callee, .. } = call.kind() else { return None };
        let Kind::Dot { object, name } = t.kind(t.strip_parens(*callee)) else { return None };
        let (object, name) = (call.at(*object), t.name(*name)?);
        if let Ty::Class(class, _) = self.infer(object, 0) {
            return function_in(class, name);
        }
        let d = self.resolve(object)?;
        function_in(d.at(declared_value(d.tree(), d.id)?), name)
    }

    fn method(self, class: Def<'a>, name: &str, depth: u32) -> Option<Def<'a>> {
        let Kind::Class { members, .. } = class.kind() else { return None };
        let own = members.iter().find_map(|m| match class.tree().kind(*m) {
            Kind::Member { key, value, method: true } if class.tree().key_name(*key).as_deref() == Some(name) => *value,
            _ => None,
        });
        match own {
            Some(function) => Some(class.at(function)),
            None if depth < MAX_DEPTH => self.method(self.base(class)?, name, depth + 1),
            None => None,
        }
    }

    fn base(self, class: Def<'a>) -> Option<Def<'a>> {
        let Kind::Class { base: Some(base), .. } = class.kind() else { return None };
        let d = self.resolve(class.at(*base))?;
        class_of(d.tree(), d.id).map(|c| d.at(c))
    }

    fn extends_array(self, class: Def<'a>) -> bool {
        let mut at = Some(class);
        for _ in 0..MAX_DEPTH {
            let Some(class) = at else { return false };
            if matches!(class.kind(), Kind::Class { base: Some(b), .. } if class.tree().ident(*b) == Some("Array")) {
                return true;
            }
            at = self.base(class);
        }
        false
    }

    /// The type of the items of an array, or of a class that extends `Array`.
    pub fn array_item(self, ty: &Ty<'a>) -> Option<Ty<'a>> {
        match ty {
            Ty::Array(item) => Some((**item).clone()),
            Ty::Class(class, args) if self.extends_array(*class) => {
                // `@template K, V` with `@extends Array<V>`
                let tags = tags_of(*class);
                let item = jsdoc::array_element(&tags);
                let index = item.and_then(|item| jsdoc::templates(&tags).iter().position(|t| *t == item));
                Some(args.get(index.unwrap_or(0)).cloned().unwrap_or(Ty::Unknown))
            }
            _ => None,
        }
    }

    /// The parameter the argument at `index` is passed for.
    pub fn parameter(self, call: Def<'a>, index: usize) -> Option<Parameter<'a>> {
        let Kind::Call { args, .. } = call.kind() else { return None };
        if args.iter().take(index + 1).any(|a| matches!(call.tree().kind(*a), Kind::Spread(_))) {
            return None;
        }
        let function = self.called(call, 0)?;
        let t = function.tree();
        let Kind::Function { params, .. } = function.kind() else { return None };
        let is_rest = |p: &&Id| matches!(t.kind(**p), Kind::Param { rest: true, .. });
        let param = params.get(index).or(params.last().filter(is_rest))?;
        let Kind::Param { target, rest, .. } = t.kind(*param) else { return None };
        let ty = self.parameter_type(function.at(*param))?;
        let flattened = *rest && is_flattened(function, *target);
        Some(Parameter { ty, rest: *rest, flattened })
    }

    // Fitting

    pub fn fits(self, actual: &Ty<'a>, expected: &Ty<'a>, depth: u32) -> bool {
        if depth > MAX_DEPTH || actual.is_unknown() || expected.is_unknown() {
            return true;
        }
        // one member that fits is enough: a condition may have ruled out the others
        if let Ty::Union(members) = actual {
            return members.iter().any(|m| self.fits(m, expected, depth + 1));
        }
        if let Ty::Union(members) = expected {
            return members.iter().any(|m| self.fits(actual, m, depth + 1));
        }
        match (actual, expected) {
            // a string that isn't known may be any member of an enum
            (Ty::Str, Ty::Lit(_)) => true,
            (Ty::Nothing, _) | (Ty::Str | Ty::Lit(_), Ty::Str) | (Ty::Num, Ty::Num) | (Ty::Bool, Ty::Bool) => true,
            (Ty::Lit(a), Ty::Lit(b)) => a == b,
            (Ty::Class(a, _), Ty::Class(b, _)) => self.is_subclass(*a, *b),
            (Ty::Array(_), Ty::Class(b, _)) => self.extends_array(*b),
            (_, Ty::Array(b)) => self.array_item(actual).is_some_and(|a| self.fits(&a, b, depth + 1)),
            (Ty::Object(props), Ty::Object(_) | Ty::Interface(..)) => {
                let Some(known) = self.props(expected).filter(|k| !k.is_empty()) else { return true };
                if known.iter().any(|(n, _)| !known.is_optional(n) && !props.iter().any(|(p, _)| p == n)) {
                    return false;
                }
                let find = |name: &str| known.iter().find(|(n, _)| n == name).map(|(_, t)| t);
                let any_known = props.is_empty() || props.iter().any(|(n, _)| find(n).is_some());
                any_known && props.iter().all(|(n, t)| find(n).is_none_or(|e| self.fits(t, e, depth + 1)))
            }
            (Ty::Interface(..) | Ty::Class(..), Ty::Object(_) | Ty::Interface(..)) => self.array_item(actual).is_none(),
            (Ty::Interface(..) | Ty::Object(_), Ty::Class(..)) => true,
            _ => false,
        }
    }

    fn is_subclass(self, class: Def<'a>, of: Def<'a>) -> bool {
        let mut at = class;
        for _ in 0..MAX_DEPTH {
            // a library file that is open in its own project is there twice
            if at.same(of) || at.file.path == of.file.path && class_name(at) == class_name(of) {
                return true;
            }
            match (self.base(at), at.kind()) {
                (Some(base), _) => at = base,
                // a base class nothing declares
                (None, Kind::Class { base, .. }) => return base.is_some(),
                _ => return true,
            }
        }
        true
    }

    /// True if the value, or everything in it after flattening, fits the type.
    pub fn fits_flattened(self, actual: &Ty<'a>, item: &Ty<'a>, depth: u32) -> bool {
        if self.fits(actual, item, depth) {
            return true;
        }
        if let Ty::Union(members) = actual {
            return members.iter().any(|m| self.fits_flattened(m, item, depth + 1));
        }
        self.array_item(actual).is_some_and(|inner| self.fits_flattened(&inner, item, depth + 1))
    }
}

/// The object literal `this` stands for: the one with the method around it.
fn this_object(this: Def<'_>) -> Option<Def<'_>> {
    let t = this.tree();
    let is_method = |a: &Id| matches!(t.kind(*a), Kind::Function { kind, .. } if *kind != FnKind::Arrow);
    let prop = t.parent(t.ancestors(this.id).find(is_method)?)?;
    matches!(t.kind(prop), Kind::Prop { .. }).then(|| t.parent(prop).map(|o| this.at(o)))?
}

/// The function an object literal or the fields of a class have under a name.
fn function_in<'a>(owner: Def<'a>, name: &str) -> Option<Def<'a>> {
    let t = owner.tree();
    let (Kind::Object(items) | Kind::Class { members: items, .. }) = owner.kind() else { return None };
    items.iter().find_map(|i| match t.kind(*i) {
        Kind::Prop { key, value, computed: false, .. } | Kind::Member { key, value: Some(value), .. }
            if t.key_name(*key).as_deref() == Some(name) && t.is_function(*value) =>
        {
            Some(owner.at(*value))
        }
        _ => None,
    })
}

fn class_name(class: Def<'_>) -> Option<&str> {
    let Kind::Class { name, .. } = class.kind() else { return None };
    class.tree().name((*name)?)
}

fn is_static(method: Def<'_>) -> bool {
    let t = method.tree();
    t.parent(method.id).is_some_and(|m| t.src(m).starts_with("static"))
}

fn widen(ty: Ty<'_>) -> Ty<'_> {
    match ty {
        Ty::Lit(_) => Ty::Str,
        other => other,
    }
}

/// True if the function calls `param.flat()` or `flat(param)`.
fn is_flattened(function: Def<'_>, param: Id) -> bool {
    let t = function.tree();
    t.descendants(function.id).into_iter().any(|call| {
        let Kind::Call { callee, args, .. } = t.kind(call) else { return false };
        if !t.callee_name(call).is_some_and(|n| FLATTEN.contains(&n)) {
            return false;
        }
        let flattened = match t.kind(*callee) {
            Kind::Dot { object, .. } => Some(*object),
            _ => args.first().copied(),
        };
        flattened.is_some_and(|f| matches!(t.kind(f), Kind::Ident(_)) && function.file.local(f) == Some(param))
    })
}
