//! Parse files and report the first error of each, by line and column.
//!   cargo run --release -p shave_ecma_parser --example parse -- <path>[:module] ...
use std::time::Instant;

fn main() {
    let mut failed = 0;
    for arg in std::env::args().skip(1) {
        let (path, is_module) = arg.strip_suffix(":module").map_or((arg.as_str(), false), |p| (p, true));
        let source = std::fs::read_to_string(path).expect("read");
        let t = Instant::now();
        // The oracle's rule (tasks/oracle/js.ts): a file that only parses as a module is one.
        let result = shave_ecma_parser::parse(&source, is_module).or_else(|e| if is_module { Err(e) } else { shave_ecma_parser::parse(&source, true) });
        let micros = t.elapsed().as_micros();
        match result {
            Ok(ast) => println!("ok   {path} ({} exprs, {} stmts, {micros} us)", ast.exprs.len(), ast.stmts.len()),
            Err(errors) => {
                failed += 1;
                for e in errors {
                    let before = &source[..e.start as usize];
                    let line = before.matches('\n').count() + 1;
                    let col = e.start as usize - before.rfind('\n').map_or(0, |i| i + 1) + 1;
                    let line_text = source.lines().nth(line - 1).unwrap_or("");
                    println!("FAIL {path}:{line}:{col}: {}\n     {}", e.message, line_text.trim());
                }
            }
        }
    }
    std::process::exit(i32::from(failed > 0));
}
