//! What functions open with `createRequest(spreadsheetIdOrTitle, sheet, { except })`, shown above
//! them. Values only known at runtime stay in the text as `{expression}`.

use crate::ast::{Id, Keyword, Kind, Tree};
use crate::model::{Def, World, function_of};

const ACTIVE: &str = "(active)";
const NONE: &str = "(none)";
const CREATE_REQUEST: &str = "createRequest";
/// Functions that take the name of a spreadsheet first and return its id.
const ID_BY_NAME: [&str; 2] = ["getFileIdByName", "generateSpreadsheet"];
const MAX_DEPTH: u32 = 5;
const MAX_RANGE: i64 = 1000;
const MAX_PLACEHOLDER: usize = 60;
const MAX_ITEMS: usize = 12;
const MAX_SHOWN: usize = 3;

/// The labels above the function whose name or declaration starts at `offset`.
#[derive(Debug, PartialEq, Eq)]
pub struct Hint {
    pub offset: u32,
    pub labels: Vec<String>,
    /// The spreadsheets and sheets of each call, uncut.
    pub targets: Vec<(String, String)>,
}

/// The place of a line of `old` in `new`, unless the line was changed.
pub fn moved_line(old: &str, new: &str, line: u32) -> Option<u32> {
    let line = line as usize;
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    if line < same {
        return Some(line as u32);
    }
    let rest = old.len().min(new.len()) - same;
    let same_end = old.iter().rev().zip(new.iter().rev()).take(rest).take_while(|(a, b)| a == b).count();
    let from_end = old.len().checked_sub(line)?;
    (from_end <= same_end).then(|| (new.len() - from_end) as u32)
}

struct Found {
    function: Id,
    spreadsheets: Vec<String>,
    sheets: Vec<String>,
    targets: Vec<(String, String)>,
}

#[derive(Clone)]
struct SheetList {
    items: Vec<String>,
    /// Given as one string, which may be a preset like `MONTHLY`.
    is_string: bool,
}

impl SheetList {
    fn items(items: Vec<String>) -> SheetList {
        SheetList { items, is_string: false }
    }
}

pub fn find(world: World<'_>) -> Vec<Hint> {
    let t = &world.file.tree;
    let mut calls: Vec<Id> = t.ids().filter(|id| matches!(t.kind(*id), Kind::Call { .. })).collect();
    // in source order, the outer one of nested calls first
    calls.sort_by_key(|c| (t.node(*c).start, std::cmp::Reverse(t.node(*c).end)));
    let targets = Targets { world, calls };
    let mut found: Vec<Found> = Vec::new();
    for &call in &targets.calls {
        let Kind::Call { args, .. } = t.kind(call) else { continue };
        if t.callee_name(call) != Some(CREATE_REQUEST) || args.iter().any(|a| matches!(t.kind(*a), Kind::Spread(_))) {
            continue;
        }
        // callbacks such as those of `forEach` have no name, so the function around them counts
        let Some(function) = t.ancestors(call).find(|a| t.is_function(*a) && name_node(t, *a).is_some()) else {
            continue;
        };
        let arg = |i: usize| args.get(i).map(|id| Def { file: world.file, id: *id });
        let spreadsheets = targets.spreadsheets(arg(0));
        let sheets = targets.sheets(arg(1), arg(2));
        let at = found.iter().position(|f| f.function == function).unwrap_or_else(|| {
            found.push(Found { function, spreadsheets: Vec::new(), sheets: Vec::new(), targets: Vec::new() });
            found.len() - 1
        });
        let found = &mut found[at];
        let target = (spreadsheets.join(" | "), sheets.join(" | "));
        if target != Default::default() && !found.targets.contains(&target) {
            found.targets.push(target);
        }
        spreadsheets.into_iter().for_each(|s| push_new(&mut found.spreadsheets, s));
        sheets.into_iter().for_each(|s| push_new(&mut found.sheets, s));
    }
    found
        .into_iter()
        .filter_map(|Found { function, spreadsheets, sheets, targets }| {
            let labels: Vec<String> = [label("Spreadsheet: ", &spreadsheets, ", "), label("Sheet: ", &sheets, " | ")]
                .into_iter()
                .flatten()
                .collect();
            let anchor = match t.kind(function) {
                Kind::Function { name: Some(_), .. } => function,
                _ => name_node(t, function)?,
            };
            (!labels.is_empty()).then(|| Hint { offset: t.node(anchor).start, labels, targets })
        })
        .collect()
}

fn label(prefix: &str, values: &[String], separator: &str) -> Option<String> {
    if values.is_empty() {
        return None;
    }
    let mut text = prefix.to_owned() + &values[..values.len().min(MAX_SHOWN)].join(separator);
    if values.len() > MAX_SHOWN {
        text += &format!("{separator}+{} more", values.len() - MAX_SHOWN);
    }
    Some(text)
}

fn push_new(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// The node naming a function: its own name, or that of what it is assigned to.
fn name_node(t: &Tree, function: Id) -> Option<Id> {
    if let Kind::Function { name: Some(name), .. } = t.kind(function) {
        return Some(*name);
    }
    match t.kind(t.parent(function)?) {
        Kind::Declarator { target, .. } => matches!(t.kind(*target), Kind::Binding(_)).then_some(*target),
        Kind::Member { key, .. } | Kind::Prop { key, .. } => Some(*key),
        Kind::Assign { target, .. } => match t.kind(*target) {
            Kind::Ident(_) => Some(*target),
            Kind::Dot { name, .. } => Some(*name),
            _ => None,
        },
        _ => None,
    }
}

struct Targets<'a> {
    world: World<'a>,
    calls: Vec<Id>,
}

impl<'a> Targets<'a> {
    fn spreadsheets(&self, argument: Option<Def<'a>>) -> Vec<String> {
        let Some(argument) = argument.filter(|a| !is_nullish(*a)) else { return vec![ACTIVE.into()] };
        let mut names = Vec::new();
        self.names(argument, 0, &mut names);
        names.retain(|n| !n.trim().is_empty() && !is_id(n));
        names
    }

    fn names(&self, expression: Def<'a>, depth: u32, out: &mut Vec<String>) {
        for source in self.sources(expression, depth) {
            match source.kind() {
                Kind::Call { args, .. }
                    if source.tree().callee_name(source.id).is_some_and(|n| ID_BY_NAME.contains(&n)) =>
                {
                    if let Some(first) = args.first() {
                        self.names(source.at(*first), depth + 1, out);
                    }
                }
                _ => self.string_text(source, depth).into_iter().for_each(|s| push_new(out, s)),
            }
        }
    }

    fn sheets(&self, argument: Option<Def<'a>>, options: Option<Def<'a>>) -> Vec<String> {
        let Some(argument) = argument.filter(|a| !is_nullish(*a)) else { return Vec::new() };
        let excepts = self.except_lists(options);
        let mut out = Vec::new();
        for list in self.sheet_lists(argument, 0) {
            // like the library, which compares the whole value: `['MONTHLY']` is a sheet of that name
            let preset = match &list.items[..] {
                [one] if list.is_string => preset(one),
                _ => None,
            };
            let mut items = Vec::new();
            preset.unwrap_or(list.items).into_iter().for_each(|i| push_new(&mut items, i));
            if items.is_empty() {
                continue;
            }
            excepts.iter().for_each(|e| push_new(&mut out, sheet_text(&items, e, list.is_string)));
        }
        out
    }

    /// The `except` option; an empty list if there is none.
    fn except_lists(&self, options: Option<Def<'a>>) -> Vec<Vec<String>> {
        let mut out = Vec::new();
        for source in options.map(|o| self.sources(o, 0)).unwrap_or_default() {
            let Kind::Object(props) = source.kind() else { continue };
            let except = props.iter().find_map(|p| match source.tree().kind(*p) {
                Kind::Prop { key, value, computed: false, .. }
                    if source.tree().key_name(*key).as_deref() == Some("except") =>
                {
                    Some(source.at(*value))
                }
                _ => None,
            });
            for list in except.filter(|e| !is_nullish(*e)).map(|e| self.sheet_lists(e, 0)).unwrap_or_default() {
                let mut items = Vec::new();
                list.items.into_iter().for_each(|i| push_new(&mut items, i));
                out.push(items);
            }
        }
        if out.is_empty() {
            out.push(Vec::new());
        }
        out
    }

    fn sheet_lists(&self, expression: Def<'a>, depth: u32) -> Vec<SheetList> {
        if depth > MAX_DEPTH {
            return Vec::new();
        }
        self.sources(expression, depth)
            .into_iter()
            .filter_map(|source| match source.kind() {
                Kind::Array(elements) => {
                    let mut items = Vec::new();
                    for element in elements {
                        let element = source.at(*element);
                        let Kind::Spread(inner) = element.kind() else {
                            items.push(self.part_text(element, depth));
                            continue;
                        };
                        match self.single_list(source.at(*inner), depth + 1) {
                            Some(list) => items.extend(list.items),
                            None => items.push(placeholder(element)),
                        }
                    }
                    Some(SheetList::items(items))
                }
                Kind::Call { .. } => {
                    Some(self.called_list(source, depth).unwrap_or_else(|| SheetList::items(vec![placeholder(source)])))
                }
                // the name of a variable alone says nothing about the sheet
                Kind::Ident(_) => None,
                Kind::Dot { .. } => Some(SheetList::items(vec![placeholder(source)])),
                Kind::Num(_) => Some(SheetList::items(vec![source.tree().src(source.id).to_owned()])),
                _ => self
                    .string_text(source, depth)
                    .map(|s| SheetList { items: s.split(", ").map(str::to_owned).collect(), is_string: true }),
            })
            .collect()
    }

    fn single_list(&self, expression: Def<'a>, depth: u32) -> Option<SheetList> {
        let mut lists = self.sheet_lists(expression, depth);
        if lists.len() == 1 { lists.pop() } else { None }
    }

    fn called_list(&self, call: Def<'a>, depth: u32) -> Option<SheetList> {
        let t = call.tree();
        let Kind::Call { callee, args, .. } = call.kind() else { return None };
        let qualifier = match t.kind(*callee) {
            Kind::Dot { object, .. } => Some(*object),
            _ => None,
        };
        let wrapped = match t.callee_name(call.id)? {
            "initArray" | "init" => match args.first() {
                Some(first) => *first,
                None => return Some(SheetList::items(Vec::new())),
            },
            "join" if args.len() == 1 && matches!(t.kind(args[0]), Kind::Str(s) if s == ", ") => qualifier?,
            "toString" => qualifier?,
            "range" => {
                let [from, until] = args[..] else { return None };
                let from: i64 = t.src(from).parse().ok()?;
                let until: i64 = t.src(until).parse().ok()?;
                let sheets = (from..=until).map(|n| n.to_string());
                return (0..=MAX_RANGE).contains(&(until - from)).then(|| SheetList::items(sheets.collect()));
            }
            _ => return None,
        };
        Some(SheetList { is_string: false, ..self.single_list(call.at(wrapped), depth + 1)? })
    }

    /// The expressions the value can come from, following variables, parameters, and conditions.
    fn sources(&self, expression: Def<'a>, depth: u32) -> Vec<Def<'a>> {
        if depth > MAX_DEPTH {
            return vec![expression];
        }
        let both = |a: Id, b: Id| {
            let mut out = self.sources(expression.at(a), depth);
            out.extend(self.sources(expression.at(b), depth));
            out
        };
        match expression.kind() {
            Kind::Paren(inner) => self.sources(expression.at(*inner), depth),
            Kind::Cond { yes, no, .. } => both(*yes, *no),
            Kind::Logical { or: true, left, right } => both(*left, *right),
            Kind::Ident(_) | Kind::Dot { .. } => {
                let values = self.world.resolve(expression).map(|d| self.values(d)).unwrap_or_default();
                let sources: Vec<_> = values.into_iter().flat_map(|v| self.sources(v, depth + 1)).collect();
                if sources.is_empty() { vec![expression] } else { sources }
            }
            _ => vec![expression],
        }
    }

    fn is_current(&self, def: Def<'_>) -> bool {
        std::ptr::eq(def.file, self.world.file)
    }

    /// What is assigned to a variable, or passed for a parameter.
    fn values(&self, def: Def<'a>) -> Vec<Def<'a>> {
        let t = def.tree();
        let Some(parent) = t.parent(def.id) else { return Vec::new() };
        match t.kind(parent) {
            Kind::Param { target, rest: false, .. } if *target == def.id && self.is_current(def) => {
                self.passed_values(def, parent)
            }
            Kind::Declarator { target, init } if *target == def.id => {
                let mut values: Vec<_> = init.iter().map(|i| def.at(*i)).collect();
                let constant = t
                    .parent(parent)
                    .is_some_and(|v| matches!(t.kind(v), Kind::Variable { keyword: Keyword::Const, .. }));
                if !constant && self.is_current(def) && def.file.reassigned.contains(&def.id) {
                    values.extend(self.assigned_values(def));
                }
                values
            }
            // the initializer in `const { title = 'x' } = options` is only a default
            _ => Vec::new(),
        }
    }

    fn assigned_values(&self, def: Def<'a>) -> Vec<Def<'a>> {
        let t = def.tree();
        let mut values: Vec<Id> = t
            .ids()
            .filter_map(|id| match t.kind(id) {
                Kind::Assign { plain: true, target, value } if def.file.local(*target) == Some(def.id) => Some(*value),
                _ => None,
            })
            // `sheets = sheets.filter(...)` narrows the value rather than replacing it
            .filter(|value| {
                !t.descendants(*value)
                    .into_iter()
                    .any(|d| matches!(t.kind(d), Kind::Ident(_)) && def.file.local(d) == Some(def.id))
            })
            .collect();
        values.sort_by_key(|v| t.node(*v).start);
        values.into_iter().map(|value| def.at(value)).collect()
    }

    /// What the calls in the file pass for a parameter.
    fn passed_values(&self, def: Def<'a>, param: Id) -> Vec<Def<'a>> {
        let t = def.tree();
        let Some(function) = t.parent(param) else { return Vec::new() };
        let Kind::Function { params, .. } = t.kind(function) else { return Vec::new() };
        let (Some(name), Some(index)) = (name_node(t, function), params.iter().position(|p| *p == param)) else {
            return Vec::new();
        };
        let name = t.key_name(name).or_else(|| t.name(name).map(str::to_owned));
        let mut out = Vec::new();
        for &call in &self.calls {
            let Kind::Call { callee, args, .. } = t.kind(call) else { continue };
            if t.callee_name(call) != name.as_deref() {
                continue;
            }
            let target = self.world.resolve(def.at(*callee)).filter(|d| self.is_current(*d));
            let target = target.and_then(|d| function_of(t, d.id)).or_else(|| {
                self.world.called_value(def.at(call)).filter(|d| self.is_current(*d)).map(|d| d.id)
            });
            if target != Some(function) {
                continue;
            }
            if args.iter().take(index + 1).any(|a| matches!(t.kind(*a), Kind::Spread(_))) {
                continue;
            }
            let default = match t.kind(param) {
                Kind::Param { default, .. } => *default,
                _ => None,
            };
            out.extend(args.get(index).copied().or(default).map(|a| def.at(a)));
        }
        out
    }

    fn string_text(&self, expression: Def<'a>, depth: u32) -> Option<String> {
        match expression.kind() {
            Kind::Str(s) => Some(s.clone()),
            Kind::Template { texts, exprs } => {
                let mut out = String::new();
                for (i, text) in texts.iter().enumerate() {
                    out += text;
                    if let Some(e) = exprs.get(i) {
                        out += &self.part_text(expression.at(*e), depth);
                    }
                }
                Some(out)
            }
            Kind::Binary { op: "+", left, right } => {
                Some(self.part_text(expression.at(*left), depth) + &self.part_text(expression.at(*right), depth))
            }
            _ => None,
        }
    }

    /// The text of one part of a string: its value if there is exactly one, else `{expression}`.
    fn part_text(&self, expression: Def<'a>, depth: u32) -> String {
        if depth > MAX_DEPTH {
            return placeholder(expression);
        }
        // what callers pass varies per call, which would hide that the name is built from a parameter
        if let Kind::Ident(_) = expression.kind()
            && let Some(d) = self.world.resolve(expression)
            && matches!(d.tree().parent(d.id).map(|p| d.tree().kind(p)), Some(Kind::Param { .. }))
        {
            return placeholder(expression);
        }
        let sources = self.sources(expression, depth + 1);
        let [source] = sources[..] else { return placeholder(expression) };
        match source.kind() {
            Kind::Num(_) => source.tree().src(source.id).to_owned(),
            _ => self.string_text(source, depth + 1).unwrap_or_else(|| placeholder(expression)),
        }
    }
}

fn is_nullish(argument: Def<'_>) -> bool {
    matches!(argument.kind(), Kind::Null) || matches!(argument.kind(), Kind::Ident(n) if n == "undefined")
}

/// A Drive file id.
fn is_id(text: &str) -> bool {
    text.len() >= 40 && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn placeholder(expression: Def<'_>) -> String {
    let text = expression.tree().src(expression.id).split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > MAX_PLACEHOLDER {
        format!("{{{}…}}", text.chars().take(MAX_PLACEHOLDER).collect::<String>())
    } else {
        format!("{{{text}}}")
    }
}

/// The sheets `selectSheet` of the library selects for these values.
fn preset(name: &str) -> Option<Vec<String>> {
    match name {
        "DAILY" => Some((1..=31).map(|n| n.to_string()).collect()),
        "DAILY_HELPER" => Some((1..=31).map(|n| format!("H{n}")).collect()),
        "MONTHLY" => {
            let months = ["JAN", "FEB", "MAR", "APR", "MEI", "JUN", "JUL", "AGS", "SEP", "OKT", "NOV", "DES"];
            Some(months.map(str::to_owned).to_vec())
        }
        _ => None,
    }
}

fn sheet_text(items: &[String], except: &[String], is_string: bool) -> String {
    let remaining: Vec<&String> = items.iter().filter(|i| !except.contains(i)).collect();
    // what is excluded from sheets only known at runtime has to be told
    let has_runtime_part = |s: &String| s.contains('{');
    let runtime_preset = is_string && matches!(items, [one] if one == "ALL" || one == "ACTIVE");
    let is_open = runtime_preset || items.iter().any(has_runtime_part);
    let untold: Vec<&String> =
        except.iter().filter(|e| !items.contains(e) && (is_open || has_runtime_part(e))).collect();
    if remaining.is_empty() {
        return NONE.into();
    }
    let except = if untold.is_empty() { String::new() } else { format!(" except {}", list_text(&untold)) };
    list_text(&remaining) + &except
}

/// `1, 2, 3, 5` as `1-3, 5`, cut after [`MAX_ITEMS`].
fn list_text(items: &[&String]) -> String {
    let mut parts = Vec::new();
    let mut start = 0;
    while start < items.len() {
        let mut end = start;
        while end + 1 < items.len() && is_next(items[end], items[end + 1]) {
            end += 1;
        }
        if end - start >= 2 {
            parts.push(format!("{}-{}", items[start], items[end]));
        } else {
            parts.extend(items[start..=end].iter().map(|s| (*s).clone()));
        }
        start = end + 1;
    }
    let more = parts.len().saturating_sub(MAX_ITEMS);
    parts.truncate(MAX_ITEMS);
    parts.join(", ") + &if more > 0 { format!(", +{more} more") } else { String::new() }
}

/// `H2` after `H1`.
fn is_next(item: &str, next: &str) -> bool {
    let digits = item.trim_start_matches(|c: char| !c.is_ascii_digit());
    let valid = !digits.is_empty() && digits.len() < 10 && (digits == "0" || !digits.starts_with('0'));
    let prefix = &item[..item.len() - digits.len()];
    valid && digits.parse::<u64>().is_ok_and(|n| next == format!("{prefix}{}", n + 1))
}
