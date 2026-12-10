//! Parse and print one file: `roundtrip <path> script|module` writes the
//! printed text to stdout, or the first error to stderr.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, path, kind] = args.as_slice() else {
        eprintln!("usage: roundtrip <path> script|module");
        std::process::exit(2);
    };
    let source = std::fs::read_to_string(path).expect("read");
    match shave_ecma_parser::parse(&source, kind == "module") {
        Ok(ast) => print!("{}", shave_ecma_codegen::print(&ast, &source)),
        Err(errors) => {
            for e in errors {
                eprintln!("{}:{}: {}", path, e.start, e.message);
            }
            std::process::exit(1);
        }
    }
}
