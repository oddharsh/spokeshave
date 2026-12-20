//! Hand-written scanners for the patterns the site's renamer writes as regular
//! expressions. Each function documents the regex it replaces and keeps its
//! matching semantics exactly: a global scan that tries every start position
//! left to right and resumes after a match. The patterns are ASCII, so
//! scanning UTF-8 bytes finds the same matches; only `\s` needs whole chars.
//!
//! No match can start anywhere but at its first byte, so each scanner jumps
//! between candidate bytes with memchr instead of trying every position:
//! `-` for the `--name` patterns, `(` for `var(` and `style(`, and the word
//! `Property` for the DOM calls. tasks/names/diff.ts holds them to the regexes.

use memchr::memchr;
use memchr::memmem;

/// `[a-z0-9]`
pub fn is_name_start(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit()
}

/// `[a-z0-9-]`
pub fn is_name(b: u8) -> bool {
    is_name_start(b) || b == b'-'
}

/// JavaScript's `\s`: WhiteSpace plus LineTerminator. Rust's
/// `char::is_whitespace` differs (it has U+0085 and lacks U+FEFF).
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{000B}' | '\u{000C}' | '\r' | ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// The byte offset after a run of `\s` starting at `at`.
pub fn skip_space(text: &str, at: usize) -> usize {
    let mut end = at;
    for c in text[at..].chars() {
        if !is_js_space(c) {
            break;
        }
        end += c.len_utf8();
    }
    end
}

/// `--[a-z0-9][a-z0-9-]*` starting exactly at `at`: the end of the name, if any.
pub fn name_at(bytes: &[u8], at: usize) -> Option<usize> {
    if bytes.len() < at + 3 || bytes[at] != b'-' || bytes[at + 1] != b'-' || !is_name_start(bytes[at + 2]) {
        return None;
    }
    let mut end = at + 3;
    while end < bytes.len() && is_name(bytes[end]) {
        end += 1;
    }
    Some(end)
}

/// The lookbehind `(?<![a-z0-9-])` at `at`: a `--` glued to a longer
/// identifier, a BEM modifier such as `.tab--active`, is no property. The
/// site's gotcha 135 (oddharsh/site#2120) added it to TOKEN and DEFINITION.
pub fn at_boundary(bytes: &[u8], at: usize) -> bool {
    at == 0 || !is_name(bytes[at - 1])
}

/// The lookbehind `(?<!style\(\s*)` at `at`: true when the text before `at`,
/// less any trailing `\s`, ends with `style(`.
pub fn after_style_paren(text: &str, at: usize) -> bool {
    let before = text[..at].trim_end_matches(is_js_space);
    before.ends_with("style(")
}

/// The next `-` at or after `from`.
fn next_dash(bytes: &[u8], from: usize) -> Option<usize> {
    memchr(b'-', bytes.get(from..)?).map(|off| from + off)
}

/// `/(?<![a-z0-9-])--[a-z0-9][a-z0-9-]*/g`: every custom-property-shaped
/// token, as ranges.
pub fn tokens(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(at) = next_dash(bytes, i) {
        match name_at(bytes, at).filter(|_| at_boundary(bytes, at)) {
            Some(end) => {
                out.push((at, end));
                i = end;
            }
            None => i = at + 1,
        }
    }
    out
}

/// `/(?<![a-z0-9-])(?<!style\(\s*)(--[a-z0-9][a-z0-9-]*)\s*:/g`: definitions,
/// as name ranges.
pub fn definitions(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(at) = next_dash(bytes, i) {
        i = at + 1;
        if at_boundary(bytes, at)
            && let Some(end) = name_at(bytes, at)
        {
            let colon = skip_space(text, end);
            if colon < bytes.len() && bytes[colon] == b':' && !after_style_paren(text, at) {
                out.push((at, end));
                i = colon + 1;
            }
        }
    }
    out
}

/// `/(?:var|style)\(\s*(--[a-z0-9][a-z0-9-]*)/g`: references, as name ranges.
///
/// Every match holds a `(` right after `var` or `style`, and the two words end
/// in different letters, so each `(` names at most one start. The leftmost `(`
/// with a match is also the leftmost match, which is what lets the scan walk
/// the parentheses in order.
pub fn references(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut from = 0;
    while let Some(off) = memchr(b'(', &bytes[from..]) {
        let paren = from + off;
        from = paren + 1;
        let opened = (paren >= i + 3 && &bytes[paren - 3..paren] == b"var") || (paren >= i + 5 && &bytes[paren - 5..paren] == b"style");
        if !opened {
            continue;
        }
        let start = skip_space(text, paren + 1);
        if let Some(end) = name_at(bytes, start) {
            out.push((start, end));
            i = end;
            from = end;
        }
    }
    out
}

/// `/(?:setProperty|getPropertyValue|removeProperty|getPropertyPriority)\(\s*(?![`"'])[^)]/g`.
///
/// With backtracking, `\s*` can give back one space for `[^)]` to take, so the
/// regex matches whenever the character after `(` exists and is neither a
/// quote nor `)`. A space counts, which is how `setProperty( "--x")` is flagged.
/// All four names contain `Property`, which never overlaps itself, so the scan
/// finds each `Property` and checks the letters around it.
pub fn dynamic_property_calls(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    for word in memmem::find_iter(bytes, b"Property") {
        let tail = &bytes[word + 8..];
        let call = if word >= i + 3 && &bytes[word - 3..word] == b"set" && tail.starts_with(b"(") {
            Some((word - 3, word + 9))
        } else if word >= i + 6 && &bytes[word - 6..word] == b"remove" && tail.starts_with(b"(") {
            Some((word - 6, word + 9))
        } else if word >= i + 3 && &bytes[word - 3..word] == b"get" && tail.starts_with(b"Value(") {
            Some((word - 3, word + 14))
        } else if word >= i + 3 && &bytes[word - 3..word] == b"get" && tail.starts_with(b"Priority(") {
            Some((word - 3, word + 17))
        } else {
            None
        };
        if let Some((start, next)) = call
            && next < bytes.len()
            && !matches!(bytes[next], b'`' | b'"' | b'\'' | b')')
        {
            out.push(start);
            i = next + 1;
        }
    }
    out
}

/// `/--[a-z0-9-]*\$\{/g`: a property name finished by a template literal.
pub fn template_names(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(at) = next_dash(bytes, i) {
        i = at + 1;
        if at + 1 < bytes.len() && bytes[at + 1] == b'-' {
            let mut end = at + 2;
            while end < bytes.len() && is_name(bytes[end]) {
                end += 1;
            }
            if bytes[end..].starts_with(b"${") {
                out.push(at);
                i = end + 2;
            }
        }
    }
    out
}

/// `/(?<![a-z0-9-])(?<!style\(\s*)(--[a-z0-9][a-z0-9-]*)\s*:[^;}]*;?/g`: one
/// declaration, as (declaration range, name range).
pub fn declarations(text: &str) -> Vec<((usize, usize), (usize, usize))> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(at) = next_dash(bytes, i) {
        i = at + 1;
        if at_boundary(bytes, at)
            && let Some(end) = name_at(bytes, at)
        {
            let colon = skip_space(text, end);
            if colon < bytes.len() && bytes[colon] == b':' && !after_style_paren(text, at) {
                let mut stop = colon + 1;
                while stop < bytes.len() && bytes[stop] != b';' && bytes[stop] != b'}' {
                    stop += 1;
                }
                if stop < bytes.len() && bytes[stop] == b';' {
                    stop += 1;
                }
                out.push(((at, stop), (at, end)));
                i = stop;
            }
        }
    }
    out
}
