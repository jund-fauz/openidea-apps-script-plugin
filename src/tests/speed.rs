//! Provider answers later than 50 ms are dropped. `cargo test --release speed -- --ignored --nocapture`

use std::fmt::Write;
use std::time::Instant;

use super::Fixture;
use crate::completion::{Context, complete};
use crate::{checks, hints, imports};

#[test]
#[ignore = "a measurement"]
fn speed_of_a_large_project() {
    let mut library = String::new();
    for i in 0..1500 {
        let _ = write!(
            library,
            "/**\n * @param {{MergeAll|MergeVertically}} type\n * @param {{{{key?: string}}}} options\n * @return {{Date}}\n */\nfunction libraryFunction{i}(type, options) {{ return new Date() }}\n"
        );
    }
    let mut source = "const { libraryFunction0, libraryFunction1 } = MASTER\n".to_owned();
    for i in 0..600 {
        let _ = write!(
            source,
            "function run{i}(sheet) {{\n  const request = createRequest('Report {i}', sheet)\n  const rows = sheet.getValues().map(row => row[0])\n  libraryFunction0('MergeAll', {{ key: rows[{i}] }})\n  return request\n}}\n"
        );
    }
    let f = Fixture::master(&library).with("Other.js", &source.replace("run", "other"));
    let time = |name: &str, run: &mut dyn FnMut()| {
        let start = Instant::now();
        (0..5).for_each(|_| run());
        println!("{name}: {:?}", start.elapsed() / 5);
    };
    time("bundled types", &mut || {
        let types = super::file("/types.d.ts", crate::typings::BUNDLED);
        assert!(types.tree.ids().count() > 1000);
    });
    let types = super::file("/types.d.ts", crate::typings::BUNDLED);
    println!("{} nodes of {} bytes", types.tree.ids().count(), size_of::<crate::ast::Node>());
    println!("{} lines", source.lines().count());
    let text = format!("{source}libraryFun");
    let context =
        Context { path: "/project/Kode.js", project: &f.project, libraries: &f.libraries, types: &[], typed: false };
    time("completion", &mut || assert!(!complete(&context, &text, text.len()).items.is_empty()));
    time("parse", &mut || drop(super::file("/project/Kode.js", &source)));
    time("missing", &mut || f.check(&source, |w| drop(imports::missing(w))));
    time("optimize", &mut || f.check(&source, |w| drop(imports::optimize(w))));
    time("hints", &mut || f.check(&source, |w| assert_eq!(hints::find(w).len(), 600)));
    time("checks", &mut || f.check(&source, |w| drop(checks::diagnostics(w))));
}
