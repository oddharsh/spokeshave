//! Offline JS search only. Emit a candidate and its local identifier locations.
use shave_ecma_minifier::{Checked, SourceKind};
use std::io::{self, BufRead};
#[derive(serde::Deserialize)]
struct Request {
    source: String,
    module: bool,
    pick: shave::Pick,
}
fn main() {
    for line in io::stdin().lock().lines() {
        let Request { source, module, pick } = serde_json::from_str(&line.unwrap()).expect("training request");
        let source_hash = shave_names::custom_properties::fnv1a(&source);
        let js = Checked::parse(source, if module { SourceKind::Module } else { SourceKind::Script }).expect("dialect");
        let mut names = Vec::new();
        let code = js.emit(pick.seed, pick.choices().expect("variant"), pick.allocation.as_ref().map(|a| a.names.as_slice()), Some(&mut names)).expect("minify");
        println!("{}", serde_json::json!({ "source_hash": source_hash, "names": names, "code": code }));
    }
}
