//! Print the parsed tree: selectors, conditions, blocks and rule merging.
//! Values live in value.rs and shorthand folding in fold.rs.

use shave_diagnostics::Diagnostic;

use crate::fold::{Printed, fold};
use crate::parser::{Declaration, Kind, Rule, Token};
use crate::value::{self, Context, Piece, join, number, piece};

fn is_ident(text: &str) -> bool {
    let b = text.as_bytes();
    let start = |c: u8| c.is_ascii_alphabetic() || c == b'_' || c >= 0x80;
    let rest = b
        .iter()
        .all(|&c| start(c) || c.is_ascii_digit() || c == b'-');
    let first = match b {
        [b'-', c, ..] => start(*c),
        [c, ..] => start(*c),
        [] => false,
    };
    rest && first
}

fn selector(tokens: &[Token], out: &mut String, dictionary: bool) {
    let mut pieces: Vec<Piece> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        i += 1;
        if dictionary
            && t.kind == Kind::Function
            && t.text == "nth-child"
            && i >= 2
            && tokens[i - 2].kind == Kind::Colon
            && tokens
                .get(i + 1)
                .is_some_and(|p| p.kind == Kind::RightParen)
        {
            let arg = &tokens[i];
            if arg.is_ident("even") || (arg.kind == Kind::Number && arg.text == "1") {
                pieces.push(Piece::new(
                    Kind::Ident,
                    if arg.is_ident("even") {
                        "nth-child(2n)"
                    } else {
                        "first-child"
                    },
                ));
                i += 2;
                continue;
            }
        }
        // `::before` and its three CSS 2 siblings print with one colon
        if t.kind == Kind::Colon
            && tokens.get(i).is_some_and(|n| n.kind == Kind::Colon)
            && tokens.get(i + 1).is_some_and(|n| {
                n.kind == Kind::Ident
                    && matches!(n.text, "before" | "after" | "first-line" | "first-letter")
            })
        {
            continue;
        }
        if t.kind == Kind::LeftBracket {
            // attribute selector: no inner spaces, an ident value goes unquoted
            pieces.push(piece(t));
            while i < tokens.len() && tokens[i].kind != Kind::RightBracket {
                let a = &tokens[i];
                i += 1;
                match a.kind {
                    Kind::Whitespace => {}
                    Kind::String if is_ident(a.text) => {
                        pieces.push(Piece::new(Kind::Ident, a.text))
                    }
                    _ => pieces.push(piece(a)),
                }
            }
            continue;
        }
        pieces.push(piece(t));
    }
    // whitespace is the descendant combinator, so it goes only beside another
    join(&pieces, out, |p| {
        p.kind == Kind::Comma || p.is_delim('>') || p.is_delim('+') || p.is_delim('~')
    });
}

pub(crate) struct CustomMedia<'o> {
    pub name: &'o str,
    pub query: Vec<Token<'o>>,
}

/// A media or supports prelude. In `@media` (`media` is `Some`), `(--name)`
/// expands to its definition and a `min-`/`max-` feature becomes a range
/// (`(width>=1024px)`). In `@supports`, a `selector()` argument prints as a
/// selector, so its descendant spaces survive.
fn condition(
    tokens: &[Token],
    media: Option<&[CustomMedia]>,
    out: &mut String,
) -> Result<(), Diagnostic> {
    let mut pieces: Vec<Piece> = Vec::with_capacity(tokens.len());
    let significant = |from: usize| {
        tokens[from..]
            .iter()
            .position(|t| t.kind != Kind::Whitespace)
            .map(|p| from + p)
    };
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        i += 1;
        if media.is_none() && t.kind == Kind::Function && t.text == "selector" {
            let close = value::matching_close(tokens, i - 1);
            let mut text = String::from("selector(");
            selector(&tokens[i..close], &mut text, false);
            text.push(')');
            pieces.push(Piece::new(Kind::Ident, text));
            i = close + 1;
            continue;
        }
        if let (Some(media), Kind::LeftParen) = (media, t.kind)
            && let Some(n) = significant(i).filter(|&n| tokens[n].kind == Kind::Ident)
        {
            let ident = tokens[n].text;
            if ident.starts_with("--") {
                let close = significant(n + 1).filter(|&c| tokens[c].kind == Kind::RightParen);
                let (Some(close), Some(definition)) =
                    (close, media.iter().find(|m| m.name == ident))
                else {
                    return Err(Diagnostic::new(
                        format!("custom media {ident} is not defined"),
                        tokens[n].start,
                        tokens[n].end,
                    ));
                };
                pieces.extend(definition.query.iter().map(piece));
                i = close + 1;
                continue;
            }
            let range = match ident {
                "min-width" => Some(("width", ">=")),
                "max-width" => Some(("width", "<=")),
                "min-height" => Some(("height", ">=")),
                "max-height" => Some(("height", "<=")),
                _ => None,
            };
            if let (Some((feature, op)), Some(colon)) = (
                range,
                significant(n + 1).filter(|&c| tokens[c].kind == Kind::Colon),
            ) {
                pieces.push(piece(t));
                pieces.push(Piece::new(Kind::Ident, feature));
                pieces.push(Piece::new(Kind::Delim, op));
                i = colon + 1;
                continue;
            }
        }
        pieces.push(piece(t));
    }
    // `and`, `or` and `not` keep their spaces: `and(` would be a function
    join(&pieces, out, |p| {
        matches!(p.kind, Kind::Comma | Kind::Colon)
            || p.is_delim('<')
            || p.is_delim('>')
            || p.is_delim('=')
    });
    Ok(())
}

fn print_block(
    dictionary: bool,
    declarations: &[Declaration],
    context: impl Fn(&Declaration) -> Context,
    out: &mut String,
) {
    let mut printed: Vec<Printed> = declarations
        .iter()
        .map(|d| {
            let mut v = String::new();
            if dictionary && d.name.starts_with("--") {
                crate::dictionary::custom(d, &mut v);
            } else if d.name.starts_with("--") {
                value::custom(&d.value, &mut v);
            } else {
                value::value(d.name, &d.value, context(d), &mut v);
            }
            Printed {
                name: d.name,
                value: v,
                important: d.important,
                typed: value::is_typed(&d.value),
            }
        })
        .collect();
    fold(&mut printed);
    if dictionary {
        crate::dictionary::layout(&mut printed);
    }
    out.push('{');
    for (i, d) in printed.iter().enumerate() {
        if i > 0 {
            out.push(';');
        }
        out.push_str(d.name);
        out.push(':');
        out.push_str(&d.value);
        if d.important {
            out.push_str("!important");
        }
    }
    out.push('}');
}

/// A style rule printed as its selector and its block, so neighbours can be
/// compared for merging.
struct StyleRule {
    selector: String,
    block: String,
    /// Every pseudo in the selector is one all evergreen engines parse, so
    /// joining it into a list cannot invalidate a neighbour.
    mergeable: bool,
}

/// Pseudo-classes and pseudo-elements every engine the site targets parses.
/// A selector list fails as a whole on one unknown pseudo, so only selectors
/// built from these may join another rule's list.
const KNOWN_PSEUDOS: &[&str] = &[
    "hover",
    "active",
    "focus",
    "focus-visible",
    "focus-within",
    "visited",
    "link",
    "checked",
    "disabled",
    "enabled",
    "first-child",
    "last-child",
    "only-child",
    "nth-child",
    "nth-last-child",
    "nth-of-type",
    "first-of-type",
    "last-of-type",
    "not",
    "is",
    "where",
    "has",
    "before",
    "after",
    "placeholder",
    "root",
    "empty",
    "target",
    "open",
    "popover-open",
    "backdrop",
    "marker",
    "selection",
    "first-line",
    "first-letter",
    "default",
    "required",
    "invalid",
    "valid",
    "indeterminate",
    "read-only",
    "placeholder-shown",
    "modal",
    "lang",
    "any-link",
];

fn mergeable(tokens: &[Token]) -> bool {
    tokens.windows(2).all(|w| {
        !(w[0].kind == Kind::Colon
            && matches!(w[1].kind, Kind::Ident | Kind::Function)
            && !KNOWN_PSEUDOS.contains(&w[1].text))
    })
}

pub(crate) struct Printer<'m, 'a> {
    pub dictionary: bool,
    pub media: &'m [CustomMedia<'a>],
}

impl Printer<'_, '_> {
    pub fn rules(&self, rules: &[Rule], out: &mut String) -> Result<(), Diagnostic> {
        // Only adjacent rules can merge. Emit a rule as soon as its successor differs.
        let mut pending: Option<StyleRule> = None;
        for rule in rules {
            let Rule::Style {
                prelude,
                declarations,
            } = rule
            else {
                flush(&mut pending, out);
                self.rule(rule, out)?;
                continue;
            };
            if declarations.is_empty() {
                continue;
            }
            let mut s = String::new();
            selector(prelude, &mut s, self.dictionary);
            let next = StyleRule {
                selector: s,
                block: String::new(),
                mergeable: mergeable(prelude),
            };
            match pending.as_mut() {
                // same selector, adjacent: one block, declarations in order
                Some(last) if last.selector == next.selector => {
                    last.block.pop();
                    last.block.push(';');
                    let mut b = String::new();
                    print_block(self.dictionary, declarations, |_| Context::Property, &mut b);
                    last.block.push_str(&b[1..]);
                    continue;
                }
                _ => {}
            }
            let mut next = next;
            print_block(
                self.dictionary,
                declarations,
                |_| Context::Property,
                &mut next.block,
            );
            match pending.as_mut() {
                // same block, adjacent: one selector list
                Some(last) if last.block == next.block && last.mergeable && next.mergeable => {
                    last.selector.push(',');
                    last.selector.push_str(&next.selector);
                }
                _ => {
                    flush(&mut pending, out);
                    pending = Some(next);
                }
            }
        }
        flush(&mut pending, out);
        Ok(())
    }

    fn rule(&self, rule: &Rule, out: &mut String) -> Result<(), Diagnostic> {
        match rule {
            Rule::Style { .. } => unreachable!("style rules print through rules()"),
            Rule::Group {
                name,
                prelude,
                rules,
            } => {
                let mut inner = String::new();
                self.rules(rules, &mut inner)?;
                if inner.is_empty() {
                    return Ok(());
                }
                out.push('@');
                out.push_str(name);
                if !prelude.is_empty() {
                    out.push(' ');
                    condition(prelude, (*name == "media").then_some(self.media), out)?;
                }
                out.push('{');
                out.push_str(&inner);
                out.push('}');
            }
            Rule::Keyframes { name, frames } => {
                out.push_str("@keyframes ");
                out.push_str(name.text);
                out.push('{');
                for (selector, declarations) in frames {
                    let pieces: Vec<Piece> = selector
                        .iter()
                        .map(|t| match t.kind {
                            Kind::Ident if t.text == "from" => Piece::new(Kind::Percentage, "0%"),
                            Kind::Percentage if number(t.text) == "100" => {
                                Piece::new(Kind::Ident, "to")
                            }
                            _ => piece(t),
                        })
                        .collect();
                    join(&pieces, out, |p| p.kind == Kind::Comma);
                    print_block(self.dictionary, declarations, |_| Context::Property, out);
                }
                out.push('}');
            }
            Rule::Property { name, declarations } => {
                let length = declarations
                    .iter()
                    .any(|d| d.name == "syntax" && d.raw == "\"<length>\"");
                out.push_str("@property ");
                out.push_str(name.text);
                print_block(
                    self.dictionary,
                    declarations,
                    |d| {
                        if length && d.name == "initial-value" {
                            Context::LengthDescriptor
                        } else {
                            Context::Descriptor
                        }
                    },
                    out,
                );
            }
        }
        Ok(())
    }
}

fn flush(pending: &mut Option<StyleRule>, out: &mut String) {
    if let Some(p) = pending.take() {
        out.push_str(&p.selector);
        out.push_str(&p.block);
    }
}
