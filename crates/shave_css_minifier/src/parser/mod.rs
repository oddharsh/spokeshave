//! Tokenizer and parser for the site's CSS dialect. Splits into its own crate,
//! `shave_css_parser`, once a second consumer needs it.
//!
//! The tree is shallow because the dialect is: style rules hold declarations
//! only (no nesting), and the only at-rules are the ones the site writes.
//!
//! `parse_indexed` keeps a single flat `Vec<Token>` and stores every prelude
//! and declaration value as a `(start, end)` token index range, avoiding
//! thousands of per-declaration heap `Vec` allocations.

pub mod tokenizer;

use std::ops::Range;

use shave_diagnostics::Diagnostic;
pub use tokenizer::{Kind, Token};

#[derive(Clone, Debug, PartialEq)]
pub struct Declaration<'a> {
    pub name: &'a str,
    /// Value tokens with outer whitespace and `!important` removed.
    pub value: Vec<Token<'a>>,
    /// The value's source text, trimmed the same way.
    pub raw: &'a str,
    pub important: bool,
    pub start: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rule<'a> {
    Style {
        prelude: Vec<Token<'a>>,
        declarations: Vec<Declaration<'a>>,
        nested: Vec<Rule<'a>>,
    },
    /// `@media`, `@supports`, `@container`, `@scope` and `@starting-style`: a prelude and child rules.
    Group {
        name: &'a str,
        prelude: Vec<Token<'a>>,
        rules: Vec<Rule<'a>>,
    },
    Keyframes {
        name: Token<'a>,
        frames: Vec<(Vec<Token<'a>>, Vec<Declaration<'a>>)>,
    },
    Property {
        name: Token<'a>,
        declarations: Vec<Declaration<'a>>,
    },
    /// `@counter-style <name> { ... }`: a named descriptor block.
    CounterStyle {
        name: Token<'a>,
        declarations: Vec<Declaration<'a>>,
    },
    /// `@view-transition`: an empty-prelude at-rule holding descriptors.
    Descriptors {
        name: &'a str,
        declarations: Vec<Declaration<'a>>,
    },
}

// ── Zero-allocation indexed representation (used by minify) ─────────────────

#[derive(Clone, Copy, Debug)]
pub(crate) struct TokRange {
    pub start: u32,
    pub end: u32,
}

impl TokRange {
    #[inline]
    pub fn as_range(self) -> Range<usize> {
        self.start as usize..self.end as usize
    }

    #[inline]
    pub fn is_empty(self) -> bool {
        self.start == self.end
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct IndexedDecl<'a> {
    pub name: &'a str,
    pub value: TokRange,
    pub raw: &'a str,
    pub important: bool,
    pub start: u32,
}

#[derive(Clone, Debug)]
pub(crate) enum IndexedRule<'a> {
    Style { prelude: TokRange, declarations: Vec<IndexedDecl<'a>>, nested: Vec<IndexedRule<'a>> },
    Group { name: &'a str, prelude: TokRange, rules: Vec<IndexedRule<'a>> },
    Keyframes { name: Token<'a>, frames: Vec<(TokRange, Vec<IndexedDecl<'a>>)> },
    Property { name: Token<'a>, declarations: Vec<IndexedDecl<'a>> },
    CounterStyle { name: Token<'a>, declarations: Vec<IndexedDecl<'a>> },
    Descriptors { name: &'a str, declarations: Vec<IndexedDecl<'a>> },
}

pub(crate) struct IndexedSheet<'a> {
    pub tokens: Vec<Token<'a>>,
    pub rules: Vec<IndexedRule<'a>>,
}

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<Token<'a>>,
    at: usize,
}

#[cold]
fn refuse(message: impl Into<String>, token: Option<&Token>) -> Diagnostic {
    match token {
        Some(t) => Diagnostic::new(message, t.start, t.end),
        None => Diagnostic::new(message, 0, 0),
    }
}

impl<'a> Parser<'a> {
    #[inline]
    fn peek(&self) -> Option<&Token<'a>> {
        self.tokens.get(self.at)
    }

    #[inline]
    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(|t| t.is(Kind::Whitespace)) {
            self.at += 1;
        }
    }

    /// Rules until a `}` (consumed) or, at the top level, the end.
    fn rules(&mut self, top: bool) -> Result<Vec<IndexedRule<'a>>, Diagnostic> {
        let mut rules = Vec::new();
        loop {
            self.skip_whitespace();
            let Some(token) = self.peek().copied() else {
                return if top { Ok(rules) } else { Err(refuse("block never closed", None)) };
            };
            match token.kind {
                Kind::RightBrace if !top => {
                    self.at += 1;
                    return Ok(rules);
                }
                Kind::AtKeyword => rules.push(self.at_rule()?),
                _ => {
                    let prelude = self.prelude()?;
                    let (declarations, nested) = self.style_block()?;
                    rules.push(IndexedRule::Style { prelude, declarations, nested });
                }
            }
        }
    }

    /// Tokens up to the next `{` (consumed), trimmed of outer whitespace.
    fn prelude(&mut self) -> Result<TokRange, Diagnostic> {
        let mut start = self.at;
        let mut depth = 0u32;
        while let Some(token) = self.peek().copied() {
            self.at += 1;
            match token.kind {
                Kind::LeftBrace if depth == 0 => {
                    let mut end = self.at - 1;
                    while end > start && self.tokens[end - 1].is(Kind::Whitespace) {
                        end -= 1;
                    }
                    while start < end && self.tokens[start].is(Kind::Whitespace) {
                        start += 1;
                    }
                    return Ok(TokRange { start: start as u32, end: end as u32 });
                }
                Kind::Function | Kind::LeftParen | Kind::LeftBracket => depth += 1,
                Kind::RightParen | Kind::RightBracket => {
                    depth = depth.checked_sub(1).ok_or_else(|| refuse("unbalanced bracket in a prelude", Some(&token)))?;
                }
                Kind::Semicolon | Kind::RightBrace | Kind::LeftBrace => {
                    return Err(refuse("statement at-rule or stray brace in a prelude", Some(&token)));
                }
                _ => {}
            }
        }
        Err(refuse("prelude never opens a block", None))
    }

    fn at_rule(&mut self) -> Result<IndexedRule<'a>, Diagnostic> {
        let at = self.tokens[self.at];
        self.at += 1;
        let name = at.text;
        let prelude = self.prelude()?;
        match name {
            "media" | "supports" | "starting-style" | "container" | "scope" => {
                let bad_prelude = match name {
                    "starting-style" => !prelude.is_empty(),
                    "scope" => false,
                    _ => prelude.is_empty(),
                };
                if bad_prelude {
                    return Err(refuse(format!("@{name} with an unexpected prelude"), Some(&at)));
                }
                let rules = self.rules(false)?;
                Ok(IndexedRule::Group { name, prelude, rules })
            }
            "view-transition" => {
                if !prelude.is_empty() {
                    return Err(refuse(format!("@{name} with an unexpected prelude"), Some(&at)));
                }
                Ok(IndexedRule::Descriptors { name, declarations: self.declarations()? })
            }
            "keyframes" | "property" | "counter-style" => {
                let slice = &self.tokens[prelude.as_range()];
                let [ident] = *slice else {
                    return Err(refuse(format!("@{name} prelude is not one ident"), Some(&at)));
                };
                if !ident.is(Kind::Ident) {
                    return Err(refuse(format!("@{name} prelude is not one ident"), Some(&ident)));
                }
                if name == "property" {
                    return Ok(IndexedRule::Property { name: ident, declarations: self.declarations()? });
                }
                if name == "counter-style" {
                    return Ok(IndexedRule::CounterStyle { name: ident, declarations: self.declarations()? });
                }
                let mut frames = Vec::new();
                loop {
                    self.skip_whitespace();
                    match self.peek() {
                        Some(t) if t.is(Kind::RightBrace) => {
                            self.at += 1;
                            return Ok(IndexedRule::Keyframes { name: ident, frames });
                        }
                        Some(_) => {
                            let selector = self.prelude()?;
                            frames.push((selector, self.declarations()?));
                        }
                        None => return Err(refuse("@keyframes never closed", Some(&at))),
                    }
                }
            }
            _ => Err(refuse(format!("unknown at-rule @{name}"), Some(&at))),
        }
    }

    /// True when the upcoming tokens before `;` or `}` open a nested `{` block.
    fn starts_nested_rule(&self) -> bool {
        let mut i = self.at;
        let mut depth = 0u32;
        while let Some(t) = self.tokens.get(i) {
            match t.kind {
                Kind::LeftBrace if depth == 0 => return true,
                Kind::Semicolon | Kind::RightBrace if depth == 0 => return false,
                Kind::Function | Kind::LeftParen | Kind::LeftBracket => depth += 1,
                Kind::RightParen | Kind::RightBracket => depth = depth.saturating_sub(1),
                _ => {}
            }
            i += 1;
        }
        false
    }

    /// Declarations and optional CSS-nested child rules up to the closing `}`.
    fn style_block(&mut self) -> Result<(Vec<IndexedDecl<'a>>, Vec<IndexedRule<'a>>), Diagnostic> {
        let mut declarations = Vec::new();
        let mut nested = Vec::new();
        loop {
            self.skip_whitespace();
            let Some(token) = self.peek().copied() else {
                return Err(refuse("declaration block never closed", None));
            };
            match token.kind {
                Kind::Semicolon => {
                    self.at += 1;
                    continue;
                }
                Kind::RightBrace => {
                    self.at += 1;
                    return Ok((declarations, nested));
                }
                Kind::AtKeyword => {
                    nested.push(self.at_rule()?);
                    continue;
                }
                _ if self.starts_nested_rule() => {
                    let prelude = self.prelude()?;
                    let (decls, child_nested) = self.style_block()?;
                    nested.push(IndexedRule::Style { prelude, declarations: decls, nested: child_nested });
                    continue;
                }
                _ => {}
            }
            if !nested.is_empty() {
                return Err(refuse("declaration after nested rule", Some(&token)));
            }
            declarations.push(self.one_declaration()?);
        }
    }

    /// Declarations up to the `}` (consumed) that closes the block.
    fn declarations(&mut self) -> Result<Vec<IndexedDecl<'a>>, Diagnostic> {
        let mut declarations = Vec::new();
        loop {
            self.skip_whitespace();
            let Some(token) = self.peek().copied() else {
                return Err(refuse("declaration block never closed", None));
            };
            match token.kind {
                Kind::Semicolon => {
                    self.at += 1;
                    continue;
                }
                Kind::RightBrace => {
                    self.at += 1;
                    return Ok(declarations);
                }
                _ => {}
            }
            declarations.push(self.one_declaration()?);
        }
    }

    fn one_declaration(&mut self) -> Result<IndexedDecl<'a>, Diagnostic> {
        let token = self.tokens[self.at];
        self.at += 1;
        if token.kind != Kind::Ident {
            return Err(refuse("nested rule or stray token in a declaration block", Some(&token)));
        }
        self.skip_whitespace();
        if !self.peek().is_some_and(|t| t.is(Kind::Colon)) {
            return Err(refuse("declaration without a colon", Some(&token)));
        }
        self.at += 1;
        let mut val_start = self.at;
        let mut depth = 0u32;
        while let Some(t) = self.peek().copied() {
            match t.kind {
                Kind::Semicolon | Kind::RightBrace if depth == 0 => break,
                Kind::LeftBrace | Kind::RightBrace => {
                    return Err(refuse("brace inside a declaration value", Some(&t)));
                }
                Kind::Function | Kind::LeftParen | Kind::LeftBracket => depth += 1,
                Kind::RightParen | Kind::RightBracket => {
                    depth = depth.checked_sub(1).ok_or_else(|| refuse("unbalanced bracket in a value", Some(&t)))?;
                }
                _ => {}
            }
            self.at += 1;
        }
        let mut val_end = self.at;
        while val_end > val_start && self.tokens[val_end - 1].is(Kind::Whitespace) {
            val_end -= 1;
        }
        while val_start < val_end && self.tokens[val_start].is(Kind::Whitespace) {
            val_start += 1;
        }
        let mut important = false;
        if val_end > val_start && self.tokens[val_end - 1].is_ident("important") {
            let mut bang = val_end - 1;
            while bang > val_start && self.tokens[bang - 1].is(Kind::Whitespace) {
                bang -= 1;
            }
            if bang == val_start || !self.tokens[bang - 1].is_delim('!') {
                return Err(refuse("`important` without `!`", Some(&token)));
            }
            val_end = bang - 1;
            while val_end > val_start && self.tokens[val_end - 1].is(Kind::Whitespace) {
                val_end -= 1;
            }
            important = true;
        }
        let slice = &self.tokens[val_start..val_end];
        if slice.iter().any(|t| t.is_delim('!')) {
            return Err(refuse("stray `!` in a value", Some(&token)));
        }
        let (Some(first), Some(last)) = (slice.first(), slice.last()) else {
            return Err(refuse("empty declaration value", Some(&token)));
        };
        let raw = &self.source[first.start as usize..last.end as usize];
        Ok(IndexedDecl { name: token.text, value: TokRange { start: val_start as u32, end: val_end as u32 }, raw, important, start: token.start })
    }
}

pub(crate) fn parse_indexed(source: &str) -> Result<IndexedSheet<'_>, Diagnostic> {
    let tokens = tokenizer::tokenize(source)?;
    let mut parser = Parser { source, tokens, at: 0 };
    let rules = parser.rules(true)?;
    Ok(IndexedSheet { tokens: parser.tokens, rules })
}

fn materialize_decls<'a>(tokens: &[Token<'a>], decls: Vec<IndexedDecl<'a>>) -> Vec<Declaration<'a>> {
    decls
        .into_iter()
        .map(|d| Declaration { name: d.name, value: tokens[d.value.as_range()].to_vec(), raw: d.raw, important: d.important, start: d.start })
        .collect()
}

fn materialize_rules<'a>(tokens: &[Token<'a>], rules: Vec<IndexedRule<'a>>) -> Vec<Rule<'a>> {
    rules
        .into_iter()
        .map(|r| match r {
            IndexedRule::Style { prelude, declarations, nested } => Rule::Style {
                prelude: tokens[prelude.as_range()].to_vec(),
                declarations: materialize_decls(tokens, declarations),
                nested: materialize_rules(tokens, nested),
            },
            IndexedRule::Group { name, prelude, rules } => {
                Rule::Group { name, prelude: tokens[prelude.as_range()].to_vec(), rules: materialize_rules(tokens, rules) }
            }
            IndexedRule::Keyframes { name, frames } => Rule::Keyframes {
                name,
                frames: frames.into_iter().map(|(sel, decls)| (tokens[sel.as_range()].to_vec(), materialize_decls(tokens, decls))).collect(),
            },
            IndexedRule::Property { name, declarations } => Rule::Property { name, declarations: materialize_decls(tokens, declarations) },
            IndexedRule::CounterStyle { name, declarations } => Rule::CounterStyle { name, declarations: materialize_decls(tokens, declarations) },
            IndexedRule::Descriptors { name, declarations } => Rule::Descriptors { name, declarations: materialize_decls(tokens, declarations) },
        })
        .collect()
}

pub fn parse(source: &str) -> Result<Vec<Rule<'_>>, Diagnostic> {
    let sheet = parse_indexed(source)?;
    Ok(materialize_rules(&sheet.tokens, sheet.rules))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals() {
        assert_eq!(parse("@import 'a.css';").unwrap_err().message, "statement at-rule or stray brace in a prelude");
        assert_eq!(parse("@font-face{src:x}").unwrap_err().message, "unknown at-rule @font-face");
        assert_eq!(parse(".a{color}").unwrap_err().message, "declaration without a colon");
        assert_eq!(parse(".a{123}").unwrap_err().message, "nested rule or stray token in a declaration block");
        assert_eq!(parse(".a{color:red").unwrap_err().message, "declaration block never closed");
    }

    #[test]
    fn important_and_raw() {
        let rules = parse(".a{ --x : 1px  2px ; color: red ! important }").unwrap();
        let Rule::Style { declarations, .. } = &rules[0] else { panic!() };
        assert_eq!(declarations[0].raw, "1px  2px");
        assert!(!declarations[0].important);
        assert_eq!(declarations[1].raw, "red");
        assert!(declarations[1].important);
    }
}
