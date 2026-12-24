//! oxc's tree converted to [`Tree`].

use oxc_allocator::Allocator;
use oxc_ast::ast as ox;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use crate::ast::{Comment, FnKind, Id, Keyword, Kind, Node, Pattern, Tree, type_params};
use crate::syntax;

/// `None` when the text has an error the parser can't recover from.
pub fn parse(text: &str, declaration_file: bool) -> Option<Tree> {
    let allocator = Allocator::default();
    let kind = if declaration_file { SourceType::d_ts() } else { SourceType::script() };
    let mut parsed = Parser::new(&allocator, text, kind).parse();
    // `import`, `export`: a module after all.
    if !declaration_file && (parsed.fatal_error || !parsed.diagnostics.is_empty()) {
        let module = Parser::new(&allocator, text, SourceType::mjs()).parse();
        if !module.fatal_error && (parsed.fatal_error || module.diagnostics.is_empty()) {
            parsed = module;
        }
    }
    if parsed.fatal_error {
        return None;
    }
    let mut c = Convert { nodes: Vec::with_capacity(text.len() / 6) };
    let program = &parsed.program;
    let body = c.stmts(&program.body);
    let root = c.add(Span::new(0, text.len() as u32), Kind::Program(body));
    let prologue_end = program
        .directives
        .last()
        .map(|d| d.span.end)
        .or(program.hashbang.as_ref().map(|h| h.span.end))
        .unwrap_or(0);
    let comments = program
        .comments
        .iter()
        .map(|c| {
            let start = &text[c.span.start as usize..c.span.end as usize];
            Comment {
                start: c.span.start,
                end: c.span.end,
                jsdoc: start.starts_with("/**") && start.len() > 4,
                line: start.starts_with("//"),
            }
        })
        .collect();
    let newer = if declaration_file { Vec::new() } else { syntax::find(program, text) };
    let mut tree = Tree { text: text.to_owned(), nodes: c.nodes, root, comments, prologue_end, newer };
    tree.nodes[root as usize].parent = root;
    for id in tree.ids() {
        for child in tree.children(id) {
            tree.nodes[child as usize].parent = id;
        }
    }
    Some(tree)
}

struct Convert {
    nodes: Vec<Node>,
}

impl Convert {
    fn add(&mut self, span: Span, kind: Kind) -> Id {
        self.nodes.push(Node { kind, start: span.start, end: span.end, parent: 0 });
        self.nodes.len() as Id - 1
    }

    fn stmts(&mut self, body: &[ox::Statement<'_>]) -> Vec<Id> {
        body.iter().map(|s| self.stmt(s)).collect()
    }

    fn block(&mut self, b: &ox::BlockStatement<'_>) -> Id {
        let body = self.stmts(&b.body);
        self.add(b.span, Kind::Block(body))
    }

    fn stmt(&mut self, s: &ox::Statement<'_>) -> Id {
        use ox::Statement as S;
        let span = s.span();
        let kind = match s {
            S::BlockStatement(b) => return self.block(b),
            S::ExpressionStatement(e) => Kind::ExprStmt(self.expr(&e.expression)),
            S::ReturnStatement(r) => Kind::Return(r.argument.as_ref().map(|a| self.expr(a))),
            S::ThrowStatement(t) => Kind::Other(vec![self.expr(&t.argument)]),
            S::IfStatement(i) => {
                let mut parts = vec![self.expr(&i.test), self.stmt(&i.consequent)];
                parts.extend(i.alternate.as_ref().map(|a| self.stmt(a)));
                Kind::Other(parts)
            }
            S::DoWhileStatement(w) => Kind::Other(vec![self.stmt(&w.body), self.expr(&w.test)]),
            S::WhileStatement(w) => Kind::Other(vec![self.expr(&w.test), self.stmt(&w.body)]),
            S::WithStatement(w) => Kind::Other(vec![self.expr(&w.object), self.stmt(&w.body)]),
            S::LabeledStatement(l) => Kind::Other(vec![self.stmt(&l.body)]),
            S::ForStatement(f) => {
                let mut parts = Vec::new();
                match &f.init {
                    Some(ox::ForStatementInit::VariableDeclaration(v)) => parts.push(self.variable(v)),
                    Some(init) => parts.extend(init.as_expression().map(|e| self.expr(e))),
                    None => {}
                }
                parts.extend(f.test.as_ref().map(|e| self.expr(e)));
                parts.extend(f.update.as_ref().map(|e| self.expr(e)));
                parts.push(self.stmt(&f.body));
                Kind::For(parts)
            }
            S::ForInStatement(f) => self.for_each(&f.left, &f.right, &f.body),
            S::ForOfStatement(f) => self.for_each(&f.left, &f.right, &f.body),
            S::SwitchStatement(s) => {
                let mut body = Vec::new();
                for case in &s.cases {
                    body.extend(case.test.as_ref().map(|t| self.expr(t)));
                    body.extend(self.stmts(&case.consequent));
                }
                let discriminant = self.expr(&s.discriminant);
                Kind::Other(vec![discriminant, self.add(s.span, Kind::Block(body))])
            }
            S::TryStatement(t) => {
                let mut parts = vec![self.block(&t.block)];
                if let Some(h) = &t.handler {
                    let param = h.param.as_ref().map(|p| self.binding(&p.pattern));
                    let body = self.stmts(&h.body.body);
                    parts.push(self.add(h.span, Kind::Catch { param, body }));
                }
                parts.extend(t.finalizer.as_ref().map(|f| self.block(f)));
                Kind::Other(parts)
            }
            S::ImportDeclaration(i) => {
                let mut names = Vec::new();
                for specifier in i.specifiers.iter().flatten() {
                    let local = specifier.local();
                    names.push(self.add(local.span, Kind::Binding(local.name.to_string())));
                }
                Kind::Other(names)
            }
            S::ExportDeclaration(e) => return self.declaration(&e.declaration),
            S::ExportDefaultDeclaration(e) => match &e.declaration {
                ox::ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                    return self.function(f, FnKind::Declaration);
                }
                ox::ExportDefaultDeclarationKind::ClassDeclaration(c) => return self.class(c, true),
                other => Kind::Other(other.as_expression().map(|e| self.expr(e)).into_iter().collect()),
            },
            _ => match s.as_declaration() {
                Some(d) => return self.declaration(d),
                None => Kind::Other(Vec::new()),
            },
        };
        self.add(span, kind)
    }

    fn for_each(&mut self, left: &ox::ForStatementLeft<'_>, right: &ox::Expression<'_>, body: &ox::Statement<'_>) -> Kind {
        let left = match left {
            ox::ForStatementLeft::VariableDeclaration(v) => self.variable(v),
            other => match other.as_assignment_target() {
                Some(t) => self.target(t),
                None => self.add(left.span(), Kind::Error),
            },
        };
        Kind::For(vec![left, self.expr(right), self.stmt(body)])
    }

    fn declaration(&mut self, d: &ox::Declaration<'_>) -> Id {
        use ox::Declaration as D;
        let kind = match d {
            D::VariableDeclaration(v) => return self.variable(v),
            D::FunctionDeclaration(f) => return self.function(f, FnKind::Declaration),
            D::ClassDeclaration(c) => return self.class(c, true),
            D::TSNamespaceDeclaration(n) => return self.namespace(n),
            D::TSInterfaceDeclaration(i) => Kind::Interface {
                name: i.id.name.to_string(),
                params: type_params(i.type_parameters.as_deref()),
                body: (i.body.span.start, i.body.span.end),
            },
            D::TSTypeAliasDeclaration(a) => {
                let value = a.type_annotation.span();
                Kind::TypeAlias {
                    name: a.id.name.to_string(),
                    params: type_params(a.type_parameters.as_deref()),
                    value: (value.start, value.end),
                }
            }
            D::TSGlobalDeclaration(g) => Kind::Global(self.stmts(&g.body.body)),
            _ => Kind::Other(Vec::new()),
        };
        self.add(d.span(), kind)
    }

    fn namespace(&mut self, n: &ox::TSNamespaceDeclaration<'_>) -> Id {
        let body = match &n.body {
            ox::TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => vec![self.namespace(inner)],
            ox::TSNamespaceDeclarationBody::TSModuleBlock(b) => self.stmts(&b.body),
        };
        self.add(n.span, Kind::Namespace { name: n.id.name.to_string(), body })
    }

    fn variable(&mut self, v: &ox::VariableDeclaration<'_>) -> Id {
        let keyword = match v.kind {
            ox::VariableDeclarationKind::Var => Keyword::Var,
            ox::VariableDeclarationKind::Let => Keyword::Let,
            _ => Keyword::Const,
        };
        let mut declarators = Vec::new();
        for d in &v.declarations {
            let target = self.binding(&d.id);
            let init = d.init.as_ref().map(|e| self.expr(e));
            declarators.push(self.add(d.span, Kind::Declarator { target, init }));
        }
        self.add(v.span, Kind::Variable { keyword, declarators })
    }

    fn binding(&mut self, b: &Pattern<'_>) -> Id {
        let kind = match b {
            Pattern::BindingIdentifier(i) => Kind::Binding(i.name.to_string()),
            Pattern::ObjectPattern(o) => {
                let mut props = Vec::new();
                for p in &o.properties {
                    let kind = Kind::PatternProp {
                        key: self.key(&p.key),
                        value: self.binding(&p.value),
                    };
                    props.push(self.add(p.span, kind));
                }
                let rest = o.rest.as_ref().map(|r| {
                    let inner = self.binding(&r.argument);
                    self.add(r.span, Kind::Spread(inner))
                });
                Kind::ObjectPattern { props, rest }
            }
            Pattern::ArrayPattern(a) => {
                let mut items: Vec<Id> =
                    a.elements.iter().filter_map(|e| e.as_binding_pattern()).map(|e| self.binding(e)).collect();
                items.extend(a.rest.as_ref().map(|r| self.binding(&r.argument)));
                Kind::ArrayPattern(items)
            }
            Pattern::AssignmentPattern(a) => {
                Kind::WithDefault { target: self.binding(&a.left), default: self.expr(&a.right) }
            }
        };
        self.add(b.span(), kind)
    }

    fn function(&mut self, f: &ox::Function<'_>, kind: FnKind) -> Id {
        let name = f.id.as_ref().map(|i| self.add(i.span, Kind::Binding(i.name.to_string())));
        let params = self.params(&f.params);
        let body = f.body.as_ref().map(|b| self.stmts(&b.statements)).unwrap_or_default();
        let plain = !f.r#async && !f.generator;
        self.add(f.span, Kind::Function { kind, name, params, body, expression_body: false, plain })
    }

    fn params(&mut self, p: &ox::FormalParameters<'_>) -> Vec<Id> {
        let mut out = Vec::new();
        for p in &p.items {
            let target = self.binding(&p.pattern);
            let default = p.initializer.as_ref().map(|d| self.expr(d));
            out.push(self.add(p.span, Kind::Param { target, default, rest: false }));
        }
        if let Some(r) = &p.rest {
            let target = self.binding(&r.rest.argument);
            out.push(self.add(r.span, Kind::Param { target, default: None, rest: true }));
        }
        out
    }

    fn class(&mut self, c: &ox::Class<'_>, declaration: bool) -> Id {
        let name = c.id.as_ref().map(|i| self.add(i.span, Kind::Binding(i.name.to_string())));
        let base = c.heritage.as_ref().map(|h| self.expr(&h.expression));
        let mut members = Vec::new();
        for m in &c.body.body {
            let kind = match m {
                ox::ClassElement::MethodDefinition(m) => Kind::Member {
                    key: self.key(&m.key),
                    value: Some(self.function(&m.value, FnKind::Method)),
                    method: matches!(m.kind, ox::MethodDefinitionKind::Method | ox::MethodDefinitionKind::Constructor),
                },
                ox::ClassElement::PropertyDefinition(p) => Kind::Member {
                    key: self.key(&p.key),
                    value: p.value.as_ref().map(|v| self.expr(v)),
                    method: false,
                },
                ox::ClassElement::StaticBlock(b) => Kind::Block(self.stmts(&b.body)),
                _ => Kind::Other(Vec::new()),
            };
            members.push(self.add(m.span(), kind));
        }
        self.add(c.span, Kind::Class { name, base, members, declaration })
    }

    fn key(&mut self, k: &ox::PropertyKey<'_>) -> Id {
        let kind = match k {
            ox::PropertyKey::StaticIdentifier(i) => Kind::Name(i.name.to_string()),
            ox::PropertyKey::PrivateIdentifier(i) => Kind::Name(format!("#{}", i.name)),
            ox::PropertyKey::StaticStringLiteral(s) => Kind::Str(s.value.display().to_string()),
            ox::PropertyKey::StaticNumericLiteral(n) => Kind::Num(n.value),
            _ => match k.as_expression() {
                Some(e) => return self.expr(e),
                None => Kind::Error,
            },
        };
        self.add(k.span(), kind)
    }

    fn exprs(&mut self, list: &[ox::Expression<'_>]) -> Vec<Id> {
        list.iter().map(|e| self.expr(e)).collect()
    }

    fn spread(&mut self, s: &ox::SpreadElement<'_>) -> Id {
        let inner = self.expr(&s.argument);
        self.add(s.span, Kind::Spread(inner))
    }

    fn args(&mut self, args: &[ox::Argument<'_>]) -> Vec<Id> {
        args.iter()
            .map(|a| match a {
                ox::Argument::SpreadElement(s) => self.spread(s),
                _ => match a.as_expression() {
                    Some(e) => self.expr(e),
                    None => self.add(a.span(), Kind::Error),
                },
            })
            .collect()
    }

    fn call(&mut self, c: &ox::CallExpression<'_>) -> Id {
        let kind = Kind::Call { callee: self.expr(&c.callee), args: self.args(&c.arguments), is_new: false };
        self.add(c.span, kind)
    }

    fn member(&mut self, m: &ox::MemberExpression<'_>) -> Id {
        let kind = match m {
            ox::MemberExpression::StaticMemberExpression(m) => Kind::Dot {
                object: self.expr(&m.object),
                name: self.add(m.property.span, Kind::Name(m.property.name.to_string())),
            },
            ox::MemberExpression::ComputedMemberExpression(m) => {
                Kind::Index { object: self.expr(&m.object), index: self.expr(&m.expression) }
            }
            ox::MemberExpression::PrivateFieldExpression(m) => Kind::Dot {
                object: self.expr(&m.object),
                name: self.add(m.field.span, Kind::Name(format!("#{}", m.field.name))),
            },
        };
        self.add(m.span(), kind)
    }

    fn property(&mut self, p: &ox::ObjectPropertyKind<'_>) -> Id {
        match p {
            ox::ObjectPropertyKind::ObjectProperty(p) => {
                let kind = Kind::Prop {
                    key: self.key(&p.key),
                    value: self.expr(&p.value),
                    shorthand: p.shorthand,
                    computed: is_computed(&p.key),
                };
                self.add(p.span, kind)
            }
            ox::ObjectPropertyKind::MethodProperty(p) => {
                let kind = Kind::Prop {
                    key: self.key(&p.key),
                    value: self.function(&p.value, FnKind::Method),
                    shorthand: false,
                    computed: is_computed(&p.key),
                };
                self.add(p.span, kind)
            }
            ox::ObjectPropertyKind::SpreadProperty(s) => self.spread(s),
        }
    }

    fn expr(&mut self, e: &ox::Expression<'_>) -> Id {
        use ox::Expression as E;
        let kind = match e {
            E::BooleanLiteral(_) => Kind::Bool,
            E::NullLiteral(_) => Kind::Null,
            E::NumericLiteral(n) => Kind::Num(n.value),
            E::StringLiteral(s) => Kind::Str(s.value.display().to_string()),
            E::ThisExpression(_) => Kind::This,
            E::Identifier(i) => Kind::Ident(i.name.to_string()),
            E::TemplateLiteral(t) => Kind::Template {
                texts: t.quasis.iter().map(|q| q.value.raw.to_string()).collect(),
                exprs: self.exprs(&t.expressions),
            },
            E::TaggedTemplateExpression(t) => {
                let mut parts = vec![self.expr(&t.tag)];
                parts.extend(self.exprs(&t.quasi.expressions));
                Kind::Other(parts)
            }
            E::ArrayExpression(a) => Kind::Array(
                a.elements
                    .iter()
                    .map(|e| match e {
                        ox::ArrayExpressionElement::SpreadElement(s) => self.spread(s),
                        _ => match e.as_expression() {
                            Some(e) => self.expr(e),
                            None => self.add(e.span(), Kind::Error),
                        },
                    })
                    .collect(),
            ),
            E::ObjectExpression(o) => Kind::Object(o.properties.iter().map(|p| self.property(p)).collect()),
            E::ArrowFunctionExpression(f) => {
                let params = self.params(&f.params);
                let (body, expression_body) = match &f.body {
                    ox::ArrowFunctionBody::FunctionBody(b) => (self.stmts(&b.statements), false),
                    other => (other.as_expression().map(|e| self.expr(e)).into_iter().collect(), true),
                };
                Kind::Function { kind: FnKind::Arrow, name: None, params, body, expression_body, plain: !f.r#async }
            }
            E::FunctionExpression(f) => return self.function(f, FnKind::Expression),
            E::ClassExpression(c) => return self.class(c, false),
            E::AssignmentExpression(a) => Kind::Assign {
                plain: a.operator == oxc_ast::ast::AssignmentOperator::Assign,
                target: self.target(&a.left),
                value: self.expr(&a.right),
            },
            E::AwaitExpression(a) => Kind::Unary { op: "await", arg: self.expr(&a.argument) },
            E::YieldExpression(y) => Kind::Other(y.argument.iter().map(|a| self.expr(a)).collect()),
            E::BinaryExpression(b) => Kind::Binary {
                op: b.operator.as_str(),
                left: self.expr(&b.left),
                right: self.expr(&b.right),
            },
            E::LogicalExpression(l) => Kind::Logical {
                or: l.operator != oxc_ast::ast::LogicalOperator::And,
                left: self.expr(&l.left),
                right: self.expr(&l.right),
            },
            E::ConditionalExpression(c) => {
                Kind::Cond { test: self.expr(&c.test), yes: self.expr(&c.consequent), no: self.expr(&c.alternate) }
            }
            E::UnaryExpression(u) => Kind::Unary { op: u.operator.as_str(), arg: self.expr(&u.argument) },
            E::UpdateExpression(u) => {
                Kind::Unary { op: u.operator.as_str(), arg: self.simple_target(&u.argument) }
            }
            E::CallExpression(c) => return self.call(c),
            E::NewExpression(n) => {
                Kind::Call { callee: self.expr(&n.callee), args: self.args(&n.arguments), is_new: true }
            }
            E::ParenthesizedExpression(p) => Kind::Paren(self.expr(&p.expression)),
            E::SequenceExpression(s) => Kind::Other(self.exprs(&s.expressions)),
            E::ChainExpression(c) => match &c.expression {
                ox::ChainElement::CallExpression(c) => return self.call(c),
                other => match other.as_member_expression() {
                    Some(m) => return self.member(m),
                    None => Kind::Error,
                },
            },
            _ => match e.as_member_expression() {
                Some(m) => return self.member(m),
                None => Kind::Error,
            },
        };
        self.add(e.span(), kind)
    }

    fn simple_target(&mut self, t: &ox::SimpleAssignmentTarget<'_>) -> Id {
        match t {
            ox::SimpleAssignmentTarget::AssignmentTargetIdentifier(i) => {
                self.add(i.span, Kind::Ident(i.name.to_string()))
            }
            _ => match t.as_member_expression() {
                Some(m) => self.member(m),
                None => self.add(t.span(), Kind::Error),
            },
        }
    }

    fn target(&mut self, t: &ox::AssignmentTarget<'_>) -> Id {
        let kind = match t {
            ox::AssignmentTarget::ArrayAssignmentTarget(a) => {
                let mut items = Vec::new();
                for element in a.elements.iter().filter_map(|e| e.as_assignment_target_maybe_default()) {
                    items.push(self.target_default(element));
                }
                items.extend(a.rest.as_ref().map(|r| self.target(&r.target)));
                Kind::ArrayPattern(items)
            }
            ox::AssignmentTarget::ObjectAssignmentTarget(o) => {
                let mut items = Vec::new();
                for p in &o.properties {
                    match p {
                        ox::AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(p) => {
                            let target = self.add(p.binding.span, Kind::Ident(p.binding.name.to_string()));
                            items.push(match &p.init {
                                Some(e) => {
                                    let default = self.expr(e);
                                    self.add(p.span, Kind::WithDefault { target, default })
                                }
                                None => target,
                            });
                        }
                        ox::AssignmentTargetProperty::AssignmentTargetPropertyProperty(p) => {
                            items.push(self.target_default(&p.binding));
                        }
                    }
                }
                items.extend(o.rest.as_ref().map(|r| self.target(&r.target)));
                Kind::ArrayPattern(items)
            }
            _ => match t.as_simple_assignment_target() {
                Some(s) => return self.simple_target(s),
                None => Kind::Error,
            },
        };
        self.add(t.span(), kind)
    }

    fn target_default(&mut self, t: &ox::AssignmentTargetMaybeDefault<'_>) -> Id {
        match t {
            ox::AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(d) => {
                let kind = Kind::WithDefault { target: self.target(&d.binding), default: self.expr(&d.init) };
                self.add(d.span, kind)
            }
            _ => match t.as_assignment_target() {
                Some(t) => self.target(t),
                None => self.add(t.span(), Kind::Error),
            },
        }
    }
}

fn is_computed(k: &ox::PropertyKey<'_>) -> bool {
    !matches!(
        k,
        ox::PropertyKey::StaticIdentifier(_)
            | ox::PropertyKey::StaticStringLiteral(_)
            | ox::PropertyKey::StaticNumericLiteral(_)
            | ox::PropertyKey::PrivateIdentifier(_)
    )
}
