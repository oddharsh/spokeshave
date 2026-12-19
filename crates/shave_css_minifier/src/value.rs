//! One declaration value, token by token: spacing, number spelling, colors,
//! zero units, and the keyword and default rewrites Lightning CSS also makes.

use std::borrow::Cow;

use crate::parser::{Kind, Token};

/// One printed token: its final text and the kind that decides spacing.
#[derive(Clone, Debug)]
pub(crate) struct Piece<'a> {
    pub kind: Kind,
    pub text: Cow<'a, str>,
}

impl<'a> Piece<'a> {
    pub fn new(kind: Kind, text: impl Into<Cow<'a, str>>) -> Self {
        Self {
            kind,
            text: text.into(),
        }
    }

    pub fn is_delim(&self, c: char) -> bool {
        self.kind == Kind::Delim && self.text.starts_with(c)
    }

    fn is_numeric(&self) -> bool {
        matches!(self.kind, Kind::Number | Kind::Dimension | Kind::Percentage)
    }

    fn is_zero(&self) -> bool {
        matches!(self.kind, Kind::Number | Kind::Dimension) && self.text == "0"
    }
}

/// Respell a number token's text: no `+`, no leading or trailing zeros.
/// String surgery only, so the value is exactly the source's.
pub(crate) fn number(text: &str) -> Cow<'_, str> {
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let (integer, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let integer = integer.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    if integer.is_empty() && fraction.is_empty() {
        return Cow::Borrowed("0");
    }
    // Every edit above only removes characters.
    if integer.len() + fraction.len() + usize::from(!fraction.is_empty()) + usize::from(negative)
        == text.len()
    {
        return Cow::Borrowed(text);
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

fn quote(text: &str) -> String {
    let q = if text.contains('"') && !text.contains('\'') {
        '\''
    } else {
        '"'
    };
    format!("{q}{text}{q}")
}

/// The printed form of one token, before any context-specific rewrite.
pub(crate) fn piece<'a>(t: &Token<'a>) -> Piece<'a> {
    let text: Cow<'a, str> = match t.kind {
        Kind::Ident | Kind::Delim => Cow::Borrowed(t.text),
        Kind::Function => Cow::Owned(format!("{}(", t.text)),
        Kind::AtKeyword => Cow::Owned(format!("@{}", t.text)),
        Kind::Hash => Cow::Owned(format!("#{}", t.text)),
        Kind::String => Cow::Owned(quote(t.text)),
        Kind::Url => Cow::Owned(format!("url({})", t.text)),
        Kind::Number => number(t.text),
        Kind::Percentage => Cow::Owned(format!("{}%", number(t.text))),
        Kind::Dimension => Cow::Owned(format!("{}{}", number(t.text), t.unit)),
        Kind::Whitespace => Cow::Borrowed(" "),
        Kind::Colon => Cow::Borrowed(":"),
        Kind::Semicolon => Cow::Borrowed(";"),
        Kind::Comma => Cow::Borrowed(","),
        Kind::LeftBracket => Cow::Borrowed("["),
        Kind::RightBracket => Cow::Borrowed("]"),
        Kind::LeftParen => Cow::Borrowed("("),
        Kind::RightParen => Cow::Borrowed(")"),
        Kind::LeftBrace => Cow::Borrowed("{"),
        Kind::RightBrace => Cow::Borrowed("}"),
    };
    Piece { kind: t.kind, text }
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
        out.push_str(&p.text);
        previous = Some(p);
    }
}

/// `,` and `/` separate; the grammar never reads the space beside them.
pub(crate) fn separator(p: &Piece) -> bool {
    p.kind == Kind::Comma || p.is_delim('/')
}

const LENGTH_UNITS: &[&str] = &[
    "px", "em", "rem", "ex", "ch", "vw", "vh", "vmin", "vmax", "dvh", "dvw", "svh", "svw", "lvh",
    "lvw", "pt", "pc", "cm", "mm", "in", "q", "cqw", "cqh", "cqi", "cqb", "lh", "rlh",
];

/// Properties whose values may hold a color keyword, so `transparent` and
/// friends are colors there and nowhere else.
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

/// Shortest hex spelling for 4 channel bytes.
pub(crate) fn hex(rgba: [u8; 4]) -> String {
    let short = rgba.iter().all(|c| c >> 4 == c & 15);
    let channels = if rgba[3] == 255 {
        &rgba[..3]
    } else {
        &rgba[..]
    };
    const HEX: &[u8] = b"0123456789abcdef";
    let mut out = String::with_capacity(9);
    out.push('#');
    for c in channels {
        if !short {
            out.push(HEX[(c >> 4) as usize] as char);
        }
        out.push(HEX[(c & 15) as usize] as char);
    }
    out
}

pub(crate) fn parse_hex(name: &str) -> Option<[u8; 4]> {
    let digits: Vec<u8> = name
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    let mut c = [255u8; 4];
    match digits.len() {
        3 | 4 => digits.iter().enumerate().for_each(|(i, d)| c[i] = d * 17),
        6 | 8 => digits
            .chunks(2)
            .enumerate()
            .for_each(|(i, pair)| c[i] = pair[0] * 16 + pair[1]),
        _ => return None,
    }
    Some(c)
}

/// `rgb()`/`rgba()` with literal integer channels and a number alpha, as
/// bytes. Alpha rounds to the nearest of 256 steps, the precision engines
/// store it at (and the rounding Lightning CSS ships today).
fn parse_rgb(args: &[Token]) -> Option<[u8; 4]> {
    let values: Vec<&Token> = args
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comma))
        .collect();
    if args.iter().any(|t| t.is_delim('/')) || !(values.len() == 3 || values.len() == 4) {
        return None;
    }
    let mut c = [255u8; 4];
    for (i, t) in values.iter().enumerate() {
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

fn significant(tokens: &[Token], from: usize) -> Option<usize> {
    tokens[from..]
        .iter()
        .position(|t| t.kind != Kind::Whitespace)
        .map(|p| from + p)
}

fn significant_before(tokens: &[Token], before: usize) -> Option<usize> {
    tokens[..before]
        .iter()
        .rposition(|t| t.kind != Kind::Whitespace)
}

/// Token indices to leave out: a `calc(` that is a whole argument of
/// `min()`, `max()` or `clamp()`, and its `)`. Those arguments are already
/// calculations, so the wrapper only adds parentheses.
fn redundant_calcs(tokens: &[Token]) -> Vec<usize> {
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

/// A value with var() or env() is one Lightning CSS cannot type, so it ships
/// the tokens as written past spacing, numbers and colors. So do we: any
/// other rewrite there would be a change the oracle cannot see through, for
/// bytes Lightning leaves on the table too.
pub(crate) fn is_typed(tokens: &[Token]) -> bool {
    !tokens
        .iter()
        .any(|t| t.kind == Kind::Function && matches!(t.text, "var" | "env"))
}

/// Minify a custom property's value: one space at most, none beside a
/// separator, numbers respelled. Its tokens are otherwise untouched, since
/// var() substitutes them anywhere. The site's only JS reader (horizon's
/// `getPropertyValue("--ink").trim()`) reads colors, which keep their text.
pub(crate) fn custom(tokens: &[Token], out: &mut String) {
    let pieces: Vec<Piece> = tokens.iter().map(piece).collect();
    join(&pieces, out, separator);
}

pub(crate) fn value(name: &str, tokens: &[Token], context: Context, out: &mut String) {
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
    let mut pieces: Vec<Piece> = Vec::with_capacity(tokens.len());
    let mut depth = 0u32;
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        i += 1;
        if skip.contains(&(i - 1)) {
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
                depth += 1;
                pieces.push(piece(t));
                // `180deg` and `to bottom` are the default direction
                if typed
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
                    && LENGTH_UNITS.contains(&t.unit.to_ascii_lowercase().as_str())
                    && number(t.text) == "0" =>
            {
                pieces.push(Piece::new(Kind::Number, "0"));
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
                pieces.push(Piece::new(Kind::Number, "700"))
            }
            Kind::Ident if typed && name == "font-weight" && t.text == "normal" => {
                pieces.push(Piece::new(Kind::Number, "400"))
            }
            _ => pieces.push(piece(t)),
        }
    }
    if typed && matches!(name, "box-shadow" | "text-shadow") {
        trim_shadow_zeros(&mut pieces);
    }
    tighten_times(&mut pieces);
    let mut printed = String::with_capacity(tokens.len() * 4);
    join(&pieces, &mut printed, separator);
    if typed && property {
        printed = keyword(name, printed);
    }
    out.push_str(&printed);
}

/// Whole-value rewrites to the shorter spelling of the same value.
fn keyword(name: &str, printed: String) -> String {
    let short = match (name, printed.as_str()) {
        ("flex", "0 0 auto") => "none",
        ("flex", "1 1 auto") => "auto",
        ("flex", "0 1 auto") => "0 auto",
        ("flex", "1 1 0%") => "1",
        // every background longhand at its initial value, spelled shortest
        ("background", "none" | "#0000") => "0 0",
        _ => return printed,
    };
    short.to_owned()
}

/// A `*` beside a number is calc() multiplication, which needs no spaces.
fn tighten_times(pieces: &mut Vec<Piece>) {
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
        // the lengths must be one run: x y [blur [spread]]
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
        // and the space that led into it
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
        let mut out = String::new();
        value(name, &tokens, Context::Property, &mut out);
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
        // `white` is a color only where the property takes one
        assert_eq!(minified("animation-name", "white"), "white");
    }
}
