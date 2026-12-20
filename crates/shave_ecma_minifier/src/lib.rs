//! Minify one file of the site's JavaScript: parse, check the dialect,
//! compress, mangle, print.
//!
//! tasks/js/compress.ts holds the output to spokeshave's vm oracle, which runs
//! the source and the output against recording stubs and compares what each
//! does to the outside world.

use std::collections::BTreeSet;

pub use shave_diagnostics::Diagnostic;
pub use shave_ecma_dialect::SourceKind;

pub mod compress;

/// Facts about the whole program, gathered from every file before any file is
/// minified.
#[derive(Clone, Debug, Default)]
pub struct ProgramFacts {
    /// Global property names that cross files (written in one, read in another).
    pub cross_file_globals: BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub struct Options<'a> {
    pub kind: SourceKind,
    /// Rename top-level bindings. True for modules.
    pub toplevel: bool,
    pub program: &'a ProgramFacts,
}

pub fn minify(source: &str, options: &Options<'_>) -> Result<String, Vec<Diagnostic>> {
    Ok(Checked::parse(source.to_owned(), options.kind)?.finish(options.program, 0))
}

/// A dialect-checked tree owns its source so spans can never be applied to
/// another file. The site driver retains this across its global facts merge.
pub struct Checked {
    ast: shave_ecma_ast::Ast,
    text: String,
    facts: shave_ecma_dialect::FileFacts,
}

impl Checked {
    pub fn parse(text: String, kind: SourceKind) -> Result<Self, Vec<Diagnostic>> {
        let ast = shave_ecma_parser::parse(&text, kind == SourceKind::Module)?;
        let facts = shave_ecma_dialect::check_ast(&ast, &text).map_err(|refusal| vec![refusal])?;
        Ok(Self { ast, text, facts })
    }

    /// Symbol lifetimes for offline training, in the same order as the print trace.
    pub fn constraints(mut self, choices: compress::Choices) -> (Vec<Vec<u32>>, Vec<String>) {
        compress::compress_with(&mut self.ast, &mut self.text, choices);
        let scopes = shave_ecma_scope::analyze(&self.ast, &self.text);
        shave_ecma_mangler::constraints(&scopes, &self.text)
    }

    pub fn facts(&self) -> &shave_ecma_dialect::FileFacts {
        &self.facts
    }

    pub fn finish(self, _program: &ProgramFacts, seed: u32) -> String {
        self.emit(seed, Default::default(), None, None).expect("no stored allocation")
    }

    /// Search records each symbol's printed byte offsets and its assigned name.
    /// Replay goes straight from checked assignments to the final print.
    pub fn emit(
        self,
        seed: u32,
        choices: compress::Choices,
        names: Option<&[String]>,
        training: Option<&mut Vec<(String, Vec<u32>)>>,
    ) -> Result<String, Vec<Diagnostic>> {
        let Self { mut ast, mut text, .. } = self;
        compress::compress_with(&mut ast, &mut text, choices);
        let scopes = shave_ecma_scope::analyze(&ast, &text);
        let renames = if let Some(names) = names {
            shave_ecma_mangler::replay(&scopes, &text, names)
                .map_err(|why| vec![Diagnostic::new(format!("invalid JS pick: {why}"), 0, 0)])?
        } else {
            let sample = shave_ecma_codegen::print(&ast, &text);
            shave_ecma_mangler::mangle_seeded(&scopes, &text, &sample, seed)
        };
        let Some(rows) = training else { return Ok(shave_ecma_codegen::print_renamed(&ast, &text, &renames)) };
        rows.clear();
        let mut trace = rustc_hash::FxHashMap::default();
        let code = shave_ecma_codegen::print_traced(&ast, &text, &renames, Some(&mut trace));
        for (index, span) in scopes.symbol_decl.iter().enumerate() {
            let name = if scopes.symbol_pinned[index] {
                String::new()
            } else {
                renames.get(&span.start).cloned().unwrap_or_else(|| span.text(&text).to_owned())
            };
            rows.push((name, Vec::new()));
        }
        for o in &scopes.occurrences {
            if let Some(&offset) = trace.get(&o.span.start) {
                rows[o.symbol as usize].1.push(offset);
            }
        }
        Ok(code)
    }
}
