//! Time the parse and scope layers of shave, oxc 0.161.0, swc-next and
//! classic swc 48 on the corpus's JS files, in process, one thread.
//!
//! ```sh
//! cargo run --release --manifest-path tasks/bench/Cargo.toml --bin parse -- <bench-corpus.json> <out.json>
//! ```
//!
//! `bench-corpus.json` is the file run.ts writes (it adds `parse_module`).
//! Same method as the main bench: 5 warm-up runs per file, then
//! `BENCH_ITERS` (default 25) measured runs; each layer's time per iteration
//! per file goes to `<out.json>` in nanoseconds. Allocator setup and teardown
//! stay outside the timer. `BENCH_PLANT=<engine>/<layer>` doubles one layer,
//! the control that shows the harness can see a 2x slowdown. `BENCH_ENGINES`
//! limits the run to a comma list of engines.

use std::{collections::BTreeMap, fs, hint::black_box, time::Instant};

use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
struct Entry {
    rel: String,
    kind: String,
    parse_module: bool,
    source: String,
}

#[derive(Serialize)]
struct FileTimes {
    rel: String,
    bytes: usize,
    layers: BTreeMap<String, Vec<u64>>,
}

type Layers = BTreeMap<String, Vec<u64>>;

fn time<T>(plant: Option<&str>, layers: &mut Layers, key: &str, f: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let value = black_box(f());
    let mut elapsed = started.elapsed();
    if plant == Some(key) {
        let target = elapsed * 2;
        while started.elapsed() < target {
            std::hint::spin_loop();
        }
        elapsed = started.elapsed();
    }
    layers.entry(key.to_owned()).or_default().push(u64::try_from(elapsed.as_nanos()).expect("fits"));
    value
}

fn shave(plant: Option<&str>, layers: &mut Layers, source: &str, module: bool) {
    let ast = time(plant, layers, "shave/parse", || shave_ecma_parser::parse(source, module));
    let ast = ast.unwrap_or_else(|errors| panic!("shave parse errors: {}", errors.len()));
    let scopes = time(plant, layers, "shave/scope", || shave_ecma_scope::analyze(&ast, source));
    drop(black_box(scopes));
}

/// The parser alone, no scope pass, to split parse from lex by instructions.
fn shave_parse(plant: Option<&str>, layers: &mut Layers, source: &str, module: bool) {
    let ast = time(plant, layers, "shave/parse", || shave_ecma_parser::parse(source, module));
    drop(black_box(ast));
}

thread_local! {
    /// The last file `shave_scope` parsed, keyed by its text. An address key
    /// went stale: the next file's source can reuse a freed one.
    static PARSED: std::cell::RefCell<Option<(String, shave_ecma_ast::Ast)>> = const { std::cell::RefCell::new(None) };
}

/// The scope pass alone: each file is parsed once, untimed, then analyzed on
/// every call, so instructions retired price scope and not the parser.
fn shave_scope(plant: Option<&str>, layers: &mut Layers, source: &str, module: bool) {
    PARSED.with_borrow_mut(|parsed| {
        if parsed.as_ref().is_none_or(|(text, _)| text != source) {
            let ast = shave_ecma_parser::parse(source, module).unwrap_or_else(|errors| panic!("shave parse errors: {}", errors.len()));
            *parsed = Some((source.to_owned(), ast));
        }
        let (_, ast) = parsed.as_ref().expect("parsed just above");
        let scopes = time(plant, layers, "shave/scope", || shave_ecma_scope::analyze(ast, source));
        drop(black_box(scopes));
    });
}

/// The lexer alone: `/` always reads as division, so a regex lexes as
/// punctuators, close enough to price the lexer.
fn shave_lex(plant: Option<&str>, layers: &mut Layers, source: &str, _module: bool) {
    time(plant, layers, "shave/lex", || {
        let mut lexer = shave_ecma_parser::lexer::Lexer::new(source);
        let mut count = 0u32;
        while lexer.next().kind != shave_ecma_parser::lexer::Kind::Eof {
            count += 1;
        }
        count
    });
}

fn oxc(plant: Option<&str>, layers: &mut Layers, source: &str, module: bool) {
    use oxc_allocator::Allocator;
    use oxc_parser::Parser;
    use oxc_semantic::SemanticBuilder;
    use oxc_span::SourceType;
    let allocator = Allocator::default();
    let source_type = if module { SourceType::mjs() } else { SourceType::cjs() };
    let parsed = time(plant, layers, "oxc/parse", || Parser::new(&allocator, source, source_type).parse());
    assert!(parsed.diagnostics.is_empty(), "oxc parse errors");
    let semantic = time(plant, layers, "oxc/semantic", || SemanticBuilder::new().build(&parsed.program).semantic.into_scoping());
    drop(black_box(semantic));
}

fn swc_next(plant: Option<&str>, layers: &mut Layers, source: &str, module: bool) {
    use swc_next_allocator::Allocator;
    use swc_next_ecma_ast::{Lang, SourceType};
    use swc_next_ecma_parser::{CommentMode, NoTokenParserConfig, Options, Parser};
    use swc_next_ecma_semantic::{AnalyzeOptions, analyze};
    let allocator = Allocator::new();
    let options = Options {
        source_type: if module { SourceType::Module } else { SourceType::Script },
        lang: Lang::Js,
        preserve_parens: false,
        comments: CommentMode::None,
        ..Options::default()
    };
    let result = time(plant, layers, "swc-next/parse", || Parser::init(&allocator, source, options, NoTokenParserConfig).parse());
    assert!(result.diagnostics.is_empty(), "swc-next parse errors");
    let count = time(plant, layers, "swc-next/semantic", || analyze(&result.ast, AnalyzeOptions::default()).diagnostics.len());
    black_box(count);
}

fn swc(plant: Option<&str>, layers: &mut Layers, source: &str, module: bool) {
    use swc_common::BytePos;
    use swc_ecma_ast::EsVersion;
    use swc_ecma_parser::{Parser, StringInput, Syntax, lexer::Lexer};
    let end = BytePos(1 + u32::try_from(source.len()).expect("fits"));
    let parsed = time(plant, layers, "swc/parse", || {
        let lexer = Lexer::new(Syntax::Es(Default::default()), EsVersion::latest(), StringInput::new(source, BytePos(1), end), None);
        let mut parser = Parser::new_from(lexer);
        if module { parser.parse_module().map(drop) } else { parser.parse_script().map(drop) }
    });
    assert!(parsed.is_ok(), "swc parse error");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [corpus, out] = args.as_slice() else { panic!("usage: parse <bench-corpus.json> <out.json>") };
    let entries: Vec<Entry> = serde_json::from_str(&fs::read_to_string(corpus).expect("read corpus")).expect("parse corpus");
    let iterations: usize = std::env::var("BENCH_ITERS").ok().map_or(25, |v| v.parse().expect("BENCH_ITERS is a number"));
    let plant = std::env::var("BENCH_PLANT").ok();
    let plant = plant.as_deref();
    let all: [(&str, fn(Option<&str>, &mut Layers, &str, bool)); 7] = [("shave", shave), ("shave-parse", shave_parse), ("shave-scope", shave_scope), ("shave-lex", shave_lex), ("oxc", oxc), ("swc-next", swc_next), ("swc", swc)];
    // `BENCH_ENGINES=shave,oxc` times only those, for a quick loop.
    let only = std::env::var("BENCH_ENGINES").ok();
    let engines: Vec<_> = all.iter().filter(|(name, _)| only.as_deref().is_none_or(|o| o.split(',').any(|n| n == *name))).map(|&(_, f)| f).collect();

    let mut files = Vec::new();
    for entry in entries.iter().filter(|e| e.kind == "js") {
        let source = fs::read_to_string(&entry.source).expect("read source");
        let mut warm = Layers::new();
        let mut layers = Layers::new();
        for &engine in &engines {
            for _ in 0..5 {
                engine(plant, &mut warm, &source, entry.parse_module);
            }
            for _ in 0..iterations {
                engine(plant, &mut layers, &source, entry.parse_module);
            }
        }
        files.push(FileTimes { rel: entry.rel.clone(), bytes: source.len(), layers });
    }
    let report = serde_json::json!({ "iterations": iterations, "warmup": 5, "plant": plant, "files": files });
    fs::write(out, serde_json::to_string(&report).expect("serialize")).expect("write report");
}
