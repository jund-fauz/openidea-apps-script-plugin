//! Google Apps Script support: an environment per project, libraries, and the code insight they need.

mod ast;
mod checks;
mod completion;
mod environment;
mod hints;
mod hover;
mod imports;
mod jsdoc;
mod model;
mod parse;
mod plugin;
mod services;
mod suppress;
mod syntax;
mod typecheck;
mod types;
mod typings;
mod versions;
#[cfg(test)]
mod tests;
