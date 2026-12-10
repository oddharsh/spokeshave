//! Time each layer of oxc 0.161.0 and swc-next on the corpus's JS files.
//!
//! ```sh
//! cargo run --release --manifest-path tasks/bench/Cargo.toml -- <corpus.json> <out-dir>
//! ```
//!
//! Writes `<out-dir>/rust.json` (nanoseconds per layer per iteration per
//! file) and each engine's outputs under `<out-dir>/<engine>/<variant>/<rel>`,
//! where variant is `full`, `compress` (no mangle) or `print` (parse and print
//! only). `BENCH_ITERS` sets measured iterations (default 25, after 5 warm-up
//! runs). `BENCH_PLANT=<engine>/<layer>` spins after that layer until its time
//! doubles: the control that shows the harness can see a 2x slowdown.

use std::{collections::BTreeMap, fs, hint::black_box, path::Path, time::Instant};

use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
struct Entry {
    rel: String,
    kind: String,
    #[serde(default)]
    module: bool,
    /// The file has static import/export, so it parses only as a module
    /// whatever the site declares. run.ts adds it; `module` still sets toplevel.
    parse_module: bool,
    source: String,
}

#[derive(Serialize)]
struct FileTimes {
    rel: String,
    bytes: usize,
    module: bool,
    layers: BTreeMap<String, Vec<u64>>,
}

struct Clock {
    plant: Option<String>,
}

impl Clock {
    /// Run `f`, record its wall time under `key`, and double it if planted.
    fn time<T>(&self, layers: &mut BTreeMap<String, Vec<u64>>, key: &str, f: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let value = black_box(f());
        let mut elapsed = started.elapsed();
        if self.plant.as_deref() == Some(key) {
            let target = elapsed * 2;
            while started.elapsed() < target {
                std::hint::spin_loop();
            }
            elapsed = started.elapsed();
        }
        layers.entry(key.to_owned()).or_default().push(u64::try_from(elapsed.as_nanos()).expect("fits"));
        value
    }
}

mod oxc {
    use oxc_allocator::Allocator;
    use oxc_codegen::{Codegen, CodegenOptions, LegalComment};
    use oxc_compat::EngineTargets;
    use oxc_mangler::Mangler;
    use oxc_minifier::{
        CompressOptions, CompressOptionsUnused, Compressor, MangleOptions, PropertyReadSideEffects, TreeShakeOptions,
    };
    use oxc_parser::Parser;
    use oxc_semantic::SemanticBuilder;
    use oxc_span::SourceType;
    use std::collections::BTreeMap;

    use super::Clock;

    /// `OXC_MINIFY_OPTIONS` from the site's tools/lib/oxc-minify-options.ts,
    /// converted the way napi/minify/src/options.rs does at crates_v0.161.0.
    fn compress_options() -> CompressOptions {
        CompressOptions {
            target: EngineTargets::from_target("esnext").expect("esnext is a target"),
            drop_debugger: true,
            join_vars: true,
            sequences: true,
            unused: CompressOptionsUnused::Remove,
            treeshake: TreeShakeOptions {
                annotations: true,
                property_read_side_effects: PropertyReadSideEffects::All,
                property_write_side_effects: true,
                unknown_global_side_effects: true,
                invalid_import_side_effects: true,
                ..TreeShakeOptions::default()
            },
            ..CompressOptions::default()
        }
    }

    fn codegen_options() -> CodegenOptions {
        let mut options = CodegenOptions::minify();
        options.ascii_only = false;
        options.comments.legal = LegalComment::None;
        options
    }

    fn source_type(rel: &str, module: bool) -> SourceType {
        if module { SourceType::mjs() } else { SourceType::from_path(rel).expect("a .js name") }
    }

    /// One full run, layer by layer, in the order `Minifier::build` uses.
    pub fn run(clock: &Clock, layers: &mut BTreeMap<String, Vec<u64>>, rel: &str, source: &str, module: bool) -> String {
        let allocator = Allocator::default();
        let parsed = clock.time(layers, "oxc/parse", || Parser::new(&allocator, source, source_type(rel, module)).parse());
        assert!(parsed.diagnostics.is_empty(), "{rel}: oxc parse errors");
        let mut program = parsed.program;
        let (stats, scoping) = clock.time(layers, "oxc/semantic", || {
            let semantic = SemanticBuilder::new().build(&program).semantic;
            (semantic.stats(), semantic.into_scoping())
        });
        clock.time(layers, "oxc/compress", || {
            Compressor::new(&allocator).build_with_scoping(&mut program, scoping, compress_options())
        });
        let mut semantic = clock.time(layers, "oxc/mangle-semantic", || {
            SemanticBuilder::new().with_build_nodes(true).with_class_table(true).with_stats(stats).build(&program).semantic
        });
        let mappings = clock.time(layers, "oxc/mangle", || {
            Mangler::default()
                .with_options(MangleOptions { top_level: Some(module), ..MangleOptions::default() })
                .build_with_semantic(&mut semantic, &program)
        });
        let scoping = semantic.into_scoping();
        clock.time(layers, "oxc/codegen", || {
            Codegen::new()
                .with_options(codegen_options())
                .with_scoping(Some(scoping))
                .with_private_member_mappings(Some(mappings))
                .build(&program)
                .code
        })
    }

    /// Untimed: compress without mangling, and parse then print.
    pub fn variants(rel: &str, source: &str, module: bool) -> (String, String) {
        let allocator = Allocator::default();
        let mut program = Parser::new(&allocator, source, source_type(rel, module)).parse().program;
        let scoping = SemanticBuilder::new().build(&program).semantic.into_scoping();
        Compressor::new(&allocator).build_with_scoping(&mut program, scoping, compress_options());
        let compress = Codegen::new().with_options(codegen_options()).build(&program).code;
        let allocator = Allocator::default();
        let program = Parser::new(&allocator, source, source_type(rel, module)).parse().program;
        let print = Codegen::new().with_options(codegen_options()).build(&program).code;
        (compress, print)
    }
}

mod swc {
    use std::collections::BTreeMap;

    use swc_next_allocator::Allocator;
    use swc_next_ecma_ast::{AstCtx, Lang, SourceType};
    use swc_next_ecma_codegen::{Options as GeneratorOptions, generate};
    use swc_next_ecma_minifier::{CompressOptions, MangleOptions, Minifier, MinifierOptions};
    use swc_next_ecma_parser::{CommentMode, NoTokenParserConfig, Options as ParseOptions, Parser};
    use swc_next_ecma_semantic::{AnalyzeOptions, analyze};

    use super::Clock;

    fn parse<'a>(allocator: &'a Allocator, source: &'a str, module: bool) -> AstCtx<'a> {
        let options = ParseOptions {
            source_type: if module { SourceType::Module } else { SourceType::Script },
            lang: Lang::Js,
            preserve_parens: false,
            comments: CommentMode::None,
            ..ParseOptions::default()
        };
        let result = Parser::init(allocator, source, options, NoTokenParserConfig).parse();
        assert!(result.diagnostics.is_empty(), "swc-next parse errors");
        result.ast
    }

    /// The site's intent: top-level names stay for scripts and shrink for modules.
    fn options(compress: bool, mangle: bool, module: bool) -> MinifierOptions {
        MinifierOptions {
            compress: compress.then(|| CompressOptions { toplevel: module, ..CompressOptions::default() }),
            mangle: mangle.then(|| MangleOptions { toplevel: module, ..MangleOptions::default() }),
        }
    }

    fn print(ast: &AstCtx<'_>) -> String {
        generate(ast, GeneratorOptions { minify: true, comments: false, ..GeneratorOptions::default() }).code
    }

    pub fn run(clock: &Clock, layers: &mut BTreeMap<String, Vec<u64>>, source: &str, parse_module: bool, module: bool) -> String {
        let allocator = Allocator::new();
        let mut ast = clock.time(layers, "swc-next/parse", || parse(&allocator, source, parse_module));
        // The minifier builds its own model; this times the standalone analysis.
        clock.time(layers, "swc-next/semantic", || analyze(&ast, AnalyzeOptions::default()).diagnostics.len());
        clock.time(layers, "swc-next/minify", || Minifier::minify(&mut ast, options(true, true, module)));
        let code = clock.time(layers, "swc-next/codegen", || print(&ast));

        let allocator = Allocator::new();
        let mut ast = parse(&allocator, source, parse_module);
        clock.time(layers, "swc-next/compress-only", || Minifier::minify(&mut ast, options(true, false, module)));
        let allocator = Allocator::new();
        let mut ast = parse(&allocator, source, parse_module);
        clock.time(layers, "swc-next/mangle-only", || Minifier::minify(&mut ast, options(false, true, module)));
        code
    }

    pub fn variants(source: &str, parse_module: bool, module: bool) -> (String, String) {
        let allocator = Allocator::new();
        let mut ast = parse(&allocator, source, parse_module);
        Minifier::minify(&mut ast, options(true, false, module));
        let compress = print(&ast);
        let allocator = Allocator::new();
        let ast = parse(&allocator, source, parse_module);
        (compress, print(&ast))
    }
}

fn write(out_dir: &Path, engine: &str, variant: &str, rel: &str, code: &str) {
    let path = out_dir.join(engine).join(variant).join(rel);
    fs::create_dir_all(path.parent().expect("rel has a parent")).expect("create out dir");
    fs::write(path, code).expect("write output");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [corpus, out_dir] = args.as_slice() else { panic!("usage: js-bench <corpus.json> <out-dir>") };
    let out_dir = Path::new(out_dir);
    let entries: Vec<Entry> = serde_json::from_str(&fs::read_to_string(corpus).expect("read corpus")).expect("parse corpus");
    let iterations: usize = std::env::var("BENCH_ITERS").ok().map_or(25, |v| v.parse().expect("BENCH_ITERS is a number"));
    let warmup = 5;
    let clock = Clock { plant: std::env::var("BENCH_PLANT").ok() };

    let mut files = Vec::new();
    for entry in entries.iter().filter(|e| e.kind == "js") {
        let source = fs::read_to_string(&entry.source).expect("read source");
        let mut layers = BTreeMap::new();
        let mut warm = BTreeMap::new();
        for _ in 0..warmup {
            oxc::run(&clock, &mut warm, &entry.rel, &source, entry.module);
            swc::run(&clock, &mut warm, &source, entry.parse_module, entry.module);
        }
        let mut oxc_code = String::new();
        let mut swc_code = String::new();
        for _ in 0..iterations {
            oxc_code = oxc::run(&clock, &mut layers, &entry.rel, &source, entry.module);
            swc_code = swc::run(&clock, &mut layers, &source, entry.parse_module, entry.module);
        }
        let (oxc_compress, oxc_print) = oxc::variants(&entry.rel, &source, entry.module);
        let (swc_compress, swc_print) = swc::variants(&source, entry.parse_module, entry.module);
        for (engine, variant, code) in [
            ("oxc", "full", &oxc_code),
            ("oxc", "compress", &oxc_compress),
            ("oxc", "print", &oxc_print),
            ("swc-next", "full", &swc_code),
            ("swc-next", "compress", &swc_compress),
            ("swc-next", "print", &swc_print),
        ] {
            write(out_dir, engine, variant, &entry.rel, code);
        }
        eprintln!("{}: {} B", entry.rel, source.len());
        files.push(FileTimes { rel: entry.rel.clone(), bytes: source.len(), module: entry.module, layers });
    }
    let report = serde_json::json!({ "iterations": iterations, "warmup": warmup, "plant": clock.plant, "files": files });
    fs::write(out_dir.join("rust.json"), serde_json::to_string(&report).expect("serialize")).expect("write rust.json");
}
