//! JSDoc tags and the types written in them, and in the interfaces of `.d.ts` files. What isn't
//! understood (conditional types, `A & B`, …) is [`TypeExpr::Unknown`].

/// The members of an object type.
#[derive(Clone, Debug, PartialEq)]
pub struct Props<T> {
    members: Vec<(String, T)>,
    /// Names of those that may be left out.
    optional: Vec<String>,
}

impl<T> Props<T> {
    pub fn new(members: Vec<(String, T)>) -> Props<T> {
        Props { members, optional: Vec::new() }
    }

    fn push(&mut self, name: String, ty: T, optional: bool) {
        if optional {
            self.optional.push(name.clone());
        }
        self.members.push((name, ty));
    }

    /// Adds the members of another type under names this one doesn't have.
    pub fn add_missing(&mut self, other: Props<T>) {
        for (name, ty) in other.members {
            if !self.members.iter().any(|(n, _)| *n == name) {
                let optional = other.optional.contains(&name);
                self.push(name, ty, optional);
            }
        }
    }

    pub fn is_optional(&self, name: &str) -> bool {
        self.optional.iter().any(|n| n == name)
    }

    pub fn map<U>(&self, mut to: impl FnMut(&T) -> U) -> Props<U> {
        let members = self.members.iter().map(|(n, t)| (n.clone(), to(t))).collect();
        Props { members, optional: self.optional.clone() }
    }
}

impl<T> std::ops::Deref for Props<T> {
    type Target = [(String, T)];

    fn deref(&self) -> &Self::Target {
        &self.members
    }
}

/// A type as written.
#[derive(Clone, Debug, PartialEq)]
pub enum TypeExpr {
    Unknown,
    Name(String, Vec<TypeExpr>),
    Text(String),
    Number,
    Array(Box<TypeExpr>),
    Union(Vec<TypeExpr>),
    Object(Props<TypeExpr>),
    // nothing here looks into these
    /// A function with the types of its parameters and of what it returns.
    Function(Vec<TypeExpr>),
    Tuple(Vec<TypeExpr>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    /// Offset of the `@` in the comment.
    pub start: usize,
    /// Without the `@`.
    pub tag: String,
    /// The text between the braces, and its offset in the comment.
    pub ty: Option<(String, usize)>,
    /// `name` of `@param {T} name`, `@param {T} [name=1]` or `@typedef {T} name`.
    pub name: String,
    pub rest: String,
}

pub fn tags(doc: &str) -> Vec<Tag> {
    let mut out: Vec<Tag> = Vec::new();
    let mut at = 0;
    while let Some(found) = doc[at..].find('@') {
        let start = at + found;
        at = start + 1;
        // only at the start of a line of the comment
        if !doc[..start].ends_with(|c: char| c.is_whitespace() || c == '*') {
            continue;
        }
        let word: String = doc[at..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if word.is_empty() {
            continue;
        }
        let mut end = at + word.len();
        let skip = |end: usize| end + doc[end..].len() - doc[end..].trim_start_matches([' ', '\t']).len();
        end = skip(end);
        let ty = doc[end..].starts_with('{').then(|| closing_brace(&doc[end..])).flatten().map(|len| {
            let inner = (doc[end + 1..end + len].to_owned(), end + 1);
            end = skip(end + len + 1);
            inner
        });
        let line = doc[end..].lines().next().unwrap_or("").trim_end_matches("*/").trim();
        let name: String =
            line.trim_start_matches('[').chars().take_while(|c| !c.is_whitespace() && !"=]".contains(*c)).collect();
        at = end;
        out.push(Tag { start, tag: word, ty, name, rest: line.to_owned() });
    }
    out
}

/// Offset of the brace that closes the one the text starts with.
fn closing_brace(text: &str) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// A type parameter of `@template {string} [T=string]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub name: String,
    pub constraint: Option<String>,
    pub default: Option<String>,
}

/// The type parameters of `@template T, U` tags. What follows without a comma is a description.
pub fn type_parameters(tags: &[Tag]) -> Vec<Template> {
    let mut out = Vec::new();
    for tag in tags.iter().filter(|t| t.tag == "template") {
        // only the first name has the constraint
        let mut constraint = tag.ty.as_ref().map(|(t, _)| t.trim().to_owned());
        let mut rest = tag.rest.as_str();
        loop {
            let (declared, after) = match rest.strip_prefix('[') {
                Some(inner) => {
                    let Some(end) = closing_bracket(inner) else { break };
                    (&inner[..end], &inner[end + 1..])
                }
                None => rest.split_at(rest.find(|c: char| c.is_whitespace() || c == ',').unwrap_or(rest.len())),
            };
            let (name, default) = match declared.split_once('=') {
                Some((name, default)) => (name.trim(), Some(default.trim().to_owned())),
                None => (declared.trim(), None),
            };
            if !is_name(name) {
                break;
            }
            out.push(Template { name: name.to_owned(), constraint: constraint.take(), default });
            match after.trim_start().strip_prefix(',') {
                Some(next) => rest = next.trim_start(),
                None => break,
            }
        }
    }
    out
}

/// Offset of the `]` that closes a bracket the text is in.
fn closing_bracket(text: &str) -> Option<usize> {
    let mut depth = 0;
    text.char_indices().find_map(|(i, c)| {
        match c {
            '[' => depth += 1,
            ']' if depth == 0 => return Some(i),
            ']' => depth -= 1,
            _ => {}
        }
        None
    })
}

fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '$')
        && text.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

/// The names of `@template T, U`.
pub fn templates(tags: &[Tag]) -> Vec<String> {
    type_parameters(tags).into_iter().map(|t| t.name).collect()
}

/// The `T` of `@extends {Array<T>}`, if the class is documented with a name there.
pub fn array_element(tags: &[Tag]) -> Option<String> {
    let tag = tags.iter().find(|t| matches!(t.tag.as_str(), "extends" | "augments"))?;
    let written = match &tag.ty {
        Some((ty, _)) => ty.as_str(),
        // a description may follow
        None => &tag.rest[..=tag.rest.rfind('>')?],
    };
    match parse(written) {
        TypeExpr::Name(name, args) if name == "Array" => match &args[..] {
            [TypeExpr::Name(item, inner)] if inner.is_empty() => Some(item.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn is_alias(tag: &Tag) -> bool {
    matches!(tag.tag.as_str(), "typedef" | "callback") && tag.name.split('.').all(is_name)
}

/// True for the tags that describe the type a `@typedef` or `@callback` before them names.
fn belongs_to(alias: &Tag, tag: &Tag) -> bool {
    match tag.tag.as_str() {
        "property" | "prop" => true,
        "param" | "arg" | "argument" | "return" | "returns" => alias.tag == "callback",
        _ => false,
    }
}

/// Each `@typedef` and `@callback` of a comment by name, as a comment of its own. The type parameters are those of
/// the comment, but in one that documents a declaration what comes after belongs to that.
pub fn aliases(doc: &str, documents: bool) -> Vec<(String, String)> {
    let tags = tags(doc);
    let end = doc.strip_suffix("*/").unwrap_or(doc).len();
    let slice = |i: usize, next: usize| {
        let text = &doc[tags[i].start..tags.get(next).map_or(end, |t| t.start)];
        text.trim_end_matches(|c: char| c.is_whitespace() || c == '*').to_owned() + "\n"
    };
    let mut out = Vec::new();
    for (i, alias) in tags.iter().enumerate().filter(|(_, t)| is_alias(t)) {
        let next = i + 1 + tags[i + 1..].iter().take_while(|t| belongs_to(alias, t)).count();
        let own = |t: &(usize, &Tag)| t.1.tag == "template" && (t.0 < i || !documents);
        let templates: String = tags.iter().enumerate().filter(own).map(|(t, _)| slice(t, t + 1) + " * ").collect();
        out.push((alias.name.clone(), format!("/**\n * {templates}{} */\n", slice(i, next))));
    }
    out
}

/// Where the `@template` of a class starts, if a `@typedef` before it in the same comment would take it.
pub fn taken_template(doc: &str) -> Option<usize> {
    let tags = tags(doc);
    let template = tags.iter().position(|t| t.tag == "template")?;
    tags[..template].iter().any(|t| matches!(t.tag.as_str(), "typedef" | "callback")).then(|| tags[template].start)
}

/// The `@typedef`s of a comment, and its `@callback`s, whose type isn't read: the name and the type.
pub fn typedefs(doc: &str) -> Vec<(String, TypeExpr)> {
    let tags = tags(doc);
    let templates = templates(&tags);
    let read = |ty: &str| parse(ty).without(&templates);
    let mut out: Vec<(String, TypeExpr)> = Vec::new();
    let mut in_typedef = false;
    for tag in &tags {
        match tag.tag.as_str() {
            "typedef" | "callback" => {
                in_typedef = tag.tag == "typedef" && !tag.name.is_empty();
                if !tag.name.is_empty() {
                    let ty = tag.ty.as_ref().filter(|_| in_typedef);
                    out.push((tag.name.clone(), ty.map_or(TypeExpr::Unknown, |(t, _)| read(t))));
                }
            }
            // `@typedef {Object} Options` and a `@property` per key; those of `a.b` are described by `a`
            "property" | "prop" if in_typedef && !tag.name.contains('.') => {
                let Some((_, ty)) = out.last_mut() else { continue };
                let prop = tag.ty.as_ref().map_or(TypeExpr::Unknown, |(t, _)| read(t));
                // `[name]`, or `{T=}`
                let optional = tag.rest.starts_with('[') || tag.ty.as_ref().is_some_and(|(t, _)| t.trim_end().ends_with('='));
                if !matches!(ty, TypeExpr::Object(_)) {
                    *ty = TypeExpr::Object(Props::new(Vec::new()));
                }
                if let TypeExpr::Object(props) = ty {
                    props.push(tag.name.clone(), prop, optional);
                }
            }
            _ => {}
        }
    }
    out
}

impl TypeExpr {
    /// True if a value of the type has something of the type `name` in it, rather than taking or returning it.
    pub fn names_value(&self, name: &str) -> bool {
        match self {
            TypeExpr::Name(n, args) => n == name || args.iter().any(|a| a.names_value(name)),
            TypeExpr::Array(item) => item.names_value(name),
            TypeExpr::Union(types) | TypeExpr::Tuple(types) => types.iter().any(|t| t.names_value(name)),
            TypeExpr::Object(props) => props.iter().any(|(_, t)| t.names_value(name)),
            _ => false,
        }
    }

    /// The type with these type parameters unknown.
    fn without(self, templates: &[String]) -> TypeExpr {
        if templates.is_empty() {
            return self;
        }
        let each = |types: Vec<TypeExpr>| types.into_iter().map(|t| t.without(templates)).collect();
        match self {
            TypeExpr::Name(name, _) if templates.contains(&name) => TypeExpr::Unknown,
            TypeExpr::Name(name, args) => TypeExpr::Name(name, each(args)),
            TypeExpr::Array(item) => TypeExpr::Array(Box::new(item.without(templates))),
            TypeExpr::Union(members) => TypeExpr::Union(each(members)),
            TypeExpr::Object(props) => TypeExpr::Object(props.map(|t| t.clone().without(templates))),
            TypeExpr::Function(types) => TypeExpr::Function(each(types)),
            TypeExpr::Tuple(types) => TypeExpr::Tuple(each(types)),
            other => other,
        }
    }
}

pub fn parse(text: &str) -> TypeExpr {
    let text = without_comments(text);
    let mut p = Parser { rest: text.trim() };
    match p.union() {
        Some(ty) if p.rest.is_empty() => ty,
        _ => TypeExpr::Unknown,
    }
}

/// The types after `extends` in what an interface has before its body.
pub fn heritage(head: &str) -> Vec<TypeExpr> {
    let head = without_comments(head);
    let mut depth = 0;
    let mut previous = ' ';
    let start = head.char_indices().find_map(|(i, c)| {
        match c {
            '<' | '(' | '{' | '[' => depth += 1,
            '>' if previous == '=' => {}
            '>' | ')' | '}' | ']' => depth -= 1,
            // not that of a type parameter
            'e' if depth == 0 && !is_name(&previous.to_string()) && head[i..].starts_with("extends") => {
                return Some(i + "extends".len());
            }
            _ => {}
        }
        previous = c;
        None
    });
    let Some(start) = start else { return Vec::new() };
    let mut p = Parser { rest: head[start..].trim() };
    let mut out = Vec::new();
    loop {
        out.push(p.union().unwrap_or(TypeExpr::Unknown));
        if !p.eat(",") {
            return out;
        }
    }
}

/// Drops comments, and the `*` that starts a line inside a JSDoc.
fn without_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('/') {
        let end = match rest[i + 1..].chars().next() {
            Some('*') => rest[i..].find("*/").map(|e| i + e + 2),
            Some('/') => Some(rest[i..].find('\n').map_or(rest.len(), |e| i + e)),
            _ => None,
        };
        out.push_str(&rest[..end.map_or(i + 1, |_| i)]);
        rest = &rest[end.unwrap_or(i + 1)..];
    }
    out.push_str(rest);
    let lines: Vec<&str> = out
        .split('\n')
        .enumerate()
        .map(|(i, l)| if i == 0 { l } else { l.trim_start().strip_prefix("* ").unwrap_or(l) })
        .collect();
    lines.join("\n")
}

struct Parser<'a> {
    rest: &'a str,
}

impl Parser<'_> {
    fn skip(&mut self, n: usize) {
        self.rest = self.rest[n..].trim_start();
    }

    fn eat(&mut self, token: &str) -> bool {
        let found = self.rest.starts_with(token);
        if found {
            self.skip(token.len());
        }
        found
    }

    fn word(&mut self) -> Option<String> {
        let len = self.rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).unwrap_or(self.rest.len());
        let word = self.rest[..len].to_owned();
        self.skip(len);
        (!word.is_empty()).then_some(word)
    }

    fn quoted(&mut self) -> Option<String> {
        let quote = self.rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        let len = self.rest[1..].find(quote)?;
        let text = self.rest[1..=len].to_owned();
        self.skip(len + 2);
        (!text.contains('\\')).then_some(text)
    }

    fn union(&mut self) -> Option<TypeExpr> {
        self.eat("|");
        let mut members = vec![self.member()?];
        while self.eat("|") {
            members.push(self.member()?);
        }
        if members.len() == 1 { members.pop() } else { Some(TypeExpr::Union(members)) }
    }

    /// A member of a union; one that isn't understood is unknown without making the others so.
    fn member(&mut self) -> Option<TypeExpr> {
        let before = self.rest;
        let ty = self.postfix();
        let read = before[..before.len() - self.rest.len()].trim_end_matches([' ', '\t', '\r']);
        // a line of an interface may end without a `;`
        let is_end = self.rest.is_empty()
            || self.rest.starts_with(['|', ',', ')', ']', '}', '>', ';'])
            || read.ends_with('\n') && !self.rest.starts_with(['&', '?']);
        if ty.is_some() && is_end {
            return ty;
        }
        self.rest = before;
        self.skip_type();
        (self.rest.len() < before.len()).then_some(TypeExpr::Unknown)
    }

    /// Moves to the end of a member of a union this parser doesn't read.
    fn skip_type(&mut self) {
        let mut depth = 0;
        let mut quote = None;
        let mut previous = ' ';
        for (i, c) in self.rest.char_indices() {
            match c {
                _ if quote.is_some() => {
                    if quote == Some(c) && previous != '\\' {
                        quote = None;
                    }
                }
                '\'' | '"' | '`' => quote = Some(c),
                '(' | '[' | '{' | '<' => depth += 1,
                '>' if previous == '=' => {}
                ')' | ']' | '}' | '>' | '|' | ',' | ';' if depth == 0 => return self.skip(i),
                ')' | ']' | '}' | '>' => depth -= 1,
                '\n' if depth == 0 && !self.rest[i..].trim_start().starts_with(['|', '&', '?', ':']) => {
                    return self.skip(i);
                }
                _ => {}
            }
            previous = c;
        }
        self.rest = "";
    }

    fn postfix(&mut self) -> Option<TypeExpr> {
        // `...T` of a rest parameter, `!T`, and `?T`, whose null doesn't matter here
        while self.eat("...") || self.eat("!") || self.eat("?") {}
        let mut ty = self.primary()?;
        while self.eat("[]") {
            ty = TypeExpr::Array(Box::new(ty));
        }
        // `T=` is optional, and `T?` may be null or is an optional item of a tuple
        if self.rest.strip_prefix(['=', '?']).is_some_and(|r| r.trim_start().is_empty() || r.trim_start().starts_with([',', ')', ']', '}', '|'])) {
            self.skip(1);
        }
        Some(ty)
    }

    fn primary(&mut self) -> Option<TypeExpr> {
        if self.eat("*") {
            return Some(TypeExpr::Unknown);
        }
        if self.rest.starts_with('(') {
            let before = self.rest;
            self.skip(1);
            let inner = self.union().filter(|_| self.eat(")"));
            if inner.is_some() && !self.rest.starts_with("=>") {
                return inner;
            }
            self.rest = before;
            return self.function("=>");
        }
        if self.eat("[") {
            return Some(TypeExpr::Tuple(self.list(']')?));
        }
        if self.eat("{") {
            return self.object();
        }
        if self.rest.starts_with(['\'', '"']) {
            return self.quoted().map(TypeExpr::Text);
        }
        if self.rest.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
            let len = self.rest.find(|c: char| !(c.is_ascii_digit() || "-.".contains(c))).unwrap_or(self.rest.len());
            self.skip(len);
            return Some(TypeExpr::Number);
        }
        let mut name = self.word()?;
        if name == "function" && self.rest.starts_with('(') {
            return self.function(":");
        }
        let mut args = Vec::new();
        loop {
            // `Array.<T>` as well as `Array<T>`
            if self.eat(".<") || self.eat("<") {
                args.push(self.union()?);
                while self.eat(",") {
                    args.push(self.union()?);
                }
                if !self.eat(">") {
                    return None;
                }
                break;
            }
            if !self.eat(".") {
                break;
            }
            name = format!("{name}.{}", self.word()?);
        }
        Some(TypeExpr::Name(name, args))
    }

    /// `(a: A, B) => C`, or `(A, B): C` after `function`. The type of what it returns is optional.
    fn function(&mut self, returns: &str) -> Option<TypeExpr> {
        self.skip(1);
        let mut types = self.list(')')?;
        if self.eat(returns) {
            types.push(self.union()?);
        } else if returns == "=>" {
            return None;
        }
        Some(TypeExpr::Function(types))
    }

    /// The types of parameters or of a tuple up to its end, each with or without a name.
    fn list(&mut self, end: char) -> Option<Vec<TypeExpr>> {
        let mut types = Vec::new();
        while !self.rest.starts_with(end) {
            let before = self.rest;
            self.eat("...");
            let is_named = self.word().is_some() && {
                self.eat("?");
                self.eat(":")
            };
            if !is_named {
                self.rest = before;
            }
            types.push(self.union()?);
            if !self.eat(",") {
                break;
            }
        }
        let ends = self.rest.starts_with(end);
        ends.then(|| self.skip(1))?;
        Some(types)
    }

    /// The members after `{`; `Unknown` if other keys are allowed.
    fn object(&mut self) -> Option<TypeExpr> {
        let mut props = Props::new(Vec::new());
        let mut open = false;
        loop {
            while self.eat(";") || self.eat(",") {}
            if self.eat("}") {
                break;
            }
            // an index or a call signature
            if self.rest.starts_with(['[', '(', '<']) {
                open = true;
                self.skip_member();
                continue;
            }
            let mut name = match self.quoted() {
                Some(name) => name,
                None => self.word()?,
            };
            if name == "readonly" && !self.rest.starts_with([':', '?', '(']) {
                name = self.word()?;
            }
            let optional = self.eat("?");
            if self.rest.starts_with(['(', '<']) {
                self.skip_member();
                props.push(name, TypeExpr::Unknown, optional);
                continue;
            }
            if !self.eat(":") {
                // `{ name }`: any type
                props.push(name, TypeExpr::Unknown, optional);
                continue;
            }
            let before = self.rest;
            let ty = self.union().filter(|_| {
                self.rest.starts_with([';', ',', '}'])
                    || before[..before.len() - self.rest.len()].trim_end_matches([' ', '\t', '\r']).ends_with('\n')
            });
            if ty.is_none() {
                self.rest = before;
                self.skip_member();
            }
            props.push(name, ty.unwrap_or(TypeExpr::Unknown), optional);
        }
        Some(if open { TypeExpr::Unknown } else { TypeExpr::Object(props) })
    }

    /// Moves to the end of a member this parser doesn't read.
    fn skip_member(&mut self) {
        let mut depth = 0;
        let mut previous = ' ';
        for (i, c) in self.rest.char_indices() {
            match c {
                '(' | '[' | '{' | '<' => depth += 1,
                '}' if depth == 0 => return self.skip(i),
                '>' if previous == '=' => {}
                ')' | ']' | '}' | '>' => depth -= 1,
                ';' | ',' | '\n' if depth == 0 => return self.skip(i + 1),
                _ => {}
            }
            previous = c;
        }
        self.rest = "";
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(n: &str) -> TypeExpr {
        TypeExpr::Name(n.into(), Vec::new())
    }

    fn object(members: &[(&str, TypeExpr)], optional: &[&str]) -> TypeExpr {
        let members = members.iter().map(|(n, t)| ((*n).to_owned(), t.clone())).collect();
        TypeExpr::Object(Props { members, optional: optional.iter().map(|n| (*n).to_owned()).collect() })
    }

    #[test]
    fn reads_the_types_apps_script_code_uses() {
        assert_eq!(parse("A | B[]"), TypeExpr::Union(vec![name("A"), TypeExpr::Array(Box::new(name("B")))]));
        assert_eq!(parse("Array.<string>"), TypeExpr::Name("Array".into(), vec![name("string")]));
        assert_eq!(parse("?Schema.Request="), name("Schema.Request"));
        assert_eq!(parse("'a'"), TypeExpr::Text("a".into()));
        let tuple = TypeExpr::Tuple(vec![name("T"), name("U")]);
        let members = [("a", name("X")), ("b", tuple)];
        assert_eq!(parse("{a?: X, b: function(T): U}"), object(&[("a", name("X")), ("b", TypeExpr::Function(vec![name("T"), name("U")]))], &["a"]));
        assert_eq!(parse("{\n  /** Doc; */\n  a?: X;\n  b(c: d): void;\n}"), object(&[("a", name("X")), ("b", TypeExpr::Unknown)], &["a"]));
        assert_eq!(parse("{ readonly a: X\n b: [T, U] }"), object(&members, &[]));
        assert_eq!(parse("{ readonly a: X\n b: keyof X\n c: X }"), object(&[("a", name("X")), ("b", TypeExpr::Unknown), ("c", name("X"))], &[]));
        for unknown in ["{[key: string]: A}", "A & B", "keyof A", "A extends B ? C : D", "import('x').Y", ""] {
            assert_eq!(parse(unknown), TypeExpr::Unknown, "{unknown}");
        }
    }

    #[test]
    fn reads_functions_and_tuples() {
        let function = |names: &[&str]| TypeExpr::Function(names.iter().map(|n| name(n)).collect());
        for ab in ["function(A): B", "[A, B]", "[A, B?]", "[a: A, ...b: B]", "(a: A) => B", "(a?: A, b: B) => void"] {
            let (TypeExpr::Function(types) | TypeExpr::Tuple(types)) = parse(ab) else { panic!("{ab}") };
            assert_eq!(types[..2], [name("A"), name("B")], "{ab}");
        }
        assert_eq!(parse("function()"), function(&[]));
        assert_eq!(parse("(A)"), name("A"));
        assert_eq!(parse("function(new:A, B=)"), function(&["A", "B"]));
    }

    #[test]
    fn a_member_of_a_union_that_is_not_understood_leaves_the_others() {
        for member in ["A & B", "keyof A", "typeof a", "A['b|c']", "`a|${b}`", "import('x').Y"] {
            let wanted = |types: [TypeExpr; 2]| TypeExpr::Union(types.into());
            assert_eq!(parse(&format!("{member}|X")), wanted([TypeExpr::Unknown, name("X")]), "{member}");
            assert_eq!(parse(&format!("X | {member}")), wanted([name("X"), TypeExpr::Unknown]), "{member}");
        }
        assert_eq!(parse("X|"), TypeExpr::Unknown);
    }

    #[test]
    fn reads_type_parameters() {
        let doc = "/**\n * @template {string|number} [K=string]\n * @template T the item\n * @template U, V - both\n */";
        let tags = tags(doc);
        assert_eq!(templates(&tags), ["K", "T", "U", "V"]);
        let first = &type_parameters(&tags)[0];
        assert_eq!((first.constraint.as_deref(), first.default.as_deref()), (Some("string|number"), Some("string")));
    }

    #[test]
    fn reads_what_an_interface_extends() {
        assert_eq!(heritage("interface A"), []);
        assert_eq!(heritage("interface A<T extends B> "), []);
        let head = "export interface Aextends<T extends () => B = {}> /* extends C */ extends D<T, E>,\n  F.G ";
        assert_eq!(heritage(head), [TypeExpr::Name("D".into(), vec![name("T"), name("E")]), name("F.G")]);
    }

    #[test]
    fn reads_the_array_a_class_extends() {
        for tag in ["@extends Array<T>", "@extends {Array<T>} a list", "@augments Array.<T>", "@extends Array<T> a list"] {
            assert_eq!(array_element(&tags(&format!("/** {tag} */"))).as_deref(), Some("T"), "{tag}");
        }
        for tag in ["@extends Base<T>", "@extends Array", "@extends {Array<T[]>}", "@extends"] {
            assert_eq!(array_element(&tags(&format!("/** {tag} */"))), None, "{tag}");
        }
    }

    #[test]
    fn aliases_become_comments_of_their_own() {
        let doc = "/**\n * Text\n * @typedef {{\n *  a: A\n * }} One\n * @typedef {Object} Two\n * @property {A} [a]\n * @callback Three\n * @param {A} a\n * @template T\n */";
        let found = aliases(doc, true);
        assert_eq!(found[0], ("One".into(), "/**\n * @typedef {{\n *  a: A\n * }} One\n */\n".into()));
        assert_eq!(found[1].1, "/**\n * @typedef {Object} Two\n * @property {A} [a]\n */\n");
        assert_eq!(found[2].1, "/**\n * @callback Three\n * @param {A} a\n */\n");
        assert_eq!(aliases(doc, false)[2].1, "/**\n * @template T\n * @callback Three\n * @param {A} a\n */\n");
        assert_eq!(aliases("/** @typedef {A} One */", false), [("One".into(), "/**\n * @typedef {A} One\n */\n".into())]);
        assert_eq!(taken_template(doc), doc.find("@template"));
        assert_eq!(taken_template("/** @template T @typedef {A} One */"), None);
        let known = typedefs("/** @template Item\n * @typedef {{a: Item|X}} One\n * @callback Two */");
        assert_eq!(known[0].1, object(&[("a", TypeExpr::Union(vec![TypeExpr::Unknown, name("X")]))], &[]));
        assert_eq!(known[1], ("Two".into(), TypeExpr::Unknown));
    }

    #[test]
    fn reads_tags() {
        let doc = "/**\n * Sends a@b.c\n * @template T, U\n * @param {{a: string}} [options={}] Text\n * @return {A|B} */";
        let tags = tags(doc);
        assert_eq!(templates(&tags), ["T", "U"]);
        assert_eq!((tags[1].name.as_str(), tags[1].ty.as_ref().unwrap().0.as_str()), ("options", "{a: string}"));
        assert_eq!(tags[2].ty.as_ref().unwrap().0, "A|B");
        assert_eq!(tags.len(), 3);
        let defs = typedefs("/**\n * @typedef {Object} Options\n * @property {string} [name]\n */");
        assert_eq!(defs, [("Options".into(), object(&[("name", name("string"))], &["name"]))]);
    }
}
