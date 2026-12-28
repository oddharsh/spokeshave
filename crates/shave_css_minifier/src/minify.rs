//! Print the parsed tree: selectors, conditions, blocks and rule merging.
//! Values live in value.rs and shorthand folding in fold.rs.

use shave_diagnostics::Diagnostic;

use crate::fold::{Printed, fold};
use crate::parser::{IndexedDecl, IndexedRule, Kind, Token};
use crate::value::{self, Context, Piece, join, number, piece};

#[inline]
fn is_ident(text: &str) -> bool {
    let b = text.as_bytes();
    let start = |c: u8| c.is_ascii_alphabetic() || c == b'_' || c >= 0x80;
    let rest = b.iter().all(|&c| start(c) || c.is_ascii_digit() || c == b'-');
    let first = match b {
        [b'-', c, ..] => start(*c),
        [c, ..] => start(*c),
        [] => false,
    };
    rest && first
}

fn selector<'a>(tokens: &[Token<'a>], pieces: &mut Vec<Piece<'a>>, out: &mut String) {
    pieces.clear();
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        i += 1;
        // `::before` and its three CSS 2 siblings print with one colon
        if t.kind == Kind::Colon
            && tokens.get(i).is_some_and(|n| n.kind == Kind::Colon)
            && tokens.get(i + 1).is_some_and(|n| n.kind == Kind::Ident && matches!(n.text, "before" | "after" | "first-line" | "first-letter"))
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
                    Kind::String if is_ident(a.text) => pieces.push(Piece::new(Kind::Ident, a.text)),
                    _ => pieces.push(piece(a)),
                }
            }
            continue;
        }
        if t.kind == Kind::Number
            && t.text.starts_with('+')
            && pieces.iter().rev().find(|p| p.kind != Kind::Whitespace).is_some_and(|p| matches!(p.kind, Kind::Ident | Kind::Dimension))
        {
            // Keep `+` in `An+B` (`:nth-child(n+13)` -> `n+13`, never `n13`).
            pieces.push(Piece::new(Kind::Number, format!("+{}", number(t.text))));
            continue;
        }
        pieces.push(piece(t));
    }
    // whitespace is the descendant combinator, so it goes only beside another
    join(pieces, out, |p| p.kind == Kind::Comma || p.is_delim('>') || p.is_delim('+') || p.is_delim('~'));
}

pub(crate) struct CustomMedia<'o> {
    pub name: &'o str,
    pub query: Vec<Token<'o>>,
}

/// A media, container or supports prelude. In `@media` (`media` is `Some`),
/// `(--name)` expands to its definition. In `@media` and `@container`
/// (`ranges` is true), `min-`/`max-` features become ranges (`(width>=1024px)`).
/// In `@supports`, a `selector()` argument prints as a selector, so its
/// descendant spaces survive.
fn condition<'a>(tokens: &[Token<'a>], media: Option<&[CustomMedia<'a>]>, ranges: bool, out: &mut String) -> Result<(), Diagnostic> {
    let mut pieces: Vec<Piece<'a>> = Vec::with_capacity(tokens.len());
    let significant = |from: usize| tokens[from..].iter().position(|t| t.kind != Kind::Whitespace).map(|p| from + p);
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        i += 1;
        if media.is_none() && !ranges && t.kind == Kind::Function && t.text == "selector" {
            let close = value::matching_close(tokens, i - 1);
            let mut text = String::from("selector(");
            let mut sel_scratch = Vec::with_capacity(close - i);
            selector(&tokens[i..close], &mut sel_scratch, &mut text);
            text.push(')');
            pieces.push(Piece::new(Kind::Ident, text));
            i = close + 1;
            continue;
        }
        if t.kind == Kind::LeftParen
            && let Some(n) = significant(i).filter(|&n| tokens[n].kind == Kind::Ident)
        {
            let ident = tokens[n].text;
            if let Some(media) = media
                && ident.starts_with("--")
            {
                let close = significant(n + 1).filter(|&c| tokens[c].kind == Kind::RightParen);
                let (Some(close), Some(definition)) = (close, media.iter().find(|m| m.name == ident)) else {
                    return Err(Diagnostic::new(format!("custom media {ident} is not defined"), tokens[n].start, tokens[n].end));
                };
                pieces.extend(definition.query.iter().map(piece));
                i = close + 1;
                continue;
            }
            if ranges {
                let range = match ident {
                    "min-width" => Some(("width", ">=")),
                    "max-width" => Some(("width", "<=")),
                    "min-height" => Some(("height", ">=")),
                    "max-height" => Some(("height", "<=")),
                    _ => None,
                };
                if let (Some((feature, op)), Some(colon)) = (range, significant(n + 1).filter(|&c| tokens[c].kind == Kind::Colon)) {
                    pieces.push(piece(t));
                    pieces.push(Piece::new(Kind::Ident, feature));
                    pieces.push(Piece::new(Kind::Delim, op));
                    i = colon + 1;
                    continue;
                }
            }
        }
        pieces.push(piece(t));
    }
    // `and`, `or` and `not` keep their spaces: `and(` would be a function
    join(&pieces, out, |p| matches!(p.kind, Kind::Comma | Kind::Colon) || p.is_delim('<') || p.is_delim('>') || p.is_delim('='));
    Ok(())
}

/// A `@scope` prelude: parenthesized selector lists separated by `to`.
fn scope_prelude<'a>(tokens: &[Token<'a>], out: &mut String) {
    let mut pieces: Vec<Piece<'a>> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        i += 1;
        if t.kind == Kind::LeftParen {
            let close = value::matching_close(tokens, i - 1);
            let mut text = String::from("(");
            let mut sel_scratch = Vec::with_capacity(close - i);
            selector(&tokens[i..close], &mut sel_scratch, &mut text);
            text.push(')');
            pieces.push(Piece::new(Kind::Ident, text));
            i = close + 1;
            continue;
        }
        pieces.push(piece(t));
    }
    join(&pieces, out, |_| false);
}

/// A style rule printed as its selector and its block, so neighbours can be
/// compared for merging.
struct StyleRule {
    selector: String,
    block: String,
    mergeable: bool,
}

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
    tokens.windows(2).all(|w| !(w[0].kind == Kind::Colon && matches!(w[1].kind, Kind::Ident | Kind::Function) && !KNOWN_PSEUDOS.contains(&w[1].text)))
}

pub(crate) struct Printer<'m, 'a> {
    pub tokens: &'m [Token<'a>],
    pub media: &'m [CustomMedia<'a>],
    pub beyond_lightning: bool,
    pub pieces: Vec<Piece<'a>>,
}

impl<'m, 'a> Printer<'m, 'a> {
    fn print_block(&mut self, declarations: &[IndexedDecl<'a>], context: impl Fn(&IndexedDecl<'a>) -> Context, out: &mut String) {
        let mut printed: Vec<Printed<'a>> = Vec::with_capacity(declarations.len());
        for d in declarations {
            let val_tokens = &self.tokens[d.value.as_range()];
            let mut v = String::with_capacity(d.raw.len());
            if d.name.starts_with("--") {
                value::custom(val_tokens, &mut self.pieces, &mut v);
            } else {
                value::value(d.name, val_tokens, context(d), self.beyond_lightning, &mut self.pieces, &mut v);
            }
            printed.push(Printed { name: d.name, value: v, important: d.important, typed: value::is_typed(val_tokens) });
        }
        if printed.len() > 1 {
            fold(&mut printed);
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

    pub fn rules(&mut self, rules: &[IndexedRule<'a>], out: &mut String) -> Result<(), Diagnostic> {
        let mut pending: Vec<StyleRule> = Vec::new();
        for rule in rules {
            let IndexedRule::Style { prelude, declarations, nested } = rule else {
                flush(&mut pending, out);
                self.rule(rule, out)?;
                continue;
            };
            if declarations.is_empty() && nested.is_empty() {
                continue;
            }
            let prelude_tokens = &self.tokens[prelude.as_range()];
            let mut s = String::with_capacity(prelude_tokens.len() * 4);
            selector(prelude_tokens, &mut self.pieces, &mut s);
            if !nested.is_empty() {
                flush(&mut pending, out);
                let mut inner = String::new();
                self.rules(nested, &mut inner)?;
                if declarations.is_empty() && inner.is_empty() {
                    continue;
                }
                out.push_str(&s);
                if declarations.is_empty() {
                    out.push('{');
                    out.push_str(&inner);
                    out.push('}');
                } else {
                    self.print_block(declarations, |_| Context::Property, out);
                    if !inner.is_empty() {
                        out.pop();
                        out.push(';');
                        out.push_str(&inner);
                        out.push('}');
                    }
                }
                continue;
            }
            let is_mergeable = mergeable(prelude_tokens);
            if let Some(last) = pending.last_mut()
                && last.selector == s
            {
                last.block.pop();
                last.block.push(';');
                let mut b = String::new();
                self.print_block(declarations, |_| Context::Property, &mut b);
                last.block.push_str(&b[1..]);
                continue;
            }
            let mut block = String::with_capacity(declarations.len() * 16);
            self.print_block(declarations, |_| Context::Property, &mut block);
            if let Some(last) = pending.last_mut()
                && last.block == block
                && last.mergeable
                && is_mergeable
            {
                last.selector.push(',');
                last.selector.push_str(&s);
            } else {
                pending.push(StyleRule { selector: s, block, mergeable: is_mergeable });
            }
        }
        flush(&mut pending, out);
        Ok(())
    }

    fn rule(&mut self, rule: &IndexedRule<'a>, out: &mut String) -> Result<(), Diagnostic> {
        match rule {
            IndexedRule::Style { .. } => unreachable!("style rules print through rules()"),
            IndexedRule::Group { name, prelude, rules } => {
                let mut inner = String::new();
                self.rules(rules, &mut inner)?;
                if inner.is_empty() {
                    return Ok(());
                }
                out.push('@');
                out.push_str(name);
                if !prelude.is_empty() {
                    let mut cond = String::new();
                    if *name == "scope" {
                        scope_prelude(&self.tokens[prelude.as_range()], &mut cond);
                    } else {
                        condition(
                            &self.tokens[prelude.as_range()],
                            (*name == "media").then_some(self.media),
                            matches!(*name, "media" | "container"),
                            &mut cond,
                        )?;
                    }
                    // `@media(width<=520px)` needs no space before `(`; `@media print` does.
                    if !cond.starts_with('(') {
                        out.push(' ');
                    }
                    out.push_str(&cond);
                }
                out.push('{');
                out.push_str(&inner);
                out.push('}');
            }
            IndexedRule::Keyframes { name, frames } => {
                out.push_str("@keyframes ");
                out.push_str(name.text);
                out.push('{');
                for (sel_range, declarations) in frames {
                    let sel_tokens = &self.tokens[sel_range.as_range()];
                    self.pieces.clear();
                    for t in sel_tokens {
                        self.pieces.push(match t.kind {
                            Kind::Ident if t.text == "from" => Piece::new(Kind::Percentage, "0%"),
                            Kind::Percentage if number(t.text) == "100" => Piece::new(Kind::Ident, "to"),
                            _ => piece(t),
                        });
                    }
                    join(&self.pieces, out, |p| p.kind == Kind::Comma);
                    self.print_block(declarations, |_| Context::Property, out);
                }
                out.push('}');
            }
            IndexedRule::Property { name, declarations } => {
                let length = declarations.iter().any(|d| d.name == "syntax" && d.raw == "\"<length>\"");
                out.push_str("@property ");
                out.push_str(name.text);
                self.print_block(
                    declarations,
                    |d| {
                        if length && d.name == "initial-value" { Context::LengthDescriptor } else { Context::Descriptor }
                    },
                    out,
                );
            }
            IndexedRule::CounterStyle { name, declarations } => {
                out.push_str("@counter-style ");
                out.push_str(name.text);
                self.print_block(declarations, |_| Context::Descriptor, out);
            }
            IndexedRule::Descriptors { name, declarations } => {
                out.push('@');
                out.push_str(name);
                self.print_block(declarations, |_| Context::Descriptor, out);
            }
        }
        Ok(())
    }
}

fn flush(pending: &mut Vec<StyleRule>, out: &mut String) {
    for p in pending.drain(..) {
        out.push_str(&p.selector);
        out.push_str(&p.block);
    }
}
