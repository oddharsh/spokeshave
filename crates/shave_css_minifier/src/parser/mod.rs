//! Tokenizer and parser for the site's CSS dialect. Splits into its own crate,
//! `shave_css_parser`, once a second consumer needs it.
//!
//! The tree is shallow because the dialect is: style rules hold declarations
//! only (no nesting), and the only at-rules are the ones the site writes.

pub mod tokenizer;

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
    },
    /// `@media`, `@supports` and `@starting-style`: a prelude and child rules.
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
}

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<Token<'a>>,
    at: usize,
}

fn refuse(message: impl Into<String>, token: Option<&Token>) -> Diagnostic {
    match token {
        Some(t) => Diagnostic::new(message, t.start, t.end),
        None => Diagnostic::new(message, 0, 0),
    }
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token<'a>> {
        self.tokens.get(self.at)
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(|t| t.is(Kind::Whitespace)) {
            self.at += 1;
        }
    }

    /// Rules until a `}` (consumed) or, at the top level, the end.
    fn rules(&mut self, top: bool) -> Result<Vec<Rule<'a>>, Diagnostic> {
        let mut rules = Vec::new();
        loop {
            self.skip_whitespace();
            let Some(token) = self.peek().copied() else {
                return if top {
                    Ok(rules)
                } else {
                    Err(refuse("block never closed", None))
                };
            };
            match token.kind {
                Kind::RightBrace if !top => {
                    self.at += 1;
                    return Ok(rules);
                }
                Kind::AtKeyword => rules.push(self.at_rule()?),
                _ => {
                    let prelude = self.prelude()?;
                    let declarations = self.declarations()?;
                    rules.push(Rule::Style {
                        prelude,
                        declarations,
                    });
                }
            }
        }
    }

    /// Tokens up to the next `{` (consumed), trimmed of whitespace.
    fn prelude(&mut self) -> Result<Vec<Token<'a>>, Diagnostic> {
        let mut prelude = Vec::new();
        let mut depth = 0u32;
        while let Some(token) = self.peek().copied() {
            self.at += 1;
            match token.kind {
                Kind::LeftBrace if depth == 0 => {
                    while prelude
                        .last()
                        .is_some_and(|t: &Token| t.is(Kind::Whitespace))
                    {
                        prelude.pop();
                    }
                    return Ok(prelude);
                }
                Kind::Function | Kind::LeftParen | Kind::LeftBracket => depth += 1,
                Kind::RightParen | Kind::RightBracket => {
                    depth = depth
                        .checked_sub(1)
                        .ok_or_else(|| refuse("unbalanced bracket in a prelude", Some(&token)))?;
                }
                Kind::Semicolon | Kind::RightBrace | Kind::LeftBrace => {
                    return Err(refuse(
                        "statement at-rule or stray brace in a prelude",
                        Some(&token),
                    ));
                }
                _ => {}
            }
            prelude.push(token);
        }
        Err(refuse("prelude never opens a block", None))
    }

    fn at_rule(&mut self) -> Result<Rule<'a>, Diagnostic> {
        let at = self.tokens[self.at];
        self.at += 1;
        let name = at.text;
        let mut prelude = self.prelude()?;
        while prelude.first().is_some_and(|t| t.is(Kind::Whitespace)) {
            prelude.remove(0);
        }
        match name {
            "media" | "supports" | "starting-style" => {
                if (name == "starting-style") != prelude.is_empty() {
                    return Err(refuse(
                        format!("@{name} with an unexpected prelude"),
                        Some(&at),
                    ));
                }
                let rules = self.rules(false)?;
                Ok(Rule::Group {
                    name,
                    prelude,
                    rules,
                })
            }
            "keyframes" | "property" => {
                let [ident] = prelude[..] else {
                    return Err(refuse(
                        format!("@{name} prelude is not one ident"),
                        Some(&at),
                    ));
                };
                if !ident.is(Kind::Ident) {
                    return Err(refuse(
                        format!("@{name} prelude is not one ident"),
                        Some(&ident),
                    ));
                }
                if name == "property" {
                    return Ok(Rule::Property {
                        name: ident,
                        declarations: self.declarations()?,
                    });
                }
                let mut frames = Vec::new();
                loop {
                    self.skip_whitespace();
                    match self.peek() {
                        Some(t) if t.is(Kind::RightBrace) => {
                            self.at += 1;
                            return Ok(Rule::Keyframes {
                                name: ident,
                                frames,
                            });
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

    /// Declarations up to the `}` (consumed) that closes the block.
    fn declarations(&mut self) -> Result<Vec<Declaration<'a>>, Diagnostic> {
        let mut declarations = Vec::new();
        loop {
            self.skip_whitespace();
            let Some(token) = self.peek().copied() else {
                return Err(refuse("declaration block never closed", None));
            };
            self.at += 1;
            match token.kind {
                Kind::Semicolon => continue,
                Kind::RightBrace => return Ok(declarations),
                Kind::Ident => {}
                _ => {
                    return Err(refuse(
                        "nested rule or stray token in a declaration block",
                        Some(&token),
                    ));
                }
            }
            self.skip_whitespace();
            if !self.peek().is_some_and(|t| t.is(Kind::Colon)) {
                return Err(refuse("declaration without a colon", Some(&token)));
            }
            self.at += 1;
            let mut value = Vec::new();
            let mut depth = 0u32;
            while let Some(t) = self.peek().copied() {
                match t.kind {
                    Kind::Semicolon | Kind::RightBrace if depth == 0 => break,
                    Kind::LeftBrace | Kind::RightBrace => {
                        return Err(refuse("brace inside a declaration value", Some(&t)));
                    }
                    Kind::Function | Kind::LeftParen | Kind::LeftBracket => depth += 1,
                    Kind::RightParen | Kind::RightBracket => {
                        depth = depth
                            .checked_sub(1)
                            .ok_or_else(|| refuse("unbalanced bracket in a value", Some(&t)))?;
                    }
                    _ => {}
                }
                value.push(t);
                self.at += 1;
            }
            let trim = |value: &mut Vec<Token<'a>>| {
                while value.last().is_some_and(|t| t.is(Kind::Whitespace)) {
                    value.pop();
                }
                while value.first().is_some_and(|t| t.is(Kind::Whitespace)) {
                    value.remove(0);
                }
            };
            trim(&mut value);
            let mut important = false;
            if value.last().is_some_and(|t| t.is_ident("important")) {
                let mut bang = value.len() - 1;
                while bang > 0 && value[bang - 1].is(Kind::Whitespace) {
                    bang -= 1;
                }
                if bang == 0 || !value[bang - 1].is_delim('!') {
                    return Err(refuse("`important` without `!`", Some(&token)));
                }
                value.truncate(bang - 1);
                trim(&mut value);
                important = true;
            }
            if value.iter().any(|t| t.is_delim('!')) {
                return Err(refuse("stray `!` in a value", Some(&token)));
            }
            let (Some(first), Some(last)) = (value.first(), value.last()) else {
                return Err(refuse("empty declaration value", Some(&token)));
            };
            let raw = &self.source[first.start as usize..last.end as usize];
            declarations.push(Declaration {
                name: token.text,
                value,
                raw,
                important,
                start: token.start,
            });
        }
    }
}

pub fn parse(source: &str) -> Result<Vec<Rule<'_>>, Diagnostic> {
    let tokens = tokenizer::tokenize(source)?;
    let mut parser = Parser {
        source,
        tokens,
        at: 0,
    };
    parser.rules(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals() {
        assert_eq!(
            parse("@import 'a.css';").unwrap_err().message,
            "statement at-rule or stray brace in a prelude"
        );
        assert_eq!(
            parse("@font-face{src:x}").unwrap_err().message,
            "unknown at-rule @font-face"
        );
        assert_eq!(
            parse(".a{b{color:red}}").unwrap_err().message,
            "declaration without a colon"
        );
        assert_eq!(
            parse(".a{&:hover{color:red}}").unwrap_err().message,
            "nested rule or stray token in a declaration block"
        );
        assert_eq!(
            parse(".a{color:red").unwrap_err().message,
            "declaration block never closed"
        );
    }

    #[test]
    fn important_and_raw() {
        let rules = parse(".a{ --x : 1px  2px ; color: red ! important }").unwrap();
        let Rule::Style { declarations, .. } = &rules[0] else {
            panic!()
        };
        assert_eq!(declarations[0].raw, "1px  2px");
        assert!(!declarations[0].important);
        assert_eq!(declarations[1].raw, "red");
        assert!(declarations[1].important);
    }
}
