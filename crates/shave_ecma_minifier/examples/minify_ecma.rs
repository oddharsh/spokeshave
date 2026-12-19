//! `minify_ecma <path> script|module [variant]` prints the minified file, or
//! the first diagnostic to stderr (exit 3 for a dialect refusal, 1 for anything
//! else). `variant` (0 to 15, default 0) turns passes off as
//! `compress::Choices::from_variant` reads it; tasks/js/pick.ts searches it.
use shave_ecma_minifier::{Options, ProgramFacts, SourceKind, compress::Choices, minify};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (path, kind, variant) = match args.as_slice() {
        [_, path, kind] => (path, kind, "0"),
        [_, path, kind, variant] => (path, kind, variant.as_str()),
        _ => {
            eprintln!("usage: minify_ecma <path> script|module [variant]");
            std::process::exit(2);
        }
    };
    let Some(choices) = variant.parse().ok().and_then(Choices::from_variant) else {
        eprintln!("variant must be 0 to {}, got {variant}", Choices::VARIANTS - 1);
        std::process::exit(2);
    };
    let source = std::fs::read_to_string(path).expect("read");
    let kind = if kind == "module" { SourceKind::Module } else { SourceKind::Script };
    let program = ProgramFacts::default();
    let started = std::time::Instant::now();
    match minify(&source, &Options { kind, toplevel: kind == SourceKind::Module, program: &program, choices }) {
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
