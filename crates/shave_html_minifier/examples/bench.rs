//! Time the minifier warm over a corpus manifest's HTML inputs.
//!
//! ```sh
//! cargo run --release -p shave_html_minifier --example bench -- ~/noodling/shave-corpus/corpus.json
//! ```
//!
//! Reads every `"source"` of an entry whose `"kind"` is `"html"`, runs the
//! whole set 12 times on one thread, and prints the cold run and the median of
//! the last 10.

use std::time::Instant;

fn main() {
    let manifest = std::env::args()
        .nth(1)
        .expect("usage: bench <manifest.json>");
    let text = std::fs::read_to_string(&manifest).expect("read manifest");
    // the manifest is the driver's JSON; this crate has no JSON parser, so pull
    // each html entry's "source" out by its known shape
    let mut sources = Vec::new();
    for entry in text.split('{').skip(1) {
        if !entry.contains("\"kind\": \"html\"") {
            continue;
        }
        let path = entry
            .split("\"source\": \"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .expect("entry has a source");
        sources.push(std::fs::read_to_string(path).expect("read source"));
    }
    let bytes: usize = sources.iter().map(String::len).sum();
    let options = shave_html_minifier::Options::default();
    let mut runs_us = Vec::new();
    for _ in 0..12 {
        let started = Instant::now();
        for source in &sources {
            std::hint::black_box(
                shave_html_minifier::minify(source, &options).expect("corpus page minifies"),
            );
        }
        runs_us.push(started.elapsed().as_micros());
    }
    let cold = runs_us[0];
    let mut warm = runs_us[2..].to_vec();
    warm.sort_unstable();
    println!(
        "{} pages, {bytes} B; cold {cold} us; warm median {} us (min {}, max {})",
        sources.len(),
        warm[warm.len() / 2],
        warm[0],
        warm[warm.len() - 1]
    );
}
