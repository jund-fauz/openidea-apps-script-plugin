//! Google Apps Script support: an environment per project, libraries, and the code insight they need.

mod ast;
mod hints;
mod imports;
mod model;
mod parse;
#[cfg(test)]
mod tests;
