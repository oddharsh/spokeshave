//! CSS Syntax Level 3 tokenizer, cut to the site's dialect: no escapes, no
//! exponents, no CDO/CDC, no bad strings or bad urls. Each of those is a
//! refusal with the byte offset where it starts.

use shave_diagnostics::Diagnostic;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ident,
    /// `name(`; `text` is the name without the paren.
    Function,
    /// `@name`; `text` is the name without the `@`.
    AtKeyword,
    /// `#name`; `text` is the name without the `#`.
    Hash,
    /// `text` is the contents without quotes.
    String,
    /// Unquoted `url(...)`; `text` is the contents.
    Url,
    Number,
    /// `text` is the number without the `%`.
    Percentage,
    /// `text` is the number; `unit` holds the unit.
    Dimension,
    Whitespace,
    Colon,
    Semicolon,
    Comma,
    LeftBracket,
    RightBracket,
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    Delim,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub unit: &'a str,
    /// Byte offsets of the whole token in the source.
    pub start: u32,
    pub end: u32,
}

impl<'a> Token<'a> {
    pub fn is(&self, kind: Kind) -> bool {
        self.kind == kind
    }

    pub fn is_delim(&self, c: char) -> bool {
        self.kind == Kind::Delim && self.text.starts_with(c)
    }

    pub fn is_ident(&self, name: &str) -> bool {
        self.kind == Kind::Ident && self.text.eq_ignore_ascii_case(name)
    }
}

fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b >= 0x80
}

fn is_name(b: u8) -> bool {
    is_name_start(b) || b.is_ascii_digit() || b == b'-'
}

fn starts_ident(bytes: &[u8], i: usize) -> bool {
    match bytes.get(i) {
        Some(b'-') => matches!(bytes.get(i + 1), Some(&b) if is_name_start(b) || b == b'-'),
        Some(&b) => is_name_start(b),
        None => false,
    }
}

fn starts_number(bytes: &[u8], i: usize) -> bool {
    let digit = |j: usize| bytes.get(j).is_some_and(u8::is_ascii_digit);
    match bytes.get(i) {
        Some(b'+' | b'-') => digit(i + 1) || (bytes.get(i + 1) == Some(&b'.') && digit(i + 2)),
        Some(b'.') => digit(i + 1),
        Some(b) => b.is_ascii_digit(),
        None => false,
    }
}

fn refuse(message: &str, start: usize, end: usize) -> Diagnostic {
    Diagnostic::new(message, start as u32, end as u32)
}

pub fn tokenize(source: &str) -> Result<Vec<Token<'_>>, Diagnostic> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::with_capacity(source.len() / 3);
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let b = bytes[i];
        let mut unit = "";
        let (kind, text_start, text_end) = match b {
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let Some(close) = memchr::memmem::find(&bytes[i + 2..], b"*/") else {
                    return Err(refuse("unterminated comment", i, bytes.len()));
                };
                i += close + 4;
                continue;
            }
            b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' => {
                while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r' | b'\x0c') {
                    i += 1;
                }
                (Kind::Whitespace, start, i)
            }
            b'"' | b'\'' => {
                let mut scan = i + 1;
                let close = loop {
                    let Some(offset) = memchr::memchr3(b, b'\\', b'\n', &bytes[scan..]) else {
                        return Err(refuse("unterminated string", i, bytes.len()));
                    };
                    let hit = scan + offset;
                    match bytes[hit] {
                        c if c == b => break hit,
                        b'\n' => return Err(refuse("escape or newline in a string", hit, hit + 1)),
                        b'\\' => {
                            let Some(&escaped) = bytes.get(hit + 1) else {
                                return Err(refuse("unterminated string", i, bytes.len()));
                            };
                            if matches!(escaped, b'\n' | b'\r' | b'\x0c') {
                                return Err(refuse("escape or newline in a string", hit, hit + 1));
                            }
                            scan = hit + 2;
                        }
                        _ => unreachable!(),
                    }
                };
                i = close + 1;
                (Kind::String, start + 1, close)
            }
            b'\\' => return Err(refuse("escape outside a string", i, i + 1)),
            b'#' if bytes.get(i + 1).is_some_and(|&b| is_name(b)) => {
                i += 1;
                while i < bytes.len() && is_name(bytes[i]) {
                    i += 1;
                }
                (Kind::Hash, start + 1, i)
            }
            b'@' if starts_ident(bytes, i + 1) => {
                i += 1;
                while i < bytes.len() && is_name(bytes[i]) {
                    i += 1;
                }
                (Kind::AtKeyword, start + 1, i)
            }
            b'<' if bytes[i..].starts_with(b"<!--") => return Err(refuse("CDO token", i, i + 4)),
            b'-' if bytes[i..].starts_with(b"-->") => return Err(refuse("CDC token", i, i + 3)),
            _ if starts_number(bytes, i) => {
                if matches!(b, b'+' | b'-') {
                    i += 1;
                }
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let number_end = i;
                if matches!(bytes.get(i), Some(b'e' | b'E'))
                    && (bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
                        || (matches!(bytes.get(i + 1), Some(b'+' | b'-')) && bytes.get(i + 2).is_some_and(u8::is_ascii_digit)))
                {
                    return Err(refuse("number with an exponent", start, i + 1));
                }
                if bytes.get(i) == Some(&b'%') {
                    i += 1;
                    (Kind::Percentage, start, number_end)
                } else if starts_ident(bytes, i) {
                    while i < bytes.len() && is_name(bytes[i]) {
                        i += 1;
                    }
                    unit = &source[number_end..i];
                    (Kind::Dimension, start, number_end)
                } else {
                    (Kind::Number, start, number_end)
                }
            }
            _ if starts_ident(bytes, i) => {
                while i < bytes.len() && is_name(bytes[i]) {
                    i += 1;
                }
                let name_end = i;
                if bytes.get(i) == Some(&b'(') {
                    i += 1;
                    if source[start..name_end].eq_ignore_ascii_case("url") {
                        let mut j = i;
                        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if !matches!(bytes.get(j), Some(b'"' | b'\'')) {
                            let Some(close) = memchr::memchr(b')', &bytes[j..]) else {
                                return Err(refuse("unterminated url()", start, bytes.len()));
                            };
                            let inner = source[j..j + close].trim_end();
                            if inner.bytes().any(|b| matches!(b, b'"' | b'\'' | b'(' | b'\\') || b.is_ascii_whitespace()) {
                                return Err(refuse("bad url()", start, j + close + 1));
                            }
                            i = j + close + 1;
                            tokens.push(Token { kind: Kind::Url, text: inner, unit, start: start as u32, end: i as u32 });
                            continue;
                        }
                    }
                    (Kind::Function, start, name_end)
                } else {
                    (Kind::Ident, start, name_end)
                }
            }
            _ => {
                i += 1;
                let kind = match b {
                    b':' => Kind::Colon,
                    b';' => Kind::Semicolon,
                    b',' => Kind::Comma,
                    b'[' => Kind::LeftBracket,
                    b']' => Kind::RightBracket,
                    b'(' => Kind::LeftParen,
                    b')' => Kind::RightParen,
                    b'{' => Kind::LeftBrace,
                    b'}' => Kind::RightBrace,
                    _ => {
                        // A non-ASCII delim takes its whole code point.
                        while i < bytes.len() && !source.is_char_boundary(i) {
                            i += 1;
                        }
                        Kind::Delim
                    }
                };
                (kind, start, i)
            }
        };
        tokens.push(Token { kind, text: &source[text_start..text_end], unit, start: start as u32, end: i as u32 });
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<(Kind, &str, &str)> {
        tokenize(source).unwrap().into_iter().map(|t| (t.kind, t.text, t.unit)).collect()
    }

    #[test]
    fn numbers_and_dimensions() {
        assert_eq!(
            kinds("-.5px 15.00% +3 1fr"),
            vec![
                (Kind::Dimension, "-.5", "px"),
                (Kind::Whitespace, " ", ""),
                (Kind::Percentage, "15.00", ""),
                (Kind::Whitespace, " ", ""),
                (Kind::Number, "+3", ""),
                (Kind::Whitespace, " ", ""),
                (Kind::Dimension, "1", "fr"),
            ]
        );
    }

    #[test]
    fn idents_functions_urls() {
        assert_eq!(
            kinds("--x var( url(a.png) url('b')"),
            vec![
                (Kind::Ident, "--x", ""),
                (Kind::Whitespace, " ", ""),
                (Kind::Function, "var", ""),
                (Kind::Whitespace, " ", ""),
                (Kind::Url, "a.png", ""),
                (Kind::Whitespace, " ", ""),
                (Kind::Function, "url", ""),
                (Kind::String, "b", ""),
                (Kind::RightParen, ")", ""),
            ]
        );
    }

    #[test]
    fn refusals() {
        assert_eq!(tokenize("a\\b").unwrap_err().message, "escape outside a string");
        assert_eq!(tokenize("1e3").unwrap_err().message, "number with an exponent");
        assert_eq!(tokenize("'a\nb'").unwrap_err().message, "escape or newline in a string");
        assert_eq!(tokenize("'a\\\nb'").unwrap_err().message, "escape or newline in a string");
        assert_eq!(kinds("'\\2713 '"), vec![(Kind::String, "\\2713 ", "")]);
        assert_eq!(tokenize("/* x").unwrap_err().message, "unterminated comment");
        // `1em` is a dimension, never an exponent
        assert_eq!(kinds("1em"), vec![(Kind::Dimension, "1", "em")]);
    }
}
