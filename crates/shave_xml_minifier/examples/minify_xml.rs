//! Minify a SVG or XML file to stdout: `cargo run -p shave_xml_minifier --example minify_xml -- <file>`.

fn main() {
    let path = std::env::args().nth(1).expect("usage: minify_xml <file.svg>");
    let source = std::fs::read_to_string(&path).expect("read input");
    match shave_xml_minifier::minify(&source, &Default::default()) {
        Ok(out) => print!("{out}"),
        Err(errors) => {
            for error in errors {
                eprintln!("{path}: {error}");
            }
            std::process::exit(1);
        }
    }
}
