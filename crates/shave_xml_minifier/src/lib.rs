//! SVG and XML minifier for aadhar.sh's own icons, sitemaps and feeds.
//!
//! Parses the document into a small tree, then prints it back with comments
//! dropped, whitespace-only text dropped where it can't render, entities
//! written as raw characters where that is legal, empty elements self-closed,
//! and `<path d>` data respelled with the fewest characters. Element names,
//! attribute names, ids and every non-whitespace text survive unchanged.
//! See README.md for the rules and what this refuses.

mod path;

use std::borrow::Cow;

pub use shave_diagnostics::Diagnostic;

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub attribute_seed: Option<u32>,
}

/// Nesting deeper than this is refused. The site's deepest file nests under 10.
const DEPTH_MAX: usize = 256;

/// Elements whose whitespace-only text is kept: SVG text content, and the
/// text-bearing elements of RSS and Atom feeds. Matched on the local name.
const PRESERVE_WHITESPACE: [&str; 12] =
    ["text", "tspan", "textPath", "title", "desc", "style", "script", "summary", "content", "description", "subtitle", "rights"];

pub fn minify(source: &str, options: &Options) -> Result<String, Vec<Diagnostic>> {
    let mut document = Parser {
        source,
        bytes: source.as_bytes(),
        pos: 0,
    }
    .document()
    .map_err(|d| vec![d])?;
    let mut out = String::with_capacity(source.len());
    out.push_str(document.declaration);
    // BIMI validators check a Tiny-PS logo as authored, so its paths stay put.
    let rewrite_paths = !document
        .root
        .attributes
        .iter()
        .any(|a| a.name == "baseProfile" && a.value == "tiny-ps");
    if let Some(seed) = options.attribute_seed {
        fn order(element: &mut Element, seed: u32) {
            element.attributes.sort_by_cached_key(|a| {
                let h = a
                    .name
                    .bytes()
                    .fold(seed, |h, b| (h ^ u32::from(b)).wrapping_mul(16777619));
                (h ^ (h >> 16)).wrapping_mul(0x9e3779b1)
            });
            for child in &mut element.children {
                if let Node::Element(e) = child {
                    order(e, seed);
                }
            }
        }
        order(&mut document.root, seed);
    }
    let mut printer = Printer { out, rewrite_paths };
    printer.element(&document.root, false).map_err(|d| vec![d])?;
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
    /// Decoded and normalized: literal tabs and newlines are already spaces.
    value: Cow<'a, str>,
    /// Byte range of the value between its quotes, for diagnostics.
    start: usize,
    end: usize,
}

enum Node<'a> {
    Element(Element<'a>),
    /// Decoded character data, with line endings normalized.
    Text(String),
    /// A CDATA section's content, printed back verbatim.
    CData(&'a str),
}

fn local_name(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

struct Parser<'a> {
    source: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn error(&self, message: impl Into<String>, start: usize) -> Diagnostic {
        Diagnostic::new(message, start as u32, (start + 1).min(self.bytes.len()) as u32)
    }

    fn rest(&self) -> &'a [u8] {
        &self.bytes[self.pos..]
    }

    fn skip_whitespace(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.pos) {
            self.pos += 1;
        }
    }

    fn find(&self, needle: &str, from: usize) -> Option<usize> {
        memchr::memmem::find(&self.bytes[from..], needle.as_bytes()).map(|i| from + i)
    }

    fn document(mut self) -> Result<Document<'a>, Diagnostic> {
        if self.rest().starts_with(b"\xEF\xBB\xBF") {
            return Err(self.error("byte order mark", 0));
        }
        let mut declaration = "";
        if self.rest().starts_with(b"<?xml ") {
            let end = self.find("?>", 0).ok_or_else(|| self.error("unterminated XML declaration", 0))? + 2;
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
        let end = self.find("--", start + 4).ok_or_else(|| self.error("unterminated comment", start))?;
        if self.bytes.get(end + 2) != Some(&b'>') {
            return Err(self.error("`--` inside a comment", end));
        }
        self.pos = end + 3;
        Ok(())
    }

    fn name(&mut self) -> Result<&'a str, Diagnostic> {
        let start = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            let ok = b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-' | b'.') || b >= 0x80;
            if !ok {
                break;
            }
            self.pos += 1;
        }
        let name = &self.source[start..self.pos];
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
        if let Some(i) = raw.find('<') {
            return Err(self.error("`<` in an attribute value", start + i));
        }
        let value = if raw.contains(['&', '\r', '\n', '\t']) {
            let mut value = String::with_capacity(raw.len());
            self.decode(raw, start, &mut value, true)?;
            Cow::Owned(value)
        } else {
            Cow::Borrowed(raw)
        };
        self.pos = end + 1;
        Ok(Attribute { name, value, start, end })
    }

    /// Reads children until `</`. Comments are dropped, so text on either side
    /// of one joins into a single text node.
    fn content(&mut self, depth: usize) -> Result<Vec<Node<'a>>, Diagnostic> {
        let mut children = Vec::new();
        let mut text = String::new();
        loop {
            let run_start = self.pos;
            let run_len = memchr::memchr(b'<', self.rest()).ok_or_else(|| self.error("unclosed element", run_start))?;
            let raw = &self.source[run_start..run_start + run_len];
            if let Some(i) = raw.find("]]>") {
                return Err(self.error("`]]>` in text", run_start + i));
            }
            self.decode(raw, run_start, &mut text, false)?;
            self.pos += run_len;
            let rest = self.rest();
            if rest.starts_with(b"<!--") {
                self.comment()?;
                continue;
            }
            if !text.is_empty() {
                children.push(Node::Text(std::mem::take(&mut text)));
            }
            if rest.starts_with(b"</") {
                return Ok(children);
            } else if rest.starts_with(b"<![CDATA[") {
                let start = self.pos + 9;
                let end = self.find("]]>", start).ok_or_else(|| self.error("unterminated CDATA section", self.pos))?;
                children.push(Node::CData(&self.source[start..end]));
                self.pos = end + 3;
            } else if rest.starts_with(b"<!") || rest.starts_with(b"<?") {
                return Err(self.error("markup declaration or processing instruction inside an element", self.pos));
            } else {
                children.push(Node::Element(self.element(depth + 1)?));
            }
        }
    }

    /// Decodes references and normalizes line endings into `out`. In an
    /// attribute, literal tabs and newlines also become spaces, as every XML
    /// reader does before handing the value over.
    fn decode(&self, raw: &str, offset: usize, out: &mut String, attribute: bool) -> Result<(), Diagnostic> {
        let mut rest = raw;
        let mut at = offset;
        while let Some(i) = rest.find(['&', '\r', '\n', '\t']) {
            out.push_str(&rest[..i]);
            let tail = &rest[i..];
            let consumed = match tail.as_bytes()[0] {
                b'&' => {
                    let semicolon = tail.find(';').ok_or_else(|| self.error("`&` without `;`", at + i))?;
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

fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

struct Printer {
    out: String,
    rewrite_paths: bool,
}

impl Printer {
    fn element(&mut self, element: &Element, preserve_inherited: bool) -> Result<(), Diagnostic> {
        self.out.push('<');
        self.out.push_str(element.name);
        let mut preserve = preserve_inherited;
        for attribute in &element.attributes {
            if attribute.name == "xml:space" {
                preserve = attribute.value == "preserve";
            }
            self.out.push(' ');
            self.out.push_str(attribute.name);
            self.out.push('=');
            if self.rewrite_paths && attribute.name == "d" && local_name(element.name) == "path" {
                let data = path::minify(&attribute.value).map_err(|message| Diagnostic::new(message, attribute.start as u32, attribute.end as u32))?;
                self.attribute_value(&data);
            } else {
                self.attribute_value(&attribute.value);
            }
        }
        if element.children.is_empty() {
            self.out.push_str("/>");
            return Ok(());
        }
        self.out.push('>');
        let has_element_child = element.children.iter().any(|c| matches!(c, Node::Element(_)));
        let keep_whitespace = preserve || !has_element_child || PRESERVE_WHITESPACE.contains(&local_name(element.name));
        for child in &element.children {
            match child {
                Node::Element(child) => self.element(child, preserve)?,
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

    fn attribute_value(&mut self, value: &str) {
        // Plain attributes have already passed XML validation and contain
        // neither entity references nor whitespace requiring normalization.
        if !value.contains(['"', '&', '<', '\r', '\n', '\t']) {
            self.out.push('"');
            self.out.push_str(value);
            self.out.push('"');
            return;
        }
        let doubles = value.bytes().filter(|&b| b == b'"').count();
        let singles = value.bytes().filter(|&b| b == b'\'').count();
        let quote = if doubles > singles { '\'' } else { '"' };
        self.out.push(quote);
        for c in value.chars() {
            match c {
                '&' => self.out.push_str("&amp;"),
                '<' => self.out.push_str("&lt;"),
                '"' if quote == '"' => self.out.push_str("&quot;"),
                '\'' if quote == '\'' => self.out.push_str("&apos;"),
                '\t' => self.out.push_str("&#9;"),
                '\n' => self.out.push_str("&#10;"),
                '\r' => self.out.push_str("&#13;"),
                _ => self.out.push(c),
            }
        }
        self.out.push(quote);
    }

    fn text(&mut self, text: &str) {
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

#[test]
fn seeded_order_is_stable_and_preserves_tiny_ps_paths() {
    let src = r#"<svg baseProfile="tiny-ps" width="5"><path d="M 0 0 L 1 1" fill="blue"/></svg>"#;
    let opts = Options { attribute_seed: Some(42) };
    let first = minify(src, &opts).unwrap();
    assert!(first.contains(r#"d="M 0 0 L 1 1""#));
    assert_eq!(first, minify(&first, &opts).unwrap());
}
