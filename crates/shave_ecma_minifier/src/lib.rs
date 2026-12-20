//! Minify one file of the site's JavaScript: parse, check the dialect,
//! compress, mangle, print.
//!
//! tasks/js/compress.ts holds the output to spokeshave's vm oracle, which runs
//! the source and the output against recording stubs and compares what each
//! does to the outside world.

pub use shave_diagnostics::Diagnostic;
pub use shave_ecma_dialect::SourceKind;

pub mod compress;

#[derive(Clone, Debug)]
pub struct Options {
    pub kind: SourceKind,
}

pub fn minify(source: &str, options: &Options) -> Result<String, Vec<Diagnostic>> {
    let ast = shave_ecma_parser::parse(source, options.kind == SourceKind::Module)?;
    shave_ecma_dialect::check_ast(&ast, source).map_err(|refusal| vec![refusal])?;
    Ok(minify_checked(ast, source))
}

/// Minify an AST that has already been parsed and dialect-checked.
pub fn minify_checked(mut ast: shave_ecma_ast::Ast, source: &str) -> String {
    let mut text = source.to_owned();
    let scopes = compress::compress(&mut ast, &mut text).unwrap_or_else(|| shave_ecma_scope::analyze(&ast, &text));
    let counts = shave_ecma_codegen::ascii_counts(&ast, &text);
    let renames = shave_ecma_mangler::mangle_with_counts(&scopes, &text, counts);
    shave_ecma_codegen::print_renamed(&ast, &text, &renames)
}
