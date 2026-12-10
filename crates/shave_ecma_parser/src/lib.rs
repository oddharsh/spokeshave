//! Parse the site's dialect of JavaScript into a [`shave_ecma_ast::Ast`].
//!
//! ```
//! let ast = shave_ecma_parser::parse("var a = 1 + 2;", false).expect("parses");
//! assert_eq!(ast.stmts_of(ast.body).len(), 1);
//! ```
//!
//! The lexer and parser refuse, with a `Diagnostic` at the span, every
//! construct the tree has no node for (see the parser's module docs). The
//! semantic refusals (eval, Proxy, `arguments`, block functions in scripts and
//! the rest) belong to `shave_ecma_dialect`, which walks the tree.

pub mod lexer;
mod parser;

pub use shave_diagnostics::Diagnostic;

/// The prefix of every refusal: a construct the site's dialect leaves out, as
/// opposed to a syntax error. The reason after it is a short fixed name
/// (`class`, `eval`), which shave_ecma_dialect's fixtures pin.
pub const OUTSIDE: &str = "outside the dialect: ";
use shave_ecma_ast::Ast;

/// Parse one file as a script or a module.
pub fn parse(source: &str, is_module: bool) -> Result<Ast, Vec<Diagnostic>> {
    parser::Parser::new(source, is_module).parse()
}
