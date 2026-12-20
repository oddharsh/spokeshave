//! Minify aadhar.sh's own stylesheets. A dialect minifier: it refuses what the
//! site doesn't write rather than handling it. README.md has the transforms,
//! the refusals and the assumptions behind them.

mod dictionary;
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
    /// Prefer spellings used by the existing site dictionaries.
    pub dictionary: bool,
    /// `@custom-media` statements to expand `@media (--name)` with.
    pub custom_media: Cow<'static, str>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            dictionary: false,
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
                return Err(Diagnostic::new("empty @custom-media statement", t.start, t.end));
            };
            let single = query.first().is_some_and(|q| q.kind == Kind::LeftParen)
                && query.last().is_some_and(|q| q.kind == Kind::RightParen)
                && query[1..query.len() - 1]
                    .iter()
                    .all(|q| !matches!(q.kind, Kind::LeftParen | Kind::RightParen | Kind::Function));
            if !(at.kind == Kind::AtKeyword && at.text == "custom-media" && name.text.starts_with("--") && single) {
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
    Printer {
        media: &media,
        dictionary: options.dictionary,
    }
    .rules(&rules, &mut out)
    .map_err(|d| vec![d])?;
    Ok(out)
}

/// Replay order choices in the final declaration blocks, after merging and
/// folding. Keep fallback order and shorthand interactions within each family.
pub fn reorder(css: &mut String, moves: &[(usize, usize, usize)]) -> Result<(), Vec<Diagnostic>> {
    if moves.is_empty() {
        return Ok(());
    }
    let error = || vec![Diagnostic::new("invalid CSS declaration move", 0, 0)];
    let mut blocks = Vec::new();
    let mut open = None;
    let mut declarations = Vec::new();
    let mut nesting = 0usize;
    for t in tokenize(css).map_err(|d| vec![d])? {
        match t.kind {
            Kind::Function | Kind::LeftParen | Kind::LeftBracket => nesting += 1,
            Kind::RightParen | Kind::RightBracket => nesting = nesting.checked_sub(1).ok_or_else(error)?,
            _ if nesting > 0 => {}
            Kind::LeftBrace => {
                open = Some(t.end as usize);
                declarations.clear();
            }
            Kind::Semicolon | Kind::RightBrace => {
                if let Some(start) = open {
                    declarations.push(start..t.start as usize);
                    if t.kind == Kind::RightBrace {
                        blocks.push(std::mem::take(&mut declarations));
                        open = None;
                    } else {
                        open = Some(t.end as usize);
                    }
                }
            }
            _ => {}
        }
    }
    // Only allow families audited for the site's ordinary style rules.
    fn family(decl: &str) -> Option<(&str, &str)> {
        let (name, _) = decl.split_once(':')?;
        let group = match name {
            "top" | "right" | "bottom" | "left" | "inset" => "inset",
            "margin" | "margin-top" | "margin-bottom" | "margin-left" | "margin-right" => "margin",
            "padding" | "padding-top" | "padding-left" | "padding-right" => "padding",
            "overflow" | "overflow-x" | "overflow-y" => "overflow",
            "white-space" | "text-wrap" => "white-space",
            "background"
            | "background-clip"
            | "-webkit-background-clip"
            | "background-color"
            | "background-image"
            | "background-position"
            | "background-repeat"
            | "background-size" => "background",
            "font"
            | "font-style"
            | "font-variant-numeric"
            | "font-weight"
            | "font-size"
            | "line-height"
            | "font-family" => "font",
            "border"
            | "border-left"
            | "border-top"
            | "border-bottom"
            | "border-right-color"
            | "border-left-color"
            | "border-bottom-color"
            | "border-color"
            | "border-top-color"
            | "border-width"
            | "border-left-width"
            | "border-top-width"
            | "border-bottom-width"
            | "border-style" => "border",
            "border-radius" | "border-top-left-radius" | "border-top-right-radius" => "radius",
            "gap" | "column-gap" => "gap",
            "flex" | "flex-shrink" => "flex",
            "place-items" | "align-items" => "align-items",
            "text-decoration" | "text-decoration-style" => "text-decoration",
            "box-shadow"
            | "box-sizing"
            | "clip-path"
            | "color"
            | "content"
            | "content-visibility"
            | "counter-reset"
            | "cursor"
            | "display"
            | "fill"
            | "filter"
            | "flex-direction"
            | "flex-wrap"
            | "float"
            | "forced-color-adjust"
            | "grid-column"
            | "grid-template-columns"
            | "grid-template-rows"
            | "height"
            | "justify-content"
            | "letter-spacing"
            | "list-style"
            | "max-height"
            | "max-width"
            | "min-height"
            | "min-width"
            | "mix-blend-mode"
            | "object-fit"
            | "opacity"
            | "outline"
            | "outline-offset"
            | "overflow-wrap"
            | "pointer-events"
            | "position"
            | "position-anchor"
            | "position-area"
            | "position-try-fallbacks"
            | "scroll-margin-top"
            | "scrollbar-width"
            | "stroke"
            | "stroke-width"
            | "text-align"
            | "text-box-edge"
            | "text-box-trim"
            | "text-overflow"
            | "text-shadow"
            | "text-transform"
            | "text-underline-offset"
            | "touch-action"
            | "transform"
            | "transition"
            | "user-select"
            | "vector-effect"
            | "vertical-align"
            | "visibility"
            | "width"
            | "z-index" => name,
            _ => return None,
        };
        Some((group, name))
    }
    fn conflicts((a, x): (&str, &str), (b, y): (&str, &str)) -> bool {
        if a != b || (a == "inset" && x != "inset" && y != "inset" && x != y) {
            return false;
        }
        // Disjoint longhands within otherwise overlapping families.
        let pair = if x < y { (x, y) } else { (y, x) };
        !matches!(
            pair,
            ("background-position", "background-repeat")
                | ("background-repeat", "background-size")
                | ("border-left-width", "border-right-color")
                | ("border-style", "border-width")
                | ("font-size", "font-style" | "font-weight")
        )
    }
    let mut touched = vec![false; blocks.len()];
    for &(block, from, to) in moves {
        let fields = blocks.get_mut(block).ok_or_else(error)?;
        if from >= to || to >= fields.len() {
            return Err(error());
        }
        let key = family(&css[fields[from].clone()]).ok_or_else(error)?;
        for other in &fields[from + 1..=to] {
            if conflicts(key, family(&css[other.clone()]).ok_or_else(error)?) {
                return Err(error());
            }
        }
        fields[from..=to].rotate_left(1);
        touched[block] = true;
    }
    for (fields, changed) in blocks.into_iter().zip(touched) {
        if !changed {
            continue;
        }
        let start = fields.iter().map(|r| r.start).min().unwrap();
        let end = fields.iter().map(|r| r.end).max().unwrap();
        let replacement = fields.iter().map(|r| &css[r.clone()]).collect::<Vec<_>>().join(";");
        css.replace_range(start..end, &replacement);
    }
    Ok(())
}

#[test]
fn move_independent_declarations_only() {
    let mut css = String::from(r#"a{content:";";color:red}b{width:1px}"#);
    reorder(&mut css, &[(0, 0, 1)]).unwrap();
    assert_eq!(css, r#"a{color:red;content:";"}b{width:1px}"#);
    for text in [
        "a{margin:0;margin-left:1px}",
        "a{color:red;color:blue}",
        "a{--a:1;color:red}",
    ] {
        let mut invalid = text.to_owned();
        assert!(reorder(&mut invalid, &[(0, 0, 1)]).is_err());
        assert_eq!(invalid, text);
    }
    assert!(reorder(&mut css, &[(0, 0, 1), (1, 0, 1)]).is_err());
    assert_eq!(css, r#"a{color:red;content:";"}b{width:1px}"#);
}

#[test]
fn dictionary_layout_respects_literals_and_selector_arguments() {
    let options = Options { dictionary: true, ..Default::default() };
    let css = r#"a:nth-child(1),b:nth-child(even){content:"nth-child(1) 50% red";color-scheme:only light;--xp-transition-demo:120ms}"#;
    assert_eq!(
        minify(css, &options).unwrap(),
        r#"a:first-child,b:nth-child(2n){content:"nth-child(1) 50% red";color-scheme:light only;--xp-transition-demo:.12s}"#
    );
    assert!(minify(css, &Default::default()).unwrap().contains("nth-child(1),"));
}

#[test]
fn dictionary_moves_reject_overlapping_properties() {
    let mut css = "a{font-size:12px;font-weight:bold}".to_string();
    reorder(&mut css, &[(0, 0, 1)]).unwrap();
    assert_eq!(css, "a{font-weight:bold;font-size:12px}");
    for text in [
        "a{font:bold 12px serif;font-size:10px}",
        "a{border-color:red;border-left-color:blue}",
        "a{top:2px;inset:0}",
        "a{background:red;background-image:none}",
        "a{background-clip:text;-webkit-background-clip:text}",
    ] {
        let mut css = text.to_owned();
        assert!(reorder(&mut css, &[(0, 0, 1)]).is_err());
        assert_eq!(css, text);
    }
}
