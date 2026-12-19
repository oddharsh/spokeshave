//! Time the minifier warm over a corpus manifest's JSON inputs.
//!
//! ```sh
//! cargo run --release -p shave_json_minifier --example bench -- tasks/corpus/corpus.json
//! ```
//!
//! Reads every `"source"` of an entry whose `"kind"` is `"json"`, runs the
//! whole set 202 times on one thread, drops the first 2, and prints the median,
//! p10 and p90 of the rest. It calls only `minify`, so it also runs unchanged
//! on a checkout from before it existed.

use std::time::Instant;

fn main() {
    let manifest = std::env::args().nth(1).expect("usage: bench <manifest.json>");
    let entries: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(&manifest).expect("read manifest")).expect("manifest is JSON");
    let sources: Vec<String> = entries
        .iter()
        .filter(|entry| entry["kind"] == "json")
        .map(|entry| std::fs::read_to_string(entry["source"].as_str().expect("entry has a source")).expect("read source"))
        .collect();
    let bytes: usize = sources.iter().map(String::len).sum();
    let options = shave_json_minifier::Options::default();
    let mut runs_us = Vec::new();
    for _ in 0..202 {
        let started = Instant::now();
        for source in &sources {
            std::hint::black_box(shave_json_minifier::minify(std::hint::black_box(source), &options).expect("corpus file minifies"));
        }
        runs_us.push(started.elapsed().as_secs_f64() * 1e6);
    }
    let mut warm = runs_us[2..].to_vec();
    warm.sort_by(f64::total_cmp);
    let at = |p: usize| warm[warm.len() * p / 100];
    println!("{} files, {bytes} B; median {:.0} us (p10 {:.0}, p90 {:.0})", sources.len(), at(50), at(10), at(90));
}
