//! Print shave's scope analysis of each file, every table in full, so two
//! builds of the scope pass can be diffed: a speedup must leave this output
//! byte-identical.
//!
//! ```sh
//! cargo run --release --manifest-path tasks/bench/Cargo.toml --bin scopedump -- <bench-corpus.json> <out.txt> [extra.js[:module]...]
//! ```

use std::{fmt::Write as _, fs};

use serde::Deserialize;

#[derive(Deserialize)]
struct Entry {
    rel: String,
    kind: String,
    parse_module: bool,
    source: String,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [corpus, out, extra @ ..] = args.as_slice() else { panic!("usage: scopedump <bench-corpus.json> <out.txt> [extra.js[:module]...]") };
    let entries: Vec<Entry> = serde_json::from_str(&fs::read_to_string(corpus).expect("read corpus")).expect("parse corpus");
    let mut inputs: Vec<(String, String, bool)> =
        entries.into_iter().filter(|e| e.kind == "js").map(|e| (e.rel, e.source, e.parse_module)).collect();
    for arg in extra {
        let (path, module) = arg.strip_suffix(":module").map_or((arg.as_str(), false), |p| (p, true));
        inputs.push((path.to_owned(), path.to_owned(), module));
    }
    let mut text = String::new();
    for (rel, path, module) in inputs {
        let source = fs::read_to_string(&path).expect("read source");
        let ast = shave_ecma_parser::parse(&source, module).unwrap_or_else(|errors| panic!("{rel}: {} parse errors", errors.len()));
        writeln!(text, "== {rel} module={module}\n{:#?}", shave_ecma_scope::analyze(&ast, &source)).expect("write to a String");
    }
    fs::write(out, text).expect("write dump");
}
