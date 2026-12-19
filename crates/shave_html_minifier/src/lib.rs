//! HTML minifier for aadhar.sh's own pages: a byte-oriented, arena-backed port
//! of the site's `tools/lib/html-minify.ts`.
//!
//! Speed architecture:
//! - 256-entry ASCII byte-class table eliminates UTF-8 `char` decoding on the
//!   99.9% ASCII hot path.
//! - Zero-copy passthrough for attribute-free lowercase start tags (`<p>`,
//!   `<div>`, `<td>`, ...) and already-collapsed text runs.
//! - Reused scratch attribute vectors (`attrs_buf`, `kept_buf`) and one flat
//!   `arena: String` eliminate tens of thousands of per-tag heap allocations.
//! - Pre-built `memmem::Finder::new("</")` reused across raw elements.
//!
//! Modes via [`Options`]:
//! - `Options::default()` is byte-identical to `tools/lib/html-minify.ts`
//!   (74/74 `HTML_ORACLE=bytes` parity).
//! - `omit_head_body_start_tags` drops attribute-free `<head>`/`<body>` start
//!   tags, checked DOM-identical by Chrome's `DOMParser` (`HTML_ORACLE=dom`).
//! - `sota_extras` also hands JSON scripts and `style="..."` attributes to the
//!   `inline` callback, which always gets `<style>` and JavaScript bodies.

use std::borrow::Cow;
use std::fmt;

use memchr::{memchr, memmem};
pub use shave_diagnostics::Diagnostic;

/// Which inline block the `inline` callback is handed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineKind {
    /// A `<script>` body the TS treats as JavaScript (no type, `module`, or a
    /// type naming javascript or ecmascript).
    Script { module: bool },
    /// A `<style>` element body.
    Style,
    /// A `<script>` body typed `application/json`, `application/ld+json`,
    /// `importmap`, or `speculationrules`.
    Json,
    /// An inline `style="..."` attribute value (declaration list without braces).
    StyleAttr,
}

/// Minifies one inline block's body (already trimmed). Returns the new body.
pub type InlineMinify<'a> = &'a dyn Fn(InlineKind, &str) -> Result<String, Vec<Diagnostic>>;

#[derive(Clone, Default)]
pub struct Options<'a> {
    /// Drop an attribute-free `<head>` or `<body>` start tag where the HTML5
    /// parser infers it. Checked by the DOM mode of `tasks/oracle/html.ts`.
    pub omit_head_body_start_tags: bool,
    /// Also minify JSON `<script>` bodies and `style="..."` attributes via
    /// `inline`.
    pub sota_extras: bool,
    /// Called on every inline block. `None` keeps raw bodies less outer whitespace.
    pub inline: Option<InlineMinify<'a>>,
}

impl fmt::Debug for Options<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Options")
            .field("omit_head_body_start_tags", &self.omit_head_body_start_tags)
            .field("sota_extras", &self.sota_extras)
            .field("inline", &self.inline.map(|_| "<callback>"))
            .finish()
    }
}

pub fn minify(source: &str, options: &Options) -> Result<String, Vec<Diagnostic>> {
    if u32::try_from(source.len()).is_err() {
        return Err(vec![Diagnostic::new(
            format!("input is {} B, over the {} B limit: token offsets are u32; split the page", source.len(), u32::MAX),
            0,
            0,
        )]);
    }
    let mut state = State {
        src: source,
        arena: String::with_capacity(source.len() / 3),
        out: Vec::with_capacity(source.len() / 24),
        stack: Vec::with_capacity(32),
        sensitive: 0,
        held: None,
        attrs_buf: Vec::with_capacity(16),
        kept_buf: Vec::with_capacity(16),
        end_tag_finder: memmem::Finder::new(b"</"),
    };
    state.tokenize(options)?;
    Ok(state.render(options.omit_head_body_start_tags))
}

/// A token offset. `minify` refuses a source over `u32::MAX` bytes; the arena
/// passing it means a hook's output blew up, which is a bug to crash on.
#[inline]
fn offset(at: usize) -> u32 {
    u32::try_from(at).expect("token offset fits u32")
}

/// Why an inline hook's `output` can't go back into a `tag` body as-is: it
/// would end the element early, or (in a script) open a comment that changes
/// where the parser looks for `</script`.
fn hook_output_escapes(tag: &str, output: &str) -> Option<String> {
    let b = output.as_bytes();
    let end = if tag == "style" { &b"</style"[..] } else { &b"</script"[..] };
    let has = |needle: &[u8]| b.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle));
    if has(end) {
        return Some(format!(
            "the inline hook's output for a <{tag}> body contains \"{}\", which would end the element early; fix the hook or leave this block out",
            std::str::from_utf8(end).expect("ascii")
        ));
    }
    if tag == "script" && has(b"<!--") {
        return Some(format!(
            "the inline hook's output for a <{tag}> body contains \"<!--\", which would open a comment; fix the hook or leave this block out"
        ));
    }
    None
}

// ── tag tables (copies of the TS sets) ──────────────────────────────────────

#[inline]
fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link" | "meta" | "source" | "track" | "wbr"
    )
}
#[inline]
fn is_raw(tag: &str) -> bool {
    matches!(tag, "script" | "style" | "textarea" | "title" | "xmp" | "plaintext")
}
#[inline]
fn is_sensitive(tag: &str) -> bool {
    matches!(tag, "pre" | "textarea" | "code")
}
#[inline]
fn is_layout(tag: &str) -> bool {
    matches!(
        tag,
        "html"
            | "head"
            | "body"
            | "div"
            | "section"
            | "nav"
            | "blockquote"
            | "form"
            | "figure"
            | "header"
            | "footer"
            | "article"
            | "fieldset"
            | "aside"
            | "dialog"
            | "main"
            | "ol"
            | "ul"
            | "dl"
            | "menu"
            | "hgroup"
            | "select"
            | "optgroup"
            | "datalist"
            | "table"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "colgroup"
            | "map"
            | "picture"
            | "svg"
            | "g"
    )
}
#[inline]
fn is_content(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "li"
            | "td"
            | "th"
            | "dd"
            | "dt"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "button"
            | "summary"
            | "details"
            | "caption"
            | "legend"
            | "option"
            | "output"
            | "figcaption"
            | "noscript"
            | "template"
            | "label"
            | "address"
            | "object"
            | "canvas"
            | "iframe"
            | "audio"
            | "video"
            | "slot"
    )
}
fn is_p_closer(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "details"
            | "dialog"
            | "div"
            | "dl"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "search"
            | "section"
            | "table"
            | "ul"
    )
}
/// End tags a parser infers before the start tag `next` (HTML spec 13.1.2.4).
#[inline]
fn omit_before(tag: &str, next: &str) -> bool {
    match tag {
        "li" => next == "li",
        "dt" | "dd" => next == "dt" || next == "dd",
        "p" => is_p_closer(next),
        "option" => next == "option" || next == "optgroup",
        "optgroup" => next == "optgroup",
        "tr" => matches!(next, "tr" | "thead" | "tbody" | "tfoot"),
        "td" | "th" => matches!(next, "td" | "th" | "tr" | "thead" | "tbody" | "tfoot"),
        "thead" | "tbody" => next == "tbody" || next == "tfoot",
        "head" => next == "body",
        _ => false,
    }
}
#[inline]
fn omit_at_end(tag: &str) -> bool {
    matches!(tag, "li" | "dt" | "dd" | "option" | "optgroup" | "tr" | "td" | "th" | "tbody" | "tfoot" | "body" | "html")
}
#[inline]
fn p_keeps_end_in(tag: &str) -> bool {
    matches!(tag, "a" | "audio" | "del" | "ins" | "map" | "noscript" | "video")
}
#[inline]
fn drop_empty(name: &str) -> bool {
    matches!(name, "class" | "id" | "style" | "title" | "name" | "value")
}
#[inline]
fn is_boolean(name: &str) -> bool {
    matches!(
        name,
        "checked"
            | "disabled"
            | "hidden"
            | "selected"
            | "readonly"
            | "required"
            | "multiple"
            | "autofocus"
            | "novalidate"
            | "async"
            | "defer"
            | "nomodule"
            | "ismap"
            | "reversed"
            | "open"
            | "inert"
            | "formnovalidate"
            | "allowfullscreen"
            | "default"
            | "playsinline"
    )
}
/// An attribute value equal to this default goes.
#[inline]
fn default_value(tag: &str, name: &str) -> Option<&'static str> {
    match (tag, name) {
        ("img", "loading") => Some("eager"),
        ("button", "type") => Some("submit"),
        ("script", "type") => Some("text/javascript"),
        ("style", "type") => Some("text/css"),
        ("style", "media") => Some("all"),
        ("form", "method") => Some("get"),
        ("a", "target") => Some("_self"),
        ("area", "shape") => Some("rect"),
        _ => None,
    }
}
/// Every named reference the site's pages use. An unknown name stays as written.
fn entity(name: &str) -> Option<char> {
    Some(match name {
        "quot" => '"',
        "apos" => '\'',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "nbsp" => '\u{a0}',
        "middot" => '\u{b7}',
        "times" => '\u{d7}',
        "rarr" => '\u{2192}',
        "larr" => '\u{2190}',
        "uarr" => '\u{2191}',
        "darr" => '\u{2193}',
        "hellip" => '\u{2026}',
        "rsquo" => '\u{2019}',
        "lsquo" => '\u{2018}',
        "rdquo" => '\u{201d}',
        "ldquo" => '\u{201c}',
        "mdash" => '\u{2014}',
        "ndash" => '\u{2013}',
        "egrave" => '\u{e8}',
        "minus" => '\u{2212}',
        "copy" => '\u{a9}',
        "deg" => '\u{b0}',
        "ge" => '\u{2265}',
        "le" => '\u{2264}',
        "divide" => '\u{f7}',
        "sup2" => '\u{b2}',
        "rsaquo" => '\u{203a}',
        "lsaquo" => '\u{2039}',
        "plusmn" => '\u{b1}',
        "nacute" => '\u{144}',
        "micro" => '\u{b5}',
        "chi" => '\u{3c7}',
        "boxbox" => '\u{29c9}',
        "blacktriangle" => '\u{25b4}',
        "approx" => '\u{2248}',
        "dagger" => '\u{2020}',
        "Dagger" => '\u{2021}',
        "check" => '\u{2713}',
        "reg" => '\u{ae}',
        "trade" => '\u{2122}',
        "laquo" => '\u{ab}',
        "raquo" => '\u{bb}',
        "eacute" => '\u{e9}',
        "agrave" => '\u{e0}',
        "ccedil" => '\u{e7}',
        "uuml" => '\u{fc}',
        "ouml" => '\u{f6}',
        "auml" => '\u{e4}',
        "szlig" => '\u{df}',
        "ntilde" => '\u{f1}',
        "frac12" => '\u{bd}',
        "sup3" => '\u{b3}',
        "infin" => '\u{221e}',
        "ne" => '\u{2260}',
        "asymp" => '\u{2248}',
        "bull" => '\u{2022}',
        "colon" => ':',
        _ => return None,
    })
}
fn is_object_prototype_name(name: &str) -> bool {
    matches!(
        name,
        "constructor"
            | "hasOwnProperty"
            | "isPrototypeOf"
            | "propertyIsEnumerable"
            | "toLocaleString"
            | "toString"
            | "valueOf"
            | "__proto__"
            | "__defineGetter__"
            | "__defineSetter__"
            | "__lookupGetter__"
            | "__lookupSetter__"
    )
}

// ── ASCII byte-class tables (fast path; UTF-8 fallback only on b >= 0x80) ───

const C_ASCII_WS: u8 = 1 << 0; // JS \s in ASCII: ' ', \t..\r
const C_COLLAPSE: u8 = 1 << 1; // [ \t\n\r\f] (no \v)
const C_NAME_REST: u8 = 1 << 2; // [A-Za-z0-9_-]
const C_ATTR_NAME: u8 = 1 << 3; // ASCII [^\s"'>/=]
const C_BARE: u8 = 1 << 4; // ASCII [^\s"'=<>`]
const C_WORD: u8 = 1 << 5; // [A-Za-z0-9_]

const BCLASS: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut b = 0usize;
    while b < 128 {
        let mut c = 0u8;
        let ws = b == b' ' as usize || (b >= 9 && b <= 13);
        if ws {
            c |= C_ASCII_WS;
        }
        if b == b' ' as usize || b == b'\t' as usize || b == b'\n' as usize || b == b'\r' as usize || b == 0x0c {
            c |= C_COLLAPSE;
        }
        let word = (b >= b'A' as usize && b <= b'Z' as usize) || (b >= b'a' as usize && b <= b'z' as usize) || (b >= b'0' as usize && b <= b'9' as usize) || b == b'_' as usize;
        if word {
            c |= C_WORD | C_NAME_REST;
        } else if b == b'-' as usize {
            c |= C_NAME_REST;
        }
        if !ws && b != b'"' as usize && b != b'\'' as usize && b != b'>' as usize && b != b'/' as usize && b != b'=' as usize {
            c |= C_ATTR_NAME;
        }
        if !ws && b != b'"' as usize && b != b'\'' as usize && b != b'=' as usize && b != b'<' as usize && b != b'>' as usize && b != b'`' as usize {
            c |= C_BARE;
        }
        t[b] = c;
        b += 1;
    }
    t
};

/// JavaScript's `\s` (and what `trim()` strips).
#[inline]
fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}
#[inline]
fn is_word(b: u8) -> bool {
    BCLASS[b as usize] & C_WORD != 0
}
#[inline]
fn is_name_rest(b: u8) -> bool {
    BCLASS[b as usize] & C_NAME_REST != 0
}
#[inline]
fn is_attr_name_char(c: char) -> bool {
    !is_ws(c) && !matches!(c, '"' | '\'' | '>' | '/' | '=')
}
#[inline]
fn is_bare_char(c: char) -> bool {
    !is_ws(c) && !matches!(c, '"' | '\'' | '=' | '<' | '>' | '`')
}

/// ASCII-lowercased, borrowed when the source is already lower case.
#[inline]
fn lower(s: &str) -> Cow<'_, str> {
    if s.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(s.to_ascii_lowercase())
    } else {
        Cow::Borrowed(s)
    }
}
#[inline]
fn byte_at(src: &[u8], i: usize) -> Option<u8> {
    src.get(i).copied()
}
#[inline]
fn skip_ws(src: &str, bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            if BCLASS[b as usize] & C_ASCII_WS != 0 {
                i += 1;
            } else {
                break;
            }
        } else {
            let c = src[i..].chars().next().expect("valid utf-8");
            if is_ws(c) {
                i += c.len_utf8();
            } else {
                break;
            }
        }
    }
    i
}
#[inline]
fn js_trim(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut start = 0;
    while start < bytes.len() && bytes[start] < 0x80 && (BCLASS[bytes[start] as usize] & C_ASCII_WS != 0) {
        start += 1;
    }
    let mut end = bytes.len();
    while end > start && bytes[end - 1] < 0x80 && (BCLASS[bytes[end - 1] as usize] & C_ASCII_WS != 0) {
        end -= 1;
    }
    let s = &s[start..end];
    if s.as_bytes().first().is_some_and(|&b| b >= 0x80) || s.as_bytes().last().is_some_and(|&b| b >= 0x80) {
        s.trim_matches(is_ws)
    } else {
        s
    }
}
#[inline]
fn is_blank_info(s: &str) -> (bool, bool) {
    // Returns (is_blank, all_collapsible_ascii_ws).
    let bytes = s.as_bytes();
    let mut all_collapsible = true;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            let cls = BCLASS[b as usize];
            if cls & C_ASCII_WS == 0 {
                return (false, false);
            }
            if cls & C_COLLAPSE == 0 {
                all_collapsible = false;
            }
            i += 1;
        } else {
            all_collapsible = false;
            let c = s[i..].chars().next().expect("valid utf-8");
            if !is_ws(c) {
                return (false, false);
            }
            i += c.len_utf8();
        }
    }
    (true, all_collapsible)
}
#[inline]
fn find(bytes: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > bytes.len() {
        return None;
    }
    memmem::find(&bytes[from..], needle).map(|at| at + from)
}

/// `[ \t\n\r\f]+` to one space (bulk slice copy, zero per-char UTF-8 decoding).
fn collapse<'a>(s: &'a str) -> Cow<'a, str> {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut first_bad = None;
    while i < len {
        let b = bytes[i];
        if BCLASS[b as usize] & C_COLLAPSE != 0 && (b != b' ' || (i + 1 < len && BCLASS[bytes[i + 1] as usize] & C_COLLAPSE != 0)) {
            first_bad = Some(i);
            break;
        }
        i += 1;
    }
    let Some(mut at) = first_bad else {
        return Cow::Borrowed(s);
    };
    let mut out = String::with_capacity(len);
    out.push_str(&s[..at]);
    while at < len {
        // Consume collapsible run -> emit one ' '
        out.push(' ');
        while at < len && BCLASS[bytes[at] as usize] & C_COLLAPSE != 0 {
            at += 1;
        }
        let run_start = at;
        while at < len {
            let b = bytes[at];
            if BCLASS[b as usize] & C_COLLAPSE != 0 && (b != b' ' || (at + 1 < len && BCLASS[bytes[at + 1] as usize] & C_COLLAPSE != 0)) {
                break;
            }
            at += 1;
        }
        out.push_str(&s[run_start..at]);
    }
    Cow::Owned(out)
}

/// `\s+` to one space, borrowing directly if already normalized (99% of `class="..."`).
fn collapse_class<'a>(s: &'a str) -> Cow<'a, str> {
    let trimmed = js_trim(s);
    let bytes = trimmed.as_bytes();
    let mut needs = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            if BCLASS[b as usize] & C_ASCII_WS != 0 && (b != b' ' || (i + 1 < bytes.len() && BCLASS[bytes[i + 1] as usize] & C_ASCII_WS != 0)) {
                needs = true;
                break;
            }
            i += 1;
        } else {
            needs = true;
            break;
        }
    }
    if !needs {
        return Cow::Borrowed(trimmed);
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut run = false;
    for c in trimmed.chars() {
        if is_ws(c) {
            if !run {
                out.push(' ');
            }
            run = true;
        } else {
            out.push(c);
            run = false;
        }
    }
    Cow::Owned(out)
}

#[inline]
fn all_bare(v: &str) -> bool {
    let bytes = v.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            if BCLASS[b as usize] & C_BARE == 0 {
                return false;
            }
            i += 1;
        } else {
            let c = v[i..].chars().next().expect("utf-8");
            if !is_bare_char(c) {
                return false;
            }
            i += c.len_utf8();
        }
    }
    true
}

// ── references ──────────────────────────────────────────────────────────────

fn starts_reference(rest: &str) -> bool {
    let b = rest.as_bytes();
    if b.first() == Some(&b'#') {
        return true;
    }
    let w = b.iter().take_while(|&&c| is_word(c)).count();
    if w == 0 {
        return false;
    }
    if b.get(w) == Some(&b';') {
        return true;
    }
    let name = rest[..w].to_ascii_lowercase();
    let n = name.as_bytes();
    matches!(
        name.as_str(),
        "amp"
            | "lt"
            | "gt"
            | "quot"
            | "nbsp"
            | "copy"
            | "reg"
            | "not"
            | "shy"
            | "deg"
            | "micro"
            | "para"
            | "middot"
            | "times"
            | "divide"
            | "sect"
            | "uml"
            | "cent"
            | "pound"
            | "yen"
            | "laquo"
            | "raquo"
            | "plusmn"
            | "sup1"
            | "sup2"
            | "sup3"
            | "szlig"
            | "eth"
            | "thorn"
            | "aelig"
    ) || (n.len() == 6 && name.starts_with("frac") && n[4].is_ascii_digit() && n[5].is_ascii_digit())
        || (n.len() > 1 && n[0].is_ascii_alphabetic() && matches!(&name[1..], "grave" | "acute" | "circ" | "tilde" | "uml" | "ring" | "cedil"))
}

fn references(s: &str, base: usize) -> Result<Cow<'_, str>, Diagnostic> {
    let b = s.as_bytes();
    let Some(first) = memchr(b'&', b) else {
        return Ok(Cow::Borrowed(s));
    };
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    let mut i = first;
    loop {
        let at = i;
        let found: Option<(usize, Option<char>)> = if b.get(at + 1) == Some(&b'#') {
            let digits = b[at + 2..].iter().take_while(|c| c.is_ascii_digit()).count();
            let hex = || b[at + 3..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
            let (start, len, radix): (usize, usize, u32) = if digits > 0 && b.get(at + 2 + digits) == Some(&b';') {
                (at + 2, digits, 10)
            } else if matches!(b.get(at + 2), Some(b'x' | b'X')) && hex() > 0 && b.get(at + 3 + hex()) == Some(&b';') {
                (at + 3, hex(), 16)
            } else {
                (0, 0, 0)
            };
            if len == 0 {
                None
            } else {
                let mut value: u64 = 0;
                for &c in &b[start..start + len] {
                    let digit = (c as char).to_digit(radix).expect("scanned as a digit of this radix");
                    value = value.saturating_mul(u64::from(radix)).saturating_add(u64::from(digit));
                }
                let end = start + len + 1;
                match u32::try_from(value).ok().and_then(char::from_u32) {
                    Some(ch) => Some((end, Some(ch))),
                    None => {
                        return Err(Diagnostic::new(
                            "numeric reference names no Unicode scalar value (the TS would throw or emit a lone surrogate)",
                            (base + at) as u32,
                            (base + end) as u32,
                        ));
                    }
                }
            }
        } else {
            let w = b[at + 1..].iter().take_while(|&&c| is_word(c)).count();
            if w > 0 && b.get(at + 1 + w) == Some(&b';') {
                let name = &s[at + 1..at + 1 + w];
                if is_object_prototype_name(name) {
                    return Err(Diagnostic::new(
                        format!("&{name}; names an Object.prototype property the TS would stringify"),
                        (base + at) as u32,
                        (base + at + w + 2) as u32,
                    ));
                }
                Some((at + w + 2, entity(name)))
            } else {
                None
            }
        };
        match found {
            Some((end, Some(ch))) => {
                out.push_str(&s[last..at]);
                match ch {
                    '<' => out.push_str("&lt;"),
                    '&' => out.push_str(if starts_reference(&s[end..]) { "&amp;" } else { "&" }),
                    _ => out.push(ch),
                }
                last = end;
                i = end;
            }
            Some((end, None)) => i = end,
            None => i = at + 1,
        }
        match memchr(b'&', &b[i..]) {
            Some(rel) => i += rel,
            None => break,
        }
    }
    out.push_str(&s[last..]);
    Ok(Cow::Owned(out))
}

fn rcdata_unescape(s: &str, tag: &str) -> String {
    let b = s.as_bytes();
    let Some(first) = memchr(b'&', b) else {
        return s.to_owned();
    };
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    let mut i = first;
    while i + 4 <= b.len() {
        if b[i] == b'&' && b[i + 1..i + 4].eq_ignore_ascii_case(b"lt;") {
            let rest = &b[i + 4..];
            let closes = rest.first() == Some(&b'/') && rest.len() > tag.len() && rest[1..=tag.len()].eq_ignore_ascii_case(tag.as_bytes());
            if !closes {
                out.push_str(&s[last..i]);
                out.push('<');
                last = i + 4;
            }
            i += 4;
        } else {
            i += 1;
        }
    }
    out.push_str(&s[last..]);
    out
}

// ── compact arena-backed tokens ─────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Open,
    Close,
    Text,
    Raw,
    Other,
}

/// Slice into either `src` (source bytes) or `arena` (synthesized bytes) or a
/// static `" "` literal. Zero per-token `String` heap allocations!
#[derive(Clone, Copy)]
enum Slice {
    Empty,
    Space,
    Src(u32, u32),
    Arena(u32, u32),
}

impl Slice {
    #[inline]
    fn as_str<'a>(self, src: &'a str, arena: &'a str) -> &'a str {
        match self {
            Slice::Empty => "",
            Slice::Space => " ",
            Slice::Src(a, b) => &src[a as usize..b as usize],
            Slice::Arena(a, b) => &arena[a as usize..b as usize],
        }
    }
}

struct Tok {
    s: Slice,
    kind: Kind,
    tag: Slice,
    parent: Slice,
    /// Cached parent flags for O(1) text trimming in `render`.
    parent_layout: bool,
    parent_block: bool,
    omitted: bool,
}

#[derive(Clone, Copy)]
struct Attr<'a> {
    name: &'a str,
    value: Option<&'a str>,
    value_at: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quote {
    None,
    Double,
    Single,
}

struct OutAttr<'v> {
    name: Cow<'v, str>,
    value: Option<Cow<'v, str>>,
    quote: Quote,
}

/// Parse a start tag whose name ends at `name_end`, writing parsed attrs into `attrs_buf`.
/// Returns `Some((after, raw, self_close))` or `None` when no tag shape fits.
fn scan_start<'a>(src: &'a str, bytes: &[u8], name_end: usize, attrs_buf: &mut Vec<Attr<'a>>) -> Option<(usize, &'a str, bool)> {
    attrs_buf.clear();
    let mut p = name_end;
    let n = bytes.len();
    loop {
        let w = skip_ws(src, bytes, p);
        if w == p || w >= n {
            break;
        }
        let b0 = bytes[w];
        if b0 < 0x80 {
            if BCLASS[b0 as usize] & C_ATTR_NAME == 0 {
                break;
            }
        } else if !is_attr_name_char(src[w..].chars().next().expect("utf-8")) {
            break;
        }
        let mut e = w;
        while e < n {
            let b = bytes[e];
            if b < 0x80 {
                if BCLASS[b as usize] & C_ATTR_NAME == 0 {
                    break;
                }
                e += 1;
            } else {
                let c = src[e..].chars().next().expect("utf-8");
                if !is_attr_name_char(c) {
                    break;
                }
                e += c.len_utf8();
            }
        }
        let name = &src[w..e];
        let mut v = skip_ws(src, bytes, e);
        if byte_at(bytes, v) != Some(b'=') {
            attrs_buf.push(Attr {
                name,
                value: None,
                value_at: e,
            });
            p = e;
            continue;
        }
        v = skip_ws(src, bytes, v + 1);
        match byte_at(bytes, v) {
            Some(q @ (b'"' | b'\'')) => {
                let close = memchr(q, &bytes[v + 1..])? + v + 1;
                attrs_buf.push(Attr {
                    name,
                    value: Some(&src[v + 1..close]),
                    value_at: v + 1,
                });
                p = close + 1;
            }
            _ => {
                let mut b = v;
                while b < n {
                    let ch = bytes[b];
                    if ch < 0x80 {
                        if BCLASS[ch as usize] & C_BARE == 0 {
                            break;
                        }
                        b += 1;
                    } else {
                        let c = src[b..].chars().next().expect("utf-8");
                        if !is_bare_char(c) {
                            break;
                        }
                        b += c.len_utf8();
                    }
                }
                if b == v {
                    return None;
                }
                attrs_buf.push(Attr {
                    name,
                    value: Some(&src[v..b]),
                    value_at: v,
                });
                p = b;
            }
        }
    }
    let raw = &src[name_end..p];
    let mut e = skip_ws(src, bytes, p);
    let mut self_close = false;
    if byte_at(bytes, e) == Some(b'/') {
        self_close = true;
        e += 1;
    }
    (byte_at(bytes, e) == Some(b'>')).then_some((e + 1, raw, self_close))
}

#[inline]
fn find_end_tag(finder: &memmem::Finder<'_>, bytes: &[u8], tag: &str, from: usize) -> Option<usize> {
    let mut at = from;
    let tag_bytes = tag.as_bytes();
    while let Some(rel) = finder.find(&bytes[at..]) {
        let start = at + rel;
        let name = start + 2;
        if bytes.len() >= name + tag_bytes.len() && bytes[name..name + tag_bytes.len()].eq_ignore_ascii_case(tag_bytes) {
            return Some(start);
        }
        at = start + 1;
    }
    None
}

enum ScriptType {
    Js { module: bool },
    Json,
    Other,
}

fn script_type(raw: &str) -> ScriptType {
    let b = raw.as_bytes();
    let mut i = 0;
    while i + 4 <= b.len() {
        if b[i..i + 4].eq_ignore_ascii_case(b"type") && (i == 0 || !is_word(b[i - 1])) {
            let mut v = skip_ws(raw, b, i + 4);
            if byte_at(b, v) == Some(b'=') {
                v = skip_ws(raw, b, v + 1);
                if matches!(byte_at(b, v), Some(b'"' | b'\'')) {
                    v += 1;
                }
                let mut e = v;
                while e < b.len() {
                    let ch = b[e];
                    if ch < 0x80 {
                        if BCLASS[ch as usize] & C_ASCII_WS != 0 || matches!(ch, b'"' | b'\'' | b'>') {
                            break;
                        }
                        e += 1;
                    } else {
                        let c = raw[e..].chars().next().expect("utf-8");
                        if is_ws(c) {
                            break;
                        }
                        e += c.len_utf8();
                    }
                }
                if e > v {
                    let ty = raw[v..e].to_ascii_lowercase();
                    if ty == "module" {
                        return ScriptType::Js { module: true };
                    }
                    if ty.contains("javascript") || ty.contains("ecmascript") {
                        return ScriptType::Js { module: false };
                    }
                    if ty == "application/json" || ty == "application/ld+json" || ty == "importmap" || ty == "speculationrules" {
                        return ScriptType::Json;
                    }
                    return ScriptType::Other;
                }
            }
        }
        i += 1;
    }
    ScriptType::Js { module: false }
}

fn names_viewport(raw: &str) -> bool {
    let b = raw.as_bytes();
    (0..b.len().saturating_sub(3)).any(|i| {
        if !b[i..i + 4].eq_ignore_ascii_case(b"name") {
            return false;
        }
        let mut v = skip_ws(raw, b, i + 4);
        if byte_at(b, v) != Some(b'=') {
            return false;
        }
        v = skip_ws(raw, b, v + 1);
        let at = |v: usize| b.get(v..v + 8).is_some_and(|s| s.eq_ignore_ascii_case(b"viewport"));
        (matches!(byte_at(b, v), Some(b'"' | b'\'')) && at(v + 1)) || at(v)
    })
}

fn tighten_commas(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ',' {
            while out.ends_with(is_ws) {
                out.pop();
            }
            out.push(',');
            while chars.peek().is_some_and(|&n| is_ws(n)) {
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[inline]
fn lower_eq(v: &str, target: &str) -> bool {
    if v.is_ascii() {
        v.eq_ignore_ascii_case(target)
    } else {
        v.to_lowercase() == target
    }
}

#[allow(clippy::too_many_arguments)]
fn write_attributes<'a>(
    attrs: &[Attr<'a>],
    raw: &'a str,
    tag: &str,
    at: usize,
    after: usize,
    options: &Options<'_>,
    kept: &mut Vec<OutAttr<'a>>,
    html: &mut String,
) -> Result<(), Vec<Diagnostic>> {
    if attrs.is_empty() {
        return Ok(());
    }
    let viewport = tag == "meta" && names_viewport(raw);
    kept.clear();
    for attr in attrs {
        if !attr.name.is_ascii() {
            return Err(vec![Diagnostic::new(
                format!("non-ASCII attribute name {:?}: the TS sorts names by UTF-16 code unit", attr.name),
                at as u32,
                after as u32,
            )]);
        }
        let name = lower(attr.name);
        let mut value: Option<Cow<'a, str>> = attr.value.map(Cow::Borrowed);
        if let Some(v) = attr.value
            && memchr(b'&', v.as_bytes()).is_some()
        {
            value = Some(Cow::Owned(references(v, attr.value_at).map_err(|d| vec![d])?.replace("&lt;", "<")));
        }
        if name == "class"
            && let Some(v) = value
        {
            value = Some(match v {
                Cow::Borrowed(b) => collapse_class(b),
                Cow::Owned(o) => Cow::Owned(collapse_class(&o).into_owned()),
            });
        }
        if viewport
            && name == "content"
            && let Some(v) = &value
        {
            value = Some(Cow::Owned(tighten_commas(v)));
        }
        if options.sota_extras
            && name == "style"
            && let Some(minify) = options.inline
            && let Some(v) = &value
            && !v.trim().is_empty()
        {
            let minified = minify(InlineKind::StyleAttr, v.trim())?;
            value = Some(Cow::Owned(minified));
        }
        if let Some(v) = &value
            && let Some(default) = default_value(tag, &name)
            && lower_eq(v, default)
        {
            continue;
        }
        if value.as_deref() == Some("")
            && (drop_empty(&name) || name == "action" || (name == "content" && tag == "meta") || (name == "src" && tag != "script"))
            && !(tag == "option" && name == "value")
        {
            continue;
        }
        if is_boolean(&name) && value.as_deref().is_some_and(|v| v.is_empty() || lower_eq(v, &name)) {
            value = None;
        }
        let quote = match value.as_deref() {
            None | Some("") => Quote::None,
            Some(v) if all_bare(v) => Quote::None,
            Some(v) if memchr(b'"', v.as_bytes()).is_none() => Quote::Double,
            Some(_) => Quote::Single,
        };
        kept.push(OutAttr { name, value, quote });
    }
    if kept.len() > 1 {
        kept.sort_by(|a, b| (b.quote != Quote::None).cmp(&(a.quote != Quote::None)).then_with(|| a.name.cmp(&b.name)));
    }
    for out in kept.iter() {
        html.push(' ');
        html.push_str(&out.name);
        let Some(v) = out.value.as_deref().filter(|v| !v.is_empty()) else {
            continue;
        };
        html.push('=');
        match out.quote {
            Quote::None => html.push_str(v),
            Quote::Double => {
                html.push('"');
                html.push_str(v);
                html.push('"');
            }
            Quote::Single => {
                html.push('\'');
                if memchr(b'\'', v.as_bytes()).is_some() {
                    html.push_str(&v.replace('\'', "&#39;"));
                } else {
                    html.push_str(v);
                }
                html.push('\'');
            }
        }
    }
    Ok(())
}

// ── the pass ────────────────────────────────────────────────────────────────

struct State<'a> {
    src: &'a str,
    arena: String,
    out: Vec<Tok>,
    /// Stack of open element tags: (tag_slice, is_layout, is_block)
    stack: Vec<(Slice, bool, bool)>,
    sensitive: u32,
    held: Option<usize>,
    attrs_buf: Vec<Attr<'a>>,
    kept_buf: Vec<OutAttr<'a>>,
    end_tag_finder: memmem::Finder<'static>,
}

impl<'a> State<'a> {
    #[inline]
    fn arena_push(&mut self, text: &str) -> Slice {
        let start = offset(self.arena.len());
        self.arena.push_str(text);
        Slice::Arena(start, offset(self.arena.len()))
    }

    #[inline]
    fn intern_tag(&mut self, raw_start: usize, raw_end: usize) -> Slice {
        let raw = &self.src[raw_start..raw_end];
        if raw.bytes().any(|b| b.is_ascii_uppercase()) {
            let start = offset(self.arena.len());
            for b in raw.bytes() {
                self.arena.push(b.to_ascii_lowercase() as char);
            }
            Slice::Arena(start, offset(self.arena.len()))
        } else {
            Slice::Src(offset(raw_start), offset(raw_end))
        }
    }

    #[inline]
    fn tag_str(&self, s: Slice) -> &str {
        s.as_str(self.src, &self.arena)
    }

    #[inline]
    fn push(&mut self, tag: Slice) {
        let t = self.tag_str(tag);
        let sens = is_sensitive(t);
        let layout = is_layout(t);
        let block = layout || is_content(t);
        if sens {
            self.sensitive += 1;
        }
        self.stack.push((tag, layout, block));
    }

    #[inline]
    fn pop(&mut self) -> Slice {
        let (tag, _, _) = self.stack.pop().expect("pop runs only on a non-empty stack");
        if is_sensitive(self.tag_str(tag)) {
            self.sensitive -= 1;
        }
        tag
    }

    #[inline]
    fn close(&mut self, tag: Slice) {
        self.out.push(Tok {
            s: Slice::Empty,
            kind: Kind::Close,
            tag,
            parent: Slice::Empty,
            parent_layout: false,
            parent_block: false,
            omitted: false,
        });
        self.held = Some(self.out.len() - 1);
    }

    #[inline]
    fn settle(&mut self, next: Option<&str>) {
        let Some(held) = self.held.take() else { return };
        let tag = self.out[held].tag.as_str(self.src, &self.arena);
        let omit = match next {
            None if tag == "p" => !p_keeps_end_in(self.stack.last().map_or("", |&(t, _, _)| t.as_str(self.src, &self.arena))),
            None => omit_at_end(tag),
            Some(next) => omit_before(tag, next),
        };
        if omit {
            self.out[held].omitted = true;
        }
    }

    #[inline]
    fn text(&mut self, start: usize, end: usize) -> Result<(), Diagnostic> {
        let t = &self.src[start..end];
        let (top_slice, top_layout, top_block) = self.stack.last().copied().unwrap_or((Slice::Empty, true, true));
        let (blank, all_collapsible) = is_blank_info(t);
        if !blank || (!self.stack.is_empty() && !top_layout) {
            self.settle(Some("#text"));
        }
        let (s, kind) = if self.sensitive > 0 {
            let s = match references(t, start)? {
                Cow::Borrowed(_) => Slice::Src(offset(start), offset(end)),
                Cow::Owned(o) => self.arena_push(&o),
            };
            (s, Kind::Raw)
        } else {
            let s = if blank && all_collapsible {
                Slice::Space
            } else {
                match collapse(t) {
                    Cow::Borrowed(_) => match references(t, start)? {
                        Cow::Borrowed(_) => Slice::Src(offset(start), offset(end)),
                        Cow::Owned(o) => self.arena_push(&o),
                    },
                    Cow::Owned(c) => match references(&c, start)? {
                        Cow::Borrowed(_) => self.arena_push(&c),
                        Cow::Owned(o) => self.arena_push(&o),
                    },
                }
            };
            (s, Kind::Text)
        };
        self.out.push(Tok {
            s,
            kind,
            tag: Slice::Empty,
            parent: top_slice,
            parent_layout: top_layout,
            parent_block: top_block,
            omitted: false,
        });
        Ok(())
    }

    fn tokenize(&mut self, options: &Options) -> Result<(), Vec<Diagnostic>> {
        let src = self.src;
        let b = src.as_bytes();
        let n = b.len();
        let mut i = 0;
        while i < n {
            if b[i] != b'<' {
                let end = memchr(b'<', &b[i..]).map_or(n, |rel| i + rel);
                self.text(i, end).map_err(|d| vec![d])?;
                i = end;
                continue;
            }
            let c1 = byte_at(b, i + 1);
            if c1 == Some(b'!') {
                let end = if b[i..].starts_with(b"<!--") {
                    find(b, b"-->", i + 4).map(|e| e + 3)
                } else {
                    None
                }
                .or_else(|| memchr(b'>', &b[(i + 2).min(n)..]).map(|rel| (i + 2).min(n) + rel + 1));
                if let Some(end) = end {
                    let t = &src[i..end];
                    let start = i;
                    i = end;
                    if t.starts_with("<!--") {
                        if t.starts_with("<!--#") {
                            self.out.push(Tok {
                                s: Slice::Src(offset(start), offset(end)),
                                kind: Kind::Other,
                                tag: Slice::Empty,
                                parent: Slice::Empty,
                                parent_layout: false,
                                parent_block: false,
                                omitted: false,
                            });
                        }
                        continue;
                    }
                    let s = if t.len() >= 9 && t.as_bytes()[..9].eq_ignore_ascii_case(b"<!doctype") && &t[..9] != "<!doctype" {
                        let a = offset(self.arena.len());
                        self.arena.push_str("<!doctype");
                        self.arena.push_str(&t[9..]);
                        Slice::Arena(a, offset(self.arena.len()))
                    } else {
                        Slice::Src(offset(start), offset(end))
                    };
                    self.out.push(Tok {
                        s,
                        kind: Kind::Other,
                        tag: Slice::Empty,
                        parent: Slice::Empty,
                        parent_layout: false,
                        parent_block: false,
                        omitted: false,
                    });
                    continue;
                }
            } else if c1 == Some(b'/') && byte_at(b, i + 2).is_some_and(|c| c.is_ascii_alphabetic()) {
                let mut e = i + 3;
                while e < n && is_name_rest(b[e]) {
                    e += 1;
                }
                let g = skip_ws(src, b, e);
                if byte_at(b, g) == Some(b'>') {
                    let tag = self.intern_tag(i + 2, e);
                    i = g + 1;
                    let tag_s = self.tag_str(tag);
                    if is_void(tag_s) || !self.stack.iter().any(|&(st, _, _)| self.tag_str(st) == tag_s) {
                        continue;
                    }
                    self.settle(None);
                    while self.stack.last().is_some_and(|&(st, _, _)| self.tag_str(st) != self.tag_str(tag)) {
                        let open = self.pop();
                        self.close(open);
                        self.settle(None);
                    }
                    self.pop();
                    self.close(tag);
                    continue;
                }
            } else if c1.is_some_and(|c| c.is_ascii_alphabetic()) {
                let mut e = i + 2;
                while e < n && is_name_rest(b[e]) {
                    e += 1;
                }
                if let Some((after, raw, self_close)) = scan_start(src, b, e, &mut self.attrs_buf) {
                    let tag = self.intern_tag(i + 1, e);
                    if self.tag_str(tag) == "constructor" {
                        return Err(vec![Diagnostic::new(
                            "<constructor> hits Object.prototype in the TS's OMIT_BEFORE table",
                            i as u32,
                            after as u32,
                        )]);
                    }
                    let at = i;
                    i = after;
                    // Settle held close tag against this start tag.
                    if let Some(held) = self.held.take() {
                        let held_tag = self.out[held].tag.as_str(self.src, &self.arena);
                        let cur_tag = tag.as_str(self.src, &self.arena);
                        if omit_before(held_tag, cur_tag) {
                            self.out[held].omitted = true;
                        }
                    }
                    // Implicitly close open elements that this start tag closes.
                    while let Some(&(top, _, _)) = self.stack.last() {
                        if !omit_before(top.as_str(self.src, &self.arena), tag.as_str(self.src, &self.arena)) {
                            break;
                        }
                        let open = self.pop();
                        self.out.push(Tok {
                            s: Slice::Empty,
                            kind: Kind::Close,
                            tag: open,
                            parent: Slice::Empty,
                            parent_layout: false,
                            parent_block: false,
                            omitted: true,
                        });
                    }
                    let foreign = self_close && self.stack.iter().any(|&(st, _, _)| matches!(st.as_str(self.src, &self.arena), "svg" | "math"));
                    let void = is_void(tag.as_str(self.src, &self.arena));

                    // Fast zero-copy path for simple attribute-free tags like `<p>`, `<div>`, `<td>`!
                    let s = if self.attrs_buf.is_empty() && !self_close && after == e + 1 && matches!(tag, Slice::Src(..)) {
                        Slice::Src(offset(at), offset(after))
                    } else {
                        let arena_start = offset(self.arena.len());
                        self.arena.push('<');
                        // Copy tag name into arena (avoid borrow conflict by copying via small stack or slice).
                        match tag {
                            Slice::Src(a, b) => self.arena.push_str(&src[a as usize..b as usize]),
                            Slice::Arena(a, b) => {
                                let copy: String = self.arena[a as usize..b as usize].to_owned();
                                self.arena.push_str(&copy);
                            }
                            _ => {}
                        }
                        if !self.attrs_buf.is_empty() {
                            let tag_start = arena_start as usize + 1;
                            let tag_len = self.arena.len() - tag_start;
                            let mut stack_tag = [0u8; 32];
                            let owned_tag;
                            let tag_name: &str = if tag_len <= stack_tag.len() {
                                stack_tag[..tag_len].copy_from_slice(&self.arena.as_bytes()[tag_start..]);
                                std::str::from_utf8(&stack_tag[..tag_len]).expect("valid utf-8")
                            } else {
                                owned_tag = self.arena[tag_start..].to_owned();
                                &owned_tag
                            };
                            write_attributes(&self.attrs_buf, raw, tag_name, at, after, options, &mut self.kept_buf, &mut self.arena)?;
                        }
                        if foreign {
                            let written = &self.arena[arena_start as usize..];
                            if written.rfind('=').is_some_and(|eq| !written[eq..].contains(|c: char| c == '"' || c == '\'' || is_ws(c))) {
                                self.arena.push(' ');
                            }
                            self.arena.push_str("/>");
                        } else {
                            self.arena.push('>');
                        }
                        Slice::Arena(arena_start, offset(self.arena.len()))
                    };

                    let (parent, parent_layout, parent_block) = self.stack.last().copied().unwrap_or((Slice::Empty, true, true));
                    let kind = if void || foreign { Kind::Other } else { Kind::Open };
                    self.out.push(Tok {
                        s,
                        kind,
                        tag,
                        parent,
                        parent_layout,
                        parent_block,
                        omitted: false,
                    });
                    if void || foreign {
                        continue;
                    }
                    let tag_owned_check = tag.as_str(self.src, &self.arena);
                    if is_raw(tag_owned_check) {
                        let end = find_end_tag(&self.end_tag_finder, b, tag_owned_check, i);
                        let whole_end = end.unwrap_or(n);
                        let whole = &src[i..whole_end];
                        let inline = match tag_owned_check {
                            "style" => Some(InlineKind::Style),
                            "script" => match script_type(raw) {
                                ScriptType::Js { module } => Some(InlineKind::Script { module }),
                                ScriptType::Json if options.sota_extras => Some(InlineKind::Json),
                                _ => None,
                            },
                            _ => None,
                        };
                        let body_slice = match (inline, options.inline) {
                            (Some(kind), Some(minify)) => {
                                let trimmed = js_trim(whole);
                                if trimmed.is_empty() {
                                    Slice::Empty
                                } else {
                                    let minified = minify(kind, trimmed)?;
                                    if let Some(message) = hook_output_escapes(tag_owned_check, &minified) {
                                        return Err(vec![Diagnostic::new(message, offset(i), offset(whole_end))]);
                                    }
                                    self.arena_push(&minified)
                                }
                            }
                            (Some(_), None) => {
                                let trimmed = js_trim(whole);
                                let off = trimmed.as_ptr() as usize - src.as_ptr() as usize;
                                Slice::Src(offset(off), offset(off + trimmed.len()))
                            }
                            (None, _) => {
                                if tag_owned_check == "title" || tag_owned_check == "textarea" {
                                    let decoded = references(whole, i).map_err(|d| vec![d])?;
                                    let unescaped = rcdata_unescape(&decoded, tag_owned_check);
                                    self.arena_push(&unescaped)
                                } else {
                                    Slice::Src(offset(i), offset(whole_end))
                                }
                            }
                        };
                        self.out.push(Tok {
                            s: body_slice,
                            kind: Kind::Raw,
                            tag: Slice::Empty,
                            parent: Slice::Empty,
                            parent_layout: false,
                            parent_block: false,
                            omitted: false,
                        });
                        self.out.push(Tok {
                            s: Slice::Empty,
                            kind: Kind::Close,
                            tag,
                            parent: Slice::Empty,
                            parent_layout: false,
                            parent_block: false,
                            omitted: false,
                        });
                        self.held = None;
                        i = end.and_then(|end| memchr(b'>', &b[end..]).map(|rel| end + rel + 1)).unwrap_or(n);
                        continue;
                    }
                    self.push(tag);
                    continue;
                }
            }
            self.text(i, i + 1).map_err(|d| vec![d])?;
            i += 1;
        }
        self.settle(None);
        while !self.stack.is_empty() {
            let open = self.pop();
            self.close(open);
            self.settle(None);
        }
        Ok(())
    }

    /// Whitespace: trim at the edges of layout and content elements and beside
    /// a block-level sibling, where CSS draws no space, and drop whitespace-only
    /// runs between a layout element's children. Layout and content tags include
    /// inline ones (button, label), whose neighboring space is drawn, so the
    /// sibling test reads `is_p_closer` instead. A closed dialog isn't drawn, so
    /// the space beside it still separates the words on either side.
    fn render(&self, omit_start_tags: bool) -> String {
        let mut w = Writer {
            html: String::with_capacity(self.src.len()),
            pending: None,
        };
        let src = self.src;
        let arena = &self.arena;
        let out = &self.out;
        for (k, tok) in out.iter().enumerate() {
            match tok.kind {
                Kind::Text => {}
                Kind::Close => {
                    if !tok.omitted {
                        w.put("</");
                        w.html.push_str(tok.tag.as_str(src, arena));
                        w.html.push('>');
                    }
                    continue;
                }
                Kind::Open if omit_start_tags => {
                    let s = tok.s.as_str(src, arena);
                    if s == "<head>" || s == "<body>" {
                        w.put_pending();
                        w.pending = Some(if s == "<head>" { "<head>" } else { "<body>" });
                        continue;
                    }
                    w.put(s);
                    continue;
                }
                Kind::Open | Kind::Raw | Kind::Other => {
                    w.put(tok.s.as_str(src, arena));
                    continue;
                }
            }
            let mut s = tok.s.as_str(src, arena);
            if s == " " && tok.parent_layout {
                continue;
            }
            let block_sibling = |t: &Tok| {
                let tag = t.tag.as_str(src, arena);
                tag != "dialog" && is_p_closer(tag)
            };
            if s.starts_with(' ') {
                let trim_start = match k.checked_sub(1).map(|p| &out[p]) {
                    None => tok.parent_block,
                    Some(prev) => match prev.kind {
                        Kind::Open => {
                            tok.parent_block && prev.tag.as_str(src, arena) == tok.parent.as_str(src, arena)
                        }
                        Kind::Close => block_sibling(prev),
                        Kind::Text | Kind::Raw | Kind::Other => false,
                    },
                };
                if trim_start {
                    s = &s[1..];
                }
            }
            if s.ends_with(' ') {
                let trim_end = match out.get(k + 1) {
                    None => tok.parent_block,
                    Some(next) => match next.kind {
                        Kind::Close => tok.parent_block,
                        Kind::Open => block_sibling(next),
                        Kind::Text | Kind::Raw | Kind::Other => false,
                    },
                };
                if trim_end {
                    s = &s[..s.len() - 1];
                }
            }
            w.put(s);
        }
        w.put_pending();
        w.html
    }
}

/// The output, with an attribute-free `<head>` or `<body>` start tag held until
/// the next bytes show whether the parser would infer it (HTML spec 13.1.2.4).
struct Writer {
    html: String,
    pending: Option<&'static str>,
}

impl Writer {
    #[inline]
    fn put(&mut self, piece: &str) {
        if piece.is_empty() {
            return;
        }
        if let Some(start) = self.pending.take() {
            let b = piece.as_bytes();
            let name_len = b.iter().skip(1).take_while(|&&c| is_name_rest(c)).count();
            let opens = b[0] == b'<' && b.get(1).is_some_and(u8::is_ascii_alphabetic);
            let name = &piece[1.min(piece.len())..1 + name_len];
            let inferred = opens
                && (start == "<head>"
                    || !matches!(
                        name,
                        "base"
                            | "basefont"
                            | "bgsound"
                            | "link"
                            | "meta"
                            | "noframes"
                            | "noscript"
                            | "script"
                            | "style"
                            | "template"
                            | "title"
                            | "head"
                            | "body"
                            | "html"
                            | "frameset"
                    ));
            if !inferred {
                self.html.push_str(start);
            }
        }
        self.html.push_str(piece);
    }

    fn put_pending(&mut self) {
        if let Some(start) = self.pending.take() {
            self.html.push_str(start);
        }
    }
}
