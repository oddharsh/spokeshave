//! Minify a corpus manifest's HTML inputs with chosen options, for the oracle.
//!
//! ```sh
//! cargo run --release -p shave_html_minifier --example corpus -- <manifest.json> <out-dir> [--omit-head-body] [--sort-by-name]
//! bun tasks/oracle.ts <manifest.json> <out-dir> html    # HTML_ORACLE=dom for a bespoke run
//! ```
//!
//! The `shave` driver runs the default options; this runs the bespoke ones.

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(manifest), Some(out_dir)) = (args.first(), args.get(1)) else {
        panic!("usage: corpus <manifest.json> <out-dir> [--omit-head-body] [--sort-by-name]");
    };
    let options = shave_html_minifier::Options {
        sort_by_name: args.iter().any(|a| a == "--sort-by-name"),
        omit_head_body_start_tags: args.iter().any(|a| a == "--omit-head-body"),
        ..Default::default()
    };
    let text = std::fs::read_to_string(manifest).expect("read manifest");
    // the manifest is the driver's JSON; this crate has no JSON parser, so pull
    // each html entry's "rel" and "source" out by their known shape
    let field = |entry: &str, key: &str| {
        entry
            .split(&format!("\"{key}\": \""))
            .nth(1)
            .and_then(|s| s.split('"').next())
            .map(str::to_owned)
    };
    let mut count = 0;
    for entry in text
        .split('{')
        .skip(1)
        .filter(|e| e.contains("\"kind\": \"html\""))
    {
        let (Some(rel), Some(source)) = (field(entry, "rel"), field(entry, "source")) else {
            panic!("entry lacks rel or source")
        };
        let html = shave_html_minifier::minify(
            &std::fs::read_to_string(&source).expect("read source"),
            &options,
        )
        .unwrap_or_else(|d| panic!("{rel}: {d:?}"));
        let path = Path::new(out_dir).join(&rel);
        std::fs::create_dir_all(path.parent().expect("rel has a parent")).expect("create out dir");
        std::fs::write(&path, html).expect("write output");
        count += 1;
    }
    println!("{count} html files -> {out_dir} ({options:?})");
}
