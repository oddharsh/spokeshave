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
    /// Passes this file's pick turns off; the default runs them all.
    pub choices: compress::Choices,
}

pub fn minify(source: &str, options: &Options<'_>) -> Result<String, Vec<Diagnostic>> {
    let ast = shave_ecma_parser::parse(source, options.kind == SourceKind::Module)?;
    shave_ecma_dialect::check_ast(&ast, source).map_err(|refusal| vec![refusal])?;
    Ok(minify_checked(ast, source, options))
}

/// Minify an AST that has already been parsed and dialect-checked.
pub fn minify_checked(mut ast: shave_ecma_ast::Ast, source: &str, options: &Options<'_>) -> String {
    let mut text = source.to_owned();
    let scopes = compress::compress_with(&mut ast, &mut text, options.choices).unwrap_or_else(|| shave_ecma_scope::analyze(&ast, &text));
    let counts = shave_ecma_codegen::ascii_counts(&ast, &text);
    let renames = shave_ecma_mangler::mangle_with_counts(&scopes, &text, counts);
    shave_ecma_codegen::print_renamed(&ast, &text, &renames)
}
