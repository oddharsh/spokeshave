//! Minify aadhar.sh's own stylesheets. A dialect minifier: it refuses what the
//! site doesn't write rather than handling it. README.md has the transforms,
//! the refusals and the assumptions behind them.

mod fold;
mod minify;
pub mod parser;
mod value;

use std::borrow::Cow;

pub use shave_diagnostics::Diagnostic;

use crate::minify::{CustomMedia, Printer};
use crate::parser::{Kind, tokenizer::tokenize};

/// The site's `@custom-media` definitions, copied from the site's
/// `src/styles/custom-media.css` (2026-12-07). The site's build appends that
/// file to every stylesheet and lets Lightning CSS expand the names, so the
/// oracle's reference expands them from the live file: a drift here fails
/// the oracle, and an undefined name fails `minify`.
pub const SITE_CUSTOM_MEDIA: &str = "\
@custom-media --p3 (color-gamut: p3);
@custom-media --reduced-motion (prefers-reduced-motion: reduce);
@custom-media --motion-ok (prefers-reduced-motion: no-preference);
@custom-media --coarse (hover: none);
@custom-media --forced-colors (forced-colors: active);
@custom-media --narrow (max-width: 520px);
";

#[derive(Clone, Debug)]
pub struct Options {
    /// `@custom-media` statements to expand `@media (--name)` with.
    pub custom_media: Cow<'static, str>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            custom_media: Cow::Borrowed(SITE_CUSTOM_MEDIA),
        }
    }
}

/// Parse `@custom-media --name (query);` statements. Each query must be one
/// parenthesized feature, so `(--name)` can expand in place.
fn custom_media(source: &str) -> Result<Vec<CustomMedia<'_>>, Diagnostic> {
    let tokens = tokenize(source)?;
    let mut definitions = Vec::new();
    let mut statement = Vec::new();
    for t in tokens {
        if t.kind == Kind::Semicolon {
            let significant: Vec<_> = statement
                .drain(..)
                .filter(|t: &parser::Token| t.kind != Kind::Whitespace)
                .collect();
            let [at, name, query @ ..] = &significant[..] else {
                return Err(Diagnostic::new(
                    "empty @custom-media statement",
                    t.start,
                    t.end,
                ));
            };
            let single = query.first().is_some_and(|q| q.kind == Kind::LeftParen)
                && query.last().is_some_and(|q| q.kind == Kind::RightParen)
                && query[1..query.len() - 1].iter().all(|q| {
                    !matches!(q.kind, Kind::LeftParen | Kind::RightParen | Kind::Function)
                });
            if !(at.kind == Kind::AtKeyword
                && at.text == "custom-media"
                && name.text.starts_with("--")
                && single)
            {
                return Err(Diagnostic::new(
                    "custom media must be `@custom-media --name (feature);`",
                    at.start,
                    t.end,
                ));
            }
            definitions.push(CustomMedia {
                name: name.text,
                query: query.to_vec(),
            });
        } else {
            statement.push(t);
        }
    }
    if statement.iter().any(|t| t.kind != Kind::Whitespace) {
        return Err(Diagnostic::new("@custom-media statement without `;`", 0, 0));
    }
    Ok(definitions)
}

pub fn minify(source: &str, options: &Options) -> Result<String, Vec<Diagnostic>> {
    let media = custom_media(&options.custom_media).map_err(|d| vec![d])?;
    let rules = parser::parse(source).map_err(|d| vec![d])?;
    let mut out = String::with_capacity(source.len() / 2);
    Printer { media: &media }
        .rules(&rules, &mut out)
        .map_err(|d| vec![d])?;
    Ok(out)
}
