//! The cases of the JetBrains plugin's tests, on its fixtures.

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::model::{Edit, File, Library, World};

mod checks;
mod completion;
mod hints;
mod imports;
mod insight;
mod plugin;
mod services;
mod speed;
mod syntax;
mod typecheck;
mod typings;
mod versions;

/// A project with one library, `MASTER`.
#[derive(Default)]
pub struct Fixture {
    project: BTreeMap<String, Rc<File>>,
    libraries: Vec<Rc<Library>>,
    types: Vec<Rc<File>>,
}

pub fn file(path: &str, text: &str) -> Rc<File> {
    Rc::new(File::parse(path, text).unwrap_or_else(|| panic!("{path} does not parse:\n{text}")))
}

impl Fixture {
    pub fn master(source: &str) -> Fixture {
        let dts = "declare global {\n  const MASTER: typeof globalThis\n}\nexport {}";
        let files = vec![file("/lib/master.js", source), file("/lib/index.d.ts", dts)];
        Fixture { libraries: vec![Rc::new(Library::new("MASTER", files))], ..Fixture::default() }
    }

    pub fn with(mut self, name: &str, text: &str) -> Fixture {
        let path = format!("/project/{name}");
        self.project.insert(path.clone(), file(&path, text));
        self
    }

    pub fn with_types(mut self, text: &str) -> Fixture {
        self.types.push(file("/types/index.d.ts", text));
        self
    }

    pub fn world<'a>(&'a self, file: &'a File) -> World<'a> {
        World { file, project: &self.project, libraries: &self.libraries, types: &self.types }
    }

    /// Runs `check` on `text` as the file `Kode.js`.
    pub fn check<T>(&self, text: &str, check: impl FnOnce(World<'_>) -> T) -> T {
        let file = file("/project/Kode.js", text);
        check(self.world(&file))
    }
}

pub fn apply(text: &str, edits: &[Edit]) -> String {
    let mut out = text.to_owned();
    for e in edits.iter().rev() {
        out.replace_range(e.start as usize..e.end as usize, &e.text);
    }
    out
}

/// The text with `[[…]]` removed, and the marked parts.
pub fn marked(text: &str) -> (String, Vec<String>) {
    let mut marks = Vec::new();
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("[[") {
        // the last two of `]]]`, so that a marked array keeps its own bracket
        let end = after.find("]]").expect("closed mark");
        let end = end + after[end..].chars().take_while(|c| *c == ']').count() - 2;
        let (mark, after) = (&after[..end], &after[end + 2..]);
        out.push_str(before);
        out.push_str(mark);
        marks.push(mark.to_owned());
        rest = after;
    }
    (out + rest, marks)
}
