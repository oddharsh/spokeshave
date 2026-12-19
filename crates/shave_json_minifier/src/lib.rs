//! JSON minifier for aadhar.sh's own JSON files.
//!
//! One pass: a recursive-descent parser that validates RFC 8259, refuses
//! duplicate keys and lone surrogates, drops insignificant whitespace, rewrites
//! escapes that have a shorter literal form, and respells numbers only when the
//! exact decimal value is unchanged.
//!
//! Zero-copy fast path: when an input is already minimal (no whitespace to
//! drop, no escape or number rewrite), no output bytes are copied until the end
//! (a single `source.to_owned()`). String values never allocate a decoded copy,
//! and small objects check duplicate keys on a reused stack without hashing.

use std::borrow::Cow;

use rustc_hash::FxHashSet;
pub use shave_diagnostics::Diagnostic;

#[derive(Clone, Debug, Default)]
pub struct Options {}

/// Nesting deeper than this is refused. The site's deepest file nests under 10.
const DEPTH_MAX: u32 = 256;

/// Objects with at most this many keys check duplicates linearly on the reused
/// key stack, avoiding per-object hash set allocation. Measured 2026-12-19 on
/// the 226-file corpus, 30 interleaved rounds of best-of-20, median: 8 and 16
/// tie (1.564 and 1.570 ms, a 16-against-16 placebo 1.567), 32 is 6% slower
/// (1.664 ms).
const LINEAR_KEY_LIMIT: usize = 16;

pub fn minify(source: &str, _options: &Options) -> Result<String, Vec<Diagnostic>> {
    let mut parser = Parser {
        bytes: source.as_bytes(),
        source,
        pos: 0,
        out: String::new(),
        copied: 0,
        dirty: false,
        key_stack: Vec::with_capacity(32),
        number: String::new(),
    };
    parser.skip_whitespace();
    parser.value(0).map_err(|d| vec![d])?;
    parser.skip_whitespace();
    if parser.pos < parser.bytes.len() {
        return Err(vec![parser.error("trailing content after the top-level value", parser.pos)]);
    }
    if !parser.dirty {
        return Ok(source.to_owned());
    }
    parser.out.push_str(&source[parser.copied..]);
    Ok(parser.out)
}

/// Returns the index of the first byte `< 0x20` in `slice`, using a 64-bit
/// SWAR fast path (exact for all 256 byte values: `b < 0x20` iff `(b & 0xE0) == 0`).
#[inline]
fn find_control_byte(slice: &[u8]) -> Option<usize> {
    const MASK_HIGH3: u64 = 0xE0E0_E0E0_E0E0_E0E0;
    const LO_BITS: u64 = 0x0101_0101_0101_0101;
    const HI_BITS: u64 = 0x8080_8080_8080_8080;

    let mut i = 0;
    let chunks = slice.len() / 8;
    while i < chunks * 8 {
        let word = u64::from_ne_bytes(slice[i..i + 8].try_into().expect("8-byte chunk"));
        let masked = word & MASK_HIGH3;
        if (masked.wrapping_sub(LO_BITS) & !masked & HI_BITS) != 0 {
            for j in 0..8 {
                if slice[i + j] < 0x20 {
                    return Some(i + j);
                }
            }
        }
        i += 8;
    }
    while i < slice.len() {
        if slice[i] < 0x20 {
            return Some(i);
        }
        i += 1;
    }
    None
}

struct Parser<'a> {
    bytes: &'a [u8],
    source: &'a str,
    pos: usize,
    out: String,
    copied: usize,
    dirty: bool,
    key_stack: Vec<Cow<'a, str>>,
    /// Scratch for a respelled number, reused across numbers.
    number: String,
}

impl<'a> Parser<'a> {
    #[cold]
    fn error(&self, message: &str, start: usize) -> Diagnostic {
        let end = (start + 1).min(self.bytes.len()).max(start);
        Diagnostic::new(message, start as u32, end as u32)
    }

    #[inline]
    fn flush_to(&mut self, end: usize) {
        if !self.dirty {
            self.dirty = true;
            self.out.reserve(self.bytes.len());
        }
        self.out.push_str(&self.source[self.copied..end]);
    }

    #[inline]
    fn skip_whitespace(&mut self) {
        let Some(&b) = self.bytes.get(self.pos) else { return };
        if !matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
            return;
        }
        self.skip_whitespace_slow();
    }

    #[cold]
    fn skip_whitespace_slow(&mut self) {
        self.flush_to(self.pos);
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.pos) {
            self.pos += 1;
        }
        self.copied = self.pos;
    }

    #[inline]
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
            Some(b'"') => self.string_value(),
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b't') => self.literal(b"true"),
            Some(b'f') => self.literal(b"false"),
            Some(b'n') => self.literal(b"null"),
            Some(_) => Err(self.error("expected a JSON value", self.pos)),
            None => Err(self.error("unexpected end of input", self.pos)),
        }
    }

    #[inline]
    fn literal(&mut self, word: &[u8]) -> Result<(), Diagnostic> {
        if self.bytes[self.pos..].starts_with(word) {
            self.pos += word.len();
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
        self.skip_whitespace();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(());
        }
        let base = self.key_stack.len();
        let mut set: Option<FxHashSet<Cow<'a, str>>> = None;
        let result = self.object_entries(depth, base, &mut set);
        self.key_stack.truncate(base);
        result
    }

    #[inline]
    fn object_entries(&mut self, depth: u32, base: usize, set: &mut Option<FxHashSet<Cow<'a, str>>>) -> Result<(), Diagnostic> {
        loop {
            let key_start = self.pos;
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(self.error("expected a string key", self.pos));
            }
            let key = self.string_key()?;
            let dup = if let Some(keys) = set.as_mut() {
                !keys.insert(key)
            } else if self.key_stack[base..].iter().any(|existing| existing.as_ref() == key.as_ref()) {
                true
            } else {
                self.key_stack.push(key);
                if self.key_stack.len() - base > LINEAR_KEY_LIMIT {
                    let mut keys = FxHashSet::with_capacity_and_hasher(LINEAR_KEY_LIMIT * 2, Default::default());
                    for k in self.key_stack.drain(base..) {
                        keys.insert(k);
                    }
                    *set = Some(keys);
                }
                false
            };
            if dup {
                return Err(Diagnostic::new("duplicate key (JSON.parse keeps the last, other readers the first)", key_start as u32, self.pos as u32));
            }
            self.skip_whitespace();
            self.expect(b':')?;
            self.skip_whitespace();
            self.value(depth + 1)?;
            self.skip_whitespace();
            match self.bytes.get(self.pos) {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_whitespace();
                }
                Some(b'}') => {
                    self.pos += 1;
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
        self.skip_whitespace();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(());
        }
        loop {
            self.value(depth + 1)?;
            self.skip_whitespace();
            match self.bytes.get(self.pos) {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_whitespace();
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(());
                }
                _ => return Err(self.error("expected `,` or `]`", self.pos)),
            }
        }
    }

    /// Validates a JSON string value without allocating a decoded copy.
    #[inline]
    fn string_value(&mut self) -> Result<(), Diagnostic> {
        let open = self.pos;
        self.pos += 1;
        loop {
            let run_start = self.pos;
            let run_len = memchr::memchr2(b'"', b'\\', &self.bytes[self.pos..]).ok_or_else(|| self.error("unterminated string", open))?;
            if let Some(control) = find_control_byte(&self.bytes[run_start..run_start + run_len]) {
                return Err(self.error("raw control character in a string", run_start + control));
            }
            self.pos += run_len;
            if self.bytes[self.pos] == b'"' {
                self.pos += 1;
                return Ok(());
            }
            self.escape(None)?;
        }
    }

    /// Validates an object key and returns its decoded value, borrowing directly
    /// from `source` whenever the key contains no escapes.
    #[inline]
    fn string_key(&mut self) -> Result<Cow<'a, str>, Diagnostic> {
        let open = self.pos;
        self.pos += 1;
        let run_start = self.pos;
        let run_len = memchr::memchr2(b'"', b'\\', &self.bytes[self.pos..]).ok_or_else(|| self.error("unterminated string", open))?;
        if let Some(control) = find_control_byte(&self.bytes[run_start..run_start + run_len]) {
            return Err(self.error("raw control character in a string", run_start + control));
        }
        self.pos += run_len;
        if self.bytes[self.pos] == b'"' {
            self.pos += 1;
            return Ok(Cow::Borrowed(&self.source[run_start..run_start + run_len]));
        }
        let mut decoded = String::with_capacity(run_len + 16);
        decoded.push_str(&self.source[run_start..run_start + run_len]);
        loop {
            self.escape(Some(&mut decoded))?;
            let seg_start = self.pos;
            let seg_len = memchr::memchr2(b'"', b'\\', &self.bytes[self.pos..]).ok_or_else(|| self.error("unterminated string", open))?;
            if let Some(control) = find_control_byte(&self.bytes[seg_start..seg_start + seg_len]) {
                return Err(self.error("raw control character in a string", seg_start + control));
            }
            decoded.push_str(&self.source[seg_start..seg_start + seg_len]);
            self.pos += seg_len;
            if self.bytes[self.pos] == b'"' {
                self.pos += 1;
                return Ok(Cow::Owned(decoded));
            }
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
                self.flush_to(start);
                self.out.push('/');
                self.copied = self.pos;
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
                let original = &self.source[start..self.pos];
                if !matches!(c, '\u{0}'..='\u{7}' | '\u{b}' | '\u{e}'..='\u{1f}' | '\u{2028}' | '\u{2029}') {
                    self.flush_to(start);
                    write_char(&mut self.out, c, original);
                    self.copied = self.pos;
                }
                return Ok(());
            }
            _ => return Err(self.error("invalid escape", start)),
        };
        if let Some(d) = decoded {
            d.push(short);
        }
        Ok(())
    }

    fn hex4(&mut self, escape_start: usize) -> Result<u32, Diagnostic> {
        let digits = self.bytes.get(self.pos..self.pos + 4).ok_or_else(|| self.error("short \\u escape", escape_start))?;
        let mut unit = 0u32;
        for &b in digits {
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u32,
                b'a'..=b'f' => (b - b'a' + 10) as u32,
                b'A'..=b'F' => (b - b'A' + 10) as u32,
                _ => return Err(self.error("bad \\u escape", escape_start)),
            };
            unit = (unit << 4) | d;
        }
        self.pos += 4;
        Ok(unit)
    }

    #[inline]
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
                i += 1;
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
            return Ok(());
        }
        // write_number holds the only copy of the respelling rules, so the
        // source is kept exactly when its output matches the source.
        self.number.clear();
        write_number(&mut self.number, negative, &self.source[int_start..int_end], fraction, exponent);
        if self.number != self.source[start..i] {
            self.flush_to(start);
            self.out.push_str(&self.number);
            self.copied = i;
        }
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
mod tests {
    use super::*;

    const DUPLICATE: &str = "duplicate key (JSON.parse keeps the last, other readers the first)";

    #[test]
    fn swar_control_byte_matches_naive_for_all_256_bytes() {
        for b in 0u8..=255 {
            for pos in 0..17 {
                let mut buf = vec![b'a'; 17];
                buf[pos] = b;
                let expected = if b < 0x20 { Some(pos) } else { None };
                assert_eq!(find_control_byte(&buf), expected, "byte {b:#04x} at {pos}");
            }
        }
    }

    #[test]
    fn duplicate_keys_detected_on_both_sides_of_the_linear_limit() {
        for count in [LINEAR_KEY_LIMIT, LINEAR_KEY_LIMIT + 1, 25] {
            let keys: Vec<String> = (0..count).map(|i| format!("\"k{i}\":{i}")).collect();
            let unique = format!("{{{}}}", keys.join(","));
            assert_eq!(minify(&unique, &Options::default()), Ok(unique.clone()), "{count} keys");
            let repeated = format!("{{{},\"k0\":99}}", keys.join(","));
            let start = repeated.rfind("\"k0\"").expect("repeated key") as u32;
            assert_eq!(minify(&repeated, &Options::default()), Err(vec![Diagnostic::new(DUPLICATE, start, start + 4)]), "{count} keys");
        }
    }

    #[test]
    fn escaped_duplicate_key_detected() {
        assert_eq!(minify(r#"{"a":1,"\u0061":2}"#, &Options::default()), Err(vec![Diagnostic::new(DUPLICATE, 7, 15)]));
    }

    // Expected outputs are main's at 3d3ff16, before the zero-copy path.
    #[test]
    fn numbers_respell_only_when_write_number_changes_them() {
        let cases = [
            ("1E+05", "1e5"),
            ("1e-0", "1"),
            ("0e5", "0"),
            ("-0.0e-00", "-0"),
            ("1e00001", "1e1"),
            ("0.00001000", "0.00001"),
            ("2e+120", "2e120"),
            ("1.0E-010", "1e-10"),
            // Already minimal, so the source comes back as is.
            ("1e5", "1e5"),
            ("-0.25e-3", "-0.25e-3"),
            ("0.5", "0.5"),
        ];
        for (input, expected) in cases {
            assert_eq!(minify(&format!("[{input}]"), &Options::default()), Ok(format!("[{expected}]")), "{input}");
        }
    }
}
