//! Minify a JSON file to stdout: `cargo run -p shave_json_minifier --example minify_json -- <file>`.

fn main() {
    let path = std::env::args().nth(1).expect("usage: minify_json <file.json>");
    let source = std::fs::read_to_string(&path).expect("read input");
    match shave_json_minifier::minify(&source, &Default::default()) {
        Ok(out) => print!("{out}"),
        Err(errors) => {
            for error in errors {
                eprintln!("{path}: {error}");
            }
            std::process::exit(1);
        }
    }
}
