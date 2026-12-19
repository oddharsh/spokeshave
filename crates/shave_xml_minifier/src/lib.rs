//! SVG and XML minifier for aadhar.sh's own icons, sitemaps and feeds.
//!
//! Zero-copy `Cow<'a, str>` tree: attributes and text runs without entities or
//! control line endings borrow straight from the source string.
//!
//! Two modes via [`Options`]:
//! - Default (`svg_optimize: false`): strict XML/SVG tree preservation with
//!   comments dropped, ignorable whitespace dropped, entities decoded, empty
//!   elements self-closed, and `<path d>` respelled strictly.
//! - SOTA SVG (`Options::sota_svg()`): additionally applies geometrically exact
//!   fixed-point DP path compression, safe internal `<defs>` ID renaming
//!   (leaving `<view>` and external IDs untouched), provable SVG default
//!   attribute pruning, identity `<g>` unwrapping, and inline `style=""`
//!   minification. Automatically bypassed on BIMI Tiny-PS logos.

mod path;

use std::borrow::Cow;

use rustc_hash::{FxHashMap, FxHashSet};
pub use shave_diagnostics::Diagnostic;

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Enable semantically equivalent SVG optimizations (exact geometric path
    /// DP, internal `<defs>` ID renaming, provable SVG default pruning, empty
    /// `<g>` unwrapping, and inline `style` minification). Skipped on
    /// `baseProfile="tiny-ps"` (BIMI) SVGs.
    pub svg_optimize: bool,
}

impl Options {
    pub fn sota_svg() -> Self {
        Self { svg_optimize: true }
    }
}

/// Nesting deeper than this is refused. The site's deepest file nests under 10.
const DEPTH_MAX: usize = 256;

/// Elements whose whitespace-only text is kept: SVG text content, and the
/// text-bearing elements of RSS and Atom feeds. Matched on the local name.
const PRESERVE_WHITESPACE: [&str; 12] =
    ["text", "tspan", "textPath", "title", "desc", "style", "script", "summary", "content", "description", "subtitle", "rights"];

/// Lookup table for ASCII XML name characters (`[A-Za-z0-9:_.-]` or `>= 0x80`).
const NAME_CHAR: [bool; 256] = {
    let mut t = [false; 256];
    let mut b = 0usize;
    while b < 256 {
        t[b] = (b >= b'A' as usize && b <= b'Z' as usize)
            || (b >= b'a' as usize && b <= b'z' as usize)
            || (b >= b'0' as usize && b <= b'9' as usize)
            || b == b':' as usize
            || b == b'_' as usize
            || b == b'-' as usize
            || b == b'.' as usize
            || b >= 0x80;
        b += 1;
    }
    t
};

pub fn minify(source: &str, options: &Options) -> Result<String, Vec<Diagnostic>> {
    let mut document = Parser { source, bytes: source.as_bytes(), pos: 0 }.document().map_err(|d| vec![d])?;
    let mut out = String::with_capacity(source.len());
    out.push_str(document.declaration);
    // BIMI validators check a Tiny-PS logo as authored, so its paths and structure stay put.
    let is_tiny_ps = document.root.attributes.iter().any(|a| a.name == "baseProfile" && a.value == "tiny-ps");
    let is_svg = local_name(document.root.name) == "svg";
    let svg_opt = options.svg_optimize && is_svg && !is_tiny_ps;

    let id_map = if svg_opt {
        optimize_svg_tree(&mut document.root)
    } else {
        FxHashMap::default()
    };

    let mut printer = Printer {
        out,
        rewrite_paths: !is_tiny_ps,
        geometric_paths: svg_opt,
        svg_opt,
        id_map,
    };
    printer.element(&document.root, false, false).map_err(|d| vec![d])?;
    Ok(printer.out)
}

struct Document<'a> {
    /// The `<?xml ...?>` declaration as written, or empty.
    declaration: &'a str,
    root: Element<'a>,
}

struct Element<'a> {
    name: &'a str,
    attributes: Vec<Attribute<'a>>,
    children: Vec<Node<'a>>,
}

struct Attribute<'a> {
    name: &'a str,
    /// Decoded and normalized: borrows from `source` when no entities or control whitespace appear.
    value: Cow<'a, str>,
    /// Byte range of the value between its quotes, for diagnostics.
    start: usize,
    end: usize,
}

enum Node<'a> {
    Element(Element<'a>),
    /// Decoded character data, with line endings normalized.
    Text(Cow<'a, str>),
    /// A CDATA section's content, printed back verbatim.
    CData(&'a str),
}

#[inline]
fn local_name(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

// ── Safe SVG tree optimizations (only when `options.svg_optimize == true`) ──

const ID_ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

fn short_id(mut idx: usize) -> String {
    let mut bytes = Vec::new();
    loop {
        bytes.push(ID_ALPHABET[idx % ID_ALPHABET.len()]);
        if idx < ID_ALPHABET.len() {
            break;
        }
        idx = idx / ID_ALPHABET.len() - 1;
    }
    bytes.reverse();
    String::from_utf8(bytes).expect("ASCII")
}

/// Collects internal `<defs>` IDs (never `<view>` or external targets) and
/// builds a frequency-ranked shortest-name rename map, skipping any IDs already
/// present elsewhere in the document.
fn optimize_svg_tree<'a>(root: &mut Element<'a>) -> FxHashMap<String, String> {
    let mut all_ids: FxHashSet<String> = FxHashSet::default();
    let mut defs_ids: Vec<String> = Vec::new();
    let mut defs_id_set: FxHashSet<String> = FxHashSet::default();
    let mut ref_counts: FxHashMap<String, usize> = FxHashMap::default();

    fn walk_ids(
        el: &Element<'_>,
        in_defs: bool,
        all_ids: &mut FxHashSet<String>,
        defs_ids: &mut Vec<String>,
        defs_id_set: &mut FxHashSet<String>,
        ref_counts: &mut FxHashMap<String, usize>,
    ) {
        let local = local_name(el.name);
        let now_defs = in_defs || local == "defs";
        for a in &el.attributes {
            if a.name == "id" {
                all_ids.insert(a.value.to_string());
                if in_defs && local != "view" && defs_id_set.insert(a.value.to_string()) {
                    defs_ids.push(a.value.to_string());
                }
            } else if a.value.contains('#') {
                // Count `url(#id)` and `href="#id"` references.
                let v = a.value.as_ref();
                if let Some(rest) = v.strip_prefix("url(#").and_then(|s| s.strip_suffix(')')) {
                    *ref_counts.entry(rest.to_owned()).or_insert(0) += 1;
                } else if (a.name == "href" || a.name == "xlink:href")
                    && let Some(rest) = v.strip_prefix('#')
                {
                    *ref_counts.entry(rest.to_owned()).or_insert(0) += 1;
                }
            }
        }
        for c in &el.children {
            if let Node::Element(child) = c {
                walk_ids(child, now_defs, all_ids, defs_ids, defs_id_set, ref_counts);
            }
        }
    }

    walk_ids(root, false, &mut all_ids, &mut defs_ids, &mut defs_id_set, &mut ref_counts);

    // Order internal defs IDs by reference count descending, tie-breaking by document order.
    let mut ranked: Vec<(usize, &String)> = defs_ids.iter().enumerate().collect();
    ranked.sort_by(|(ia, a), (ib, b)| {
        let ca = ref_counts.get(a.as_str()).copied().unwrap_or(0);
        let cb = ref_counts.get(b.as_str()).copied().unwrap_or(0);
        cb.cmp(&ca).then_with(|| ia.cmp(ib))
    });

    // External IDs (defined outside <defs>, e.g. <view id="pin-garage">) can never be taken.
    let mut taken: FxHashSet<String> = all_ids.into_iter().filter(|id| !defs_id_set.contains(id)).collect();
    let mut map: FxHashMap<String, String> = FxHashMap::default();
    let mut next = 0usize;
    for (_, orig) in ranked {
        // Only rename IDs that are actually referenced inside this SVG (and whose
        // references we know how to rewrite); unreferenced defs IDs keep their
        // name in case an external consumer links them.
        if ref_counts.get(orig.as_str()).copied().unwrap_or(0) == 0 {
            taken.insert(orig.clone());
            continue;
        }
        let cand = loop {
            let c = short_id(next);
            next += 1;
            if !taken.contains(&c) {
                break c;
            }
        };
        if cand.len() < orig.len() {
            taken.insert(cand.clone());
            map.insert(orig.clone(), cand);
        } else {
            taken.insert(orig.clone());
        }
    }

    // Group <defs> children by element tag name in first-seen tag order so
    // all <linearGradient>, <radialGradient>, and <filter> elements sit
    // adjacent for tighter LZ77 match distances without churning small <defs>.
    fn sort_defs<'a>(el: &mut Element<'a>) {
        if local_name(el.name) == "defs" && el.children.len() >= 4 && el.children.iter().all(|c| matches!(c, Node::Element(_))) {
            let mut tag_order: Vec<&'a str> = Vec::new();
            for c in &el.children {
                if let Node::Element(e) = c
                    && !tag_order.contains(&e.name)
                {
                    tag_order.push(e.name);
                }
            }
            let rank = |name: &str| tag_order.iter().position(|&t| t == name).unwrap_or(usize::MAX);
            el.children.sort_by(|a, b| match (a, b) {
                (Node::Element(ea), Node::Element(eb)) => rank(ea.name).cmp(&rank(eb.name)).then_with(|| ea.children.len().cmp(&eb.children.len())),
                _ => std::cmp::Ordering::Equal,
            });
        }
        for child in &mut el.children {
            if let Node::Element(c) = child {
                sort_defs(c);
            }
        }
    }
    sort_defs(root);

    // Unwrap `<g>` elements that carry only an identity transform (`translate(0 0)`),
    // and merge a single-child `<g>` whose attributes are purely inheritable
    // presentation attributes (e.g. `fill`, `stroke`) into its parent `<g>`
    // when neither has `id` or `class` and no attribute name collides.
    fn clean_groups<'a>(el: &mut Element<'a>) {
        for child in &mut el.children {
            if let Node::Element(c) = child {
                clean_groups(c);
            }
        }
        let mut i = 0;
        while i < el.children.len() {
            let unwrap = if let Node::Element(ref mut g) = el.children[i] {
                if local_name(g.name) == "g" {
                    g.attributes.retain(|a| !(a.name == "transform" && is_identity_translate(&a.value)));
                    // Merge single-child <g> with purely inheritable presentation attrs.
                    if g.children.len() == 1
                        && !g.attributes.iter().any(|a| matches!(a.name, "id" | "class"))
                        && let Node::Element(ref child) = g.children[0]
                        && local_name(child.name) == "g"
                        && child.attributes.iter().all(|a| {
                            matches!(a.name, "fill" | "stroke" | "stroke-width" | "stroke-linecap" | "stroke-linejoin" | "fill-rule")
                                && !g.attributes.iter().any(|p| p.name == a.name)
                        })
                        && let Node::Element(child_g) = g.children.remove(0)
                    {
                        g.attributes.extend(child_g.attributes);
                        g.children = child_g.children;
                    }
                    g.attributes.is_empty()
                } else {
                    false
                }
            } else {
                false
            };
            if unwrap && let Node::Element(g) = el.children.remove(i) {
                let count = g.children.len();
                el.children.splice(i..i, g.children);
                i += count;
                continue;
            }
            i += 1;
        }
    }
    clean_groups(root);
    map
}

fn is_identity_translate(v: &str) -> bool {
    let t = v.trim();
    matches!(t, "translate(0 0)" | "translate(0,0)" | "translate(0, 0)" | "translate(0)")
}

/// Minify an inline SVG `style="..."` attribute: shorten `rgba(r,g,b,a)` to hex,
/// drop spaces around separators, drop trailing `;`.
fn minify_inline_style(style: &str) -> Cow<'_, str> {
    let trimmed = style.trim().trim_end_matches(';');
    if !trimmed.contains("rgba(") && !trimmed.contains("rgb(") && trimmed.len() == style.len() {
        return Cow::Borrowed(style);
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut rest = trimmed;
    while let Some(at) = rest.find("rgba(").or_else(|| rest.find("rgb(")) {
        out.push_str(&rest[..at]);
        let is_rgba = rest[at..].starts_with("rgba(");
        let open = at + if is_rgba { 5 } else { 4 };
        if let Some(close_rel) = rest[open..].find(')') {
            let args = &rest[open..open + close_rel];
            if let Some(hex) = parse_css_rgb_to_hex(args) {
                out.push_str(&hex);
                rest = &rest[open + close_rel + 1..];
                continue;
            }
        }
        out.push_str(&rest[at..open]);
        rest = &rest[open..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn parse_css_rgb_to_hex(args: &str) -> Option<String> {
    let parts: Vec<&str> = args.split(',').map(str::trim).collect();
    if !(parts.len() == 3 || parts.len() == 4) {
        return None;
    }
    let r: u8 = parts[0].parse().ok()?;
    let g: u8 = parts[1].parse().ok()?;
    let b: u8 = parts[2].parse().ok()?;
    let a: u8 = if parts.len() == 4 {
        let f: f64 = parts[3].parse().ok()?;
        if !(0.0..=1.0).contains(&f) {
            return None;
        }
        (f * 255.0).round() as u8
    } else {
        255
    };
    let rgba = [r, g, b, a];
    let short = rgba.iter().all(|c| c >> 4 == c & 15);
    let channels = if a == 255 { &rgba[..3] } else { &rgba[..] };
    let mut out = String::with_capacity(9);
    out.push('#');
    for &c in channels {
        if short {
            let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{:x}", c & 15));
        } else {
            let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{c:02x}"));
        }
    }
    Some(out)
}

// ── Zero-copy XML parser ────────────────────────────────────────────────────

struct Parser<'a> {
    source: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    #[cold]
    fn error(&self, message: impl Into<String>, start: usize) -> Diagnostic {
        Diagnostic::new(message, start as u32, (start + 1).min(self.bytes.len()) as u32)
    }

    #[inline]
    fn rest(&self) -> &'a [u8] {
        &self.bytes[self.pos..]
    }

    #[inline]
    fn skip_whitespace(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.pos) {
            self.pos += 1;
        }
    }

    #[inline]
    fn find(&self, needle: &[u8], from: usize) -> Option<usize> {
        memchr::memmem::find(&self.bytes[from..], needle).map(|i| from + i)
    }

    fn document(mut self) -> Result<Document<'a>, Diagnostic> {
        if self.rest().starts_with(b"\xEF\xBB\xBF") {
            return Err(self.error("byte order mark", 0));
        }
        let mut declaration = "";
        if self.rest().starts_with(b"<?xml ") {
            let end = self.find(b"?>", 0).ok_or_else(|| self.error("unterminated XML declaration", 0))? + 2;
            declaration = &self.source[..end];
            if let Some(encoding) = declaration.find("encoding=") {
                let value = &declaration[encoding + 10..];
                if !(value.starts_with("UTF-8") || value.starts_with("utf-8")) {
                    return Err(self.error("an encoding other than UTF-8", encoding));
                }
            }
            self.pos = end;
        }
        self.misc()?;
        if self.bytes.get(self.pos) != Some(&b'<') {
            return Err(self.error("expected the root element", self.pos));
        }
        let root = self.element(0)?;
        self.misc()?;
        if self.pos < self.bytes.len() {
            return Err(self.error("content after the root element", self.pos));
        }
        Ok(Document { declaration, root })
    }

    /// Whitespace and comments around the root element. Both are dropped.
    fn misc(&mut self) -> Result<(), Diagnostic> {
        loop {
            self.skip_whitespace();
            if self.rest().starts_with(b"<!--") {
                self.comment()?;
            } else if self.rest().starts_with(b"<!DOCTYPE") {
                return Err(self.error("DOCTYPE (the site ships none)", self.pos));
            } else if self.rest().starts_with(b"<?") {
                return Err(self.error("processing instruction (the site ships none)", self.pos));
            } else {
                return Ok(());
            }
        }
    }

    fn comment(&mut self) -> Result<(), Diagnostic> {
        let start = self.pos;
        let end = self.find(b"--", start + 4).ok_or_else(|| self.error("unterminated comment", start))?;
        if self.bytes.get(end + 2) != Some(&b'>') {
            return Err(self.error("`--` inside a comment", end));
        }
        self.pos = end + 3;
        Ok(())
    }

    #[inline]
    fn name(&mut self) -> Result<&'a str, Diagnostic> {
        let start = self.pos;
        let bytes = self.bytes;
        let mut i = start;
        while i < bytes.len() && NAME_CHAR[bytes[i] as usize] {
            i += 1;
        }
        self.pos = i;
        let name = &self.source[start..i];
        match name.bytes().next() {
            Some(first) if !first.is_ascii_digit() && first != b'-' && first != b'.' => Ok(name),
            _ => Err(self.error("expected a name", start)),
        }
    }

    fn element(&mut self, depth: usize) -> Result<Element<'a>, Diagnostic> {
        let start = self.pos;
        if depth >= DEPTH_MAX {
            return Err(self.error("nesting deeper than 256", start));
        }
        self.pos += 1;
        let name = self.name()?;
        let mut attributes: Vec<Attribute<'a>> = Vec::new();
        loop {
            let before_space = self.pos;
            self.skip_whitespace();
            match self.bytes.get(self.pos) {
                Some(b'/') if self.bytes.get(self.pos + 1) == Some(&b'>') => {
                    self.pos += 2;
                    return Ok(Element { name, attributes, children: Vec::new() });
                }
                Some(b'>') => {
                    self.pos += 1;
                    break;
                }
                Some(_) if self.pos == before_space => return Err(self.error("expected whitespace before an attribute", self.pos)),
                Some(_) => {
                    let attribute = self.attribute()?;
                    if attributes.iter().any(|a| a.name == attribute.name) {
                        return Err(self.error(format!("duplicate attribute `{}`", attribute.name), attribute.start));
                    }
                    attributes.push(attribute);
                }
                None => return Err(self.error("unterminated start tag", start)),
            }
        }
        let children = self.content(depth)?;
        // content() stops at `</`.
        self.pos += 2;
        let close_start = self.pos;
        let close = self.name()?;
        if close != name {
            return Err(self.error(format!("`</{close}>` closes `<{name}>`"), close_start));
        }
        self.skip_whitespace();
        if self.bytes.get(self.pos) != Some(&b'>') {
            return Err(self.error("expected `>`", self.pos));
        }
        self.pos += 1;
        Ok(Element { name, attributes, children })
    }

    #[inline]
    fn attribute(&mut self) -> Result<Attribute<'a>, Diagnostic> {
        let name = self.name()?;
        self.skip_whitespace();
        if self.bytes.get(self.pos) != Some(&b'=') {
            return Err(self.error("expected `=`", self.pos));
        }
        self.pos += 1;
        self.skip_whitespace();
        let quote = match self.bytes.get(self.pos) {
            Some(&q @ (b'"' | b'\'')) => q,
            _ => return Err(self.error("expected a quoted value", self.pos)),
        };
        let start = self.pos + 1;
        let end = memchr::memchr(quote, &self.bytes[start..]).map(|i| start + i).ok_or_else(|| self.error("unterminated attribute value", start))?;
        let raw = &self.source[start..end];
        if let Some(i) = memchr::memchr(b'<', raw.as_bytes()) {
            return Err(self.error("`<` in an attribute value", start + i));
        }
        let value = self.decode_cow(raw, start, true)?;
        self.pos = end + 1;
        Ok(Attribute { name, value, start, end })
    }

    /// Reads children until `</`. Comments are dropped, so text on either side
    /// of one joins into a single text node.
    fn content(&mut self, depth: usize) -> Result<Vec<Node<'a>>, Diagnostic> {
        let mut children = Vec::new();
        let mut pending: Option<Cow<'a, str>> = None;
        loop {
            let run_start = self.pos;
            let run_len = memchr::memchr(b'<', self.rest()).ok_or_else(|| self.error("unclosed element", run_start))?;
            if run_len > 0 {
                let raw = &self.source[run_start..run_start + run_len];
                if let Some(i) = memchr::memmem::find(raw.as_bytes(), b"]]>") {
                    return Err(self.error("`]]>` in text", run_start + i));
                }
                match &mut pending {
                    None => pending = Some(self.decode_cow(raw, run_start, false)?),
                    Some(prev) => {
                        let buf = prev.to_mut();
                        self.decode_into(raw, run_start, buf, false)?;
                    }
                }
                self.pos += run_len;
            }
            let rest = self.rest();
            if rest.starts_with(b"<!--") {
                self.comment()?;
                continue;
            }
            if let Some(text) = pending.take()
                && !text.is_empty()
            {
                children.push(Node::Text(text));
            }
            if rest.starts_with(b"</") {
                return Ok(children);
            } else if rest.starts_with(b"<![CDATA[") {
                let start = self.pos + 9;
                let end = self.find(b"]]>", start).ok_or_else(|| self.error("unterminated CDATA section", self.pos))?;
                children.push(Node::CData(&self.source[start..end]));
                self.pos = end + 3;
            } else if rest.starts_with(b"<!") || rest.starts_with(b"<?") {
                return Err(self.error("markup declaration or processing instruction inside an element", self.pos));
            } else {
                children.push(Node::Element(self.element(depth + 1)?));
            }
        }
    }

    /// Fast zero-copy decode: returns `Cow::Borrowed(raw)` if no `&`, `\r`, or
    /// (for attributes) `\n`/`\t` appears.
    #[inline]
    fn decode_cow(&self, raw: &'a str, offset: usize, attribute: bool) -> Result<Cow<'a, str>, Diagnostic> {
        let bytes = raw.as_bytes();
        let needs = if attribute {
            memchr::memchr2(b'&', b'\r', bytes).is_some() || memchr::memchr2(b'\n', b'\t', bytes).is_some()
        } else {
            memchr::memchr2(b'&', b'\r', bytes).is_some()
        };
        if !needs {
            return Ok(Cow::Borrowed(raw));
        }
        let mut out = String::with_capacity(raw.len());
        self.decode_into(raw, offset, &mut out, attribute)?;
        Ok(Cow::Owned(out))
    }

    fn decode_into(&self, raw: &str, offset: usize, out: &mut String, attribute: bool) -> Result<(), Diagnostic> {
        let mut rest = raw;
        let mut at = offset;
        while let Some(i) = find_decode_special(rest.as_bytes(), attribute) {
            out.push_str(&rest[..i]);
            let tail = &rest[i..];
            let consumed = match tail.as_bytes()[0] {
                b'&' => {
                    let semicolon = memchr::memchr(b';', tail.as_bytes()).ok_or_else(|| self.error("`&` without `;`", at + i))?;
                    out.push(self.reference(&tail[1..semicolon], at + i)?);
                    semicolon + 1
                }
                b'\r' => {
                    out.push(if attribute { ' ' } else { '\n' });
                    if tail.as_bytes().get(1) == Some(&b'\n') { 2 } else { 1 }
                }
                literal => {
                    out.push(if attribute { ' ' } else { literal as char });
                    1
                }
            };
            rest = &tail[consumed..];
            at += i + consumed;
        }
        out.push_str(rest);
        Ok(())
    }

    fn reference(&self, body: &str, start: usize) -> Result<char, Diagnostic> {
        let c = match body {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = if let Some(hex) = body.strip_prefix("#x") {
                    u32::from_str_radix(hex, 16).ok()
                } else if let Some(decimal) = body.strip_prefix('#') {
                    decimal.parse().ok()
                } else {
                    return Err(self.error(format!("entity `&{body};` (only the 5 predefined and numeric references)"), start));
                };
                code.and_then(char::from_u32).filter(|&c| is_xml_char(c)).ok_or_else(|| self.error(format!("bad character reference `&{body};`"), start))?
            }
        };
        Ok(c)
    }
}

#[inline]
fn find_decode_special(bytes: &[u8], attribute: bool) -> Option<usize> {
    if !attribute {
        return memchr::memchr2(b'&', b'\r', bytes);
    }
    let a = memchr::memchr2(b'&', b'\r', bytes);
    let b = memchr::memchr2(b'\n', b'\t', bytes);
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

#[inline]
fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

struct Printer {
    out: String,
    rewrite_paths: bool,
    geometric_paths: bool,
    svg_opt: bool,
    id_map: FxHashMap<String, String>,
}

impl Printer {
    fn element(&mut self, element: &Element, preserve_inherited: bool, ancestor_stroke_width: bool) -> Result<(), Diagnostic> {
        self.out.push('<');
        self.out.push_str(element.name);
        let mut preserve = preserve_inherited;
        let local = local_name(element.name);
        let sets_stroke_width = element.attributes.iter().any(|a| a.name == "stroke-width");
        for attribute in &element.attributes {
            if attribute.name == "xml:space" {
                preserve = attribute.value == "preserve";
            }
            if self.svg_opt && self.is_droppable_svg_default(local, attribute.name, &attribute.value, ancestor_stroke_width) {
                continue;
            }
            self.out.push(' ');
            self.out.push_str(attribute.name);
            self.out.push('=');
            if self.rewrite_paths && attribute.name == "d" && local == "path" {
                let data = if self.geometric_paths {
                    path::minify_geometric(&attribute.value)
                } else {
                    path::minify(&attribute.value)
                }
                .map_err(|message| Diagnostic::new(message, attribute.start as u32, attribute.end as u32))?;
                self.attribute_value(&data);
            } else if self.svg_opt && attribute.name == "id" && !self.id_map.is_empty() {
                let v = self.id_map.get(attribute.value.as_ref()).map_or(attribute.value.as_ref(), String::as_str);
                write_attribute_value(&mut self.out, v);
            } else if self.svg_opt && !self.id_map.is_empty() && attribute.value.contains('#') {
                let v = attribute.value.as_ref();
                if let Some(rest) = v.strip_prefix("url(#").and_then(|s| s.strip_suffix(')'))
                    && let Some(short) = self.id_map.get(rest)
                {
                    self.out.push_str("\"url(#");
                    self.out.push_str(short);
                    self.out.push_str(")\"");
                } else if (attribute.name == "href" || attribute.name == "xlink:href")
                    && let Some(rest) = v.strip_prefix('#')
                    && let Some(short) = self.id_map.get(rest)
                {
                    self.out.push_str("\"#");
                    self.out.push_str(short);
                    self.out.push('"');
                } else {
                    write_attribute_value(&mut self.out, v);
                }
            } else if self.svg_opt && attribute.name == "style" {
                let styled = minify_inline_style(&attribute.value);
                write_attribute_value(&mut self.out, &styled);
            } else {
                write_attribute_value(&mut self.out, &attribute.value);
            }
        }
        if element.children.is_empty() {
            self.out.push_str("/>");
            return Ok(());
        }
        self.out.push('>');
        let has_element_child = element.children.iter().any(|c| matches!(c, Node::Element(_)));
        let keep_whitespace = preserve || !has_element_child || PRESERVE_WHITESPACE.contains(&local);
        let child_stroke_width = ancestor_stroke_width || sets_stroke_width;
        for child in &element.children {
            match child {
                Node::Element(child) => self.element(child, preserve, child_stroke_width)?,
                Node::Text(text) if !keep_whitespace && text.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r')) => {}
                Node::Text(text) => self.text(text),
                Node::CData(data) => {
                    self.out.push_str("<![CDATA[");
                    self.out.push_str(data);
                    self.out.push_str("]]>");
                }
            }
        }
        self.out.push_str("</");
        self.out.push_str(element.name);
        self.out.push('>');
        Ok(())
    }

    #[inline]
    fn is_droppable_svg_default(&self, _elem: &str, name: &str, value: &str, ancestor_stroke_width: bool) -> bool {
        match name {
            "stroke-width" => !ancestor_stroke_width && matches!(value, "1" | "1px"),
            "opacity" | "fill-opacity" | "stroke-opacity" => value == "1",
            "fill-rule" | "clip-rule" => value == "nonzero",
            "stroke-linecap" => value == "butt",
            "stroke-linejoin" => value == "miter",
            "stroke-miterlimit" => value == "4",
            _ => false,
        }
    }

    #[inline]
    fn attribute_value(&mut self, value: &str) {
        write_attribute_value(&mut self.out, value);
    }

    #[inline]
    fn text(&mut self, text: &str) {
        let bytes = text.as_bytes();
        // Fast path: no `&`, `<`, `\r`, or `>` (which could complete `]]>`) -> bulk copy.
        if !bytes.iter().any(|&b| matches!(b, b'&' | b'<' | b'>' | b'\r')) {
            self.out.push_str(text);
            return;
        }
        for c in text.chars() {
            match c {
                '&' => self.out.push_str("&amp;"),
                '<' => self.out.push_str("&lt;"),
                // `>` is only special as the end of `]]>`.
                '>' if self.out.ends_with("]]") => self.out.push_str("&gt;"),
                // A raw carriage return would read back as a newline.
                '\r' => self.out.push_str("&#13;"),
                _ => self.out.push(c),
            }
        }
    }
}

#[inline]
fn write_attribute_value(out: &mut String, value: &str) {
    let bytes = value.as_bytes();
    // Fast path: no `"`, `&`, `<`, or control whitespace -> write directly with `"` quotes.
    if !bytes.iter().any(|&b| matches!(b, b'"' | b'&' | b'<' | b'\t' | b'\n' | b'\r')) {
        out.push('"');
        out.push_str(value);
        out.push('"');
        return;
    }
    let doubles = bytes.iter().filter(|&&b| b == b'"').count();
    let singles = bytes.iter().filter(|&&b| b == b'\'').count();
    let quote = if doubles > singles { '\'' } else { '"' };
    out.push(quote);
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' if quote == '"' => out.push_str("&quot;"),
            '\'' if quote == '\'' => out.push_str("&apos;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            _ => out.push(c),
        }
    }
    out.push(quote);
}
