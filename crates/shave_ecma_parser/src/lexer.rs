//! The lexer: bytes to 12-byte tokens with a kind and a span, no value.
//!
//! JavaScript can't be tokenized without the grammar, at two places: `/` is
//! division or the start of a regex, and `}` closes a block or continues a
//! template. The lexer always reads the plain punctuator, and the parser,
//! which knows which one it expects, asks for a rescan ([`Lexer::rescan_regex`],
//! [`Lexer::rescan_template_continuation`]). No heuristic is involved.
//!
//! Refused here, because the site doesn't write them: non-ASCII or escaped
//! identifiers, legacy octal numbers (`017`), HTML comments (`<!--`), and a
//! hashbang.

use memchr::{memchr, memchr2, memchr3};
use shave_diagnostics::Diagnostic;
use shave_ecma_ast::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Eof,
    /// A malformed token; the lexer has already recorded why.
    Error,
    Ident,
    Num,
    BigInt,
    Str,
    Regex,
    /// `` `text` `` with no substitution.
    Template,
    /// `` `text${ ``
    TemplateHead,
    /// `}text${`, from a rescan.
    TemplateMiddle,
    /// `` }text` ``, from a rescan.
    TemplateTail,
    // Reserved words. Contextual ones (let, async, await, of, as, from, get,
    // set, static, target, meta) stay `Ident`.
    Break,
    Case,
    Catch,
    Class,
    Const,
    Continue,
    Debugger,
    Default,
    Delete,
    Do,
    Else,
    Enum,
    Export,
    Extends,
    False,
    Finally,
    For,
    Function,
    If,
    Import,
    In,
    Instanceof,
    New,
    Null,
    Return,
    Super,
    Switch,
    This,
    Throw,
    True,
    Try,
    Typeof,
    Var,
    Void,
    While,
    With,
    Yield,
    // Punctuators.
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Semi,
    Comma,
    Dot,
    Ellipsis,
    QuestionDot,
    Question,
    Colon,
    Arrow,
    Lt,
    Gt,
    LtEq,
    GtEq,
    EqEq,
    NotEq,
    EqEqEq,
    NotEqEq,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    StarStar,
    PlusPlus,
    MinusMinus,
    Shl,
    Shr,
    UShr,
    Amp,
    Pipe,
    Caret,
    Bang,
    Tilde,
    AmpAmp,
    PipePipe,
    QuestionQuestion,
    Eq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    StarStarEq,
    ShlEq,
    ShrEq,
    UShrEq,
    AmpEq,
    PipeEq,
    CaretEq,
    AmpAmpEq,
    PipePipeEq,
    QuestionQuestionEq,
    /// `#name`, only so the parser can refuse private names by span.
    Private,
    /// `@`, refused the same way (decorators).
    At,
}

impl Kind {
    /// Words that may stand where an identifier is expected after `.` or as a
    /// property key: every reserved word does.
    pub const fn is_word(self) -> bool {
        matches!(self, Self::Ident) || (self as u8 >= Self::Break as u8 && self as u8 <= Self::Yield as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    /// A line terminator sits between this token and the one before it, which
    /// is all automatic semicolon insertion and `a \n ++b` need.
    pub newline_before: bool,
    pub start: u32,
    pub end: u32,
}

impl Token {
    pub const fn span(self) -> Span {
        Span::new(self.start, self.end)
    }
}

fn keyword(word: &[u8]) -> Kind {
    match word {
        b"break" => Kind::Break,
        b"case" => Kind::Case,
        b"catch" => Kind::Catch,
        b"class" => Kind::Class,
        b"const" => Kind::Const,
        b"continue" => Kind::Continue,
        b"debugger" => Kind::Debugger,
        b"default" => Kind::Default,
        b"delete" => Kind::Delete,
        b"do" => Kind::Do,
        b"else" => Kind::Else,
        b"enum" => Kind::Enum,
        b"export" => Kind::Export,
        b"extends" => Kind::Extends,
        b"false" => Kind::False,
        b"finally" => Kind::Finally,
        b"for" => Kind::For,
        b"function" => Kind::Function,
        b"if" => Kind::If,
        b"import" => Kind::Import,
        b"in" => Kind::In,
        b"instanceof" => Kind::Instanceof,
        b"new" => Kind::New,
        b"null" => Kind::Null,
        b"return" => Kind::Return,
        b"super" => Kind::Super,
        b"switch" => Kind::Switch,
        b"this" => Kind::This,
        b"throw" => Kind::Throw,
        b"true" => Kind::True,
        b"try" => Kind::Try,
        b"typeof" => Kind::Typeof,
        b"var" => Kind::Var,
        b"void" => Kind::Void,
        b"while" => Kind::While,
        b"with" => Kind::With,
        b"yield" => Kind::Yield,
        _ => Kind::Ident,
    }
}

const fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

const fn is_ident_part(b: u8) -> bool {
    CLASS[b as usize] & IDENT != 0
}

const IDENT: u8 = 1;
/// Space, tab, vertical tab, form feed.
const SPACE: u8 = 2;
const NEWLINE: u8 = 4;
/// Bytes that may begin trivia past the blanks: `/`, `<`, `#`, non-ASCII.
const TRIVIA: u8 = 32;
/// Bytes that start an ASCII identifier: letters, `_`, `$`.
const IDENT_START: u8 = 64;

/// Each ASCII byte's class, so the two loops that see most bytes, identifiers
/// and blanks between tokens, take one load per byte.
static CLASS: [u8; 256] = {
    let mut table = [0u8; 256];
    let mut b = 0;
    while b < 128 {
        let c = b as u8;
        if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' {
            table[b] = IDENT;
        }
        if matches!(c, b' ' | b'\t' | 0x0B | 0x0C) {
            table[b] = SPACE;
        }
        if matches!(c, b'\n' | b'\r') {
            table[b] = NEWLINE;
        }
        if matches!(c, b'/' | b'<' | b'#') {
            table[b] = TRIVIA;
        }
        if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            table[b] |= IDENT_START;
        }
        b += 1;
    }
    while b < 256 {
        table[b] = TRIVIA;
        b += 1;
    }
    table
};

/// Each byte that is a whole token by itself, whatever follows it; `Eof`
/// for every other byte.
static PUNCT: [Kind; 256] = {
    let mut table = [Kind::Eof; 256];
    table[b'{' as usize] = Kind::LBrace;
    table[b'}' as usize] = Kind::RBrace;
    table[b'(' as usize] = Kind::LParen;
    table[b')' as usize] = Kind::RParen;
    table[b'[' as usize] = Kind::LBracket;
    table[b']' as usize] = Kind::RBracket;
    table[b';' as usize] = Kind::Semi;
    table[b',' as usize] = Kind::Comma;
    table[b':' as usize] = Kind::Colon;
    table[b'~' as usize] = Kind::Tilde;
    table[b'@' as usize] = Kind::At;
    table
};

// SWAR: 8 bytes in a `u64`, little-endian, classified at once. Each test
// sets a byte's high bit (`HIGH`) when that byte passes, exactly: no carry or
// borrow crosses into the next byte.
const LOW: u64 = 0x0101_0101_0101_0101;
const HIGH: u64 = 0x8080_8080_8080_8080;

/// Bytes below `n`, for `n <= 0x80`. `v | HIGH` keeps each lane's
/// subtraction from borrowing; `!v` drops bytes of 0x80 and up.
const fn below(v: u64, n: u8) -> u64 {
    !((v | HIGH).wrapping_sub(LOW * n as u64)) & !v & HIGH
}

/// Bytes equal to `c`: the exact zero-byte test on `v ^ c`.
const fn equal(v: u64, c: u8) -> u64 {
    let x = v ^ (LOW * c as u64);
    !(((x & !HIGH) + !HIGH) | x) & HIGH
}

/// ASCII identifier parts, the table's `IDENT`: `| 0x20` folds upper case
/// onto lower (and `@[\\]^` onto bytes outside a to z).
const fn ident_parts(v: u64) -> u64 {
    let letters = v | (LOW * 0x20);
    (below(letters, b'z' + 1) & !below(letters, b'a')) | (below(v, b'9' + 1) & !below(v, b'0')) | equal(v, b'_') | equal(v, b'$')
}

/// The end of the identifier parts at `pos`, 8 bytes a step: the exit is a
/// word that holds the end, where a byte loop's exit misses once per word.
fn ident_end(bytes: &[u8], mut pos: usize) -> usize {
    while let Some(word) = bytes.get(pos..pos + 8) {
        let stop = !ident_parts(u64::from_le_bytes(word.try_into().expect("8 bytes"))) & HIGH;
        if stop != 0 {
            return pos + (stop.trailing_zeros() / 8) as usize;
        }
        pos += 8;
    }
    let rest = &bytes[pos..];
    pos + rest.iter().position(|&b| !is_ident_part(b)).unwrap_or(rest.len())
}

/// The first byte at or after `pos` that stops a string body quoted by
/// `quote`: the quote, `\\`, `\n` or `\r`. 8 bytes a step, like
/// [`ident_end`]; `None` when the source ends first.
fn string_stop(bytes: &[u8], mut pos: usize, quote: u8) -> Option<usize> {
    while let Some(word) = bytes.get(pos..pos + 8) {
        let v = u64::from_le_bytes(word.try_into().expect("8 bytes"));
        let stop = equal(v, quote) | equal(v, b'\\') | equal(v, b'\n') | equal(v, b'\r');
        if stop != 0 {
            return Some(pos + (stop.trailing_zeros() / 8) as usize);
        }
        pos += 8;
    }
    let rest = &bytes[pos..];
    rest.iter().position(|&b| b == quote || b == b'\\' || b == b'\n' || b == b'\r').map(|off| pos + off)
}

/// The end of the run of spaces at `pos`. Eight at a time: XOR with eight
/// spaces leaves the first other byte as the lowest nonzero one.
fn spaces_end(bytes: &[u8], mut pos: usize) -> usize {
    while let Some(word) = bytes.get(pos..pos + 8) {
        let differing = u64::from_le_bytes(word.try_into().expect("8 bytes")) ^ 0x2020_2020_2020_2020;
        pos += (differing.trailing_zeros() / 8) as usize;
        if differing != 0 {
            return pos;
        }
    }
    while bytes.get(pos) == Some(&b' ') {
        pos += 1;
    }
    pos
}

/// JavaScript's WhiteSpace outside ASCII.
fn is_unicode_space(c: char) -> bool {
    matches!(c, '\u{00A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
}

/// U+2028 or U+2029 in UTF-8 text, found by their lead byte, which ASCII-only
/// comments never hold.
fn has_unicode_line_break(text: &[u8]) -> bool {
    memchr::memchr_iter(0xE2, text).any(|at| text.get(at + 1) == Some(&0x80) && matches!(text.get(at + 2), Some(0xA8 | 0xA9)))
}

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

#[derive(Clone)]
pub struct Lexer<'a> {
    source: &'a str,
    bytes: &'a [u8],
    pos: usize,
    pub comments: Vec<Span>,
    pub errors: Vec<Diagnostic>,
}

/// Where the lexer stands, for the parser's one-token lookaheads.
#[derive(Clone, Copy)]
pub struct Checkpoint {
    pos: usize,
    comments: usize,
    errors: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        // One comment per 245 B of the corpus, 125 B in the densest file.
        Self { source, bytes: source.as_bytes(), pos: 0, comments: Vec::with_capacity(source.len() / 128), errors: Vec::new() }
    }

    pub fn source(&self) -> &'a str {
        self.source
    }

    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint { pos: self.pos, comments: self.comments.len(), errors: self.errors.len() }
    }

    pub fn restore(&mut self, at: Checkpoint) {
        self.pos = at.pos;
        self.comments.truncate(at.comments);
        self.errors.truncate(at.errors);
    }

    fn error(&mut self, message: &str, start: usize, end: usize) -> Kind {
        self.errors.push(Diagnostic::new(message, start as u32, end as u32));
        Kind::Error
    }

    fn refuse(&mut self, reason: &str, start: usize, end: usize) -> Kind {
        self.error(&format!("{}{reason}", crate::OUTSIDE), start, end)
    }

    fn peek(&self, ahead: usize) -> u8 {
        self.bytes.get(self.pos + ahead).copied().unwrap_or(0)
    }

    /// Skip whitespace and comments; true when a line terminator was crossed.
    fn skip_trivia(&mut self) -> bool {
        let mut newline = false;
        loop {
            // Blanks first, off the table, with the position in a register.
            let mut pos = self.pos;
            let mut class = 0;
            while let Some(&b) = self.bytes.get(pos) {
                class = CLASS[b as usize];
                if class & (SPACE | NEWLINE) == 0 {
                    break;
                }
                newline |= class & NEWLINE != 0;
                pos += 1;
            }
            self.pos = pos;
            // Most tokens start right here; only these bytes can open more trivia.
            if class & TRIVIA == 0 {
                return newline;
            }
            match self.peek(0) {
                b'/' if self.peek(1) == b'/' => {
                    let start = self.pos;
                    let rest = &self.bytes[self.pos..];
                    // A line comment also ends at U+2028/9; the site writes neither
                    // inside one, and `memchr2` keeps the common case a scan.
                    let end = memchr2(b'\n', b'\r', rest).map_or(self.bytes.len(), |off| self.pos + off);
                    if has_unicode_line_break(&self.bytes[start..end]) {
                        self.error("a line comment holds U+2028 or U+2029", start, end);
                    }
                    self.comments.push(Span::new(start as u32, end as u32));
                    self.pos = end;
                }
                b'/' if self.peek(1) == b'*' => {
                    let start = self.pos;
                    let mut at = self.pos + 2;
                    let end = loop {
                        match memchr(b'*', &self.bytes[at..]) {
                            Some(off) if self.bytes.get(at + off + 1) == Some(&b'/') => break Some(at + off + 2),
                            Some(off) => at += off + 1,
                            None => break None,
                        }
                    };
                    let Some(end) = end else {
                        self.error("unterminated comment", start, self.bytes.len());
                        self.pos = self.bytes.len();
                        return newline;
                    };
                    let text = &self.bytes[start..end];
                    if memchr2(b'\n', b'\r', text).is_some() || has_unicode_line_break(text) {
                        newline = true;
                    }
                    self.comments.push(Span::new(start as u32, end as u32));
                    self.pos = end;
                }
                b'<' if self.bytes[self.pos..].starts_with(b"<!--") => {
                    self.refuse("HTML-like comment", self.pos, self.pos + 4);
                    self.pos += 4;
                }
                b'#' if self.pos == 0 && self.peek(1) == b'!' => {
                    let end = memchr(b'\n', self.bytes).unwrap_or(self.bytes.len());
                    self.refuse("hashbang", 0, end);
                    self.pos = end;
                }
                b if b >= 0x80 => {
                    let c = self.source[self.pos..].chars().next().expect("a char starts here");
                    if is_line_terminator(c) {
                        newline = true;
                    } else if !is_unicode_space(c) {
                        return newline;
                    }
                    self.pos += c.len_utf8();
                }
                _ => return newline,
            }
        }
    }

    /// The next token, reading `/` as division and `}` as a brace.
    pub fn next_token(&mut self) -> Token {
        // The two commonest gaps before a token, one space and a line feed with
        // its indentation, skip here; anything left goes to `skip_trivia`.
        let mut pos = self.pos;
        let mut newline_before = false;
        match self.bytes.get(pos) {
            Some(b' ') => pos += 1,
            Some(b'\n') => {
                pos = spaces_end(self.bytes, pos + 1);
                newline_before = true;
            }
            _ => {}
        }
        self.pos = pos;
        if self.bytes.get(pos).is_some_and(|&b| CLASS[b as usize] & (SPACE | NEWLINE | TRIVIA) != 0) {
            newline_before |= self.skip_trivia();
        }
        let start = self.pos;
        // Punctuators and identifiers are most tokens: two predictable tests
        // ahead of `scan`'s jump table, which takes the rest.
        let kind = match self.bytes.get(start) {
            None => Kind::Eof,
            Some(&b) => {
                let punct = PUNCT[b as usize];
                if punct != Kind::Eof {
                    self.pos = start + 1;
                    punct
                } else if CLASS[b as usize] & IDENT_START != 0 {
                    self.pos = start + 1;
                    self.identifier(start)
                } else {
                    self.scan(start)
                }
            }
        };
        Token { kind, newline_before, start: start as u32, end: self.pos as u32 }
    }

    /// The rest of an identifier or keyword whose first byte is behind `pos`.
    #[inline(always)]
    fn identifier(&mut self, start: usize) -> Kind {
        self.pos = ident_end(self.bytes, self.pos);
        match self.peek(0) {
            b'\\' => self.refuse("escaped identifier", start, self.pos + 1),
            c if c >= 0x80 && self.non_ascii_ident_char() => self.refuse("non-ASCII identifier", start, self.pos),
            _ => keyword(&self.bytes[start..self.pos]),
        }
    }

    fn scan(&mut self, start: usize) -> Kind {
        let b = self.bytes[start];
        self.pos += 1;
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'$' => self.identifier(start),
            b'0'..=b'9' => self.number(start),
            b'.' if self.peek(0).is_ascii_digit() => self.number(start),
            b'"' | b'\'' => self.string(start, b),
            b'`' => self.template(start),
            b'{' => Kind::LBrace,
            b'}' => Kind::RBrace,
            b'(' => Kind::LParen,
            b')' => Kind::RParen,
            b'[' => Kind::LBracket,
            b']' => Kind::RBracket,
            b';' => Kind::Semi,
            b',' => Kind::Comma,
            b':' => Kind::Colon,
            b'~' => Kind::Tilde,
            b'@' => Kind::At,
            b'#' => {
                while self.pos < self.bytes.len() && is_ident_part(self.bytes[self.pos]) {
                    self.pos += 1;
                }
                Kind::Private
            }
            b'.' => {
                if self.peek(0) == b'.' && self.peek(1) == b'.' {
                    self.pos += 2;
                    Kind::Ellipsis
                } else {
                    Kind::Dot
                }
            }
            b'?' => match (self.peek(0), self.peek(1)) {
                // `a?.5:b` is a conditional, so `?.` needs a non-digit after it.
                (b'.', d) if !d.is_ascii_digit() => self.take(1, Kind::QuestionDot),
                (b'?', b'=') => self.take(2, Kind::QuestionQuestionEq),
                (b'?', _) => self.take(1, Kind::QuestionQuestion),
                _ => Kind::Question,
            },
            b'=' => match (self.peek(0), self.peek(1)) {
                (b'=', b'=') => self.take(2, Kind::EqEqEq),
                (b'=', _) => self.take(1, Kind::EqEq),
                (b'>', _) => self.take(1, Kind::Arrow),
                _ => Kind::Eq,
            },
            b'!' => match (self.peek(0), self.peek(1)) {
                (b'=', b'=') => self.take(2, Kind::NotEqEq),
                (b'=', _) => self.take(1, Kind::NotEq),
                _ => Kind::Bang,
            },
            b'+' => match self.peek(0) {
                b'+' => self.take(1, Kind::PlusPlus),
                b'=' => self.take(1, Kind::PlusEq),
                _ => Kind::Plus,
            },
            b'-' => match self.peek(0) {
                b'-' => self.take(1, Kind::MinusMinus),
                b'=' => self.take(1, Kind::MinusEq),
                _ => Kind::Minus,
            },
            b'*' => match (self.peek(0), self.peek(1)) {
                (b'*', b'=') => self.take(2, Kind::StarStarEq),
                (b'*', _) => self.take(1, Kind::StarStar),
                (b'=', _) => self.take(1, Kind::StarEq),
                _ => Kind::Star,
            },
            b'/' => match self.peek(0) {
                b'=' => self.take(1, Kind::SlashEq),
                _ => Kind::Slash,
            },
            b'%' => match self.peek(0) {
                b'=' => self.take(1, Kind::PercentEq),
                _ => Kind::Percent,
            },
            b'<' => match (self.peek(0), self.peek(1)) {
                (b'<', b'=') => self.take(2, Kind::ShlEq),
                (b'<', _) => self.take(1, Kind::Shl),
                (b'=', _) => self.take(1, Kind::LtEq),
                _ => Kind::Lt,
            },
            b'>' => match (self.peek(0), self.peek(1), self.peek(2)) {
                (b'>', b'>', b'=') => self.take(3, Kind::UShrEq),
                (b'>', b'>', _) => self.take(2, Kind::UShr),
                (b'>', b'=', _) => self.take(2, Kind::ShrEq),
                (b'>', _, _) => self.take(1, Kind::Shr),
                (b'=', _, _) => self.take(1, Kind::GtEq),
                _ => Kind::Gt,
            },
            b'&' => match (self.peek(0), self.peek(1)) {
                (b'&', b'=') => self.take(2, Kind::AmpAmpEq),
                (b'&', _) => self.take(1, Kind::AmpAmp),
                (b'=', _) => self.take(1, Kind::AmpEq),
                _ => Kind::Amp,
            },
            b'|' => match (self.peek(0), self.peek(1)) {
                (b'|', b'=') => self.take(2, Kind::PipePipeEq),
                (b'|', _) => self.take(1, Kind::PipePipe),
                (b'=', _) => self.take(1, Kind::PipeEq),
                _ => Kind::Pipe,
            },
            b'^' => match self.peek(0) {
                b'=' => self.take(1, Kind::CaretEq),
                _ => Kind::Caret,
            },
            b'\\' => self.refuse("escaped identifier", start, start + 1),
            _ => {
                let c = self.source[start..].chars().next().expect("a char starts here");
                self.pos = start + c.len_utf8();
                self.error("unexpected character", start, self.pos)
            }
        }
    }

    fn take(&mut self, extra: usize, kind: Kind) -> Kind {
        self.pos += extra;
        kind
    }

    /// True when a non-ASCII char at `pos` would continue an identifier, which
    /// the dialect refuses; whitespace and line terminators end it as usual.
    fn non_ascii_ident_char(&mut self) -> bool {
        let c = self.source[self.pos..].chars().next().expect("a char starts here");
        if is_unicode_space(c) || is_line_terminator(c) {
            return false;
        }
        self.pos += c.len_utf8();
        true
    }

    fn digits(&mut self, valid: impl Fn(u8) -> bool) {
        while self.pos < self.bytes.len() && (valid(self.bytes[self.pos]) || (self.bytes[self.pos] == b'_' && valid(self.peek(1)))) {
            self.pos += 1;
        }
    }

    fn number(&mut self, start: usize) -> Kind {
        let first = self.bytes[start];
        let mut kind = Kind::Num;
        if first == b'0' && matches!(self.peek(0), b'x' | b'X' | b'o' | b'O' | b'b' | b'B') {
            let radix = self.peek(0).to_ascii_lowercase();
            self.pos += 1;
            match radix {
                b'x' => self.digits(|b| b.is_ascii_hexdigit()),
                b'o' => self.digits(|b| (b'0'..=b'7').contains(&b)),
                _ => self.digits(|b| b == b'0' || b == b'1'),
            }
            if self.peek(0) == b'n' {
                self.pos += 1;
                kind = Kind::BigInt;
            }
        } else if first == b'0' && self.peek(0).is_ascii_digit() {
            self.digits(|b| b.is_ascii_digit());
            return self.refuse("legacy octal number", start, self.pos);
        } else {
            if first != b'.' {
                self.digits(|b| b.is_ascii_digit());
                if self.peek(0) == b'n' {
                    self.pos += 1;
                    return self.after_number(start, Kind::BigInt);
                }
                if self.peek(0) == b'.' {
                    self.pos += 1;
                }
            }
            self.digits(|b| b.is_ascii_digit());
            if matches!(self.peek(0), b'e' | b'E') {
                let sign = usize::from(matches!(self.peek(1), b'+' | b'-'));
                if self.peek(1 + sign).is_ascii_digit() {
                    self.pos += 1 + sign;
                    self.digits(|b| b.is_ascii_digit());
                }
            }
        }
        self.after_number(start, kind)
    }

    /// `3in x` is an error in JS: no identifier may touch a number.
    fn after_number(&mut self, start: usize, kind: Kind) -> Kind {
        let next = self.peek(0);
        if is_ident_start(next) || next.is_ascii_digit() || next == b'\\' {
            return self.error("an identifier starts right after a number", start, self.pos + 1);
        }
        kind
    }

    fn string(&mut self, start: usize, quote: u8) -> Kind {
        loop {
            let Some(stop) = string_stop(self.bytes, self.pos, quote) else {
                self.pos = self.bytes.len();
                return self.error("unterminated string", start, self.pos);
            };
            self.pos = stop;
            match self.bytes[self.pos] {
                b'\\' => {
                    // Skip the escaped char whole; a `\` before a line break continues the line.
                    self.pos += 1;
                    if self.peek(0) == b'\r' && self.peek(1) == b'\n' {
                        self.pos += 2;
                    } else if let Some(c) = self.source[self.pos..].chars().next() {
                        if c.is_ascii_digit() && c != '0' || (c == '0' && self.peek(1).is_ascii_digit()) {
                            return self.refuse("legacy octal escape", self.pos - 1, self.pos + 1);
                        }
                        self.pos += c.len_utf8();
                    }
                }
                b'\n' | b'\r' => return self.error("unterminated string", start, self.pos),
                _ => {
                    self.pos += 1;
                    return Kind::Str;
                }
            }
        }
    }

    /// Scan template text from `pos` to its end: a backtick, or `${`.
    fn template_text(&mut self, start: usize, done: Kind, more: Kind) -> Kind {
        loop {
            let rest = &self.bytes[self.pos..];
            let Some(off) = memchr3(b'`', b'\\', b'$', rest) else {
                self.pos = self.bytes.len();
                return self.error("unterminated template", start, self.pos);
            };
            self.pos += off;
            match self.bytes[self.pos] {
                b'`' => {
                    self.pos += 1;
                    return done;
                }
                b'\\' => {
                    self.pos += 1;
                    if let Some(c) = self.source[self.pos..].chars().next() {
                        self.pos += c.len_utf8();
                    }
                }
                _ if self.peek(1) == b'{' => {
                    self.pos += 2;
                    return more;
                }
                _ => self.pos += 1,
            }
        }
    }

    fn template(&mut self, start: usize) -> Kind {
        self.template_text(start, Kind::Template, Kind::TemplateHead)
    }

    /// The parser read `}` where a template substitution ends: scan on from
    /// that brace as template text.
    pub fn rescan_template_continuation(&mut self, brace: Token) -> Token {
        let start = brace.start as usize;
        self.pos = start + 1;
        let kind = self.template_text(start, Kind::TemplateTail, Kind::TemplateMiddle);
        Token { kind, newline_before: brace.newline_before, start: brace.start, end: self.pos as u32 }
    }

    /// The parser read `/` or `/=` where an expression starts: scan a regex.
    pub fn rescan_regex(&mut self, slash: Token) -> Token {
        let start = slash.start as usize;
        self.pos = start + 1;
        let mut in_class = false;
        let kind = loop {
            match self.bytes.get(self.pos) {
                None | Some(b'\n' | b'\r') => break self.error("unterminated regex", start, self.pos),
                Some(b'\\') => {
                    self.pos += 1;
                    if let Some(c) = self.source[self.pos..].chars().next() {
                        if is_line_terminator(c) {
                            break self.error("unterminated regex", start, self.pos);
                        }
                        self.pos += c.len_utf8();
                    }
                }
                Some(b'[') => {
                    in_class = true;
                    self.pos += 1;
                }
                Some(b']') => {
                    in_class = false;
                    self.pos += 1;
                }
                Some(b'/') if !in_class => {
                    self.pos += 1;
                    while self.pos < self.bytes.len() && is_ident_part(self.bytes[self.pos]) {
                        self.pos += 1;
                    }
                    break Kind::Regex;
                }
                Some(_) => {
                    let c = self.source[self.pos..].chars().next().expect("a char starts here");
                    if is_line_terminator(c) {
                        break self.error("unterminated regex", start, self.pos);
                    }
                    self.pos += c.len_utf8();
                }
            }
        };
        Token { kind, newline_before: slash.newline_before, start: slash.start, end: self.pos as u32 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every byte value in every lane, among seeded neighbours that would show
    /// a carry or borrow between lanes, classes as the table does.
    #[test]
    fn swar_ident_parts_match_the_table() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..2_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            for lane in 0..8 {
                for b in 0..=255u8 {
                    let mut bytes = seed.to_le_bytes();
                    bytes[lane] = b;
                    let parts = ident_parts(u64::from_le_bytes(bytes));
                    for (i, &byte) in bytes.iter().enumerate() {
                        assert_eq!(parts & 1 << (8 * i + 7) != 0, is_ident_part(byte), "{byte:#x} in lane {i}");
                    }
                }
            }
        }
        assert_eq!(ident_end(b"abcdefghijklmnopq.r", 0), 17);
        assert_eq!(ident_end(b"a_$9Z", 1), 5);
        // Each stop byte in each lane of a 16-byte body, and at the short tail.
        for quote in *b"\"'" {
            for stop in [quote, b'\\', b'\n', b'\r'] {
                for at in 0..20 {
                    let mut body = vec![if quote == b'"' { b'\'' } else { b'"' }; 20];
                    body[at] = stop;
                    assert_eq!(string_stop(&body, 0, quote), Some(at), "{stop:#x} at {at}");
                }
            }
            assert_eq!(string_stop(b"abcdefghijklmnop", 0, quote), None);
        }
    }

    fn kinds(source: &str) -> Vec<(Kind, &str)> {
        let mut lexer = Lexer::new(source);
        let mut out = Vec::new();
        loop {
            let t = lexer.next_token();
            if t.kind == Kind::Eof {
                return out;
            }
            out.push((t.kind, t.span().text(source)));
        }
    }

    #[test]
    fn punctuators_take_the_longest_match() {
        assert_eq!(
            kinds("a>>>=b?.c??=d?.5:e...f"),
            [
                (Kind::Ident, "a"),
                (Kind::UShrEq, ">>>="),
                (Kind::Ident, "b"),
                (Kind::QuestionDot, "?."),
                (Kind::Ident, "c"),
                (Kind::QuestionQuestionEq, "??="),
                (Kind::Ident, "d"),
                (Kind::Question, "?"),
                (Kind::Num, ".5"),
                (Kind::Colon, ":"),
                (Kind::Ident, "e"),
                (Kind::Ellipsis, "..."),
                (Kind::Ident, "f"),
            ]
        );
    }

    #[test]
    fn numbers_strings_and_keywords() {
        assert_eq!(
            kinds("0x1F 1_000 1e-3 2n .5 'a\\'b' \"c\" typeof of"),
            [
                (Kind::Num, "0x1F"),
                (Kind::Num, "1_000"),
                (Kind::Num, "1e-3"),
                (Kind::BigInt, "2n"),
                (Kind::Num, ".5"),
                (Kind::Str, "'a\\'b'"),
                (Kind::Str, "\"c\""),
                (Kind::Typeof, "typeof"),
                (Kind::Ident, "of"),
            ]
        );
    }

    #[test]
    fn comments_go_off_the_token_stream_and_mark_newlines() {
        let mut lexer = Lexer::new("a /* x\n */ b // y\nc");
        let a = lexer.next_token();
        let b = lexer.next_token();
        let c = lexer.next_token();
        assert_eq!((a.newline_before, b.newline_before, c.newline_before), (false, true, true));
        assert_eq!(lexer.comments.len(), 2);
    }

    #[test]
    fn unicode_line_breaks_in_comments() {
        // In a block comment U+2029 is a line break; U+2603 shares its first byte.
        let mut lexer = Lexer::new("a /* \u{2603} */ b /* \u{2029} */ c");
        let lines: Vec<bool> = (0..3).map(|_| lexer.next_token().newline_before).collect();
        assert_eq!(lines, [false, false, true]);
        let mut lexer = Lexer::new("a // \u{2028}\nb");
        while lexer.next_token().kind != Kind::Eof {}
        assert_eq!(lexer.errors.len(), 1);
    }

    #[test]
    fn the_parser_decides_regex_and_template_continuations() {
        let source = "/[/]x/g `a${b}c${d}e`";
        let mut lexer = Lexer::new(source);
        let slash = lexer.next_token();
        assert_eq!(slash.kind, Kind::Slash);
        let regex = lexer.rescan_regex(slash);
        assert_eq!((regex.kind, regex.span().text(source)), (Kind::Regex, "/[/]x/g"));
        let head = lexer.next_token();
        assert_eq!((head.kind, head.span().text(source)), (Kind::TemplateHead, "`a${"));
        assert_eq!(lexer.next_token().kind, Kind::Ident);
        let brace = lexer.next_token();
        let middle = lexer.rescan_template_continuation(brace);
        assert_eq!((middle.kind, middle.span().text(source)), (Kind::TemplateMiddle, "}c${"));
        lexer.next_token();
        let tail = lexer.rescan_template_continuation(lexer.clone().next_token());
        assert_eq!((tail.kind, tail.span().text(source)), (Kind::TemplateTail, "}e`"));
    }

    #[test]
    fn refuses_what_the_dialect_leaves_out() {
        for source in ["017", "'\\07'", "caf\u{e9}", "a\\u0062", "<!-- x", "#!/usr/bin/env node\n1"] {
            let mut lexer = Lexer::new(source);
            while lexer.next_token().kind != Kind::Eof {}
            assert!(!lexer.errors.is_empty(), "{source:?} should be refused");
        }
        let mut lexer = Lexer::new("'caf\u{e9}' // \u{2603}\n`\u{e9}`");
        while lexer.next_token().kind != Kind::Eof {}
        assert_eq!(lexer.errors, []);
    }
}
