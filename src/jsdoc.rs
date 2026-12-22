//! JSDoc tags and the types written in them, and in the interfaces of `.d.ts` files. What isn't
//! understood (functions, tuples, conditional types, …) is [`TypeExpr::Unknown`].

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
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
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
        out.push(Tag { tag: word, ty, name, rest: line.to_owned() });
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

/// The names of `@template T, U`.
pub fn templates(tags: &[Tag]) -> Vec<String> {
    tags.iter()
        .filter(|t| t.tag == "template")
        .flat_map(|t| t.rest.split([',', ' ']))
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `{ … }` typedefs of a comment: the name and the type.
pub fn typedefs(doc: &str) -> Vec<(String, TypeExpr)> {
    let tags = tags(doc);
    let mut out: Vec<(String, TypeExpr)> = Vec::new();
    for tag in &tags {
        match tag.tag.as_str() {
            "typedef" if !tag.name.is_empty() => {
                let ty = tag.ty.as_ref().map_or(TypeExpr::Unknown, |(t, _)| parse(t));
                out.push((tag.name.clone(), ty));
            }
            // `@typedef {Object} Options` and a `@property` per key
            "property" | "prop" => {
                let Some((_, ty)) = out.last_mut() else { continue };
                let prop = tag.ty.as_ref().map_or(TypeExpr::Unknown, |(t, _)| parse(t));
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

pub fn parse(text: &str) -> TypeExpr {
    let text = without_comments(text);
    let mut p = Parser { rest: text.trim() };
    match p.union() {
        Some(ty) if p.rest.is_empty() => ty,
        _ => TypeExpr::Unknown,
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
        let mut members = vec![self.postfix()?];
        while self.eat("|") {
            members.push(self.postfix()?);
        }
        if members.len() == 1 { members.pop() } else { Some(TypeExpr::Union(members)) }
    }

    fn postfix(&mut self) -> Option<TypeExpr> {
        // `...T` of a rest parameter, `!T`, and `?T`, whose null doesn't matter here
        while self.eat("...") || self.eat("!") || self.eat("?") {}
        let mut ty = self.primary()?;
        while self.eat("[]") {
            ty = TypeExpr::Array(Box::new(ty));
        }
        self.eat("=");
        Some(ty)
    }

    fn primary(&mut self) -> Option<TypeExpr> {
        if self.eat("*") {
            return Some(TypeExpr::Unknown);
        }
        if self.eat("(") {
            let inner = self.union()?;
            return self.eat(")").then_some(inner);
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
        let members = [("a", name("X")), ("b", TypeExpr::Unknown)];
        assert_eq!(parse("{a?: X, b: function(T): U}"), object(&members, &["a"]));
        assert_eq!(parse("{\n  /** Doc; */\n  a?: X;\n  b(c: d): void;\n}"), object(&members, &["a"]));
        assert_eq!(parse("{ readonly a: X\n b: [A, B] }"), object(&members, &[]));
        for unknown in ["function(A): B", "[A, B]", "{[key: string]: A}", "A & B", "keyof A", ""] {
            assert_eq!(parse(unknown), TypeExpr::Unknown, "{unknown}");
        }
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
