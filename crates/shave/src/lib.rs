//! Minify a site's text assets in parallel: JS, CSS, HTML, JSON, SVG and XML.
//!
//! A run has three phases. Analyze reads every file and, for JS, checks the
//! dialect and collects the global names the file writes and reads. Merge is
//! the one sequential step: it joins those facts into [`ProgramFacts`], which
//! no single file can know. Minify then rewrites every file with the merged
//! facts in hand. Analyze and minify run on rayon's pool, one file per task.
//!
//! A run given the staged tree ([`Staged`]) adds a fourth phase, names: the
//! minified outputs replace their staged copies, and [`shave_names`] renames
//! CSS custom properties across the whole tree at once, Worker source included,
//! because a name one file defines is read in others.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    time::Instant,
};

use rayon::prelude::*;
use rustc_hash::FxHashSet;
use serde::{Deserialize, Serialize};
use shave_diagnostics::Diagnostic;
use shave_ecma_dialect::{FileFacts, SourceKind};
use shave_ecma_minifier::ProgramFacts;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Js,
    Css,
    Html,
    Json,
    Svg,
    Xml,
}

/// One file to minify, as the corpus manifest lists it.
#[derive(Clone, Debug, Deserialize)]
pub struct Input {
    /// The path the file is served at, relative to the site root.
    pub rel: String,
    pub kind: Kind,
    /// JS only: the file is an ES module (static import/export).
    #[serde(default)]
    pub module: bool,
    /// JS only: parse as ES module even when staged as a classic script.
    #[serde(default)]
    pub parse_module: bool,
    /// Where the readable source lives on disk.
    pub source: PathBuf,
    /// Where the site stages the minified file (`public/luna.css`), the path
    /// the names phase knows it by.
    #[serde(default)]
    pub staged: Option<String>,
}

/// The staged tree a names phase renames across: every file the site's step
/// 5c reads, the shell files ranked first, and the fewest renames that counts
/// as a working scan.
#[derive(Clone, Debug)]
pub struct Staged {
    pub files: Vec<shave_names::File>,
    pub shell: FxHashSet<String>,
    pub floor: usize,
}

/// What the names phase did.
#[derive(Clone, Debug, Default, Serialize)]
pub struct NamesReport {
    pub renamed: usize,
    pub dropped: usize,
    pub staged_files: usize,
    pub outputs_placed: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Output {
    pub rel: String,
    pub kind: Kind,
    pub bytes_in: usize,
    pub bytes_out: usize,
    pub analyze_us: u64,
    pub minify_us: u64,
    #[serde(skip)]
    pub code: Option<String>,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Timings {
    pub read_us: u64,
    pub analyze_us: u64,
    pub merge_us: u64,
    pub minify_us: u64,
    pub names_us: u64,
    pub threads: usize,
}

/// Controls whether `shave` stays strictly compatible with legacy byte/oracle
/// references (`RunOptions::default()`) or enables full SOTA transforms
/// (HTML `<head>`/`<body>` omission + inline CSS/JS/JSON/style-attr minification,
/// CSS beyond-Lightning folding, and geometric SVG path + `<defs>` optimization).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunOptions {
    pub sota: bool,
    pub html_inline: bool,
}

impl RunOptions {
    pub const fn sota() -> Self {
        Self { sota: true, html_inline: true }
    }

    pub const fn sota_structural() -> Self {
        Self { sota: true, html_inline: false }
    }
}

struct Loaded {
    input: Input,
    source: String,
    ast: Option<shave_ecma_dialect::Ast>,
    facts: Result<FileFacts, Vec<Diagnostic>>,
    analyze_us: u64,
}

fn js_kind(input: &Input) -> SourceKind {
    if input.module || input.parse_module { SourceKind::Module } else { SourceKind::Script }
}

fn analyze(input: &Input, source: &str) -> (Option<shave_ecma_dialect::Ast>, Result<FileFacts, Vec<Diagnostic>>) {
    match input.kind {
        Kind::Js => match shave_ecma_dialect::parse_and_check(source, js_kind(input)) {
            Ok((ast, facts)) => (Some(ast), Ok(facts)),
            Err(errors) => (None, Err(errors)),
        },
        Kind::Css | Kind::Html | Kind::Json | Kind::Svg | Kind::Xml => (None, Ok(FileFacts::default())),
    }
}

/// A global crosses files when one file writes it and a different file reads it.
fn merge(loaded: &[Loaded]) -> ProgramFacts {
    let mut writers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut readers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for file in loaded {
        if let Ok(facts) = &file.facts {
            for name in &facts.global_writes {
                writers.entry(name).or_default().push(&file.input.rel);
            }
            for name in &facts.global_reads {
                readers.entry(name).or_default().push(&file.input.rel);
            }
        }
    }
    let mut program = ProgramFacts::default();
    for (name, written_in) in &writers {
        let Some(read_in) = readers.get(name) else { continue };
        if read_in.iter().any(|reader| !written_in.contains(reader)) {
            program.cross_file_globals.insert((*name).to_owned());
        }
    }
    program
}

fn minify_inline_html(kind: shave_html_minifier::InlineKind, body: &str, program: &ProgramFacts) -> Result<String, Vec<Diagnostic>> {
    use shave_html_minifier::InlineKind;
    match kind {
        InlineKind::Style => {
            let css_opts = shave_css_minifier::Options::sota();
            match shave_css_minifier::minify(body, &css_opts) {
                Ok(out) => Ok(out),
                Err(_) => Ok(body.to_owned()),
            }
        }
        InlineKind::StyleAttr => {
            let wrapped = format!("*{{{body}}}");
            let css_opts = shave_css_minifier::Options::sota();
            match shave_css_minifier::minify(&wrapped, &css_opts) {
                Ok(out) => {
                    if let Some(inner) = out.strip_prefix("*{").and_then(|s| s.strip_suffix('}')) {
                        Ok(inner.to_owned())
                    } else {
                        Ok(body.to_owned())
                    }
                }
                Err(_) => Ok(body.to_owned()),
            }
        }
        InlineKind::Json => match shave_json_minifier::minify(body, &Default::default()) {
            Ok(out) => Ok(out),
            Err(_) => Ok(body.to_owned()),
        },
        InlineKind::Script { module } => {
            let sk = if module { SourceKind::Module } else { SourceKind::Script };
            let opts = shave_ecma_minifier::Options { kind: sk, toplevel: module, program };
            match shave_ecma_minifier::minify(body, &opts) {
                Ok(out) => Ok(out),
                // Gracefully preserve inline scripts outside the dialect (e.g. getters).
                Err(_) => Ok(body.to_owned()),
            }
        }
    }
}

fn minify(file: Loaded, program: &ProgramFacts, run_opts: &RunOptions) -> Result<String, Vec<Diagnostic>> {
    let source = file.source.as_str();
    match file.input.kind {
        Kind::Js => {
            let kind = js_kind(&file.input);
            let options = shave_ecma_minifier::Options { kind, toplevel: kind == SourceKind::Module, program };
            match file.ast {
                Some(ast) => Ok(shave_ecma_minifier::minify_checked(ast, source, &options)),
                None => shave_ecma_minifier::minify(source, &options),
            }
        }
        Kind::Css => {
            let opts = if run_opts.sota { shave_css_minifier::Options::sota() } else { Default::default() };
            shave_css_minifier::minify(source, &opts)
        }
        Kind::Html => {
            if run_opts.sota {
                let inline_cb = |kind, body: &str| minify_inline_html(kind, body, program);
                let opts = shave_html_minifier::Options {
                    omit_head_body_start_tags: true,
                    sota_extras: run_opts.html_inline,
                    inline: run_opts.html_inline.then_some(&inline_cb as shave_html_minifier::InlineMinify<'_>),
                };
                shave_html_minifier::minify(source, &opts)
            } else {
                shave_html_minifier::minify(source, &Default::default())
            }
        }
        Kind::Json => shave_json_minifier::minify(source, &Default::default()),
        Kind::Svg => {
            let opts = if run_opts.sota { shave_xml_minifier::Options::sota_svg() } else { Default::default() };
            shave_xml_minifier::minify(source, &opts)
        }
        Kind::Xml => shave_xml_minifier::minify(source, &Default::default()),
    }
}

fn micros(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX)
}

pub fn run(inputs: Vec<Input>, staged: Option<Staged>) -> (Vec<Output>, ProgramFacts, NamesReport, Timings) {
    run_with_options(inputs, staged, &RunOptions::default())
}

pub fn run_with_options(
    inputs: Vec<Input>,
    staged: Option<Staged>,
    run_opts: &RunOptions,
) -> (Vec<Output>, ProgramFacts, NamesReport, Timings) {
    let mut timings = Timings { threads: rayon::current_num_threads(), ..Timings::default() };

    let started = Instant::now();
    let read: Vec<(Input, std::io::Result<String>)> = inputs
        .into_par_iter()
        .map(|input| {
            let text = std::fs::read_to_string(&input.source);
            (input, text)
        })
        .collect();
    timings.read_us = micros(started);

    let started = Instant::now();
    let loaded: Vec<Loaded> = read
        .into_par_iter()
        .map(|(input, text)| match text {
            Ok(source) => {
                let t = Instant::now();
                let (ast, facts) = analyze(&input, &source);
                Loaded { input, source, ast, facts, analyze_us: micros(t) }
            }
            Err(error) => {
                let facts = Err(vec![Diagnostic::new(format!("read {}: {error}", input.source.display()), 0, 0)]);
                Loaded { input, source: String::new(), ast: None, facts, analyze_us: 0 }
            }
        })
        .collect();
    timings.analyze_us = micros(started);

    let started = Instant::now();
    let program = merge(&loaded);
    timings.merge_us = micros(started);

    let staged_rels: Vec<Option<String>> = loaded.iter().map(|f| f.input.staged.clone()).collect();

    let started = Instant::now();
    let mut outputs: Vec<Output> = loaded
        .into_par_iter()
        .map(|file| {
            let rel = file.input.rel.clone();
            let kind = file.input.kind;
            let bytes_in = file.source.len();
            let analyze_us = file.analyze_us;
            let t = Instant::now();
            let result = match &file.facts {
                Ok(_) => minify(file, &program, run_opts),
                Err(errors) => Err(errors.clone()),
            };
            let minify_us = micros(t);
            let (code, errors) = match result {
                Ok(code) => (Some(code), Vec::new()),
                Err(errors) => (None, errors.iter().map(ToString::to_string).collect()),
            };
            Output {
                rel,
                kind,
                bytes_in,
                bytes_out: code.as_ref().map_or(0, String::len),
                analyze_us,
                minify_us,
                code,
                errors,
            }
        })
        .collect();
    timings.minify_us = micros(started);

    let started = Instant::now();
    let names = staged.map(|staged| rename_across(&staged_rels, &mut outputs, staged)).unwrap_or_default();
    timings.names_us = micros(started);

    (outputs, program, names, timings)
}

/// Put each minified output in place of its staged copy, rename across the
/// whole tree, and hand the renamed text back to the outputs. An output with
/// no staged copy, or one that failed to minify, leaves the staged file as is.
fn rename_across(staged_rels: &[Option<String>], outputs: &mut [Output], staged: Staged) -> NamesReport {
    let mut files = staged.files;
    let slots: HashMap<String, usize> = files.iter().enumerate().map(|(i, f)| (f.rel.clone(), i)).collect();
    let mut placed: Vec<(usize, usize)> = Vec::new();
    for (k, (staged_rel, output)) in staged_rels.iter().zip(outputs.iter()).enumerate() {
        let (Some(rel), Some(code)) = (staged_rel, &output.code) else { continue };
        if let Some(&slot) = slots.get(rel) {
            files[slot].text.clone_from(code);
            placed.push((k, slot));
        }
    }
    let report = NamesReport { staged_files: files.len(), outputs_placed: placed.len(), ..NamesReport::default() };
    match shave_names::custom_properties::rename(files, &staged.shell, staged.floor) {
        Ok(renamed) => {
            for &(k, slot) in &placed {
                let text = renamed.files[slot].text.clone();
                outputs[k].bytes_out = text.len();
                outputs[k].code = Some(text);
            }
            NamesReport { renamed: renamed.map.len(), dropped: renamed.dropped.len(), ..report }
        }
        Err(errors) => NamesReport { errors: errors.iter().map(ToString::to_string).collect(), ..report },
    }
}
