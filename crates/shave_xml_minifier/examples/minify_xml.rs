//! Minify a SVG or XML file to stdout: `cargo run -p shave_xml_minifier --example minify_xml -- [--sota-svg] <file>`.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (options, path) = match args.as_slice() {
        [flag, path] if flag == "--sota-svg" => (shave_xml_minifier::Options::sota_svg(), path.as_str()),
        [path] => (shave_xml_minifier::Options::default(), path.as_str()),
        _ => {
            eprintln!("usage: minify_xml [--sota-svg] <file.svg>");
            std::process::exit(2);
        }
    };
    let source = std::fs::read_to_string(path).expect("read input");
    match shave_xml_minifier::minify(&source, &options) {
        Ok(out) => print!("{out}"),
        Err(errors) => {
            for error in errors {
                eprintln!("{path}: {error}");
            }
            std::process::exit(1);
        }
    }
}
