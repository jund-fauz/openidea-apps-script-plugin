//! An owned, simplified syntax tree of one JavaScript (or `.d.ts`) file. oxc's own tree borrows
//! from an arena, which can't be cached between calls; this one can, and has parent links.

use crate::syntax::Newer;
use oxc_ast::ast::{BindingPattern, TSTypeParameterDeclaration};

pub type Id = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyword {
    Var,
    Let,
    Const,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FnKind {
    Declaration,
    Expression,
    Arrow,
    Method,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Program(Vec<Id>),
    Block(Vec<Id>),
    Variable { keyword: Keyword, declarators: Vec<Id> },
    Declarator { target: Id, init: Option<Id> },
    /// `plain`: neither async nor a generator.
    Function { kind: FnKind, name: Option<Id>, params: Vec<Id>, body: Vec<Id>, expression_body: bool, plain: bool },
    Param { target: Id, default: Option<Id>, rest: bool },
    Class { name: Option<Id>, base: Option<Id>, members: Vec<Id>, declaration: bool },
    /// `value` is a function for a method.
    Member { key: Id, value: Option<Id>, method: bool },
    ObjectPattern { props: Vec<Id>, rest: Option<Id> },
    PatternProp { key: Id, value: Id },
    ArrayPattern(Vec<Id>),
    WithDefault { target: Id, default: Id },
    /// A name being declared.
    Binding(String),
    /// A name being read or assigned.
    Ident(String),
    /// A property name: nothing that resolves.
    Name(String),
    Str(String),
    Num(f64),
    Bool,
    Null,
    This,
    /// Raw texts around the expressions.
    Template { texts: Vec<String>, exprs: Vec<Id> },
    Array(Vec<Id>),
    Object(Vec<Id>),
    Prop { key: Id, value: Id, shorthand: bool, computed: bool },
    Spread(Id),
    Call { callee: Id, args: Vec<Id>, is_new: bool },
    Dot { object: Id, name: Id },
    Index { object: Id, index: Id },
    Cond { test: Id, yes: Id, no: Id },
    /// `or` for `||` and `??`.
    Logical { or: bool, left: Id, right: Id },
    Binary { op: &'static str, left: Id, right: Id },
    Unary { op: &'static str, arg: Id },
    /// `plain` for `=`.
    Assign { plain: bool, target: Id, value: Id },
    Paren(Id),
    Return(Option<Id>),
    ExprStmt(Id),
    For(Vec<Id>),
    Catch { param: Option<Id>, body: Vec<Id> },
    /// `declare namespace A { … }`
    Namespace { name: String, body: Vec<Id> },
    /// `declare global { … }`
    Global(Vec<Id>),
    /// `body` is the source range of `{ … }`.
    Interface { name: String, params: Vec<String>, body: (u32, u32) },
    TypeAlias { name: String, params: Vec<String>, value: (u32, u32) },
    Other(Vec<Id>),
    Error,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    pub start: u32,
    pub end: u32,
    pub parent: Id,
}

#[derive(Clone, Copy, Debug)]
pub struct Comment {
    pub start: u32,
    pub end: u32,
    pub jsdoc: bool,
    pub line: bool,
}

#[derive(Debug)]
pub struct Tree {
    pub text: String,
    pub nodes: Vec<Node>,
    pub root: Id,
    pub comments: Vec<Comment>,
    /// End of the hashbang or the last directive (`"use strict"`); 0 without any.
    pub prologue_end: u32,
    /// Syntax that Apps Script doesn't have.
    pub newer: Vec<Newer>,
}

impl Tree {
    pub fn node(&self, id: Id) -> &Node {
        &self.nodes[id as usize]
    }

    pub fn kind(&self, id: Id) -> &Kind {
        &self.nodes[id as usize].kind
    }

    pub fn src(&self, id: Id) -> &str {
        let n = self.node(id);
        &self.text[n.start as usize..n.end as usize]
    }

    pub fn parent(&self, id: Id) -> Option<Id> {
        let parent = self.node(id).parent;
        (parent != id).then_some(parent)
    }

    /// The parents of a node, nearest first.
    pub fn ancestors(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        std::iter::successors(self.parent(id), |id| self.parent(*id))
    }

    pub fn ids(&self) -> impl Iterator<Item = Id> + use<> {
        0..self.nodes.len() as Id
    }

    pub fn top_level(&self) -> &[Id] {
        match self.kind(self.root) {
            Kind::Program(body) => body,
            _ => &[],
        }
    }

    /// The text of a name node.
    pub fn name(&self, id: Id) -> Option<&str> {
        match self.kind(id) {
            Kind::Binding(n) | Kind::Ident(n) | Kind::Name(n) => Some(n),
            _ => None,
        }
    }

    pub fn ident(&self, id: Id) -> Option<&str> {
        match self.kind(id) {
            Kind::Ident(n) => Some(n),
            _ => None,
        }
    }

    /// The name of a property key that isn't computed.
    pub fn key_name(&self, id: Id) -> Option<String> {
        match self.kind(id) {
            Kind::Name(n) | Kind::Ident(n) | Kind::Str(n) => Some(n.clone()),
            Kind::Num(n) => Some(number_text(*n)),
            _ => None,
        }
    }

    pub fn strip_parens(&self, mut id: Id) -> Id {
        while let Kind::Paren(inner) = self.kind(id) {
            id = *inner;
        }
        id
    }

    pub fn is_function(&self, id: Id) -> bool {
        matches!(self.kind(id), Kind::Function { .. })
    }

    pub fn enclosing_function(&self, id: Id) -> Option<Id> {
        self.ancestors(id).find(|a| self.is_function(*a))
    }

    /// The last part of what a call calls: `run` in `a.b.run()`.
    pub fn callee_name(&self, call: Id) -> Option<&str> {
        let Kind::Call { callee, .. } = self.kind(call) else { return None };
        match self.kind(self.strip_parens(*callee)) {
            Kind::Ident(n) => Some(n),
            Kind::Dot { name, .. } => self.name(*name),
            _ => None,
        }
    }

    pub fn in_comment(&self, offset: u32) -> bool {
        self.comments.iter().any(|c| c.start < offset && (offset < c.end || c.line && offset == c.end))
    }

    pub fn children(&self, id: Id) -> Vec<Id> {
        match self.kind(id) {
            Kind::Program(b)
            | Kind::Block(b)
            | Kind::Global(b)
            | Kind::Other(b)
            | Kind::ArrayPattern(b)
            | Kind::Array(b)
            | Kind::Object(b)
            | Kind::For(b)
            | Kind::Namespace { body: b, .. }
            | Kind::Template { exprs: b, .. }
            | Kind::Variable { declarators: b, .. } => b.clone(),
            Kind::Declarator { target, init } => some([Some(*target), *init]),
            Kind::Function { name, params, body, .. } => {
                name.iter().chain(params).chain(body).copied().collect()
            }
            Kind::Param { target, default, .. } => some([Some(*target), *default]),
            Kind::Class { name, base, members, .. } => name.iter().chain(base).chain(members).copied().collect(),
            Kind::Member { key, value, .. } => some([Some(*key), *value]),
            Kind::ObjectPattern { props, rest } => props.iter().chain(rest).copied().collect(),
            Kind::PatternProp { key, value, .. } | Kind::Prop { key, value, .. } => vec![*key, *value],
            Kind::WithDefault { target, default } => vec![*target, *default],
            Kind::Spread(a) | Kind::Paren(a) | Kind::ExprStmt(a) | Kind::Unary { arg: a, .. } => vec![*a],
            Kind::Call { callee, args, .. } => std::iter::once(callee).chain(args).copied().collect(),
            Kind::Dot { object, name } => vec![*object, *name],
            Kind::Index { object, index } => vec![*object, *index],
            Kind::Cond { test, yes, no } => vec![*test, *yes, *no],
            Kind::Logical { left, right, .. } | Kind::Binary { left, right, .. } => vec![*left, *right],
            Kind::Assign { target, value, .. } => vec![*target, *value],
            Kind::Return(a) => a.iter().copied().collect(),
            Kind::Catch { param, body } => param.iter().chain(body).copied().collect(),
            Kind::Binding(_)
            | Kind::Ident(_)
            | Kind::Name(_)
            | Kind::Str(_)
            | Kind::Num(_)
            | Kind::Bool
            | Kind::Null
            | Kind::This
            | Kind::Interface { .. }
            | Kind::TypeAlias { .. }
            | Kind::Error => Vec::new(),
        }
    }

    /// Everything below a node, in source order.
    pub fn descendants(&self, id: Id) -> Vec<Id> {
        let mut out = Vec::new();
        let mut stack = vec![id];
        while let Some(at) = stack.pop() {
            stack.extend(self.children(at).into_iter().rev());
            if at != id {
                out.push(at);
            }
        }
        out
    }

    /// The values a function returns.
    pub fn returned(&self, function: Id) -> Vec<Id> {
        let Kind::Function { body, expression_body, .. } = self.kind(function) else { return Vec::new() };
        if *expression_body {
            return body.clone();
        }
        self.descendants(function)
            .into_iter()
            .filter(|n| self.enclosing_function(*n) == Some(function))
            .filter_map(|n| if let Kind::Return(value) = self.kind(n) { *value } else { None })
            .collect()
    }

    /// The JSDoc right before a node, its text and offset.
    pub fn jsdoc_before(&self, start: u32) -> Option<(&str, u32)> {
        let at = self.comments.partition_point(|c| c.end <= start);
        let c = self.comments[..at].last().filter(|c| c.jsdoc)?;
        let between = &self.text[c.end as usize..start as usize];
        between.trim().is_empty().then(|| (&self.text[c.start as usize..c.end as usize], c.start))
    }

    /// The JSDoc of a declaration: before it, or before the statement or property holding it.
    pub fn jsdoc_of(&self, id: Id) -> Option<(&str, u32)> {
        let mut at = id;
        loop {
            if let Some(doc) = self.jsdoc_before(self.node(at).start) {
                return Some(doc);
            }
            let parent = self.parent(at)?;
            let holds = match self.kind(parent) {
                Kind::Variable { declarators, .. } => declarators[0] == at,
                Kind::Declarator { init, .. } => *init == Some(at),
                Kind::Prop { value, .. } => *value == at,
                Kind::Member { value, .. } => *value == Some(at),
                Kind::Assign { value, .. } => *value == at,
                Kind::ExprStmt(_) => true,
                _ => false,
            };
            if !holds {
                return None;
            }
            at = parent;
        }
    }
}

fn some<const N: usize>(items: [Option<Id>; N]) -> Vec<Id> {
    items.into_iter().flatten().collect()
}

pub fn number_text(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { n.to_string() }
}

pub(crate) fn type_params(p: Option<&TSTypeParameterDeclaration<'_>>) -> Vec<String> {
    p.map(|p| p.params.iter().map(|p| p.name.name.to_string()).collect()).unwrap_or_default()
}

pub(crate) type Pattern<'a> = BindingPattern<'a>;
