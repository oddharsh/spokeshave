//! `mangle <path> script|module [collide]` prints the file parsed, mangled and
//! printed. `collide` plants a bug for the oracle's control: every renamed
//! identifier gets the same name, which must capture something.
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (path, kind, plant) = match args.as_slice() {
        [_, path, kind] => (path, kind, false),
        [_, path, kind, plant] if plant == "collide" => (path, kind, true),
        _ => {
            eprintln!("usage: mangle <path> script|module [collide]");
            std::process::exit(2);
        }
    };
    let source = std::fs::read_to_string(path).expect("read");
    let started = Instant::now();
    let ast = match shave_ecma_parser::parse(&source, kind == "module") {
        Ok(ast) => ast,
        Err(errors) => {
            eprintln!("{path}:{}: {}", errors[0].start, errors[0].message);
            std::process::exit(1);
        }
    };
    // The mangler assumes the dialect: no eval, and no Annex B block functions.
    if let Err(refusal) = shave_ecma_dialect::check_ast(&ast, &source) {
        eprintln!("refused: {}", refusal.message);
        std::process::exit(3);
    }
    let scopes = shave_ecma_scope::analyze(&ast, &source);
    let sample = shave_ecma_codegen::print(&ast, &source);
    let mut renames = shave_ecma_mangler::mangle(&scopes, &source, &sample);
    if plant && let Some(first) = renames.values().next().cloned() {
        for name in renames.values_mut() {
            name.clone_from(&first);
        }
    }
    let out = shave_ecma_codegen::print_renamed(&ast, &source, &renames);
    eprintln!("{} us", started.elapsed().as_micros());
    print!("{out}");
}
