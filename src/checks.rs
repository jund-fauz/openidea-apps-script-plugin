//! Values passed, assigned or returned where JSDoc declares a string enum such as
//! `{MergeAll|MergeVertically}`, and what is passed to rest parameters their function flattens.
//! TypeScript has neither rule: it reads the names as `any` and wants no arrays there.

use openidea_plugin::{Diagnostic, Severity};

use crate::ast::{FnKind, Id, Kind};
use crate::model::{Def, World};
use crate::types::{Ty, union};

pub const ENUM: &str = "jsdoc-string-enum";
pub const FLATTENED: &str = "flattened-rest";
const UNKNOWN_KEY: &str = "Unknown key ";

/// A problem the TypeScript compiler finds as well. It doesn't look for unknown keys in what a callback returns.
pub fn is_type_mismatch(d: &Diagnostic) -> bool {
    match d.code.as_deref() {
        Some(ENUM) => true,
        Some(FLATTENED) => !d.message.starts_with(UNKNOWN_KEY),
        _ => false,
    }
}

#[derive(Clone, Copy)]
struct Labels {
    value: &'static str,
    target: &'static str,
}

const ARGUMENT: Labels = Labels { value: "Argument type", target: "parameter type" };
const INITIALIZER: Labels = Labels { value: "Initializer type", target: "variable type" };
const ASSIGNMENT: Labels = Labels { value: "Assigned expression type", target: "type" };
const RETURN: Labels = Labels { value: "Returned expression type", target: "type" };
const PROPERTY: Labels = Labels { value: "Property type", target: "type" };

struct Check<'a> {
    world: World<'a>,
    out: Vec<Diagnostic>,
}

pub fn diagnostics(world: World<'_>) -> Vec<Diagnostic> {
    let mut c = Check { world, out: Vec::new() };
    let t = &world.file.tree;
    let here = |id: Id| Def { file: world.file, id };
    for id in t.ids() {
        match t.kind(id) {
            Kind::Call { args, .. } => {
                for (index, arg) in args.iter().enumerate() {
                    let Some(p) = world.parameter(here(id), index) else { continue };
                    if p.flattened {
                        c.flattened(here(*arg), &p.ty);
                    } else if !p.rest {
                        c.value(here(*arg), &p.ty, ARGUMENT);
                    } else if let Kind::Object(props) = t.kind(*arg) {
                        c.properties(here(*arg), props, &p.ty, false);
                    }
                }
            }
            Kind::Declarator { init: Some(init), .. } => {
                if let Some(ty) = world.written_type(here(id)) {
                    c.value(here(*init), &ty, INITIALIZER);
                }
            }
            Kind::Assign { plain: true, target, value } => {
                if let Some(ty) = world.target_type(here(*target)) {
                    c.value(here(*value), &ty, ASSIGNMENT);
                }
            }
            // a pattern may have defaults of its own for what `= {}` leaves out
            Kind::Param { target, default: Some(value), rest: false } if t.name(*target).is_some() => {
                if let Some(ty) = world.parameter_type(here(id)) {
                    c.value(here(*value), &ty, INITIALIZER);
                }
            }
            Kind::Member { value: Some(value), method: false, .. } if !t.is_function(*value) => {
                if let Some(ty) = world.written_type(here(id)) {
                    c.value(here(*value), &ty, INITIALIZER);
                }
            }
            // `function f({ mode = 'On' })`
            Kind::PatternProp { key, value } => {
                let Kind::WithDefault { default, .. } = t.kind(*value) else { continue };
                let param = t.parent(id).and_then(|p| t.parent(p));
                let ty = param.and_then(|p| world.parameter_type(here(p))).and_then(|ty| world.props(&ty));
                let name = t.key_name(*key);
                if let Some((_, ty)) = ty.iter().flat_map(|p| p.iter()).find(|(n, _)| Some(n) == name.as_ref()) {
                    c.value(here(*default), ty, INITIALIZER);
                }
            }
            Kind::Function { plain: true, kind, .. } if *kind != FnKind::Arrow || t.jsdoc_of(id).is_some() => {
                let Some(ty) = world.return_type(here(id)) else { continue };
                for value in t.returned(id) {
                    c.value(here(value), &ty, RETURN);
                }
            }
            _ => {}
        }
    }
    c.out.sort_by_key(|d| (d.range.start.line, d.range.start.character));
    c.out
}

impl<'a> Check<'a> {
    fn report(&mut self, node: Def<'a>, code: &str, message: String) {
        self.out.push(Diagnostic::new(node.file.node_range(node.id), Severity::Error, message).code(code));
    }

    /// Checks a value for a type with an enum somewhere in it.
    fn value(&mut self, value: Def<'a>, expected: &Ty<'a>, labels: Labels) {
        if expected.has_enum() {
            self.part(value, expected, labels);
        }
    }

    fn part(&mut self, value: Def<'a>, expected: &Ty<'a>, labels: Labels) {
        match value.kind() {
            Kind::Paren(inner) => return self.part(value.at(*inner), expected, labels),
            Kind::Cond { yes, no, .. } => {
                self.part(value.at(*yes), expected, labels);
                return self.part(value.at(*no), expected, labels);
            }
            Kind::Object(props) => {
                let before = self.out.len();
                self.properties(value, props, expected, true);
                // reported on the property
                if self.out.len() > before {
                    return;
                }
            }
            Kind::Array(items) => {
                let types: Vec<_> = expected.members().iter().filter_map(|m| self.world.array_item(m)).collect();
                for item in items {
                    if let (Kind::Object(props), [ty]) = (value.tree().kind(*item), &types[..]) {
                        self.properties(value.at(*item), props, ty, true);
                    }
                }
            }
            _ => {}
        }
        let actual = self.world.infer(value, 0);
        let is_null = matches!(value.kind(), Kind::Null) && !expected.takes_null();
        if is_null || !self.world.fits(&actual, expected, 0) {
            let (actual, expected) = (shown(value, &actual), expected.text());
            let message = format!("{} {actual} is not assignable to {} {expected}", labels.value, labels.target);
            self.report(value, ENUM, message);
        }
    }

    /// Checks the values of keys; those of keys without an enum only with `plain`.
    fn properties(&mut self, literal: Def<'a>, props: &[Id], expected: &Ty<'a>, plain: bool) {
        let objects: Vec<_> = expected.members().iter().filter_map(|m| self.world.props(m)).collect();
        // with several candidates the right one depends on the other keys
        let [known] = &objects[..] else { return };
        for prop in props {
            let Kind::Prop { key, value, computed: false, .. } = literal.tree().kind(*prop) else { continue };
            let Some(name) = literal.tree().key_name(*key) else { continue };
            let Some((_, ty)) = known.iter().find(|(n, _)| *n == name) else { continue };
            let value = literal.at(*value);
            // what TypeScript would infer from the expected type, such as a tuple, can't be judged here
            let simple = matches!(
                value.kind(),
                Kind::Str(_)
                    | Kind::Num(_)
                    | Kind::Bool
                    | Kind::Null
                    | Kind::Template { .. }
                    | Kind::Ident(_)
                    | Kind::Dot { .. }
                    | Kind::Call { is_new: true, .. }
            );
            if plain && simple || ty.has_enum() {
                self.part(value, ty, PROPERTY);
            } else if let Kind::Object(props) = value.kind() {
                self.properties(value, props, ty, plain);
            }
        }
    }

    fn flattened(&mut self, argument: Def<'a>, item: &Ty<'a>) {
        if item.is_unknown() {
            return;
        }
        let mut unknown = Vec::new();
        self.unknown_keys(argument, item, &mut unknown);
        for (node, key) in &unknown {
            let message = format!("{UNKNOWN_KEY}'{key}' in an object for parameter type {}", item.text());
            self.report(*node, FLATTENED, message);
        }
        let actual = match argument.kind() {
            // the strings themselves, which `infer` makes a plain `string`
            Kind::Array(items) if items.iter().all(|i| matches!(argument.tree().kind(*i), Kind::Str(_))) => {
                Ty::Array(Box::new(match items[..] {
                    [] => Ty::Unknown,
                    _ => union(items.iter().map(|i| self.world.infer(argument.at(*i), 0))),
                }))
            }
            _ => self.world.infer(argument, 0),
        };
        let is_null = matches!(argument.kind(), Kind::Null) && !item.takes_null();
        if unknown.is_empty() && (is_null || !self.world.fits_flattened(&actual, item, 0)) {
            let expected = union([item.clone(), Ty::Array(Box::new(item.clone()))]);
            let (actual, expected) = (shown(argument, &actual), expected.text());
            let message = format!("Argument type {actual} is not assignable to parameter type {expected}");
            self.report(argument, FLATTENED, message);
        }
    }

    /// Keys, at any depth, of the object literals `value` puts where `ty` or arrays of it belong.
    fn unknown_keys(&self, value: Def<'a>, ty: &Ty<'a>, out: &mut Vec<(Def<'a>, String)>) {
        let t = value.tree();
        match value.kind() {
            Kind::Paren(inner) => self.unknown_keys(value.at(*inner), ty, out),
            Kind::Cond { yes, no, .. } => {
                self.unknown_keys(value.at(*yes), ty, out);
                self.unknown_keys(value.at(*no), ty, out);
            }
            Kind::Array(items) => items.iter().for_each(|i| self.unknown_keys(value.at(*i), ty, out)),
            Kind::Call { args, .. } if matches!(t.callee_name(value.id), Some("map" | "flatMap")) => {
                if let Some(callback) = args.first()
                    && matches!(t.kind(*callback), Kind::Function { plain: true, .. })
                {
                    t.returned(*callback).into_iter().for_each(|r| self.unknown_keys(value.at(r), ty, out));
                }
            }
            Kind::Object(props) => {
                let objects = self.world.object_types(ty);
                // a string has an indexer, which allows any key; the members of a class aren't known here
                if objects.iter().any(|o| matches!(o, Ty::Unknown | Ty::Str | Ty::Lit(_) | Ty::Class(..))) {
                    return;
                }
                let records: Vec<_> = objects.iter().filter_map(|o| self.world.props(o)).collect();
                if records.is_empty() || records.iter().any(|r| r.is_empty()) {
                    return;
                }
                for prop in props {
                    let Kind::Prop { key, value: inner, computed: false, .. } = t.kind(*prop) else { continue };
                    let Some(name) = t.key_name(*key) else { continue };
                    let types: Vec<_> = records.iter().flat_map(|r| r.iter()).filter(|(n, _)| *n == name).collect();
                    match types[..] {
                        [] => out.push((value.at(*key), name)),
                        [(_, ty)] => self.unknown_keys(value.at(*inner), ty, out),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// The type of a value as WebStorm writes it: `[{a: string}]` for an array with objects.
fn shown<'a>(value: Def<'a>, ty: &Ty<'a>) -> String {
    let t = value.tree();
    match (value.kind(), ty) {
        (Kind::Null, _) => "null".into(),
        (Kind::Paren(inner), _) => shown(value.at(*inner), ty),
        (Kind::Array(items), Ty::Array(item)) if items.iter().any(|i| matches!(t.kind(*i), Kind::Object(_))) => {
            // without spreads each item has its own type, but only their union is at hand
            format!("[{}]", item.members().iter().map(|m| m.shown().text()).collect::<Vec<_>>().join(", "))
        }
        _ => ty.shown().text(),
    }
}

impl<'a> World<'a> {
    /// The members of a type an object literal may be, with arrays replaced by their items.
    pub fn object_types(self, ty: &Ty<'a>) -> Vec<Ty<'a>> {
        ty.members()
            .iter()
            .filter(|m| !matches!(m, Ty::Nothing))
            .flat_map(|m| match self.array_item(m) {
                Some(item) => self.object_types(&item),
                None => vec![m.clone()],
            })
            .collect()
    }

    /// The type the place of a value declares, arrays and `T` alike. The flag tells whether
    /// TypeScript can't know it, because the value is for a flattened rest parameter.
    pub fn expected(self, value: Def<'a>) -> Option<(Ty<'a>, bool)> {
        let t = value.tree();
        let parent = value.at(t.parent(value.id)?);
        match parent.kind() {
            Kind::Paren(_) | Kind::Array(_) | Kind::Logical { .. } => self.expected(parent),
            Kind::Cond { test, .. } if *test != value.id => self.expected(parent),
            Kind::Prop { key, value: v, .. } if *v == value.id => {
                let name = t.key_name(*key)?;
                let (object, flattened) = self.expected(parent.at(t.parent(parent.id)?))?;
                let records: Vec<_> = self.object_types(&object).iter().filter_map(|o| self.props(o)).collect();
                let members = records.iter().flat_map(|r| r.iter());
                let types: Vec<_> = members.filter(|(n, _)| *n == name).map(|(_, ty)| ty.clone()).collect();
                (!types.is_empty()).then(|| (union(types), flattened))
            }
            Kind::Call { args, .. } => {
                let p = self.parameter(parent, args.iter().position(|a| *a == value.id)?)?;
                Some((p.ty, p.flattened))
            }
            Kind::Declarator { .. } | Kind::Member { method: false, .. } => Some((self.written_type(parent)?, false)),
            Kind::Param { rest: false, .. } => Some((self.parameter_type(parent)?, false)),
            Kind::Assign { plain: true, target, value: v } if *v == value.id => {
                Some((self.target_type(parent.at(*target))?, false))
            }
            Kind::Return(_) => self.expected_return(value.at(t.enclosing_function(value.id)?)),
            Kind::Function { expression_body: true, .. } => self.expected_return(parent),
            _ => None,
        }
    }

    /// What a function should return: its `@return`, or what `items.map(…)` is for.
    fn expected_return(self, function: Def<'a>) -> Option<(Ty<'a>, bool)> {
        let t = function.tree();
        let Kind::Function { plain: true, .. } = function.kind() else { return None };
        if let Some(ty) = self.return_type(function) {
            return Some((ty, false));
        }
        let call = function.at(t.parent(function.id)?);
        match call.kind() {
            Kind::Call { args, .. }
                if args.first() == Some(&function.id)
                    && matches!(t.callee_name(call.id), Some("map" | "flatMap")) =>
            {
                self.expected(call)
            }
            _ => None,
        }
    }
}
