//! Shorter spellings that mean the same thing: `let` for a `const` nothing
//! writes, `Error(x)` for `new Error(x)`, `{a:1}` for `{"a":1}`, and `"·"`
//! for `"\u00b7"`.

use super::*;

/// Built-ins that do the same whether called or constructed. Called with
/// `new` or without, each `Error` makes a new error, and `Array(n)` an array.
const SAME_WITHOUT_NEW: [&str; 9] =
    ["Error", "TypeError", "RangeError", "SyntaxError", "ReferenceError", "EvalError", "URIError", "AggregateError", "Array"];

impl Compressor<'_> {
    /// `const` to `let`, when no code writes the names. A write to a `const`
    /// throws and one to a `let` doesn't, so a written name keeps its `const`.
    /// A pinned name (a script's top level, an export) can be written from
    /// code this compressor never sees.
    pub(super) fn lets(&mut self) {
        let facts = self.facts(shave_ecma_scope::analyze(self.ast, self.text));
        let mut used: FxHashMap<u32, bool> = FxHashMap::default();
        for o in &facts.scopes.occurrences {
            if !o.is_decl {
                *used.entry(o.symbol).or_insert(true) &= facts.steady.contains(&o.span.start);
            }
        }
        for index in 0..self.ast.stmts.len() {
            let Stmt::Var(VarKind::Const, decls) = self.ast.stmts[index] else { continue };
            let mut names = FxHashSet::default();
            for d in self.ast.declarators_of(decls) {
                self.pattern_idents(d.target, &mut names);
            }
            let unwritten = names.iter().all(|start| {
                facts.declares.get(start).is_some_and(|&s| !facts.scopes.symbol_pinned[s as usize] && used.get(&s).copied().unwrap_or(true))
            });
            if unwritten {
                self.ast.stmts[index] = Stmt::Var(VarKind::Let, decls);
            }
        }
    }

    /// `new Error(x)` to `Error(x)`, where nothing declares the name.
    pub(super) fn drop_new(&mut self) {
        let scopes = shave_ecma_scope::analyze(self.ast, self.text);
        let globals: FxHashSet<u32> =
            scopes.unresolved.iter().filter(|u| SAME_WITHOUT_NEW.contains(&u.span.text(self.text))).map(|u| u.span.start).collect();
        for index in 0..self.ast.exprs.len() {
            if let Expr::New { callee, args } = self.ast.exprs[index]
                && let Expr::Ident(name) = self.ast.expr(callee)
                && globals.contains(&name.start)
            {
                self.ast.exprs[index] = Expr::Call { callee, args, optional: false };
            }
        }
    }

    /// `{"a":1}` to `{a:1}`, for a key that's an ASCII identifier name with
    /// no escapes. A quoted key and a bare one name the same property, and a
    /// reserved word is a valid bare key. `"__proto__"` sets the prototype
    /// either way, since only a computed key doesn't.
    pub(super) fn bare_keys(&mut self) {
        for index in 0..self.ast.props.len() {
            let prop = self.ast.props[index];
            let PropKey::Str(span) = prop.key else { continue };
            assert!(matches!(prop.kind, PropKind::Init | PropKind::Method), "only a written-out key can be a string");
            let inner = Span::new(span.start + 1, span.end - 1);
            if is_identifier_name(inner.text(self.text)) {
                self.ast.props[index].key = PropKey::Ident(inner);
            }
        }
    }

    /// `"\u00b7"` to `"·"`: each `\uXXXX` or `\xXX` escape of a non-ASCII
    /// character in a string literal, written as the character (2 or 3 bytes
    /// of UTF-8 against 4 or 6).
    pub(super) fn raw_non_ascii(&mut self) {
        for index in 0..self.ast.exprs.len() {
            let Expr::Str(span) = self.ast.exprs[index] else { continue };
            if let Some(raw) = unescape_non_ascii(span.text(self.text)) {
                let span = self.synth(&raw);
                self.ast.exprs[index] = Expr::Str(span);
            }
        }
    }
}

fn is_identifier_name(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_' || b == b'$') && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
}

/// `raw` with its non-ASCII escapes written as characters, when it has any.
fn unescape_non_ascii(raw: &str) -> Option<String> {
    if !raw.contains('\\') {
        return None;
    }
    let mut out = String::with_capacity(raw.len());
    let mut changed = false;
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        if c != '\\' {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let after = &rest[1..];
        let escape = [('u', 4), ('x', 2)].into_iter().find_map(|(letter, digits)| {
            let hex = after.strip_prefix(letter)?.get(..digits)?;
            if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let code = u32::from_str_radix(hex, 16).expect("checked hex digits");
            Some((code, 2 + digits))
        });
        match escape.and_then(|(code, len)| writable(code).map(|ch| (ch, len))) {
            Some((ch, len)) => {
                out.push(ch);
                rest = &rest[len..];
                changed = true;
            }
            None => {
                // Any other escape, copied whole so its second character
                // can't start a new one.
                let next = after.chars().next().expect("a string literal never ends in a lone backslash");
                out.push('\\');
                out.push(next);
                rest = &after[next.len_utf8()..];
            }
        }
    }
    changed.then_some(out)
}

/// The character to write for an escape of `code`, when it's safe raw:
/// non-ASCII, not a line or paragraph separator (before ES2019 a string
/// couldn't hold one raw), not the byte order mark, and not a surrogate half.
fn writable(code: u32) -> Option<char> {
    if code < 0x80 || code == 0x2028 || code == 0x2029 || code == 0xfeff {
        return None;
    }
    char::from_u32(code)
}
