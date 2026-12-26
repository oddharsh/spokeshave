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
use shave_ecma_dialect::SourceKind;
use shave_ecma_minifier::{Checked, ProgramFacts};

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

/// Per-file choices found offline. Zero/default reproduces ordinary minification.
#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pick {
    pub seed: u32,
    pub variant: u8,
    pub compact_expressions: bool,
    pub template_strings: bool,
    pub functions_first: bool,
    pub literal_first: bool,
    pub allocation: Option<Allocation>,
    pub sort_by_name: bool,
    pub quote_attributes: Vec<String>,
    pub attribute_seed: Option<u32>,
    pub field_moves: Vec<(u32, String, usize)>,
    pub css_dictionary: Option<u32>,
    pub css_moves: Vec<(usize, usize, usize)>,
    pub omit_head_body_start_tags: bool,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Allocation {
    pub source_hash: u32,
    pub names: Vec<String>,
}

impl Pick {
    pub fn choices(&self) -> Result<shave_ecma_minifier::compress::Choices, Vec<Diagnostic>> {
        if self.variant >= 32 {
            return Err(vec![Diagnostic::new("unknown JS variant", 0, 0)]);
        }
        Ok(shave_ecma_minifier::compress::Choices {
            keep_declaration_order: self.variant & 1 != 0,
            keep_functions: self.variant & 2 != 0,
            keep_exits: self.variant & 4 != 0,
            keep_const: self.variant & 8 != 0,
            compact_guards: self.variant & 16 != 0,
            compact_expressions: self.compact_expressions,
            template_strings: self.template_strings,
            functions_first: self.functions_first,
            literal_first: self.literal_first,
        })
    }
}

enum Prepared {
    Js(Box<Checked>),
    Text(String),
}

struct Loaded {
    input: Input,
    bytes_in: usize,
    prepared: Result<Prepared, Vec<Diagnostic>>,
    analyze_us: u64,
}

fn js_kind(input: &Input) -> SourceKind {
    if input.module { SourceKind::Module } else { SourceKind::Script }
}

/// A global crosses files when one file writes it and a different file reads it.
fn merge(loaded: &[Loaded]) -> ProgramFacts {
    let mut writers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut readers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for file in loaded {
        if let Ok(Prepared::Js(js)) = &file.prepared {
            let facts = js.facts();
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

fn minify(kind: Kind, prepared: Prepared, program: &ProgramFacts, pick: &Pick) -> Result<String, Vec<Diagnostic>> {
    let source = match prepared {
        Prepared::Js(js) => {
            if pick.variant == 0
                && !pick.compact_expressions
                && !pick.template_strings
                && !pick.functions_first
                && !pick.literal_first
                && pick.allocation.is_none()
            {
                return Ok(js.finish(program, pick.seed));
            }
            return js.emit(pick.seed, pick.choices()?, pick.allocation.as_ref().map(|a| a.names.as_slice()), None);
        }
        Prepared::Text(text) => text,
    };
    let source = source.as_str();
    match kind {
        Kind::Js => unreachable!("scripts were parsed at analysis"),
        Kind::Css => {
            if pick.css_dictionary.is_some_and(|hash| hash != shave_names::custom_properties::fnv1a(source)) {
                return Err(vec![Diagnostic::new("CSS dictionary pick is stale", 0, 0)]);
            }
            let options = shave_css_minifier::Options {
                dictionary: pick.css_dictionary.is_some(),
                ..Default::default()
            };
            let mut css = shave_css_minifier::minify(source, &options)?;
            shave_css_minifier::reorder(&mut css, &pick.css_moves)?;
            Ok(css)
        }
        Kind::Html => shave_html_minifier::minify(
            source,
            &shave_html_minifier::Options {
                sort_by_name: pick.sort_by_name,
                quote_attributes: &pick.quote_attributes,
                omit_head_body_start_tags: pick.omit_head_body_start_tags,
                inline: None,
            },
        ),
        Kind::Json => shave_json_minifier::minify_records(source, &pick.field_moves),
        Kind::Svg | Kind::Xml => shave_xml_minifier::minify(source, &shave_xml_minifier::Options { attribute_seed: pick.attribute_seed }),
    }
}

fn micros(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX)
}

pub fn run(inputs: Vec<Input>, staged: Option<Staged>) -> (Vec<Output>, ProgramFacts, NamesReport, Timings) {
    run_with_picks(inputs, staged, &HashMap::new())
}

pub fn run_with_picks(
    inputs: Vec<Input>,
    staged: Option<Staged>,
    picks: &HashMap<String, Pick>,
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
                let bytes_in = source.len();
                let prepared = if input.kind == Kind::Js {
                    if let Some(allocation) = picks.get(&input.rel).and_then(|p| p.allocation.as_ref())
                        && allocation.source_hash != shave_names::custom_properties::fnv1a(&source)
                    {
                        Err(vec![Diagnostic::new("stale JS allocation", 0, 0)])
                    } else {
                        Checked::parse(source, js_kind(&input)).map(|js| Prepared::Js(Box::new(js)))
                    }
                } else {
                    Ok(Prepared::Text(source))
                };
                Loaded { input, bytes_in, prepared, analyze_us: micros(t) }
            }
            Err(error) => {
                let prepared = Err(vec![Diagnostic::new(format!("read {}: {error}", input.source.display()), 0, 0)]);
                Loaded { input, bytes_in: 0, prepared, analyze_us: 0 }
            }
        })
        .collect();
    timings.analyze_us = micros(started);

    let started = Instant::now();
    let program = merge(&loaded);
    timings.merge_us = micros(started);

    let started = Instant::now();
    let paths = staged.as_ref().map(|_| loaded.iter().map(|f| f.input.staged.clone()).collect::<Vec<_>>());
    let default_pick = Pick::default();
    let mut outputs: Vec<Output> = loaded
        .into_par_iter()
        .map(|file| {
            let t = Instant::now();
            let pick = picks.get(&file.input.rel).unwrap_or(&default_pick);
            let result = file.prepared.and_then(|parsed| minify(file.input.kind, parsed, &program, pick));
            let minify_us = micros(t);
            let (code, errors) = match result {
                Ok(code) => (Some(code), Vec::new()),
                Err(errors) => (None, errors.iter().map(ToString::to_string).collect()),
            };
            Output {
                rel: file.input.rel,
                kind: file.input.kind,
                bytes_in: file.bytes_in,
                bytes_out: code.as_ref().map_or(0, String::len),
                analyze_us: file.analyze_us,
                minify_us,
                code,
                errors,
            }
        })
        .collect();
    timings.minify_us = micros(started);

    let started = Instant::now();
    let names = staged.zip(paths).map(|(staged, paths)| rename_across(&paths, &mut outputs, staged)).unwrap_or_default();
    timings.names_us = micros(started);

    (outputs, program, names, timings)
}

/// Put each minified output in place of its staged copy, rename across the
/// whole tree, and hand the renamed text back to the outputs. An output with
/// no staged copy, or one that failed to minify, leaves the staged file as is.
fn rename_across(paths: &[Option<String>], outputs: &mut [Output], staged: Staged) -> NamesReport {
    let mut files = staged.files;
    let slots: HashMap<String, usize> = files.iter().enumerate().map(|(i, f)| (f.rel.clone(), i)).collect();
    let mut placed: Vec<(usize, usize)> = Vec::new();
    for (k, (path, output)) in paths.iter().zip(outputs.iter()).enumerate() {
        let (Some(rel), Some(code)) = (path, &output.code) else { continue };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_plan_is_bound_to_its_stylesheet() {
        let source = "a{color:red;display:block}";
        let hash = shave_names::custom_properties::fnv1a(source);
        let plan = Pick { css_dictionary: Some(hash), css_moves: vec![(0, 0, 1)], ..Default::default() };
        let print = |text: &str| minify(Kind::Css, Prepared::Text(text.into()), &Default::default(), &plan);
        assert_eq!(print(source).unwrap(), "a{display:block;color:red}");
        assert!(print("a{color:blue;display:block}").is_err());
    }

    #[test]
    fn rejects_stale_and_unknown_picks() {
        let file = Input {
            rel: "guard.js".into(),
            kind: Kind::Js,
            module: true,
            source: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
            staged: None,
        };
        let hash = shave_names::custom_properties::fnv1a(&std::fs::read_to_string(&file.source).unwrap());
        let pick = Pick { allocation: Some(Allocation { source_hash: hash ^ 1, names: vec![] }), ..Default::default() };
        let picks = HashMap::from([(file.rel.clone(), pick)]);
        let (outputs, ..) = run_with_picks(vec![file], None, &picks);
        assert!(outputs[0].code.is_none());
        assert!(outputs[0].errors[0].contains("stale JS allocation"));
        assert!(Pick { variant: 32, ..Default::default() }.choices().is_err());
    }
}
