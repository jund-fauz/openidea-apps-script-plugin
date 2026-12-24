//! `// noinspection <id>` comments, with the ids of the JetBrains plugin's inspections, so that a
//! project used in both IDEs needs them once.

use openidea_plugin::{Position, Range};

use crate::model::File;
use crate::{checks, imports, services};

const IDS: [(&str, &str); 4] = [
    ("AppsScriptMissingLibraryImport", imports::MISSING),
    ("AppsScriptMissingAdvancedService", services::MISSING),
    ("AppsScriptJSDocStringEnum", checks::ENUM),
    ("AppsScriptFlattenedRest", checks::FLATTENED),
];

/// Where problems with these codes aren't wanted.
#[derive(Debug, PartialEq, Eq)]
pub struct Suppression {
    codes: Vec<&'static str>,
    range: Range,
}

impl Suppression {
    pub fn covers(&self, code: &str, at: Position) -> bool {
        let key = |p: Position| (p.line, p.character);
        self.codes.contains(&code) && (key(self.range.start)..key(self.range.end)).contains(&key(at))
    }
}

/// Such a comment counts for the statement or member below it. Above the first statement and apart
/// from it by an empty line, it counts for the whole file.
pub fn find(file: &File) -> Vec<Suppression> {
    let t = &file.tree;
    if !t.text.contains("noinspection") {
        return Vec::new();
    }
    let first = t.top_level().first().map_or(t.text.len() as u32, |s| t.node(*s).start);
    let mut out = Vec::new();
    for c in &t.comments {
        let codes: Vec<_> = t.text[c.start as usize..c.end as usize].lines().flat_map(codes).collect();
        if codes.is_empty() {
            continue;
        }
        let mut lines = t.text[c.end as usize..].split('\n').skip(1);
        let is_apart = lines.next().is_none_or(|line| line.trim().is_empty());
        let range = if c.start < first && is_apart {
            Some((0, t.text.len() as u32))
        } else {
            let start = next_code(file, c.end);
            let below = t.ids().filter(|id| *id != t.root && t.node(*id).start == start);
            below.map(|id| t.node(id).end).max().map(|end| (start, end))
        };
        out.extend(range.map(|(start, end)| Suppression { codes, range: file.range(start, end) }));
    }
    out
}

/// The codes a line of a comment names, as in `noinspection A, B why`.
fn codes(line: &str) -> Vec<&'static str> {
    let line = line.trim_start_matches(|c: char| c.is_whitespace() || "/*@".contains(c));
    let Some(names) = line.strip_prefix("noinspection").filter(|rest| rest.starts_with(char::is_whitespace)) else {
        return Vec::new();
    };
    let names = names.split(',').filter_map(|name| name.split_whitespace().next()).map(|n| n.trim_end_matches("*/"));
    let is_named = |id: &str| names.clone().any(|name| name == id || name == "ALL");
    IDS.iter().filter(|(id, _)| is_named(id)).map(|(_, code)| *code).collect()
}

/// The first offset that is neither whitespace nor in a comment.
fn next_code(file: &File, from: u32) -> u32 {
    let t = &file.tree;
    let mut at = from;
    loop {
        let rest = &t.text[at as usize..];
        at += (rest.len() - rest.trim_start().len()) as u32;
        match t.comments.iter().find(|c| c.start == at) {
            Some(comment) => at = comment.end,
            None => return at,
        }
    }
}
