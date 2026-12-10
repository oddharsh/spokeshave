//! `minify_ecma <path> script|module` prints the minified file, or the first
//! diagnostic to stderr (exit 3 for a dialect refusal, 1 for anything else).
use shave_ecma_minifier::{Options, ProgramFacts, SourceKind, minify};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, path, kind] = args.as_slice() else {
        eprintln!("usage: minify_ecma <path> script|module");
        std::process::exit(2);
    };
    let source = std::fs::read_to_string(path).expect("read");
    let kind = if kind == "module" { SourceKind::Module } else { SourceKind::Script };
    let program = ProgramFacts::default();
    let started = std::time::Instant::now();
    match minify(&source, &Options { kind, toplevel: kind == SourceKind::Module, program: &program }) {
        Ok(code) => {
            eprintln!("{} us", started.elapsed().as_micros());
            print!("{code}");
        }
        Err(errors) => {
            eprintln!("{}", errors[0].message);
            let refused = errors[0].message.starts_with(shave_ecma_parser::OUTSIDE);
            std::process::exit(if refused { 3 } else { 1 });
        }
    }
}
