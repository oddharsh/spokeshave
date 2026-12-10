//! `scope <path> script|module` prints one line per identifier occurrence, in
//! source order: `<byte offset> <symbol id>`, or `<byte offset> global`.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, path, kind] = args.as_slice() else {
        eprintln!("usage: scope <path> script|module");
        std::process::exit(2);
    };
    let source = std::fs::read_to_string(path).expect("read");
    let ast = match shave_ecma_parser::parse(&source, kind == "module") {
        Ok(ast) => ast,
        Err(errors) => {
            eprintln!("{path}:{}: {}", errors[0].start, errors[0].message);
            std::process::exit(1);
        }
    };
    let scopes = shave_ecma_scope::analyze(&ast, &source);
    let mut lines: Vec<(u32, String)> = scopes.occurrences.iter().map(|o| (o.span.start, o.symbol.to_string())).collect();
    lines.extend(scopes.unresolved.iter().map(|u| (u.span.start, "global".to_owned())));
    lines.sort();
    let mut out = String::new();
    for (start, what) in lines {
        out.push_str(&format!("{start} {what}\n"));
    }
    print!("{out}");
}
