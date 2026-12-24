//! Syntax newer than ES2020, which Apps Script refuses to save, although its runtime has the
//! functions of later editions.

use std::collections::HashSet;

use openidea_plugin::{Diagnostic, Severity};
use oxc_ast::ast as ox;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;

use crate::model::File;

pub const NEWER: &str = "newer-syntax";
/// The errors the TypeScript compiler has for some of it, with ES2020 as its target.
const COMPILER_CODES: [&str; 6] = ["TS1375", "TS1378", "TS1431", "TS1432", "TS1501", "TS1503"];

/// A piece of code that needs a newer edition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newer {
    pub start: u32,
    pub end: u32,
    pub what: &'static str,
    /// `None`: in no edition up to ES2025.
    pub year: Option<u16>,
}

pub fn diagnostics(file: &File) -> Vec<Diagnostic> {
    let report = |n: &Newer| {
        let since = n.year.map(|y| format!(" (ES{y})")).unwrap_or_default();
        let message = format!("{}{since}: Apps Script only supports syntax up to ES2020", n.what);
        Diagnostic::new(file.range(n.start, n.end), Severity::Error, message).code(NEWER)
    };
    file.tree.newer.iter().map(report).collect()
}

/// Whether the compiler says the same as `diagnostics`.
pub fn is_repeated(d: &Diagnostic) -> bool {
    d.code.as_deref().is_some_and(|code| COMPILER_CODES.contains(&code))
}

/// Finds it in a script. A file with `import` or `export` is left out: a build tool makes a script
/// of it first.
pub fn find(program: &ox::Program<'_>, text: &str) -> Vec<Newer> {
    if program.body.iter().any(ox::Statement::is_module_declaration) {
        return Vec::new();
    }
    let mut finder = Finder { text, functions: 0, out: Vec::new() };
    finder.visit_program(program);
    finder.out.sort_by_key(|n| n.start);
    finder.out
}

struct Finder<'t> {
    text: &'t str,
    /// How many functions the current node is in.
    functions: u32,
    out: Vec<Newer>,
}

impl Finder<'_> {
    fn add(&mut self, span: Span, what: &'static str, year: impl Into<Option<u16>>) {
        self.out.push(Newer { start: span.start, end: span.end, what, year: year.into() });
    }

    fn number(&mut self, span: Span) {
        if self.text[span.start as usize..span.end as usize].contains('_') {
            self.add(span, "Numeric separators", 2021);
        }
    }

    fn top_level_await(&mut self, start: u32) {
        if self.functions == 0 {
            self.add(Span::new(start, start + 5), "Top-level await", 2022);
        }
    }

    fn pattern(&mut self, span: Span, pattern: &str) {
        let mut names = HashSet::new();
        let (mut rest, mut in_class) = (pattern, false);
        while let Some(c) = rest.chars().next() {
            let mut length = c.len_utf8();
            match c {
                '\\' => length += rest[1..].chars().next().map_or(0, char::len_utf8),
                '[' => in_class = true,
                ']' => in_class = false,
                '(' if !in_class => {
                    if let Some(group) = rest.strip_prefix("(?") {
                        let flags = group.trim_start_matches(['i', 'm', 's', '-']);
                        if flags.len() < group.len() && flags.starts_with(':') {
                            self.add(span, "Modifiers in a regular expression", 2025);
                        }
                        let name = group.strip_prefix('<').filter(|n| !n.starts_with(['=', '!']));
                        if let Some((name, _)) = name.and_then(|n| n.split_once('>'))
                            && !names.insert(name)
                        {
                            self.add(span, "Groups with the same name", 2025);
                        }
                    }
                }
                _ => {}
            }
            rest = &rest[length..];
        }
    }
}

impl<'a> Visit<'a> for Finder<'_> {
    fn visit_function(&mut self, it: &ox::Function<'a>, flags: ScopeFlags) {
        self.functions += 1;
        walk::walk_function(self, it, flags);
        self.functions -= 1;
    }

    fn visit_arrow_function_expression(&mut self, it: &ox::ArrowFunctionExpression<'a>) {
        self.functions += 1;
        walk::walk_arrow_function_expression(self, it);
        self.functions -= 1;
    }

    fn visit_assignment_expression(&mut self, it: &ox::AssignmentExpression<'a>) {
        if it.operator.is_logical() {
            let from = it.left.span().end;
            let operator = it.operator.as_str();
            let between = &self.text[from as usize..it.right.span().start as usize];
            let start = from + between.find(operator).unwrap_or_default() as u32;
            self.add(Span::new(start, start + operator.len() as u32), "Logical assignment", 2021);
        }
        walk::walk_assignment_expression(self, it);
    }

    fn visit_numeric_literal(&mut self, it: &ox::NumericLiteral<'a>) {
        self.number(it.span);
    }

    fn visit_big_int_literal(&mut self, it: &ox::BigIntLiteral<'a>) {
        self.number(it.span);
    }

    fn visit_reg_exp_literal(&mut self, it: &ox::RegExpLiteral<'a>) {
        let literal = &self.text[it.span.start as usize..it.span.end as usize];
        let Some((pattern, flags)) = literal.rsplit_once('/') else { return };
        for (flag, what, year) in [('d', "The regular expression flag 'd'", 2022), ('v', "The regular expression flag 'v'", 2024)] {
            if let Some(at) = flags.find(flag) {
                let at = it.span.end - (flags.len() - at) as u32;
                self.add(Span::new(at, at + 1), what, year);
            }
        }
        self.pattern(it.span, &pattern[1..]);
    }

    fn visit_property_definition(&mut self, it: &ox::PropertyDefinition<'a>) {
        let what = if it.key.is_private_identifier() { "Private class members" } else { "Class fields" };
        self.add(it.key.span(), what, 2022);
        walk::walk_property_definition(self, it);
    }

    fn visit_method_definition(&mut self, it: &ox::MethodDefinition<'a>) {
        if it.key.is_private_identifier() {
            self.add(it.key.span(), "Private class members", 2022);
        }
        walk::walk_method_definition(self, it);
    }

    fn visit_accessor_property(&mut self, it: &ox::AccessorProperty<'a>) {
        self.add(it.key.span(), "Auto-accessors", None);
        walk::walk_accessor_property(self, it);
    }

    fn visit_static_block(&mut self, it: &ox::StaticBlock<'a>) {
        self.add(Span::new(it.span.start, it.span.start + 6), "Static blocks", 2022);
        walk::walk_static_block(self, it);
    }

    fn visit_private_in_expression(&mut self, it: &ox::PrivateInExpression<'a>) {
        self.add(it.left.span, "Checks for private members", 2022);
        walk::walk_private_in_expression(self, it);
    }

    fn visit_await_expression(&mut self, it: &ox::AwaitExpression<'a>) {
        self.top_level_await(it.span.start);
        walk::walk_await_expression(self, it);
    }

    fn visit_for_of_statement(&mut self, it: &ox::ForOfStatement<'a>) {
        if it.r#await {
            let start = it.span.start as usize;
            let at = self.text[start..].find("await").unwrap_or_default();
            self.top_level_await((start + at) as u32);
        }
        walk::walk_for_of_statement(self, it);
    }

    fn visit_variable_declaration(&mut self, it: &ox::VariableDeclaration<'a>) {
        if matches!(it.kind, ox::VariableDeclarationKind::Using | ox::VariableDeclarationKind::AwaitUsing) {
            self.add(it.span, "'using' declarations", None);
        }
        walk::walk_variable_declaration(self, it);
    }

    fn visit_import_expression(&mut self, it: &ox::ImportExpression<'a>) {
        if let Some(options) = &it.options {
            self.add(options.span(), "Import attributes", 2025);
        }
        walk::walk_import_expression(self, it);
    }

    fn visit_decorator(&mut self, it: &ox::Decorator<'a>) {
        self.add(it.span, "Decorators", None);
        walk::walk_decorator(self, it);
    }

    fn visit_hashbang(&mut self, it: &ox::Hashbang<'a>) {
        self.add(it.span, "Hashbang comments", 2023);
    }
}
