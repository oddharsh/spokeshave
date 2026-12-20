//! HTML minifier for aadhar.sh's own pages: a port of the site's
//! `tools/lib/html-minify.ts`, byte for byte. One pass over tokens with a stack
//! of open elements, then one pass that settles whitespace. The README lists
//! every rule; the TS header gives the reason for each.
//!
//! Where the TS runs on JavaScript semantics the site never exercises (lone
//! surrogates from numeric references, `Object.prototype` names leaking out of
//! its lookup tables, Unicode attribute names sorted by UTF-16 code units), this
//! crate refuses the input instead of imitating the accident.

use std::borrow::Cow;
use std::fmt;

use memchr::{memchr, memmem};
pub use shave_diagnostics::Diagnostic;

/// Which inline block the `inline` callback is handed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineKind {
    /// A `<script>` body the TS treats as JavaScript (no type, `module`, or a
    /// type naming javascript or ecmascript).
    Script {
        module: bool,
    },
    Style,
}

/// Minifies one inline block's body (already trimmed). Returns the new body.
pub type InlineMinify<'a> = &'a dyn Fn(InlineKind, &str) -> Result<String, Vec<Diagnostic>>;

#[derive(Clone, Default)]
pub struct Options<'a> {
    /// Sort solely by attribute name, keeping common prefixes stable when values change quoting.
    pub sort_by_name: bool,
    /// Quote otherwise bare values after sorting, keeping DOM attribute order.
    pub quote_attributes: &'a [String],
    /// Called on every JavaScript `<script>` and every `<style>` body. `None`
    /// keeps the body's bytes less outer whitespace, as the TS does.
    pub inline: Option<InlineMinify<'a>>,
    /// Bespoke, off by default so the output stays byte-identical to the TS:
    /// drop an attribute-free `<head>` or `<body>` start tag where the parser
    /// infers it. Checked by the DOM mode of tasks/oracle/html.ts.
    pub omit_head_body_start_tags: bool,
}

impl fmt::Debug for Options<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Options")
            .field("omit_head_body_start_tags", &self.omit_head_body_start_tags)
            .field("sort_by_name", &self.sort_by_name)
            .field("quote_attributes", &self.quote_attributes)
            .field("inline", &self.inline.map(|_| "<callback>"))
            .finish()
    }
}

pub fn minify(source: &str, options: &Options) -> Result<String, Vec<Diagnostic>> {
    let mut state = State {
        src: source,
        out: Vec::with_capacity(source.len() / 16),
        stack: Vec::new(),
        sensitive: 0,
        held: None,
    };
    state.tokenize(options)?;
    Ok(state.render(options.omit_head_body_start_tags))
}

// ── tag tables (copies of the TS sets) ──────────────────────────────────────

fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "source"
            | "track"
            | "wbr"
    )
}
fn is_raw(tag: &str) -> bool {
    matches!(
        tag,
        "script" | "style" | "textarea" | "title" | "xmp" | "plaintext"
    )
}
fn is_sensitive(tag: &str) -> bool {
    matches!(tag, "pre" | "textarea" | "code")
}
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
fn omit_at_end(tag: &str) -> bool {
    matches!(
        tag,
        "li" | "dt"
            | "dd"
            | "option"
            | "optgroup"
            | "tr"
            | "td"
            | "th"
            | "tbody"
            | "tfoot"
            | "body"
            | "html"
    )
}
fn p_keeps_end_in(tag: &str) -> bool {
    matches!(
        tag,
        "a" | "audio" | "del" | "ins" | "map" | "noscript" | "video"
    )
}
fn drop_empty(name: &str) -> bool {
    matches!(name, "class" | "id" | "style" | "title" | "name" | "value")
}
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
        "dagger" => '†',
        "Dagger" => '‡',
        "check" => '✓',
        "reg" => '®',
        "trade" => '™',
        "laquo" => '«',
        "raquo" => '»',
        "eacute" => 'é',
        "agrave" => 'à',
        "ccedil" => 'ç',
        "uuml" => 'ü',
        "ouml" => 'ö',
        "auml" => 'ä',
        "szlig" => 'ß',
        "ntilde" => 'ñ',
        "frac12" => '½',
        "sup3" => '³',
        "infin" => '∞',
        "ne" => '≠',
        "asymp" => '≈',
        "bull" => '•',
        "colon" => ':',
        _ => return None,
    })
}
/// Names the TS's plain-object tables inherit from `Object.prototype`. A lookup
/// there returns a function, not a string, so the TS output is an accident.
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

// ── character classes (JavaScript's, which the TS used) ─────────────────────

/// JavaScript's `\s` (and what `trim()` strips).
fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}
/// `\w` without the `u` flag.
fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
fn is_name_rest(b: u8) -> bool {
    is_word(b) || b == b'-'
}
fn is_attr_name(c: char) -> bool {
    !is_ws(c) && !matches!(c, '"' | '\'' | '>' | '/' | '=')
}
fn is_bare(c: char) -> bool {
    !is_ws(c) && !matches!(c, '"' | '\'' | '=' | '<' | '>' | '`')
}
/// ASCII-lowercased, borrowed when the source is already lower case.
fn lower(s: &str) -> Cow<'_, str> {
    if s.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(s.to_ascii_lowercase())
    } else {
        Cow::Borrowed(s)
    }
}
fn char_at(src: &str, i: usize) -> Option<char> {
    src.get(i..).and_then(|s| s.chars().next())
}
fn byte_at(src: &str, i: usize) -> Option<u8> {
    src.as_bytes().get(i).copied()
}
fn skip_ws(src: &str, mut i: usize) -> usize {
    while let Some(c) = char_at(src, i)
        && is_ws(c)
    {
        i += c.len_utf8();
    }
    i
}
fn js_trim(s: &str) -> &str {
    s.trim_matches(is_ws)
}
fn is_blank(s: &str) -> bool {
    s.chars().all(is_ws)
}
fn find(src: &str, needle: &str, from: usize) -> Option<usize> {
    if from > src.len() {
        return None;
    }
    memmem::find(&src.as_bytes()[from..], needle.as_bytes()).map(|at| at + from)
}
/// `[ \t\n\r\f]+` to one space (the TS COLLAPSE regex: no \v, no Unicode).
fn collapse(s: &str) -> Cow<'_, str> {
    let is = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c');
    let bytes = s.as_bytes();
    // already collapsed: every whitespace byte is a lone space
    let needs = bytes
        .iter()
        .enumerate()
        .any(|(k, &b)| is(b) && (b != b' ' || bytes.get(k + 1).is_some_and(|&n| is(n))));
    if !needs {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut run = false;
    for c in s.chars() {
        if c.is_ascii() && is(c as u8) {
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
/// `\s+` to one space, Unicode whitespace included.
fn collapse_unicode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = false;
    for c in s.chars() {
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
    out
}

// ── references ──────────────────────────────────────────────────────────────

/// Is `rest` (what follows a decoded "&") the start of another reference? The
/// TS LEGACY regex: "#", a `\w+;`, or a legacy name browsers read without ";".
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
    // every legacy alternative is all word characters and ends at (?!\w), so it must be the whole run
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
    ) || (n.len() == 6
        && name.starts_with("frac")
        && n[4].is_ascii_digit()
        && n[5].is_ascii_digit())
        || (n.len() > 1
            && n[0].is_ascii_alphabetic()
            && matches!(
                &name[1..],
                "grave" | "acute" | "circ" | "tilde" | "uml" | "ring" | "cedil"
            ))
}

/// Decode `&#n;`, `&#xh;` and the named references in ENTITIES. "<" stays
/// escaped, and "&" stays escaped only where a bare one would start another
/// reference. `base` is `s`'s offset in the source, for diagnostics.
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
        // (match end, decoded char, or None to keep the text as written)
        let found: Option<(usize, Option<char>)> = if b.get(at + 1) == Some(&b'#') {
            let digits = b[at + 2..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            let hex = || {
                b[at + 3..]
                    .iter()
                    .take_while(|c| c.is_ascii_hexdigit())
                    .count()
            };
            let (start, len, radix): (usize, usize, u32) =
                if digits > 0 && b.get(at + 2 + digits) == Some(&b';') {
                    (at + 2, digits, 10)
                } else if matches!(b.get(at + 2), Some(b'x' | b'X'))
                    && hex() > 0
                    && b.get(at + 3 + hex()) == Some(&b';')
                {
                    (at + 3, hex(), 16)
                } else {
                    (0, 0, 0)
                };
            if len == 0 {
                None
            } else {
                let mut value: u64 = 0;
                for &c in &b[start..start + len] {
                    let digit = (c as char)
                        .to_digit(radix)
                        .expect("scanned as a digit of this radix");
                    value = value
                        .saturating_mul(u64::from(radix))
                        .saturating_add(u64::from(digit));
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
                        format!(
                            "&{name}; names an Object.prototype property the TS would stringify"
                        ),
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
                    '&' => out.push_str(if starts_reference(&s[end..]) {
                        "&amp;"
                    } else {
                        "&"
                    }),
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

/// RCDATA (`<title>`, `<textarea>`): `&lt;` (any case) turns back into "<"
/// unless it would spell the element's own end tag.
fn rcdata_unescape(s: &str, tag: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    let mut i = 0;
    while i + 4 <= b.len() {
        if b[i] == b'&' && b[i + 1..i + 4].eq_ignore_ascii_case(b"lt;") {
            let rest = &b[i + 4..];
            let closes = rest.first() == Some(&b'/')
                && rest.len() > tag.len()
                && rest[1..=tag.len()].eq_ignore_ascii_case(tag.as_bytes());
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

// ── tokens ──────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Open,
    Close,
    Text,
    Raw,
    Other,
}

struct Tok<'a> {
    s: Cow<'a, str>,
    kind: Kind,
    tag: Option<Cow<'a, str>>,
    parent: Option<Cow<'a, str>>,
    /// an end tag the parser infers, so it writes nothing
    omitted: bool,
}

struct Attr<'a> {
    name: &'a str,
    value: Option<&'a str>,
    /// byte offset of the value in the source
    value_at: usize,
}

struct StartTag<'a> {
    after: usize,
    attrs: Vec<Attr<'a>>,
    raw: &'a str,
    self_close: bool,
}

/// Parse a start tag whose name ends at `name_end`. None when no tag shape fits.
fn scan_start(src: &str, name_end: usize) -> Option<StartTag<'_>> {
    let mut attrs = Vec::new();
    let mut p = name_end;
    loop {
        let w = skip_ws(src, p);
        if w == p {
            break;
        }
        match char_at(src, w) {
            Some(c) if is_attr_name(c) => {}
            _ => break,
        }
        let mut e = w;
        while let Some(c) = char_at(src, e)
            && is_attr_name(c)
        {
            e += c.len_utf8();
        }
        let name = &src[w..e];
        let mut v = skip_ws(src, e);
        if byte_at(src, v) != Some(b'=') {
            attrs.push(Attr {
                name,
                value: None,
                value_at: e,
            });
            p = e;
            continue;
        }
        v = skip_ws(src, v + 1);
        match byte_at(src, v) {
            Some(q @ (b'"' | b'\'')) => {
                let close = memchr(q, &src.as_bytes()[v + 1..])? + v + 1;
                attrs.push(Attr {
                    name,
                    value: Some(&src[v + 1..close]),
                    value_at: v + 1,
                });
                p = close + 1;
            }
            _ => {
                let mut b = v;
                while let Some(c) = char_at(src, b)
                    && is_bare(c)
                {
                    b += c.len_utf8();
                }
                if b == v {
                    return None;
                }
                attrs.push(Attr {
                    name,
                    value: Some(&src[v..b]),
                    value_at: v,
                });
                p = b;
            }
        }
    }
    let raw = &src[name_end..p];
    let mut e = skip_ws(src, p);
    let mut self_close = false;
    if byte_at(src, e) == Some(b'/') {
        self_close = true;
        e += 1;
    }
    (byte_at(src, e) == Some(b'>')).then_some(StartTag {
        after: e + 1,
        attrs,
        raw,
        self_close,
    })
}

/// The first `</tag` at or after `from`, tag compared ASCII case-insensitively
/// and with no boundary after it (as the TS does).
fn find_end_tag(src: &str, tag: &str, from: usize) -> Option<usize> {
    let b = src.as_bytes();
    let finder = memmem::Finder::new("</");
    let mut at = from;
    while let Some(rel) = finder.find(&b[at..]) {
        let start = at + rel;
        let name = start + 2;
        if b.len() >= name + tag.len()
            && b[name..name + tag.len()].eq_ignore_ascii_case(tag.as_bytes())
        {
            return Some(start);
        }
        at = start + 1;
    }
    None
}

/// The TS isJs: the first `\btype\s*=\s*["']?([^"'\s>]+)` (case-insensitive) in
/// the raw attributes. None when the script is not JavaScript, else whether it
/// is a module.
fn script_kind(raw: &str) -> Option<bool> {
    let b = raw.as_bytes();
    let mut i = 0;
    while i + 4 <= b.len() {
        if b[i..i + 4].eq_ignore_ascii_case(b"type") && (i == 0 || !is_word(b[i - 1])) {
            let mut v = skip_ws(raw, i + 4);
            if byte_at(raw, v) == Some(b'=') {
                v = skip_ws(raw, v + 1);
                if matches!(byte_at(raw, v), Some(b'"' | b'\'')) {
                    v += 1;
                }
                let mut e = v;
                while let Some(c) = char_at(raw, e)
                    && !is_ws(c)
                    && !matches!(c, '"' | '\'' | '>')
                {
                    e += c.len_utf8();
                }
                if e > v {
                    let ty = raw[v..e].to_lowercase();
                    let module = ty == "module";
                    return (module || ty.contains("javascript") || ty.contains("ecmascript"))
                        .then_some(module);
                }
            }
        }
        i += 1;
    }
    Some(false)
}

/// The TS `/name\s*=\s*["']?viewport/i` anywhere in the raw attributes.
fn names_viewport(raw: &str) -> bool {
    let b = raw.as_bytes();
    (0..b.len().saturating_sub(3)).any(|i| {
        if !b[i..i + 4].eq_ignore_ascii_case(b"name") {
            return false;
        }
        let mut v = skip_ws(raw, i + 4);
        if byte_at(raw, v) != Some(b'=') {
            return false;
        }
        v = skip_ws(raw, v + 1);
        let at = |v: usize| {
            b.get(v..v + 8)
                .is_some_and(|s| s.eq_ignore_ascii_case(b"viewport"))
        };
        (matches!(byte_at(raw, v), Some(b'"' | b'\'')) && at(v + 1)) || at(v)
    })
}

/// `\s*,\s*` to ",".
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

/// `v.toLowerCase() === target` for an ASCII `target`, without allocating when
/// `v` is ASCII (Unicode lowercasing can still reach ASCII: U+212A KELVIN SIGN is "k").
fn lower_eq(v: &str, target: &str) -> bool {
    if v.is_ascii() {
        v.eq_ignore_ascii_case(target)
    } else {
        v.to_lowercase() == target
    }
}

/// Attributes: sorted (quoted values first, then by name), unquoted where the
/// value allows, and empty or default values dropped. Appends to `html`.
fn attributes(
    start: &StartTag<'_>,
    tag: &str,
    at: usize,
    html: &mut String,
    options: &Options,
) -> Result<(), Diagnostic> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Quote {
        None,
        Double,
        Single,
    }
    struct Out<'v> {
        name: Cow<'v, str>,
        value: Option<Cow<'v, str>>,
        quote: Quote,
    }
    if start.attrs.is_empty() {
        return Ok(());
    }
    let viewport = tag == "meta" && names_viewport(start.raw);
    let mut kept: Vec<Out> = Vec::with_capacity(start.attrs.len());
    for attr in &start.attrs {
        if !attr.name.is_ascii() {
            return Err(Diagnostic::new(
                format!(
                    "non-ASCII attribute name {:?}: the TS sorts names by UTF-16 code unit",
                    attr.name
                ),
                at as u32,
                start.after as u32,
            ));
        }
        let name = lower(attr.name);
        let mut value: Option<Cow<str>> = attr.value.map(Cow::Borrowed);
        if let Some(v) = attr.value
            && v.contains('&')
        {
            value = Some(Cow::Owned(
                references(v, attr.value_at)?.replace("&lt;", "<"),
            ));
        }
        if name == "class"
            && let Some(v) = &value
            && v.contains(is_ws)
        {
            value = Some(Cow::Owned(collapse_unicode(js_trim(v))));
        }
        if viewport
            && name == "content"
            && let Some(v) = &value
        {
            value = Some(Cow::Owned(tighten_commas(v)));
        }
        if let Some(v) = &value
            && let Some(default) = default_value(tag, &name)
            && lower_eq(v, default)
        {
            continue;
        }
        if value.as_deref() == Some("")
            && (drop_empty(&name)
                || name == "action"
                || (name == "content" && tag == "meta")
                || (name == "src" && tag != "script"))
            && !(tag == "option" && name == "value")
        {
            continue;
        }
        // A boolean loses only an empty or self-named value: hidden="until-found" is a different state from hidden.
        if is_boolean(&name)
            && value
                .as_deref()
                .is_some_and(|v| v.is_empty() || lower_eq(v, &name))
        {
            value = None;
        }
        let quote = match value.as_deref() {
            None | Some("") => Quote::None,
            Some(v) if v.chars().all(is_bare) => Quote::None,
            Some(v) if !v.contains('"') => Quote::Double,
            Some(_) => Quote::Single,
        };
        kept.push(Out { name, value, quote });
    }
    // quoted values first, then the rest, each group by name (minify-html's order); stable, like Array.sort
    kept.sort_by(|a, b| {
        if options.sort_by_name {
            return a.name.cmp(&b.name);
        }
        (b.quote != Quote::None)
            .cmp(&(a.quote != Quote::None))
            .then_with(|| a.name.cmp(&b.name))
    });
    for out in &kept {
        html.push(' ');
        html.push_str(&out.name);
        let Some(v) = out.value.as_deref().filter(|v| !v.is_empty()) else {
            continue;
        };
        html.push('=');
        let quote = if out.quote == Quote::None && options.quote_attributes.iter().any(|k| k == &out.name) {
            Quote::Double
        } else {
            out.quote
        };
        match quote {
            Quote::None => html.push_str(v),
            Quote::Double => {
                html.push('"');
                html.push_str(v);
                html.push('"');
            }
            Quote::Single => {
                html.push('\'');
                html.push_str(&v.replace('\'', "&#39;"));
                html.push('\'');
            }
        }
    }
    Ok(())
}

// ── the pass ────────────────────────────────────────────────────────────────

struct State<'a> {
    src: &'a str,
    out: Vec<Tok<'a>>,
    stack: Vec<Cow<'a, str>>,
    /// open <pre>, <textarea> and <code> elements
    sensitive: u32,
    /// the last end tag, already in `out`, whose bytes wait on what follows it
    held: Option<usize>,
}

impl<'a> State<'a> {
    fn push(&mut self, tag: Cow<'a, str>) {
        if is_sensitive(&tag) {
            self.sensitive += 1;
        }
        self.stack.push(tag);
    }

    fn pop(&mut self) -> Cow<'a, str> {
        let tag = self
            .stack
            .pop()
            .expect("pop runs only on a non-empty stack");
        if is_sensitive(&tag) {
            self.sensitive -= 1;
        }
        tag
    }

    fn close(&mut self, tag: Cow<'a, str>) {
        self.out.push(Tok {
            s: Cow::Borrowed(""),
            kind: Kind::Close,
            tag: Some(tag),
            parent: None,
            omitted: false,
        });
        self.held = Some(self.out.len() - 1);
    }

    /// Settle the held end tag: empty it if the next start tag (or, with None,
    /// the parent's end) lets the parser infer it.
    fn settle(&mut self, next: Option<&str>) {
        let Some(held) = self.held.take() else { return };
        let tag = self.out[held]
            .tag
            .as_deref()
            .expect("a held token is an end tag");
        let omit = match next {
            None if tag == "p" => !p_keeps_end_in(self.stack.last().map_or("", |t| t)),
            None => omit_at_end(tag),
            Some(next) => omit_before(tag, next),
        };
        if omit {
            self.out[held].omitted = true;
        }
    }

    fn text(&mut self, t: &'a str, at: usize) -> Result<(), Diagnostic> {
        let top = self.stack.last().cloned();
        let blank = is_blank(t);
        // text keeps a held end tag; so does whitespace that will survive (any parent but a layout one)
        if !blank || top.as_deref().is_some_and(|top| !is_layout(top)) {
            self.settle(Some("#text"));
        }
        let (s, kind) = if self.sensitive > 0 {
            (references(t, at)?, Kind::Raw)
        } else {
            // a run of only collapsible whitespace is one space
            let s = if blank
                && t.bytes()
                    .all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c'))
            {
                Cow::Borrowed(" ")
            } else {
                match collapse(t) {
                    Cow::Borrowed(c) => references(c, at)?,
                    Cow::Owned(c) => Cow::Owned(references(&c, at)?.into_owned()),
                }
            };
            (s, Kind::Text)
        };
        self.out.push(Tok {
            s,
            kind,
            tag: None,
            parent: top,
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
                self.text(&src[i..end], i).map_err(|d| vec![d])?;
                i = end;
                continue;
            }
            let c1 = byte_at(src, i + 1);
            if c1 == Some(b'!') {
                // <!-- ... -->, and the other <!...> forms (an unterminated comment falls through to them)
                let end = if src[i..].starts_with("<!--") {
                    find(src, "-->", i + 4).map(|e| e + 3)
                } else {
                    None
                }
                .or_else(|| find(src, ">", i + 2).map(|e| e + 1));
                if let Some(end) = end {
                    let t = &src[i..end];
                    i = end;
                    if t.starts_with("<!--") {
                        if t.starts_with("<!--#") {
                            self.out.push(Tok {
                                s: Cow::Borrowed(t),
                                kind: Kind::Other,
                                tag: None,
                                parent: None,
                                omitted: false,
                            });
                        }
                        continue;
                    }
                    let s = if t.len() >= 9 && t.as_bytes()[..9].eq_ignore_ascii_case(b"<!doctype")
                    {
                        Cow::Owned(format!("<!doctype{}", &t[9..]))
                    } else {
                        Cow::Borrowed(t)
                    };
                    self.out.push(Tok {
                        s,
                        kind: Kind::Other,
                        tag: None,
                        parent: None,
                        omitted: false,
                    });
                    continue;
                }
            } else if c1 == Some(b'/')
                && byte_at(src, i + 2).is_some_and(|c| c.is_ascii_alphabetic())
            {
                let mut e = i + 3;
                while byte_at(src, e).is_some_and(is_name_rest) {
                    e += 1;
                }
                let g = skip_ws(src, e);
                if byte_at(src, g) == Some(b'>') {
                    let tag = lower(&src[i + 2..e]);
                    i = g + 1;
                    // a stray end tag means nothing
                    if is_void(&tag) || !self.stack.contains(&tag) {
                        continue;
                    }
                    self.settle(None);
                    while self.stack.last().is_some_and(|t| *t != tag) {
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
                while byte_at(src, e).is_some_and(is_name_rest) {
                    e += 1;
                }
                if let Some(start) = scan_start(src, e) {
                    let tag = lower(&src[i + 1..e]);
                    if tag == "constructor" {
                        return Err(vec![Diagnostic::new(
                            "<constructor> hits Object.prototype in the TS's OMIT_BEFORE table",
                            i as u32,
                            start.after as u32,
                        )]);
                    }
                    let at = i;
                    i = start.after;
                    self.settle(Some(&tag));
                    // A start tag the parser lets close the open element closes it here too, with its end tag omitted.
                    while let Some(top) = self.stack.last()
                        && omit_before(top, &tag)
                    {
                        let open = self.pop();
                        self.out.push(Tok {
                            s: Cow::Borrowed(""),
                            kind: Kind::Close,
                            tag: Some(open),
                            parent: None,
                            omitted: true,
                        });
                    }
                    // in SVG and MathML a "/>" closes the element, so it stays; in HTML it means nothing
                    let foreign =
                        start.self_close && self.stack.iter().any(|s| s == "svg" || s == "math");
                    let void = is_void(&tag);
                    let s = if matches!(tag, Cow::Borrowed(_)) && byte_at(src, e) == Some(b'>') {
                        Cow::Borrowed(&src[at..start.after])
                    } else {
                        let mut s = String::with_capacity(start.after - at);
                        s.push('<');
                        s.push_str(&tag);
                        attributes(&start, &tag, at, &mut s, options)
                            .map_err(|d| vec![d])?;

                        if foreign {
                            // `<a x=y/>` would read the "/" into the value (the tag name holds no "=")
                            if s.rfind('=').is_some_and(|eq| {
                                !s[eq..].contains(|c: char| c == '"' || c == '\'' || is_ws(c))
                            }) {
                                s.push(' ');
                            }
                            s.push_str("/>");
                        } else {
                            s.push('>');
                        }
                        Cow::Owned(s)
                    };
                    let parent = self.stack.last().cloned();
                    let kind = if void || foreign {
                        Kind::Other
                    } else {
                        Kind::Open
                    };
                    self.out.push(Tok {
                        s,
                        kind,
                        tag: Some(tag.clone()),
                        parent,
                        omitted: false,
                    });
                    if void || foreign {
                        continue;
                    }
                    if is_raw(&tag) {
                        let end = find_end_tag(src, &tag, i);
                        let whole = &src[i..end.unwrap_or(n)];
                        let inline = match &*tag {
                            "style" => Some(InlineKind::Style),
                            "script" => {
                                script_kind(start.raw).map(|module| InlineKind::Script { module })
                            }
                            _ => None,
                        };
                        let mut body: Cow<str> = match (inline, options.inline) {
                            (Some(kind), Some(minify)) => Cow::Owned(minify(kind, js_trim(whole))?),
                            (Some(_), None) => Cow::Borrowed(js_trim(whole)),
                            (None, _) => Cow::Borrowed(whole),
                        };
                        // RCDATA: references apply and tags don't, so "<" needs no escape unless it would close the element
                        if tag == "title" || tag == "textarea" {
                            body = Cow::Owned(rcdata_unescape(
                                &references(&body, i).map_err(|d| vec![d])?,
                                &tag,
                            ));
                        }
                        self.out.push(Tok {
                            s: body,
                            kind: Kind::Raw,
                            tag: None,
                            parent: None,
                            omitted: false,
                        });
                        self.out.push(Tok {
                            s: Cow::Borrowed(""),
                            kind: Kind::Close,
                            tag: Some(tag),
                            parent: None,
                            omitted: false,
                        });
                        self.held = None;
                        i = end
                            .and_then(|end| memchr(b'>', &b[end..]).map(|rel| end + rel + 1))
                            .unwrap_or(n);
                        continue;
                    }
                    self.push(tag);
                    continue;
                }
            }
            // no tag shape fits: the "<" is text on its own
            self.text(&src[i..i + 1], i).map_err(|d| vec![d])?;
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

    /// Whitespace: trim at the edges of layout and content elements, drop
    /// whitespace-only runs between a layout element's children.
    fn render(&self, omit_start_tags: bool) -> String {
        let mut w = Writer {
            html: String::with_capacity(self.src.len()),
            pending: None,
        };
        for (k, tok) in self.out.iter().enumerate() {
            match tok.kind {
                Kind::Text => {}
                Kind::Close => {
                    if !tok.omitted {
                        w.put("</");
                        w.html
                            .push_str(tok.tag.as_deref().expect("an end tag has a name"));
                        w.html.push('>');
                    }
                    continue;
                }
                Kind::Open if omit_start_tags && (tok.s == "<head>" || tok.s == "<body>") => {
                    w.put_pending();
                    w.pending = Some(if tok.s == "<head>" {
                        "<head>"
                    } else {
                        "<body>"
                    });
                    continue;
                }
                Kind::Open | Kind::Raw | Kind::Other => {
                    w.put(&tok.s);
                    continue;
                }
            }
            let parent = tok.parent.as_deref();
            let layout = parent.is_none_or(is_layout);
            let block = layout || parent.is_some_and(is_content);
            let mut s: &str = &tok.s;
            if s == " " && layout {
                continue;
            }
            let prev = k.checked_sub(1).map(|p| &self.out[p]);
            let next = self.out.get(k + 1);
            let sibling = |tag: &str| tag != "dialog" && is_p_closer(tag);
            if s.starts_with(' ')
                && match prev {
                    None => block,
                    Some(p) if p.kind == Kind::Open => block && p.tag.as_deref() == parent,
                    Some(p) => p.kind == Kind::Close && p.tag.as_deref().is_some_and(sibling),
                }
            {
                s = &s[1..];
            }
            if s.ends_with(' ')
                && match next {
                    None => block,
                    Some(n) if n.kind == Kind::Close => block,
                    Some(n) => n.kind == Kind::Open && n.tag.as_deref().is_some_and(sibling),
                }
            {
                s = &s[..s.len() - 1];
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
    fn put(&mut self, piece: &str) {
        if piece.is_empty() {
            return;
        }
        if let Some(start) = self.pending.take() {
            let b = piece.as_bytes();
            let name_len = b.iter().skip(1).take_while(|&&c| is_name_rest(c)).count();
            let opens = b[0] == b'<' && b.get(1).is_some_and(u8::is_ascii_alphabetic);
            let name = &piece[1.min(piece.len())..1 + name_len];
            // head: the first thing inside is an element. body: the first thing
            // inside is an element the "after head" insertion mode would not
            // move into <head> (or treat as another html/head/body/frameset).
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

#[test]
fn quote_bare_values_without_moving_attributes() {
    let keys = ["role".into()];
    let options = Options { quote_attributes: &keys, ..Default::default() };
    let html = r#"<div role="button" id="x" title="a b"></div>"#;
    assert_eq!(minify(html, &options).unwrap(), r#"<div title="a b" id=x role="button"></div>"#);
}
