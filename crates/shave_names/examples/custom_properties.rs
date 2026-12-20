//! Run step 5c over a dumped staged tree and print the result as JSON.
//!
//!   cargo run --release -p shave_names --example custom_properties -- staged.json shell.json 80 > out.json
//!
//! staged.json is `[[rel, text], ...]` in the build's listing order and
//! shell.json is `[rel, ...]`, as tasks/names/dump-preload.ts writes them.
//! The output is `{ map, dropped, files, micros }`, where `files` holds only
//! the files the step changed.

use std::time::Instant;

use rustc_hash::FxHashSet;
use shave_names::File;
use shave_names::custom_properties::rename;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, staged, shell, floor] = args.as_slice() else {
        eprintln!("usage: custom_properties <staged.json> <shell.json> <floor>");
        std::process::exit(2);
    };
    let staged: Vec<(String, String)> = serde_json::from_str(&std::fs::read_to_string(staged).expect("read staged")).expect("parse staged");
    let shell: FxHashSet<String> =
        serde_json::from_str::<Vec<String>>(&std::fs::read_to_string(shell).expect("read shell")).expect("parse shell").into_iter().collect();
    let files: Vec<File> = staged.iter().map(|(rel, text)| File { rel: rel.clone(), text: text.clone() }).collect();

    let start = Instant::now();
    let result = rename(files, &shell, floor.parse().expect("floor is a count"));
    let micros = start.elapsed().as_micros();
    match result {
        Ok(renamed) => {
            let changed: Vec<(&str, &str)> = renamed
                .files
                .iter()
                .zip(&staged)
                .filter(|(after, (_, before))| after.text != *before)
                .map(|(after, _)| (after.rel.as_str(), after.text.as_str()))
                .collect();
            let out = serde_json::json!({ "map": renamed.map, "dropped": renamed.dropped, "files": changed, "micros": micros });
            println!("{out}");
        }
        Err(diagnostics) => {
            for d in diagnostics {
                eprintln!("{d}");
            }
            std::process::exit(1);
        }
    }
}
