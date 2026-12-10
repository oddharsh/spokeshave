//! Minify HTML from stdin to stdout.
//!
//! ```sh
//! cargo run --release -p shave_html_minifier --example minify_html < page.html
//! ```
//!
//! With `--nul`, stdin holds many documents separated by NUL bytes, and stdout
//! answers each in order, NUL-separated, with `\u{1}` plus the diagnostics for a
//! refusal. tasks/oracle uses this for a differential fuzz against the TS.

use std::io::{Read, Write};

fn main() {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .expect("stdin is UTF-8");
    let options = shave_html_minifier::Options::default();
    let mut stdout = std::io::stdout().lock();
    let answer = |doc: &str| match shave_html_minifier::minify(doc, &options) {
        Ok(html) => html,
        Err(diagnostics) => format!(
            "\u{1}{}",
            diagnostics
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        ),
    };
    if std::env::args().any(|a| a == "--nul") {
        for doc in input.split('\0') {
            stdout.write_all(answer(doc).as_bytes()).expect("write");
            stdout.write_all(b"\0").expect("write");
        }
    } else {
        stdout.write_all(answer(&input).as_bytes()).expect("write");
    }
}
