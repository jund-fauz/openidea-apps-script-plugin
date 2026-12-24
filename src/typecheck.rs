//! Errors of the TypeScript compiler, from the checker of the JetBrains plugin (`checker.cjs`, kept
//! the same) in a Node.js process per project. It is kept running, so that after the first check
//! only what changed is checked again. Answers are collected by a timer: waiting for them would hold
//! up completion.

use std::collections::BTreeMap;

use openidea_plugin::host::{self, Child, Command};
use openidea_plugin::{Diagnostic, Error, Position, Project, Range, Severity};
use serde::{Deserialize, Serialize};

use crate::environment::write_changed;

const CHECKER: &str = include_str!("../assets/checker.cjs");
const STARTER: &str = include_str!("../assets/start-checker.cjs");
/// The host takes at most 1 MiB at a time.
const MAX_WRITE: usize = 512 << 10;
const MAX_READ: u32 = 1 << 20;
const MAX_FAILURES: u32 = 3;
/// How often the timer may find no answer: about a minute.
const MAX_WAITS: u32 = 240;

const MODE: &str = "type-check";

/// Chosen in the plugin's own dialog for all projects, as a plugin can't change its settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    #[default]
    On,
    Strict,
}

pub fn mode() -> Mode {
    let saved = host::storage::get(MODE).ok().flatten();
    saved.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

pub fn set_mode(mode: Mode) -> Result<(), Error> {
    host::storage::set(MODE, &serde_json::to_string(&mode).map_err(|e| Error::Failed(e.to_string()))?)
}

#[derive(Debug, Serialize)]
pub struct Library {
    pub name: String,
    pub files: Vec<String>,
}

/// What `checker.cjs` reads; the names are those of its JSON.
#[derive(Debug, Serialize)]
pub struct Request {
    pub id: u32,
    pub file: String,
    pub project: Vec<String>,
    pub types: Vec<String>,
    pub libraries: Vec<Library>,
    pub services: Vec<String>,
    /// The types of names the Apps Script types declare differently.
    pub retyped: BTreeMap<String, String>,
    pub strict: bool,
    /// The text of files that may differ from what is on disk.
    pub overlays: BTreeMap<String, String>,
}

/// An error at UTF-16 offsets of the text that was checked.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TypeError {
    pub start: usize,
    pub end: usize,
    pub code: u32,
    pub message: String,
    /// It works, but probably not as meant.
    #[serde(default)]
    pub warning: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Answer {
    id: u32,
    diagnostics: Vec<TypeError>,
    error: Option<String>,
    fatal: Option<String>,
}

struct Checked {
    text: String,
    /// What the project was like, see `Checker::changed`.
    stamp: u32,
    errors: Vec<TypeError>,
}

struct Waiting {
    id: u32,
    path: String,
    text: String,
    stamp: u32,
    waits: u32,
}

/// The checker of one project.
#[derive(Default)]
pub struct Checker {
    child: Option<Child>,
    output: String,
    waiting: Option<Waiting>,
    /// Files by path.
    checked: BTreeMap<String, Checked>,
    stamp: u32,
    last_id: u32,
    failures: u32,
    answered: bool,
}

/// What `Checker::collect` found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Collected {
    /// A file has new errors, or none anymore.
    pub changed: bool,
    /// Why the project isn't checked anymore, for the user.
    pub stopped: Option<String>,
}

impl Checker {
    /// Another file, a library or a setting changed, so every file has to be checked again.
    pub fn changed(&mut self) {
        self.stamp += 1;
    }

    /// Tries again after failures.
    pub fn retry(&mut self) {
        self.failures = 0;
        self.changed();
    }

    /// The compiler checks the project, so other checks of the same mistakes are not needed.
    pub fn is_active(&self) -> bool {
        self.answered
    }

    pub fn is_running(&self) -> bool {
        self.child.is_some()
    }

    /// Ends the process until a file is to be checked again.
    pub fn pause(&mut self) {
        self.child = None;
        self.waiting = None;
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    pub fn needs(&self, path: &str, text: &str) -> bool {
        self.failures < MAX_FAILURES
            && self.checked.get(path).is_none_or(|c| c.stamp != self.stamp || c.text != text)
    }

    /// The last known errors of a file, moved along with what was typed since.
    pub fn diagnostics(&self, path: &str, text: &str) -> Vec<Diagnostic> {
        let Some(checked) = self.checked.get(path).filter(|c| !c.errors.is_empty()) else { return Vec::new() };
        let new: Vec<u16> = text.encode_utf16().collect();
        let errors = moved(&checked.errors, &checked.text, &new);
        errors.iter().map(|e| to_diagnostic(e, &new)).collect()
    }

    /// Asks for the errors of a file. Its answer comes with `collect`.
    pub fn ask(&mut self, project: &Project, folder: &str, mut request: Request, text: &str) -> Result<(), Error> {
        self.last_id += 1;
        request.id = self.last_id;
        let json = serde_json::to_string(&request).map_err(|e| Error::Failed(e.to_string()))? + "\n";
        if self.child.is_none() {
            self.child = Some(start(project, folder)?);
            self.output.clear();
        }
        if let Some(child) = &self.child {
            for part in parts(&json, MAX_WRITE) {
                child.write(part)?;
            }
        }
        self.waiting = Some(Waiting {
            id: request.id,
            path: request.file,
            text: text.to_owned(),
            stamp: self.stamp,
            waits: 0,
        });
        Ok(())
    }

    /// Ends the process after a failure. The reason, once it isn't tried again.
    pub fn stop(&mut self, reason: String) -> Option<String> {
        self.child = None;
        self.waiting = None;
        self.failures += 1;
        host::log(openidea_plugin::LogLevel::Warn, &format!("The type checker stopped: {reason}"));
        if self.failures < MAX_FAILURES {
            return None;
        }
        self.answered = false;
        self.checked.clear();
        Some(reason)
    }

    /// Reads what the process wrote since the last time.
    pub fn collect(&mut self) -> Collected {
        let Some(child) = &self.child else { return Collected::default() };
        let mut ended = None;
        loop {
            match child.poll(MAX_READ) {
                Ok(chunk) => {
                    self.output += &chunk.stdout;
                    if !chunk.stderr.trim().is_empty() {
                        host::log(openidea_plugin::LogLevel::Warn, &format!("Type checker: {}", chunk.stderr.trim()));
                    }
                    if let Some(status) = chunk.status {
                        ended = Some(format!("it exited with {status}"));
                    }
                    if ended.is_some() || chunk.stdout.is_empty() {
                        break;
                    }
                }
                Err(e) => {
                    ended = Some(e.to_string());
                    break;
                }
            }
        }
        let mut out = Collected::default();
        while let Some(end) = self.output.find('\n') {
            let line: String = self.output.drain(..=end).collect();
            match self.read(&line) {
                Ok(changed) => out.changed |= changed,
                Err(fatal) => {
                    self.failures = MAX_FAILURES;
                    out.stopped = self.stop(fatal);
                    return out;
                }
            }
        }
        if let Some(waiting) = &mut self.waiting {
            waiting.waits += 1;
            if waiting.waits > MAX_WAITS {
                ended = ended.or(Some("no answer in a minute".into()));
            }
        }
        if let Some(reason) = ended {
            out.stopped = self.stop(reason);
        }
        out
    }

    /// Takes a line of the process. True if it was an answer that matters; an error if the checker
    /// can't work at all.
    pub fn read(&mut self, line: &str) -> Result<bool, String> {
        let Ok(answer) = serde_json::from_str::<Answer>(line) else { return Ok(false) };
        if let Some(fatal) = answer.fatal {
            return Err(fatal);
        }
        let Some(waiting) = self.waiting.take_if(|w| w.id == answer.id) else { return Ok(false) };
        let mut errors = answer.diagnostics;
        if let Some(error) = answer.error {
            host::log(openidea_plugin::LogLevel::Warn, &format!("Type checking {} failed: {error}", waiting.path));
            errors.clear();
        } else {
            self.failures = 0;
            self.answered = true;
        }
        let checked = Checked { text: waiting.text, stamp: waiting.stamp, errors };
        self.checked.insert(waiting.path, checked);
        Ok(true)
    }

    #[cfg(test)]
    pub fn waits_for(&mut self, id: u32, path: &str, text: &str) {
        let (path, text) = (path.to_owned(), text.to_owned());
        self.waiting = Some(Waiting { id, path, text, stamp: self.stamp, waits: 0 });
    }
}

fn start(project: &Project, folder: &str) -> Result<Child, Error> {
    let (checker, starter) = (format!("{folder}/checker.cjs"), format!("{folder}/start-checker.cjs"));
    write_changed(&checker, CHECKER);
    write_changed(&starter, STARTER);
    host::start_stream(&Command::new("node").arg(&starter).arg(&checker), Some(project), None)
}

/// The text in pieces of at most `max` bytes.
pub fn parts(text: &str, max: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = max.min(rest.len());
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (part, after) = rest.split_at(end);
        out.push(part);
        rest = after;
    }
    out
}

/// The errors of `old` where they are in `new`, without those in the part that changed.
fn moved(errors: &[TypeError], old: &str, new: &[u16]) -> Vec<TypeError> {
    let old: Vec<u16> = old.encode_utf16().collect();
    if old == new {
        return errors.to_vec();
    }
    let same = |pairs: &mut dyn Iterator<Item = (&u16, &u16)>| pairs.take_while(|(a, b)| a == b).count();
    let before = same(&mut old.iter().zip(new));
    let shared = old.len().min(new.len()) - before;
    let after = same(&mut old.iter().rev().zip(new.iter().rev())).min(shared);
    let tail = old.len() - after;
    let shift = |offset: usize| offset - tail + (new.len() - after);
    let place = |e: &TypeError| {
        if e.end < before {
            Some(e.clone())
        } else if e.start >= tail {
            Some(TypeError { start: shift(e.start), end: shift(e.end), ..e.clone() })
        } else {
            None
        }
    };
    errors.iter().filter_map(place).collect()
}

fn position(text: &[u16], offset: usize) -> Position {
    const NEW_LINE: u16 = b'\n' as u16;
    let before = &text[..offset.min(text.len())];
    let start = before.iter().rposition(|c| *c == NEW_LINE).map_or(0, |i| i + 1);
    let line = before.iter().filter(|c| **c == NEW_LINE).count();
    Position { line: line as u32, character: (before.len() - start) as u32 }
}

fn to_diagnostic(error: &TypeError, text: &[u16]) -> Diagnostic {
    let range = Range { start: position(text, error.start), end: position(text, error.end.max(error.start)) };
    let severity = if error.warning { Severity::Warning } else { Severity::Error };
    Diagnostic::new(range, severity, error.message.clone()).code(format!("TS{}", error.code))
}
