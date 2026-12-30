//! The libraries `appsscript.json` names, downloaded with clasp to the plugin's folder and shared
//! by all projects. A version in Apps Script never changes, so it is downloaded once; the latest
//! code (HEAD, `None`) is downloaded again in every session, and by a `Refresh` while it is in use.

use std::time::{Duration, Instant};

use openidea_plugin::host::{Child, Command};
use openidea_plugin::{Error, Project, Range, TextEdit, host, text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::environment::{self as env, Sources, slashes};
use crate::services::Service;

pub const MANIFEST: &str = "appsscript.json";
pub const CLASP_FILE: &str = ".clasp.json";
const MIN_CLASP: u32 = 3;
const MAX_REFRESH: Duration = Duration::from_secs(60);

/// A library listed in `appsscript.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependency {
    pub name: String,
    pub script_id: String,
    /// `None` when the project runs the library's latest code (HEAD).
    pub version: Option<u32>,
}

/// A version of a library that exists in Apps Script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub number: u32,
    pub description: String,
}

/// Why clasp could not do something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    NotAllowed,
    Missing,
    Outdated,
    NotLoggedIn,
    ApiDisabled,
    Failed(String),
}

impl Problem {
    pub fn text(&self) -> &str {
        match self {
            Self::NotAllowed => "the plugin is not allowed to run clasp",
            Self::Missing => "clasp is not installed",
            Self::Outdated => "clasp is older than version 3",
            Self::NotLoggedIn => "clasp is not logged in",
            Self::ApiDisabled => "The Apps Script API is turned off for your account",
            Self::Failed(message) => message,
        }
    }

    /// Whether the steps of the setup guide solve it.
    pub fn needs_setup(&self) -> bool {
        !matches!(self, Self::Failed(_))
    }
}

// The manifest

fn string(value: &Value, key: &str) -> Option<String> {
    let text = match value.get(key)? {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => return None,
    };
    (!text.trim().is_empty()).then_some(text)
}

/// Also keeps a script id out of paths and command lines unless it looks like one.
fn is_script_id(id: &str) -> bool {
    !id.starts_with('-') && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Whether the text is JSON at all, which it may not be while it is edited.
pub fn is_valid(text: &str) -> bool {
    serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).is_ok()
}

pub fn parse(text: &str) -> Vec<Dependency> {
    let Ok(manifest) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else { return Vec::new() };
    let libraries = manifest.pointer("/dependencies/libraries").and_then(Value::as_array);
    let mut out: Vec<Dependency> = Vec::new();
    for library in libraries.into_iter().flatten() {
        let Some(name) = string(library, "userSymbol") else { continue };
        let Some(script_id) = string(library, "libraryId").filter(|id| is_script_id(id)) else { continue };
        let is_head = string(library, "developmentMode").is_some_and(|m| m.eq_ignore_ascii_case("true"));
        let version = string(library, "version").and_then(|v| v.parse().ok()).filter(|v| *v > 0 && !is_head);
        if out.iter().all(|d| d.name != name) {
            out.push(Dependency { name, script_id, version });
        }
    }
    out
}

/// The advanced services a manifest turns on.
pub fn parse_services(text: &str) -> Vec<Service> {
    let manifest = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let services = manifest.pointer("/dependencies/enabledAdvancedServices").and_then(Value::as_array);
    services.into_iter().flatten().filter_map(service).collect()
}

fn service(entry: &Value) -> Option<Service> {
    let part = |key| string(entry, key).unwrap_or_default();
    Some(Service { symbol: string(entry, "userSymbol")?, id: part("serviceId"), version: part("version") })
}

/// The path and text of the project's manifest: in the `rootDir` of `.clasp.json`, the project
/// folder, or its `src`.
pub fn read_manifest(project: &Project) -> Option<(String, String)> {
    let clasp = project.read_file(CLASP_FILE).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let folder = clasp.and_then(|c| string(&c, "rootDir").or_else(|| string(&c, "srcDir")));
    let folder = folder.map(|f| slashes(f.trim_start_matches("./")));
    let folders = folder.into_iter().chain(["".into(), "src".into()]);
    folders.into_iter().find_map(|folder| {
        let path = if folder.is_empty() || folder == "." { MANIFEST.into() } else { format!("{folder}/{MANIFEST}") };
        project.read_file(&path).ok().map(|text| (path, text))
    })
}

/// Where the value of a property is in the text of an object without nested ones.
fn value_range(entry: &str, key: &str) -> Option<(usize, usize)> {
    let quoted = format!("\"{key}\"");
    let mut from = 0;
    while let Some(found) = entry[from..].find(&quoted) {
        let after = from + found + quoted.len();
        let rest = entry[after..].trim_start();
        if let Some(value) = rest.strip_prefix(':') {
            let value = value.trim_start();
            let start = entry.len() - value.len();
            let len = match value.strip_prefix('"') {
                Some(text) => text.find('"')? + 2,
                None => value.find(|c: char| c.is_whitespace() || c == ',' || c == '}')?,
            };
            return Some((start, start + len));
        }
        from = after;
    }
    None
}

fn with_property(entry: &str, key: &str, value: &str) -> String {
    if let Some((start, end)) = value_range(entry, key) {
        return format!("{}{value}{}", &entry[..start], &entry[end..]);
    }
    // in front of the first property, with the same whitespace
    let inner = &entry[1..];
    let indent = &inner[..inner.len() - inner.trim_start().len()];
    format!("{{{indent}\"{key}\": {value},{inner}")
}

/// The manifest with a library on another version, or on HEAD. The rest keeps its formatting.
/// `None` when the library's entry can't be changed.
pub fn with_version(text: &str, name: &str, version: Option<u32>) -> Option<String> {
    let symbol = serde_json::to_string(name).ok()?;
    let mut open = None;
    let mut found = None;
    for (at, c) in text.char_indices() {
        match c {
            '{' => open = Some(at),
            '}' => {
                let Some(start) = open.take() else { continue };
                let entry = &text[start..=at];
                if value_range(entry, "userSymbol").is_some_and(|(s, e)| entry[s..e] == symbol) {
                    found = Some((start, at + 1));
                    break;
                }
            }
            _ => {}
        }
    }
    let (start, end) = found?;
    let entry = with_property(&text[start..end], "version", &format!("\"{}\"", version.unwrap_or(0)));
    let entry = with_property(&entry, "developmentMode", if version.is_none() { "true" } else { "false" });
    let result = format!("{}{entry}{}", &text[..start], &text[end..]);
    parse(&result).iter().any(|d| d.name == name && d.version == version).then_some(result)
}

/// The items of the array or object that opens at `open`, and where it closes.
fn items(text: &str, open: usize) -> Option<(Vec<&str>, usize)> {
    let mut items = Vec::new();
    let (mut depth, mut start) = (0, open + 1);
    let (mut in_string, mut is_escaped) = (false, false);
    for (at, c) in text.char_indices().skip_while(|(at, _)| *at <= open) {
        if in_string {
            in_string = is_escaped || c != '"';
            is_escaped = c == '\\' && !is_escaped;
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' | '[' => depth += 1,
            '}' | ']' if depth > 0 => depth -= 1,
            ',' | '}' | ']' if depth == 0 => {
                items.push(text[start..at].trim());
                start = at + 1;
                if c != ',' {
                    return Some((items, at));
                }
            }
            _ => {}
        }
    }
    None
}

/// Where the array or object of a property of the object at `open` opens. `Err` when the property
/// has another value.
fn container(text: &str, open: usize, key: &str, opener: char) -> Option<Result<usize, ()>> {
    let quoted = format!("\"{key}\"");
    items(text, open)?.0.into_iter().find_map(|item| {
        let value = item.strip_prefix(&quoted)?.trim_start().strip_prefix(':')?.trim_start();
        // items are parts of the text
        let at = value.as_ptr() as usize - text.as_ptr() as usize;
        Some(if value.starts_with(opener) { Ok(at) } else { Err(()) })
    })
}

/// The manifest with one more library, on a version or on HEAD. The rest keeps its formatting.
/// `None` when there is no place for it.
pub fn with_library(text: &str, library: &Dependency) -> Option<String> {
    if !is_valid(text) || parse(text).iter().any(|d| d.name == library.name) {
        return None;
    }
    let result = with_dependency(text, "libraries", &[
        ("userSymbol", json!(library.name)),
        ("version", json!(library.version.unwrap_or(0).to_string())),
        ("libraryId", json!(library.script_id)),
        ("developmentMode", json!(library.version.is_none())),
    ])?;
    parse(&result).contains(library).then_some(result)
}

/// The manifest with one more entry at the end of a list in its dependencies.
fn with_dependency(text: &str, list: &str, properties: &[(&str, Value)]) -> Option<String> {
    let root = text.find('{')?;
    let mut lines = vec!["{".to_owned()];
    for (at, (key, value)) in properties.iter().enumerate() {
        let comma = if at + 1 < properties.len() { "," } else { "" };
        lines.push(format!("\t\"{key}\": {value}{comma}"));
    }
    lines.push("}".to_owned());
    let wrap = |lines: &mut Vec<String>, first: &str, last: &str| {
        lines.iter_mut().for_each(|l| l.insert(0, '\t'));
        lines.insert(0, first.to_owned());
        lines.push(last.to_owned());
    };
    // the innermost part that is there already gets the rest
    let (open, depth) = match container(text, root, "dependencies", '{') {
        None => {
            wrap(&mut lines, &format!("\"{list}\": ["), "]");
            wrap(&mut lines, "\"dependencies\": {", "}");
            (root, 1)
        }
        Some(dependencies) => {
            let dependencies = dependencies.ok()?;
            match container(text, dependencies, list, '[') {
                None => {
                    wrap(&mut lines, &format!("\"{list}\": ["), "]");
                    (dependencies, 2)
                }
                Some(entries) => (entries.ok()?, 3),
            }
        }
    };
    let whitespace = |from: usize| &text[from..text.len() - text[from..].trim_start().len()];
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let unit = whitespace(root + 1).rsplit_once('\n').map(|(_, indent)| indent);
    let (_, close) = items(text, open)?;
    let end = text[..close].trim_end().len();
    let is_empty = end == open + 1;
    let gap = whitespace(open + 1);
    let indent = match gap.rsplit_once('\n') {
        Some((_, indent)) if !is_empty => indent.to_owned(),
        // its items are on the line of the bracket
        _ if !is_empty => unit.unwrap_or_default().repeat(depth - 1),
        _ => unit.unwrap_or_default().repeat(depth),
    };
    let added = match unit {
        Some(unit) => {
            let lines: Vec<_> = lines.iter().map(|l| l.replace('\t', unit)).collect();
            lines.join(&format!("{newline}{indent}"))
        }
        None => lines.concat().replace('\t', ""),
    };
    Some(if !is_empty {
        let gap = if gap.contains('\n') { gap } else if unit.is_some() { " " } else { "" };
        format!("{},{gap}{added}{}", &text[..end], &text[end..])
    } else if let Some(unit) = unit {
        let outer = unit.repeat(depth - 1);
        format!("{}{newline}{indent}{added}{newline}{outer}{}", &text[..end], &text[close..])
    } else {
        format!("{}{added}{}", &text[..end], &text[close..])
    })
}

/// What becomes of the advanced services of a manifest: `Some` of its entry with this name, or a new
/// one with `None`, gets the second value, and is removed without one.
pub type ServiceChange = (Option<String>, Option<Service>);

/// The manifest with its advanced services changed. The rest keeps its formatting. `None` when an
/// entry isn't there or can't be changed.
pub fn with_services(text: &str, changes: &[ServiceChange]) -> Option<String> {
    const LIST: &str = "enabledAdvancedServices";
    if !is_valid(text) {
        return None;
    }
    let mut out = text.to_owned();
    let list = container(text, text.find('{')?, "dependencies", '{')
        .and_then(Result::ok)
        .and_then(|open| container(text, open, LIST, '['))
        .and_then(Result::ok);
    let entries = list.and_then(|open| items(text, open)).map(|(entries, _)| entries).unwrap_or_default();
    let symbol = |entry: &str| Some(service(&serde_json::from_str(entry).ok()?)?.symbol);
    // the positions are those of the old text, so the last entry is changed first
    let mut old = Vec::new();
    for (from, to) in changes {
        if let Some(from) = from {
            old.push((entries.iter().position(|e| symbol(e).as_ref() == Some(from))?, to));
        }
    }
    old.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let start = |at: usize| entries[at].as_ptr() as usize - text.as_ptr() as usize;
    for (at, to) in old {
        let end = start(at) + entries[at].len();
        if let Some(to) = to {
            let entry = with_property(entries[at], "userSymbol", &json!(to.symbol).to_string());
            let entry = with_property(&entry, "version", &json!(to.version).to_string());
            out.replace_range(start(at)..end, &entry);
        } else {
            // those after it are gone or changed already, in `out`
            let (mut remaining, close) = items(&out, list?)?;
            remaining.retain(|e| !e.is_empty());
            let place = |entry: &str| entry.as_ptr() as usize - out.as_ptr() as usize;
            let range = match (at.checked_sub(1).map(|i| remaining[i]), remaining.get(at + 1)) {
                (_, Some(next)) => start(at)..place(next),
                (Some(previous), None) => place(previous) + previous.len()..end,
                (None, None) => list? + 1..close,
            };
            out.replace_range(range, "");
        }
    }
    for (_, to) in changes.iter().filter(|(from, _)| from.is_none()) {
        let to = to.as_ref()?;
        let properties = [("userSymbol", json!(to.symbol)), ("version", json!(to.version)), ("serviceId", json!(to.id))];
        out = with_dependency(&out, LIST, &properties)?;
    }
    let found = parse_services(&out);
    let is_done = |(from, to): &ServiceChange| match to {
        Some(to) => found.iter().any(|s| s.symbol == to.symbol && s.version == to.version),
        None => from.as_ref().is_some_and(|name| changes.iter().flat_map(|c| &c.1).any(|s| s.symbol == *name) || found.iter().all(|s| s.symbol != *name)),
    };
    (is_valid(&out) && changes.iter().all(is_done)).then_some(out)
}

/// The script id in what the user entered: the id itself, or the address of the script or library.
pub fn entered_script_id(text: &str) -> Option<String> {
    let text = text.trim();
    let id = match text.split_once("://") {
        Some((_, address)) => {
            let mut parts = address.split(['/', '?', '#']);
            parts.find(|p| matches!(*p, "projects" | "library" | "d"))?;
            parts.find(|p| !matches!(*p, "d" | "projects"))?
        }
        None => text,
    };
    // Google's have 57 characters, but nothing promises that
    (id.len() >= 20 && is_script_id(id)).then(|| id.to_owned())
}

/// The script a project is, from the text of its `.clasp.json`.
pub fn clasp_script_id(text: &str) -> Option<String> {
    string(&serde_json::from_str(text).ok()?, "scriptId").filter(|id| is_script_id(id))
}

/// The one edit that turns a text into another.
pub fn difference(old: &str, new: &str) -> TextEdit {
    let same = |pairs: &mut dyn Iterator<Item = (char, char)>| -> usize {
        pairs.take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum()
    };
    let start = same(&mut old.chars().zip(new.chars()));
    let end = same(&mut old[start..].chars().rev().zip(new[start..].chars().rev()));
    let range = Range { start: text::position(old, start), end: text::position(old, old.len() - end) };
    TextEdit { range, text: new[start..new.len() - end].to_owned() }
}

// clasp

/// What a failed run of clasp with this output means.
pub fn failure(output: &str) -> Problem {
    let message = output.trim();
    let lower = message.to_lowercase();
    let has = |texts: &[&str]| texts.iter().any(|t| lower.contains(t));
    if has(&["no credentials", "invalid_grant", "invalid_rapt", "not logged in", "could not read api credentials"]) {
        Problem::NotLoggedIn
    } else if has(&["has not enabled the apps script api"]) {
        Problem::ApiDisabled
    } else if has(&["unknown command", "unknown option"]) {
        Problem::Outdated
    } else {
        let last: String = message.lines().last().unwrap_or_default().chars().take(300).collect();
        Problem::Failed(if last.trim().is_empty() { "clasp failed".into() } else { last })
    }
}

fn finished(status: Option<i32>, stdout: String, stderr: &str) -> Result<String, Problem> {
    match status {
        Some(0) => Ok(stdout),
        _ => Err(failure(if stderr.trim().is_empty() { &stdout } else { stderr })),
    }
}

fn not_run(error: &Error) -> Problem {
    let text = error.to_string();
    match error {
        Error::Denied(_) => Problem::NotAllowed,
        Error::NotFound(_) => Problem::Missing,
        // allowed while it wasn't installed
        _ if text.contains("was not found on PATH") => Problem::Missing,
        _ if text.contains("timed out") => too_slow(),
        _ => Problem::Failed(text),
    }
}

fn too_slow() -> Problem {
    Problem::Failed("clasp did not answer in time".into())
}

fn run(project: &Project, args: &[&str]) -> Result<String, Problem> {
    let out = host::run_command(&Command::new("clasp").args(args), Some(project), None).map_err(|e| not_run(&e))?;
    finished(out.status, out.stdout, &out.stderr)
}

/// Whether clasp is there, recent enough, and logged in.
pub fn check_setup(project: &Project) -> Result<(), Problem> {
    let version = run(project, &["--version"])?;
    let major = version.trim().split('.').next().and_then(|v| v.parse::<u32>().ok());
    if major.is_some_and(|m| m < MIN_CLASP) {
        return Err(Problem::Outdated);
    }
    let user = run(project, &["show-authorized-user", "--json"])?;
    let user: Value = serde_json::from_str(&user).unwrap_or_default();
    if user["loggedIn"] == json!(false) { Err(Problem::NotLoggedIn) } else { Ok(()) }
}

/// The versions in clasp's answer, newest first.
pub fn parse_versions(text: &str) -> Result<Vec<Version>, Problem> {
    let unexpected = || Problem::Failed("clasp returned an unexpected list of versions".into());
    let list: Vec<Value> = serde_json::from_str(text).map_err(|_| unexpected())?;
    let version = |v: &Value| {
        let number = u32::try_from(v["versionNumber"].as_u64()?).ok()?;
        Some(Version { number, description: v["description"].as_str().unwrap_or_default().to_owned() })
    };
    let mut out = list.iter().map(version).collect::<Option<Vec<_>>>().ok_or_else(unexpected)?;
    out.sort_by_key(|v| std::cmp::Reverse(v.number));
    Ok(out)
}

pub fn list(project: &Project, script_id: &str) -> Result<Vec<Version>, Problem> {
    parse_versions(&run(project, &["list-versions", script_id, "--json"])?)
}

// Downloaded versions

#[derive(Default, Serialize, Deserialize)]
struct Snapshot {
    files: Sources,
}

fn tag(version: Option<u32>) -> String {
    version.map_or_else(|| "head".into(), |v| v.to_string())
}

/// Written when a download is complete, so one that was cut off is never used.
fn snapshot_path(script_id: &str, version: Option<u32>) -> Option<String> {
    Some(format!("{}/version.{script_id}.{}.json", slashes(&host::fs::plugin_dir().ok()?), tag(version)))
}

pub fn is_downloaded(script_id: &str, version: Option<u32>) -> bool {
    snapshot_path(script_id, version).is_some_and(|p| host::fs::stat(&p).is_ok())
}

/// The scripts of a downloaded version.
pub fn read(script_id: &str, version: Option<u32>) -> Option<Sources> {
    let text = host::fs::read_file(&snapshot_path(script_id, version)?).ok()?;
    serde_json::from_str::<Snapshot>(&text).ok().map(|s| s.files)
}

fn not_saved(e: Error) -> Problem {
    Problem::Failed(format!("cannot save the library: {e}"))
}

/// Downloads a version, or the latest code in place of what was there.
pub fn download(project: &Project, script_id: &str, version: Option<u32>) -> Result<(), Problem> {
    let args = pull_args(script_id, version)?;
    run(project, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
    store(script_id, version).map(drop)
}

/// What clasp is run with to download a version.
fn pull_args(script_id: &str, version: Option<u32>) -> Result<Vec<String>, Problem> {
    let folder = slashes(&host::fs::plugin_dir().map_err(not_saved)?);
    // Processes run in the project, so clasp is told where to write by a project file of its own.
    // It makes the folders, which a plugin can't.
    let tag = tag(version);
    let target = format!("versions/{script_id}/{tag}");
    let config = format!("{folder}/clasp.{script_id}.{tag}.json");
    let text = json!({ "scriptId": script_id, "rootDir": target }).to_string();
    host::fs::write_file(&config, &text).map_err(not_saved)?;
    let mut args = vec!["-P", &config, "pull", "--json"];
    match version {
        Some(_) => args.extend(["--versionNumber", &tag]),
        // files that are gone from the library must not stay from the last download
        None => args.extend(["--deleteUnusedFiles", "--force"]),
    }
    Ok(args.into_iter().map(str::to_owned).collect())
}

/// Keeps what clasp downloaded. False if it is what was there already.
fn store(script_id: &str, version: Option<u32>) -> Result<bool, Problem> {
    let folder = slashes(&host::fs::plugin_dir().map_err(not_saved)?);
    let mut files = env::read_folder(&format!("{folder}/versions/{script_id}/{}", tag(version))).map_err(not_saved)?;
    files.retain(|(path, _)| env::is_script(path));
    if files.is_empty() {
        return Err(Problem::Failed("clasp downloaded no scripts".into()));
    }
    files.sort();
    let before = read(script_id, version).map(|mut files| {
        files.sort();
        files
    });
    if before.as_ref() == Some(&files) {
        return Ok(false);
    }
    let text = serde_json::to_string(&Snapshot { files }).map_err(|e| Problem::Failed(e.to_string()))?;
    let path = snapshot_path(script_id, version).ok_or_else(|| Problem::Failed("no plugin folder".into()))?;
    host::fs::write_file(&path, &text).map_err(not_saved)?;
    Ok(true)
}

/// A download of a library's latest code that runs while the plugin does other things.
pub struct Refresh {
    script_id: String,
    child: Child,
    stdout: String,
    stderr: String,
    started: Instant,
}

impl Refresh {
    pub fn start(project: &Project, script_id: &str) -> Result<Self, Problem> {
        let command = Command::new("clasp").args(pull_args(script_id, None)?);
        let child = host::start(&command, Some(project)).map_err(|e| not_run(&e))?;
        let (stdout, stderr) = Default::default();
        Ok(Self { script_id: script_id.to_owned(), child, stdout, stderr, started: Instant::now() })
    }

    /// `None` while clasp still runs, then whether the code is different from what was there.
    pub fn poll(&mut self) -> Option<Result<bool, Problem>> {
        let chunk = match self.child.wait(1) {
            Ok(chunk) => chunk,
            Err(e) => return Some(Err(not_run(&e))),
        };
        self.stdout += &chunk.stdout;
        self.stderr += &chunk.stderr;
        if chunk.status.is_none() {
            // dropping it ends clasp
            return (self.started.elapsed() > MAX_REFRESH).then(|| Err(too_slow()));
        }
        let done = finished(chunk.status, std::mem::take(&mut self.stdout), &self.stderr);
        Some(done.and_then(|_| store(&self.script_id, None)))
    }
}
