//! One declaration value, token by token: spacing, number spelling, colors,
//! zero units, time units, gradient defaults, and keyword rewrites.
//!
//! Zero-allocation piece representation: avoids per-token `format!` strings by
//! formatting prefixes/suffixes directly during `join`.

use std::borrow::Cow;

use crate::parser::{Kind, Token};

/// One printed token: its final text and the kind that decides spacing.
#[derive(Clone, Debug)]
pub(crate) struct Piece<'a> {
    pub kind: Kind,
    pub text: Cow<'a, str>,
    pub unit: &'a str,
    /// When true, `text` already contains any prefix/suffix (`#`, `(`, `%`, quotes, `url()`).
    pub preformatted: bool,
}

impl<'a> Piece<'a> {
    #[inline]
    pub fn new(kind: Kind, text: impl Into<Cow<'a, str>>) -> Self {
        Self {
            kind,
            text: text.into(),
            unit: "",
            preformatted: true,
        }
    }

    #[inline]
    pub fn is_delim(&self, c: char) -> bool {
        self.kind == Kind::Delim && self.text.starts_with(c)
    }

    #[inline]
    fn is_numeric(&self) -> bool {
        matches!(self.kind, Kind::Number | Kind::Dimension | Kind::Percentage)
    }

    #[inline]
    fn is_zero(&self) -> bool {
        matches!(self.kind, Kind::Number | Kind::Dimension)
            && self.text == "0"
            && self.unit.is_empty()
    }
}

/// Respell a number token's text: no `+`, no leading or trailing zeros.
/// String surgery only, so the value is exactly the source's.
#[inline]
pub(crate) fn number(text: &str) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    let (negative, digits) = match bytes.first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let (integer, fraction) = match memchr::memchr(b'.', digits.as_bytes()) {
        Some(dot) => (&digits[..dot], &digits[dot + 1..]),
        None => (digits, ""),
    };
    let integer = integer.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    if integer.is_empty() && fraction.is_empty() {
        return Cow::Borrowed("0");
    }
    // Fast borrow check when already minimal!
    if !bytes.starts_with(b"+") {
        let expected_len = usize::from(negative)
            + integer.len()
            + if fraction.is_empty() {
                0
            } else {
                1 + fraction.len()
            };
        if expected_len == text.len() {
            return Cow::Borrowed(text);
        }
        if !negative && fraction.is_empty() {
            return Cow::Borrowed(integer);
        }
    }
    let mut out = String::with_capacity(text.len());
    if negative {
        out.push('-');
    }
    out.push_str(integer);
    if !fraction.is_empty() {
        out.push('.');
        out.push_str(fraction);
    }
    Cow::Owned(out)
}

/// The printed form of one token without allocating wrapper strings.
#[inline]
pub(crate) fn piece<'a>(t: &Token<'a>) -> Piece<'a> {
    match t.kind {
        Kind::Number | Kind::Percentage => Piece {
            kind: t.kind,
            text: number(t.text),
            unit: "",
            preformatted: false,
        },
        Kind::Dimension => Piece {
            kind: Kind::Dimension,
            text: number(t.text),
            unit: t.unit,
            preformatted: false,
        },
        Kind::Whitespace => Piece {
            kind: Kind::Whitespace,
            text: Cow::Borrowed(" "),
            unit: "",
            preformatted: true,
        },
        Kind::Colon => Piece::new(Kind::Colon, ":"),
        Kind::Semicolon => Piece::new(Kind::Semicolon, ";"),
        Kind::Comma => Piece::new(Kind::Comma, ","),
        Kind::LeftBracket => Piece::new(Kind::LeftBracket, "["),
        Kind::RightBracket => Piece::new(Kind::RightBracket, "]"),
        Kind::LeftParen => Piece::new(Kind::LeftParen, "("),
        Kind::RightParen => Piece::new(Kind::RightParen, ")"),
        Kind::LeftBrace => Piece::new(Kind::LeftBrace, "{"),
        Kind::RightBrace => Piece::new(Kind::RightBrace, "}"),
        _ => Piece {
            kind: t.kind,
            text: Cow::Borrowed(t.text),
            unit: "",
            preformatted: false,
        },
    }
}

#[inline]
fn write_piece(p: &Piece<'_>, out: &mut String) {
    if p.preformatted {
        out.push_str(&p.text);
        return;
    }
    match p.kind {
        Kind::Ident | Kind::Delim | Kind::Number => out.push_str(&p.text),
        Kind::Function => {
            out.push_str(&p.text);
            out.push('(');
        }
        Kind::AtKeyword => {
            out.push('@');
            out.push_str(&p.text);
        }
        Kind::Hash => {
            out.push('#');
            out.push_str(&p.text);
        }
        Kind::String => {
            let q = if p.text.contains('"') && !p.text.contains('\'') {
                '\''
            } else {
                '"'
            };
            out.push(q);
            out.push_str(&p.text);
            out.push(q);
        }
        Kind::Url => {
            out.push_str("url(");
            out.push_str(&p.text);
            out.push(')');
        }
        Kind::Percentage => {
            out.push_str(&p.text);
            out.push('%');
        }
        Kind::Dimension => {
            out.push_str(&p.text);
            out.push_str(p.unit);
        }
        _ => out.push_str(&p.text),
    }
}

/// Join pieces, keeping a whitespace piece only where both neighbours need
/// it: never after an opening paren or before a closing one, and never
/// beside a piece `tight` names.
pub(crate) fn join(pieces: &[Piece], out: &mut String, tight: impl Fn(&Piece) -> bool) {
    let mut previous: Option<&Piece> = None;
    for (i, p) in pieces.iter().enumerate() {
        if p.kind == Kind::Whitespace {
            let next = pieces[i + 1..].iter().find(|n| n.kind != Kind::Whitespace);
            if let (Some(a), Some(b)) = (previous, next) {
                let opens = matches!(a.kind, Kind::Function | Kind::LeftParen);
                if !opens
                    && b.kind != Kind::RightParen
                    && !tight(a)
                    && !tight(b)
                    && !out.ends_with(' ')
                {
                    out.push(' ');
                }
            }
            continue;
        }
        write_piece(p, out);
        previous = Some(p);
    }
}

/// `,` and `/` separate; the grammar never reads the space beside them.
#[inline]
pub(crate) fn separator(p: &Piece) -> bool {
    p.kind == Kind::Comma || p.is_delim('/')
}

fn is_length_unit(unit: &str) -> bool {
    let b = unit.as_bytes();
    if b.is_empty() || b.len() > 4 {
        return false;
    }
    let mut lower = [0u8; 4];
    for (i, &c) in b.iter().enumerate() {
        lower[i] = c.to_ascii_lowercase();
    }
    matches!(
        &lower[..b.len()],
        b"px"
            | b"em"
            | b"rem"
            | b"ex"
            | b"ch"
            | b"vw"
            | b"vh"
            | b"vmin"
            | b"vmax"
            | b"dvh"
            | b"dvw"
            | b"svh"
            | b"svw"
            | b"lvh"
            | b"lvw"
            | b"pt"
            | b"pc"
            | b"cm"
            | b"mm"
            | b"in"
            | b"q"
            | b"cqw"
            | b"cqh"
            | b"cqi"
            | b"cqb"
            | b"lh"
            | b"rlh"
    )
}

/// Properties whose values may hold a color keyword, so `transparent` and
/// friends are colors there and nowhere else.
#[inline]
fn takes_color(property: &str) -> bool {
    matches!(
        property,
        "color"
            | "background"
            | "background-color"
            | "background-image"
            | "border"
            | "border-color"
            | "border-top"
            | "border-right"
            | "border-bottom"
            | "border-left"
            | "border-top-color"
            | "border-right-color"
            | "border-bottom-color"
            | "border-left-color"
            | "outline"
            | "outline-color"
            | "box-shadow"
            | "text-shadow"
            | "fill"
            | "stroke"
            | "filter"
            | "caret-color"
            | "accent-color"
            | "scrollbar-color"
            | "text-decoration"
            | "text-decoration-color"
            | "column-rule"
    )
}

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Shortest hex spelling for 4 channel bytes (zero `format!` allocations).
#[inline]
pub(crate) fn hex(rgba: [u8; 4]) -> String {
    let short = rgba.iter().all(|c| c >> 4 == c & 15);
    let channels = if rgba[3] == 255 {
        &rgba[..3]
    } else {
        &rgba[..]
    };
    let mut buf = [0u8; 9];
    buf[0] = b'#';
    let mut len = 1;
    for &c in channels {
        if short {
            buf[len] = HEX_DIGITS[(c & 15) as usize];
            len += 1;
        } else {
            buf[len] = HEX_DIGITS[(c >> 4) as usize];
            buf[len + 1] = HEX_DIGITS[(c & 15) as usize];
            len += 2;
        }
    }
    std::str::from_utf8(&buf[..len])
        .expect("ASCII hex")
        .to_owned()
}

#[inline]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[inline]
pub(crate) fn parse_hex(name: &str) -> Option<[u8; 4]> {
    let b = name.as_bytes();
    let mut c = [255u8; 4];
    match b.len() {
        3 => {
            c[0] = hex_nibble(b[0])? * 17;
            c[1] = hex_nibble(b[1])? * 17;
            c[2] = hex_nibble(b[2])? * 17;
        }
        4 => {
            c[0] = hex_nibble(b[0])? * 17;
            c[1] = hex_nibble(b[1])? * 17;
            c[2] = hex_nibble(b[2])? * 17;
            c[3] = hex_nibble(b[3])? * 17;
        }
        6 => {
            c[0] = (hex_nibble(b[0])? << 4) | hex_nibble(b[1])?;
            c[1] = (hex_nibble(b[2])? << 4) | hex_nibble(b[3])?;
            c[2] = (hex_nibble(b[4])? << 4) | hex_nibble(b[5])?;
        }
        8 => {
            c[0] = (hex_nibble(b[0])? << 4) | hex_nibble(b[1])?;
            c[1] = (hex_nibble(b[2])? << 4) | hex_nibble(b[3])?;
            c[2] = (hex_nibble(b[4])? << 4) | hex_nibble(b[5])?;
            c[3] = (hex_nibble(b[6])? << 4) | hex_nibble(b[7])?;
        }
        _ => return None,
    }
    Some(c)
}

/// `rgb()`/`rgba()` with literal integer channels and a number alpha, as bytes.
fn parse_rgb(args: &[Token]) -> Option<[u8; 4]> {
    let mut values: [&Token; 4] = [args.first()?; 4];
    let mut count = 0usize;
    for t in args {
        if t.is_delim('/') {
            return None;
        }
        if matches!(t.kind, Kind::Whitespace | Kind::Comma) {
            continue;
        }
        if count == 4 {
            return None;
        }
        values[count] = t;
        count += 1;
    }
    if !(count == 3 || count == 4) {
        return None;
    }
    let mut c = [255u8; 4];
    for (i, t) in values[..count].iter().enumerate() {
        if i < 3 {
            if t.kind != Kind::Number || t.text.contains('.') {
                return None;
            }
            c[i] = t.text.parse().ok()?;
        } else {
            let alpha: f64 = match t.kind {
                Kind::Number => t.text.parse().ok()?,
                Kind::Percentage => t.text.parse::<f64>().ok()? / 100.0,
                _ => return None,
            };
            if !(0.0..=1.0).contains(&alpha) {
                return None;
            }
            c[3] = (alpha * 255.0).round() as u8;
        }
    }
    Some(c)
}

/// Shorten exact `ms` integer values to `s` when shorter (`120ms` -> `.12s`, `1000ms` -> `1s`).
#[inline]
fn shorten_ms(text: &str) -> Option<String> {
    if text.starts_with('-') || text.contains('.') {
        return None;
    }
    let n: u64 = text.parse().ok()?;
    if n == 0 {
        return None;
    }
    let secs = n / 1000;
    let rem = n % 1000;
    let mut out = String::with_capacity(8);
    if secs > 0 {
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{secs}"));
    }
    if rem > 0 {
        out.push('.');
        let d1 = (rem / 100) as u8 + b'0';
        let d2 = ((rem / 10) % 10) as u8 + b'0';
        let d3 = (rem % 10) as u8 + b'0';
        out.push(d1 as char);
        if d2 != b'0' || d3 != b'0' {
            out.push(d2 as char);
        }
        if d3 != b'0' {
            out.push(d3 as char);
        }
    }
    out.push('s');
    // Original length is `text.len() + 2` ("ms").
    (out.len() < text.len() + 2).then_some(out)
}

/// Exact `oklch(100% 0 0)` -> `#fff` and `oklch(0% 0 0)` -> `#000` (beyond Lightning).
fn parse_oklch_bw(args: &[Token]) -> Option<&'static str> {
    let mut vals: [&Token; 4] = [args.first()?; 4];
    let mut count = 0usize;
    for t in args {
        if t.kind == Kind::Whitespace {
            continue;
        }
        if count == 4 {
            return None;
        }
        vals[count] = t;
        count += 1;
    }
    if count != 3 {
        return None;
    }
    let l = vals[0];
    let c = vals[1];
    let h = vals[2];
    if c.kind == Kind::Number
        && number(c.text) == "0"
        && h.kind == Kind::Number
        && number(h.text) == "0"
    {
        if (l.kind == Kind::Percentage && number(l.text) == "100")
            || (l.kind == Kind::Number && number(l.text) == "1")
        {
            return Some("#fff");
        }
        if (l.kind == Kind::Percentage || l.kind == Kind::Number) && number(l.text) == "0" {
            return Some("#000");
        }
    }
    None
}

pub(crate) fn matching_close(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0;
    for (j, t) in tokens.iter().enumerate().skip(open) {
        match t.kind {
            Kind::Function | Kind::LeftParen | Kind::LeftBracket => depth += 1,
            Kind::RightParen | Kind::RightBracket => {
                depth -= 1;
                if depth == 0 {
                    return j;
                }
            }
            _ => {}
        }
    }
    tokens.len() - 1
}

#[inline]
fn significant(tokens: &[Token], from: usize) -> Option<usize> {
    tokens[from..]
        .iter()
        .position(|t| t.kind != Kind::Whitespace)
        .map(|p| from + p)
}

#[inline]
fn significant_before(tokens: &[Token], before: usize) -> Option<usize> {
    tokens[..before]
        .iter()
        .rposition(|t| t.kind != Kind::Whitespace)
}

/// Token indices to leave out: a `calc(` that is a whole argument of
/// `min()`, `max()` or `clamp()`, and its `)`.
fn redundant_calcs(tokens: &[Token]) -> Vec<usize> {
    // Fast skip: 95%+ of declarations contain no `calc(`.
    if !tokens
        .iter()
        .any(|t| t.kind == Kind::Function && t.text == "calc")
    {
        return Vec::new();
    }
    let mut skip = Vec::new();
    let mut stack: Vec<&str> = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            Kind::Function => {
                let parent_is_math = stack
                    .last()
                    .is_some_and(|p| matches!(*p, "min" | "max" | "clamp"));
                if t.text == "calc" && parent_is_math {
                    let close = matching_close(tokens, i);
                    let before = significant_before(tokens, i).map(|b| tokens[b].kind);
                    let after = significant(tokens, close + 1).map(|a| tokens[a].kind);
                    if matches!(before, Some(Kind::Function | Kind::Comma))
                        && matches!(after, Some(Kind::Comma | Kind::RightParen))
                    {
                        skip.push(i);
                        skip.push(close);
                    }
                }
                stack.push(t.text);
            }
            Kind::LeftParen | Kind::LeftBracket => stack.push(""),
            Kind::RightParen | Kind::RightBracket => {
                stack.pop();
            }
            _ => {}
        }
    }
    skip
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Context {
    Property,
    /// `@property initial-value` for a `<length>` syntax: a zero can drop its unit.
    LengthDescriptor,
    Descriptor,
}

#[inline]
pub(crate) fn is_typed(tokens: &[Token]) -> bool {
    !tokens
        .iter()
        .any(|t| t.kind == Kind::Function && matches!(t.text, "var" | "env"))
}

/// Minify a custom property's value: one space at most, none beside a
/// separator, numbers respelled.
pub(crate) fn custom<'a>(tokens: &[Token<'a>], scratch: &mut Vec<Piece<'a>>, out: &mut String) {
    scratch.clear();
    scratch.extend(tokens.iter().map(piece));
    join(scratch, out, separator);
}

pub(crate) fn value<'a>(
    name: &str,
    tokens: &[Token<'a>],
    context: Context,
    beyond_lightning: bool,
    pieces: &mut Vec<Piece<'a>>,
    out: &mut String,
) {
    let typed = is_typed(tokens);
    let property = context == Context::Property;
    let colors = typed && property && takes_color(name);
    let strip_zero_units =
        typed && (context == Context::LengthDescriptor || (property && name != "flex"));
    let skip = if typed {
        redundant_calcs(tokens)
    } else {
        Vec::new()
    };

    pieces.clear();
    let mut depth = 0u32;
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        i += 1;
        if !skip.is_empty() && skip.contains(&(i - 1)) {
            continue;
        }
        match t.kind {
            Kind::Function | Kind::LeftParen | Kind::LeftBracket => {
                if t.kind == Kind::Function && matches!(t.text, "rgb" | "rgba") {
                    let close = matching_close(tokens, i - 1);
                    if let Some(c) = parse_rgb(&tokens[i..close]) {
                        pieces.push(Piece::new(Kind::Hash, hex(c)));
                        i = close + 1;
                        continue;
                    }
                }
                if beyond_lightning && property && t.kind == Kind::Function && t.text == "oklch" {
                    let close = matching_close(tokens, i - 1);
                    if let Some(short) = parse_oklch_bw(&tokens[i..close]) {
                        pieces.push(Piece::new(Kind::Hash, short));
                        i = close + 1;
                        continue;
                    }
                }
                depth += 1;
                pieces.push(piece(t));
                // `180deg` and `to bottom` are the default direction in linear-gradient.
                if (typed || beyond_lightning)
                    && t.kind == Kind::Function
                    && matches!(t.text, "linear-gradient" | "repeating-linear-gradient")
                {
                    let first = significant(tokens, i);
                    let direction_end = first.and_then(|f| {
                        let d = &tokens[f];
                        if d.kind == Kind::Dimension && d.unit == "deg" && number(d.text) == "180" {
                            Some(f)
                        } else if d.is_ident("to") {
                            significant(tokens, f + 1).filter(|&b| tokens[b].is_ident("bottom"))
                        } else {
                            None
                        }
                    });
                    if let Some(comma) = direction_end
                        .and_then(|e| significant(tokens, e + 1))
                        .filter(|&c| tokens[c].kind == Kind::Comma)
                    {
                        i = comma + 1;
                    }
                }
            }
            Kind::RightParen | Kind::RightBracket => {
                depth -= 1;
                pieces.push(piece(t));
            }
            Kind::Dimension
                if depth == 0
                    && strip_zero_units
                    && is_length_unit(t.unit)
                    && number(t.text) == "0" =>
            {
                pieces.push(Piece::new(Kind::Number, "0"));
            }
            Kind::Dimension if typed && property && t.unit.eq_ignore_ascii_case("ms") => {
                if let Some(short) = shorten_ms(t.text) {
                    pieces.push(Piece::new(Kind::Dimension, short));
                } else {
                    pieces.push(piece(t));
                }
            }
            Kind::Hash if property => match parse_hex(t.text) {
                Some(c) => pieces.push(Piece::new(Kind::Hash, hex(c))),
                None => pieces.push(piece(t)),
            },
            Kind::Ident if colors && t.text == "transparent" => {
                pieces.push(Piece::new(Kind::Hash, "#0000"))
            }
            Kind::Ident if colors && t.text == "white" => {
                pieces.push(Piece::new(Kind::Hash, "#fff"))
            }
            Kind::Ident if colors && t.text == "black" => {
                pieces.push(Piece::new(Kind::Hash, "#000"))
            }
            Kind::Ident
                if typed
                    && (name == "font-weight" || (name == "font" && depth == 0))
                    && t.text == "bold" =>
            {
                pieces.push(Piece::new(Kind::Number, "700"));
            }
            Kind::Ident if typed && name == "font-weight" && t.text == "normal" => {
                pieces.push(Piece::new(Kind::Number, "400"));
            }
            _ => pieces.push(piece(t)),
        }
    }
    if typed && matches!(name, "box-shadow" | "text-shadow") {
        trim_shadow_zeros(pieces);
    }
    if beyond_lightning && property {
        trim_gradient_stops(pieces);
    }
    tighten_times(pieces);
    let start_len = out.len();
    join(pieces, out, separator);
    if typed
        && property
        && let Some(short) = keyword_short(name, &out[start_len..])
    {
        out.truncate(start_len);
        out.push_str(short);
    }
}

/// Drop redundant `0%` on the first stop and `100%` on the last stop of
/// `linear-gradient(...)` (CSS Images 3 §3.4.3).
fn trim_gradient_stops(pieces: &mut Vec<Piece<'_>>) {
    let mut i = 0;
    while i < pieces.len() {
        if pieces[i].kind == Kind::Function && pieces[i].text == "linear-gradient" {
            // Find matching `)`
            let mut depth = 1u32;
            let mut close = i + 1;
            while close < pieces.len() && depth > 0 {
                match pieces[close].kind {
                    Kind::Function | Kind::LeftParen => depth += 1,
                    Kind::RightParen => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                close += 1;
            }
            if depth != 0 {
                i += 1;
                continue;
            }
            // Collect top-level comma positions inside this gradient.
            let mut commas = Vec::new();
            let mut d = 0u32;
            for (j, piece) in pieces.iter().enumerate().take(close).skip(i + 1) {
                match piece.kind {
                    Kind::Function | Kind::LeftParen => d += 1,
                    Kind::RightParen => d -= 1,
                    Kind::Comma if d == 0 => commas.push(j),
                    _ => {}
                }
            }
            if commas.is_empty() {
                i = close + 1;
                continue;
            }
            // Check last stop: `... 100%)` (single stop position at the end).
            let mut cuts = Vec::new();
            let last_start = *commas.last().expect("non-empty") + 1;
            if let Some(last_sig) = (last_start..close)
                .rev()
                .find(|&j| pieces[j].kind != Kind::Whitespace)
                && pieces[last_sig].kind == Kind::Percentage
                && pieces[last_sig].text == "100"
            {
                // Make sure the preceding significant token is NOT also a length/percentage (two-position stop).
                let prev_sig = (last_start..last_sig)
                    .rev()
                    .find(|&j| pieces[j].kind != Kind::Whitespace);
                if prev_sig.is_some_and(|p| !pieces[p].is_numeric()) {
                    cuts.push(last_sig);
                    if last_sig > last_start && pieces[last_sig - 1].kind == Kind::Whitespace {
                        cuts.push(last_sig - 1);
                    }
                }
            }
            // Check first color stop (after direction if first arg is direction, else arg 0).
            let first_arg_end = commas[0];
            let first_is_dir = (i + 1..first_arg_end).any(|j| {
                (pieces[j].kind == Kind::Ident && pieces[j].text.eq_ignore_ascii_case("to"))
                    || (pieces[j].kind == Kind::Dimension
                        && matches!(
                            pieces[j].unit.to_ascii_lowercase().as_str(),
                            "deg" | "rad" | "grad" | "turn"
                        ))
            });
            let (stop_start, stop_end) = if first_is_dir && commas.len() >= 2 {
                (commas[0] + 1, commas[1])
            } else if !first_is_dir {
                (i + 1, commas[0])
            } else {
                (0, 0)
            };
            if stop_end > stop_start
                && let Some(last_sig) = (stop_start..stop_end)
                    .rev()
                    .find(|&j| pieces[j].kind != Kind::Whitespace)
                && pieces[last_sig].kind == Kind::Percentage
                && pieces[last_sig].text == "0"
            {
                let prev_sig = (stop_start..last_sig)
                    .rev()
                    .find(|&j| pieces[j].kind != Kind::Whitespace);
                if prev_sig.is_some_and(|p| !pieces[p].is_numeric()) {
                    cuts.push(last_sig);
                    if last_sig > stop_start && pieces[last_sig - 1].kind == Kind::Whitespace {
                        cuts.push(last_sig - 1);
                    }
                }
            }
            if !cuts.is_empty() {
                cuts.sort_unstable();
                cuts.dedup();
                for idx in cuts.into_iter().rev() {
                    pieces.remove(idx);
                }
            }
            i += 1;
        } else {
            i += 1;
        }
    }
}

/// Whole-value rewrites to the shorter spelling of the same value.
#[inline]
fn keyword_short(name: &str, printed: &str) -> Option<&'static str> {
    Some(match (name, printed) {
        ("flex", "0 0 auto") => "none",
        ("flex", "1 1 auto") => "auto",
        ("flex", "0 1 auto") => "0 auto",
        ("flex", "1 1 0%") => "1",
        ("background", "none" | "#0000") => "0 0",
        _ => return None,
    })
}

/// A `*` beside a number is calc() multiplication, which needs no spaces.
fn tighten_times(pieces: &mut Vec<Piece>) {
    if !pieces.iter().any(|p| p.is_delim('*')) {
        return;
    }
    let mut i = 0;
    while i < pieces.len() {
        if pieces[i].is_delim('*') {
            let before = pieces[..i].iter().rposition(|p| p.kind != Kind::Whitespace);
            let after = pieces[i + 1..]
                .iter()
                .position(|p| p.kind != Kind::Whitespace)
                .map(|p| i + 1 + p);
            if before.is_some_and(|b| pieces[b].is_numeric())
                || after.is_some_and(|a| pieces[a].is_numeric())
            {
                if pieces
                    .get(i + 1)
                    .is_some_and(|p| p.kind == Kind::Whitespace)
                {
                    pieces.remove(i + 1);
                }
                if i > 0 && pieces[i - 1].kind == Kind::Whitespace {
                    pieces.remove(i - 1);
                    i -= 1;
                }
            }
        }
        i += 1;
    }
}

/// In each shadow, a zero spread and then a zero blur are the defaults, so
/// they go.
fn trim_shadow_zeros(pieces: &mut Vec<Piece>) {
    let mut start = 0;
    let mut depth = 0;
    let mut shadows: Vec<(usize, usize)> = Vec::new();
    for (i, p) in pieces.iter().enumerate() {
        match p.kind {
            Kind::Function | Kind::LeftParen => depth += 1,
            Kind::RightParen => depth -= 1,
            Kind::Comma if depth == 0 => {
                shadows.push((start, i));
                start = i + 1;
            }
            _ => {}
        }
    }
    shadows.push((start, pieces.len()));
    let mut cuts: Vec<usize> = Vec::new();
    for (from, to) in shadows {
        let mut depth = 0;
        let mut lengths: Vec<usize> = Vec::new();
        for (j, p) in pieces[from..to].iter().enumerate() {
            match p.kind {
                Kind::Function | Kind::LeftParen => depth += 1,
                Kind::RightParen => depth -= 1,
                Kind::Number | Kind::Dimension if depth == 0 => lengths.push(from + j),
                _ => {}
            }
        }
        let contiguous = lengths.windows(2).all(|w| {
            pieces[w[0] + 1..w[1]]
                .iter()
                .all(|p| p.kind == Kind::Whitespace)
        });
        if !contiguous || lengths.len() < 3 {
            continue;
        }
        if lengths.len() == 4 && pieces[lengths[3]].is_zero() {
            cuts.extend(lengths.pop());
        }
        if lengths.len() == 3 && pieces[lengths[2]].is_zero() {
            cuts.push(lengths[2]);
        }
    }
    cuts.sort_unstable();
    for cut in cuts.into_iter().rev() {
        pieces.remove(cut);
        if cut > 0 && pieces[cut - 1].kind == Kind::Whitespace {
            pieces.remove(cut - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::tokenizer::tokenize;

    fn minified(name: &str, source: &str) -> String {
        let tokens = tokenize(source).unwrap();
        let mut pieces = Vec::new();
        let mut out = String::new();
        value(
            name,
            &tokens,
            Context::Property,
            false,
            &mut pieces,
            &mut out,
        );
        out
    }

    #[test]
    fn numbers() {
        assert_eq!(number("0.50"), ".5");
        assert_eq!(number("15.00"), "15");
        assert_eq!(number("-0.0"), "0");
        assert_eq!(number("+3"), "3");
        assert_eq!(number("010"), "10");
        assert_eq!(number("-0.25"), "-.25");
        assert_eq!(number("100"), "100");
    }

    #[test]
    fn hex_spelling() {
        assert_eq!(hex([255, 255, 255, 255]), "#fff");
        assert_eq!(hex([0, 0, 0, 0]), "#0000");
        assert_eq!(hex([0x00, 0x14, 0x5a, 0x8c]), "#00145a8c");
        assert_eq!(parse_hex("FFFFFF"), Some([255, 255, 255, 255]));
        assert_eq!(parse_hex("12345"), None);
    }

    #[test]
    fn values() {
        assert_eq!(minified("margin", "0px  -4px"), "0 -4px");
        assert_eq!(minified("width", "calc(0px + 1px)"), "calc(0px + 1px)");
        assert_eq!(
            minified("width", "min(360px, calc(100vw - 16px))"),
            "min(360px,100vw - 16px)"
        );
        assert_eq!(minified("width", "calc(168 * 2px)"), "calc(168*2px)");
        assert_eq!(
            minified("box-shadow", "2px 2px 0 0 red, inset 0 1px 0 #ffffff"),
            "2px 2px red,inset 0 1px #fff"
        );
        assert_eq!(
            minified("box-shadow", "2px 2px 0 var(--x)"),
            "2px 2px 0 var(--x)"
        );
        assert_eq!(minified("color", "rgba(0, 20, 90, .4)"), "#00145a66");
        assert_eq!(
            minified("background", "linear-gradient(180deg, #fff, transparent)"),
            "linear-gradient(#fff,#0000)"
        );
        assert_eq!(
            minified("background", "linear-gradient(to bottom, red, blue)"),
            "linear-gradient(red,blue)"
        );
        assert_eq!(
            minified("background", "linear-gradient(to right, red, blue)"),
            "linear-gradient(to right,red,blue)"
        );
        assert_eq!(minified("background", "transparent"), "0 0");
        assert_eq!(minified("flex", "0 0 auto"), "none");
        assert_eq!(minified("flex", "1 1 0px"), "1 1 0px");
        assert_eq!(
            minified("font", "bold 9px/12px var(--f)"),
            "bold 9px/12px var(--f)"
        );
        assert_eq!(minified("font-weight", "bold"), "700");
        assert_eq!(minified("content", "'·'"), "\"·\"");
        assert_eq!(minified("animation-name", "white"), "white");
        assert_eq!(minified("transition-duration", "120ms"), ".12s");
        assert_eq!(minified("transition-duration", "60ms"), "60ms");
    }
}
