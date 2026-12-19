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

    pub fn facts(&self) -> &shave_ecma_dialect::FileFacts {
        &self.facts
    }

    pub fn finish(self, _program: &ProgramFacts, seed: u32) -> String {
        let Self { mut ast, mut text, .. } = self;
        compress::compress(&mut ast, &mut text);
        let scopes = shave_ecma_scope::analyze(&ast, &text);
        let sample = shave_ecma_codegen::print(&ast, &text);
        let renames = shave_ecma_mangler::mangle_seeded(&scopes, &text, &sample, seed);
        shave_ecma_codegen::print_renamed(&ast, &text, &renames)
    }
}
