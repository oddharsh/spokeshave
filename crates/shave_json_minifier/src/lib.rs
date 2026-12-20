//! JSON minifier for aadhar.sh's own JSON files.
//!
//! One pass: a recursive-descent parser that writes the minified text as it
//! reads. It drops insignificant whitespace, rewrites escapes that have a
//! shorter literal form, and respells numbers only when the exact decimal value
//! is unchanged. It refuses duplicate keys, lone surrogates, and anything
//! RFC 8259 rejects. See README.md for the rules and their reasons.

use std::borrow::Cow;

use rustc_hash::FxHashSet;
pub use shave_diagnostics::Diagnostic;

#[derive(Clone, Debug, Default)]
pub struct Options {}

/// Nesting deeper than this is refused. The site's deepest file nests under 10.
const DEPTH_MAX: u32 = 256;

pub fn minify(source: &str, _options: &Options) -> Result<String, Vec<Diagnostic>> {
    minify_records(source, &[])
}

/// Move selected fields in records accessed by key. Never apply to objects
/// whose enumeration order matters. Numeric lexemes and arrays stay intact.
pub fn minify_records(source: &str, moves: &[(u32, String, usize)]) -> Result<String, Vec<Diagnostic>> {
    let mut parser = Parser { moves, bytes: source.as_bytes(), source, pos: 0, out: String::with_capacity(source.len()) };
    parser.skip_whitespace();
    parser.value(0).map_err(|d| vec![d])?;
    parser.skip_whitespace();
    if parser.pos < parser.bytes.len() {
        return Err(vec![parser.error("trailing content after the top-level value", parser.pos)]);
    }
    Ok(parser.out)
}

// A control byte has all three high bits clear. Detect a zero byte
// after masking, then locate it precisely only on the error path.
fn has_control(bytes: &[u8]) -> bool {
    let (words, tail) = bytes.as_chunks::<8>();
    words.iter().any(|w| {
        let high = u64::from_ne_bytes(*w) & 0xe0e0_e0e0_e0e0_e0e0;
        high.wrapping_sub(0x0101_0101_0101_0101) & !high & 0x8080_8080_8080_8080 != 0
    }) || tail.iter().any(|&b| b < 32)
}

struct Parser<'a> {
    moves: &'a [(u32, String, usize)],
    bytes: &'a [u8],
    source: &'a str,
    pos: usize,
    out: String,
}

impl<'a> Parser<'a> {
    fn error(&self, message: &str, start: usize) -> Diagnostic {
        let end = (start + 1).min(self.bytes.len()).max(start);
        Diagnostic::new(message, start as u32, end as u32)
    }

    fn skip_whitespace(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.pos) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), Diagnostic> {
        if self.bytes.get(self.pos) == Some(&byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.error(&format!("expected `{}`", byte as char), self.pos))
        }
    }

    fn value(&mut self, depth: u32) -> Result<(), Diagnostic> {
        match self.bytes.get(self.pos) {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string(false).map(|_| ()),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b't') => self.literal("true"),
            Some(b'f') => self.literal("false"),
            Some(b'n') => self.literal("null"),
            Some(_) => Err(self.error("expected a JSON value", self.pos)),
            None => Err(self.error("unexpected end of input", self.pos)),
        }
    }

    fn literal(&mut self, word: &str) -> Result<(), Diagnostic> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            self.out.push_str(word);
            Ok(())
        } else {
            Err(self.error("expected a JSON value", self.pos))
        }
    }

    fn object(&mut self, depth: u32) -> Result<(), Diagnostic> {
        if depth >= DEPTH_MAX {
            return Err(self.error("nesting deeper than 256", self.pos));
        }
        self.pos += 1;
        self.out.push('{');
        self.skip_whitespace();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            self.out.push('}');
            return Ok(());
        }
        let mut keys = FxHashSet::default();
        let order = self.moves.iter().any(|m| m.0 == depth);
        let mut fields = Vec::new();
        let start = self.out.len();
        loop {
            let key_start = self.pos;
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(self.error("expected a string key", self.pos));
            }
            let field = self.out.len();
            let key = self.string(true)?;
            if order {
                fields.push((key.clone(), field..field));
            }
            if !keys.insert(key) {
                return Err(Diagnostic::new(
                    "duplicate key (JSON.parse keeps the last, other readers the first)",
                    key_start as u32,
                    self.pos as u32,
                ));
            }
            self.skip_whitespace();
            self.expect(b':')?;
            self.out.push(':');
            self.skip_whitespace();
            self.value(depth + 1)?;
            if let Some((_, range)) = fields.last_mut() {
                range.end = self.out.len();
            }
            self.skip_whitespace();
            match self.bytes.get(self.pos) {
                Some(b',') => {
                    self.pos += 1;
                    self.out.push(',');
                    self.skip_whitespace();
                }
                Some(b'}') => {
                    if order {
                        for (level, name, to) in self.moves {
                            if *level == depth
                                && *to < fields.len()
                                && let Some(from) = fields.iter().position(|(k, _)| k == name)
                            {
                                let pair = fields.remove(from);
                                fields.insert(*to, pair);
                            }
                        }
                        let mut sorted = String::with_capacity(self.out.len() - start);
                        for (_, range) in fields {
                            if !sorted.is_empty() {
                                sorted.push(',');
                            }
                            sorted.push_str(&self.out[range]);
                        }
                        self.out.truncate(start);
                        self.out.push_str(&sorted);
                    }
                    self.pos += 1;
                    self.out.push('}');
                    return Ok(());
                }
                _ => return Err(self.error("expected `,` or `}`", self.pos)),
            }
        }
    }

    fn array(&mut self, depth: u32) -> Result<(), Diagnostic> {
        if depth >= DEPTH_MAX {
            return Err(self.error("nesting deeper than 256", self.pos));
        }
        self.pos += 1;
        self.out.push('[');
        self.skip_whitespace();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            self.out.push(']');
            return Ok(());
        }
        loop {
            self.value(depth + 1)?;
            self.skip_whitespace();
            match self.bytes.get(self.pos) {
                Some(b',') => {
                    self.pos += 1;
                    self.out.push(',');
                    self.skip_whitespace();
                }
                Some(b']') => {
                    self.pos += 1;
                    self.out.push(']');
                    return Ok(());
                }
                _ => return Err(self.error("expected `,` or `]`", self.pos)),
            }
        }
    }

    /// Only object keys need a decoded copy for duplicate detection.
    /// Value strings often contain whole HTML documents with many escapes.
    fn string(&mut self, key: bool) -> Result<Cow<'a, str>, Diagnostic> {
        let open = self.pos;
        self.pos += 1;
        self.out.push('"');
        // A literal can use the input slice as its key. Only escapes require
        // separate storage for the decoded spelling.
        let mut decoded = None::<String>;
        loop {
            let run_start = self.pos;
            let run_len = memchr::memchr2(b'"', b'\\', &self.bytes[self.pos..]).ok_or_else(|| self.error("unterminated string", open))?;
            let run = &self.source[run_start..run_start + run_len];
            if has_control(run.as_bytes()) {
                let control = run.bytes().position(|b| b < 0x20).unwrap();
                return Err(self.error("raw control character in a string", run_start + control));
            }
            self.out.push_str(run);
            if let Some(buffer) = &mut decoded {
                buffer.push_str(run);
            }
            self.pos += run_len;
            if self.bytes[self.pos] == b'"' {
                self.pos += 1;
                self.out.push('"');
                return Ok(match decoded {
                    Some(s) => Cow::Owned(s),
                    None => Cow::Borrowed(run),
                });
            }
            self.escape(key.then(|| decoded.get_or_insert_with(|| run.to_owned())))?;
        }
    }

    fn escape(&mut self, decoded: Option<&mut String>) -> Result<(), Diagnostic> {
        let start = self.pos;
        let Some(&kind) = self.bytes.get(self.pos + 1) else {
            return Err(self.error("unterminated string", start));
        };
        self.pos += 2;
        let short = match kind {
            b'"' => '"',
            b'\\' => '\\',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'/' => {
                self.out.push('/');
                if let Some(d) = decoded {
                    d.push('/');
                }
                return Ok(());
            }
            b'u' => {
                let unit = self.hex4(start)?;
                let c = match unit {
                    0xD800..=0xDBFF => {
                        let low_start = self.pos;
                        if !self.bytes[self.pos..].starts_with(b"\\u") {
                            return Err(self.error("lone high surrogate", start));
                        }
                        self.pos += 2;
                        let low = self.hex4(low_start)?;
                        if !(0xDC00..=0xDFFF).contains(&low) {
                            return Err(self.error("lone high surrogate", start));
                        }
                        let scalar = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
                        // SAFETY: a high and a low surrogate combine to 0x10000..=0x10FFFF.
                        char::from_u32(scalar).expect("a surrogate pair decodes to a scalar value")
                    }
                    0xDC00..=0xDFFF => return Err(self.error("lone low surrogate", start)),
                    // SAFETY: the surrogate range is matched above.
                    _ => char::from_u32(unit).expect("a non-surrogate BMP unit is a scalar value"),
                };
                if let Some(d) = decoded {
                    d.push(c);
                }
                write_char(&mut self.out, c, &self.source[start..self.pos]);
                return Ok(());
            }
            _ => return Err(self.error("invalid escape", start)),
        };
        if let Some(d) = decoded {
            d.push(short);
        }
        self.out.push_str(&self.source[start..self.pos]);
        Ok(())
    }

    fn hex4(&mut self, escape_start: usize) -> Result<u32, Diagnostic> {
        let digits = self.bytes.get(self.pos..self.pos + 4).ok_or_else(|| self.error("short \\u escape", escape_start))?;
        if !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err(self.error("bad \\u escape", escape_start));
        }
        let unit = digits.iter().fold(0, |acc, &b| acc * 16 + (b as char).to_digit(16).expect("checked hex digit"));
        self.pos += 4;
        Ok(unit)
    }

    fn number(&mut self) -> Result<(), Diagnostic> {
        let start = self.pos;
        let bytes = self.bytes;
        let mut i = self.pos;
        let negative = bytes[i] == b'-';
        if negative {
            i += 1;
        }
        let int_start = i;
        match bytes.get(i) {
            Some(b'0') => i += 1,
            Some(b'1'..=b'9') => {
                while let Some(b'0'..=b'9') = bytes.get(i) {
                    i += 1;
                }
            }
            _ => return Err(self.error("invalid number", start)),
        }
        let int_end = i;
        let mut fraction = None;
        if bytes.get(i) == Some(&b'.') {
            i += 1;
            let fraction_start = i;
            while let Some(b'0'..=b'9') = bytes.get(i) {
                i += 1;
            }
            if i == fraction_start {
                return Err(self.error("invalid number", start));
            }
            fraction = Some(&self.source[fraction_start..i]);
        }
        let mut exponent = None;
        if let Some(b'e' | b'E') = bytes.get(i) {
            i += 1;
            let exponent_negative = bytes.get(i) == Some(&b'-');
            if let Some(b'+' | b'-') = bytes.get(i) {
                i += 1;
            }
            let digits_start = i;
            while let Some(b'0'..=b'9') = bytes.get(i) {
                i += 1;
            }
            if i == digits_start {
                return Err(self.error("invalid number", start));
            }
            exponent = Some((exponent_negative, &self.source[digits_start..i]));
        }
        self.pos = i;
        if fraction.is_none() && exponent.is_none() {
            // An integer literal ships as written: it is already minimal, and
            // respelling it as `1e6` would break readers that parse integers.
            self.out.push_str(&self.source[start..i]);
            return Ok(());
        }
        write_number(&mut self.out, negative, &self.source[int_start..int_end], fraction, exponent);
        Ok(())
    }
}

/// Writes a number that had a fraction or an exponent, keeping its exact
/// decimal value: trailing fraction zeros go, `E` becomes `e`, and the
/// exponent loses its `+` and leading zeros. Plain stays plain and exponent
/// form stays exponent form, so no rounding question can arise.
fn write_number(out: &mut String, negative: bool, integer: &str, fraction: Option<&str>, exponent: Option<(bool, &str)>) {
    let fraction = fraction.map(|f| f.trim_end_matches('0')).filter(|f| !f.is_empty());
    let exponent = exponent.map(|(neg, digits)| (neg, digits.trim_start_matches('0'))).filter(|(_, digits)| !digits.is_empty());
    let is_zero = integer == "0" && fraction.is_none();
    if negative {
        out.push('-');
    }
    out.push_str(integer);
    if let Some(fraction) = fraction {
        out.push('.');
        out.push_str(fraction);
    }
    // 0e5 is 0, so its exponent carries nothing.
    if let Some((exponent_negative, digits)) = exponent
        && !is_zero
    {
        out.push('e');
        if exponent_negative {
            out.push('-');
        }
        out.push_str(digits);
    }
}

/// Writes a character decoded from a `\u` escape in its shortest form that
/// every reader agrees on. `original` is the escape as written.
fn write_char(out: &mut String, c: char, original: &str) {
    match c {
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        '\u{8}' => out.push_str("\\b"),
        '\u{c}' => out.push_str("\\f"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        // Other control characters must stay escaped. U+2028 and U+2029 stay
        // escaped too, so the text stays safe to paste into a script.
        '\u{0}'..='\u{1f}' | '\u{2028}' | '\u{2029}' => out.push_str(original),
        _ => out.push(c),
    }
}

#[cfg(test)]
mod record_tests {
    use super::*;

    #[test]
    fn control_scan_handles_each_byte_and_tail() {
        for i in 0..17 {
            for b in 0..=255 {
                let mut bytes = [b'x'; 17];
                bytes[i] = b;
                assert_eq!(has_control(&bytes), b < 32);
            }
        }
    }

    #[test]
    fn move_only_at_selected_depth() {
        let rules = [(1, "a".into(), 0)];
        let src = r#"{"z":{"b":9007199254740993,"\u0061":[2,1]},"a":"a\/b"}"#;
        assert_eq!(minify_records(src, &rules).unwrap(), r#"{"z":{"a":[2,1],"b":9007199254740993},"a":"a/b"}"#);
        assert!(minify_records(r#"{"z":{"a":0,"\u0061":1}}"#, &rules).is_err());
    }
}
