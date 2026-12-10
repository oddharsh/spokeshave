//! The whole-site name table: names that more than one file can see, renamed
//! together across every language at once.
//!
//! Today it holds CSS custom properties ([`custom_properties`]), a port of the
//! site's `tools/lib/mangle-custom-properties.ts` that matches it byte for byte.
//! Class names and ids come next, once shave has its own JS parser and scope
//! analysis to trace them through scripts (see docs/architecture/design.md).

pub mod custom_properties;
mod scan;

pub use shave_diagnostics::Diagnostic;

/// One staged file: the path the site stages it at (`public/luna.css`,
/// `src/worker/photos.ts`) and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub rel: String,
    pub text: String,
}
