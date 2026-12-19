//! Join constant strings: `"a"+"b"` to `"ab"`, and `x+"a"+"b"` (which parses
//! as `(x+"a")+"b"`) to `x+"ab"`. The second is safe because `x+"a"` is
//! always a concatenation: `x` converts to a string once either way, and the
//! characters land in the same order.
//!
//! The join works on raw literal text, escapes kept. Two literals with
//! different quotes are requoted to whichever quote needs fewer escapes. A
//! literal ending in the escape `\0` never joins one starting with a digit,
//! since `\01` would be a legacy octal escape. A join whose result would be a
//! whole expression statement is skipped: first in a body, a lone string is a
//! directive.

use super::*;

/// Joins per call before giving up on a fixed point; a chain of n literals
/// takes n - 1 joins, and the corpus's longest chain is far shorter.
const MAX_PASSES: usize = 64;

impl Compressor<'_> {
    pub(super) fn join_strings(&mut self) -> bool {
        let statements: FxHashSet<ExprId> = self.ast.stmts.iter().filter_map(|&s| if let Stmt::Expr(e) = s { Some(e) } else { None }).collect();
        let mut changed = false;
        for _ in 0..MAX_PASSES {
            let mut joined = false;
            for index in 0..self.ast.exprs.len() {
                let id = ExprId(index as u32);
                if statements.contains(&id) {
                    continue;
                }
                let Expr::Binary(BinaryOp::Add, left, right) = self.ast.expr(id) else { continue };
                let folded = match (self.ast.expr(left), self.ast.expr(right)) {
                    (Expr::Str(a), Expr::Str(b)) => self.join(a, b).map(Expr::Str),
                    // `(x + "a") + "b"`
                    (Expr::Binary(BinaryOp::Add, x, inner), Expr::Str(b)) => match self.ast.expr(inner) {
                        Expr::Str(a) => self.join(a, b).map(|s| Expr::Binary(BinaryOp::Add, x, self.add(Expr::Str(s)))),
                        _ => None,
                    },
                    // `"a" + ("b" + y)`
                    (Expr::Str(a), Expr::Binary(BinaryOp::Add, inner, y)) => match self.ast.expr(inner) {
                        Expr::Str(b) => self.join(a, b).map(|s| Expr::Binary(BinaryOp::Add, self.add(Expr::Str(s)), y)),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(expr) = folded {
                    self.ast.exprs[index] = expr;
                    joined = true;
                }
            }
            if !joined {
                return changed;
            }
            changed = true;
        }
        changed
    }

    /// One literal holding `a`'s characters then `b`'s, or none when the
    /// join would change what the escapes mean.
    fn join(&mut self, a: Span, b: Span) -> Option<Span> {
        let (a, b) = (a.text(self.text), b.text(self.text));
        let (a_inner, b_inner) = (&a[1..a.len() - 1], &b[1..b.len() - 1]);
        if ends_in_null_escape(a_inner) && b_inner.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let quote = if a.as_bytes()[0] == b.as_bytes()[0] {
            a.as_bytes()[0]
        } else {
            let doubles = unescaped(a_inner, b'"') + unescaped(b_inner, b'"');
            let singles = unescaped(a_inner, b'\'') + unescaped(b_inner, b'\'');
            if singles < doubles { b'\'' } else { b'"' }
        };
        let mut literal = String::with_capacity(a.len() + b.len());
        literal.push(quote as char);
        requote(a_inner, quote, &mut literal);
        requote(b_inner, quote, &mut literal);
        literal.push(quote as char);
        Some(self.synth(&literal))
    }
}

/// Raw literal text with every unescaped `quote` escaped.
fn requote(inner: &str, quote: u8, out: &mut String) {
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            out.push(c);
            // The escaped character, whatever it is, stays escaped.
            out.extend(chars.next());
        } else {
            if c == quote as char {
                out.push('\\');
            }
            out.push(c);
        }
    }
}

/// How many times `quote` appears unescaped.
fn unescaped(inner: &str, quote: u8) -> usize {
    let mut count = 0;
    let mut bytes = inner.bytes();
    while let Some(b) = bytes.next() {
        if b == b'\\' {
            bytes.next();
        } else if b == quote {
            count += 1;
        }
    }
    count
}

/// True when the last escape sequence is `\0` and nothing follows it.
fn ends_in_null_escape(inner: &str) -> bool {
    let Some(head) = inner.strip_suffix("\\0") else { return false };
    // `\\0` is an escaped backslash then a plain 0: count the backslashes.
    let backslashes = head.bytes().rev().take_while(|&b| b == b'\\').count();
    backslashes % 2 == 0
}

impl Compressor<'_> {
    pub(super) fn compact_values(&mut self) {
        for i in 0..self.ast.exprs.len() {
            match self.ast.exprs[i] {
                // Both operands are strings. No abstract equality coercion.
                Expr::Binary(op @ (BinaryOp::StrictEq | BinaryOp::StrictNotEq), a, b)
                    if matches!(
                        (self.ast.expr(a), self.ast.expr(b)),
                        (Expr::Unary(UnaryOp::Typeof, _), Expr::Str(_)) | (Expr::Str(_), Expr::Unary(UnaryOp::Typeof, _))
                    ) =>
                {
                    self.ast.exprs[i] = Expr::Binary(
                        if op == BinaryOp::StrictEq {
                            BinaryOp::Eq
                        } else {
                            BinaryOp::NotEq
                        },
                        a,
                        b,
                    );
                }
                Expr::Binary(BinaryOp::Add, left, right) if let Expr::Template { quasis: b, exprs: y } = self.ast.expr(right) => {
                    // (x + template) + template also concatenates strings.
                    let (prefix, first_template) = match self.ast.expr(left) {
                        Expr::Binary(BinaryOp::Add, x, t) => (Some(x), t),
                        _ => (None, left),
                    };
                    let Expr::Template { quasis: a, exprs: x } = self.ast.expr(first_template) else {
                        continue;
                    };
                    // Conversion of x may have side effects before evaluation of y.
                    if prefix.is_some() && !self.ast.exprs_of(y).is_empty() {
                        continue;
                    }
                    let mut parts = self.ast.spans_of(a).to_vec();
                    let tail = parts.last().unwrap().text(self.text);
                    let (first, rest) = self.ast.spans_of(b).split_first().unwrap();
                    let head = first.text(self.text);
                    // Preserve substitutions, escapes and CRLF normalization at the seam.
                    if tail.ends_with('$') && head.starts_with('{')
                        || tail.ends_with('\r') && head.starts_with('\n')
                        || ends_in_null_escape(tail) && head.starts_with(|c: char| c.is_ascii_digit())
                    {
                        continue;
                    }
                    let joined = format!("{tail}{head}");
                    let seam = parts.len() - 1;
                    parts.extend_from_slice(rest);
                    parts[seam] = self.synth(&joined);
                    let values = [self.ast.exprs_of(x), self.ast.exprs_of(y)].concat();
                    let template = Expr::Template {
                        quasis: self.ast.push_spans(&parts),
                        exprs: self.ast.push_exprs(&values),
                    };
                    self.ast.exprs[i] = if let Some(x) = prefix {
                        Expr::Binary(BinaryOp::Add, x, self.add(template))
                    } else {
                        template
                    };
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requote_escapes_only_the_new_quote() {
        let mut out = String::new();
        requote(r#"a"b\'c\"d"#, b'"', &mut out);
        assert_eq!(out, r#"a\"b\'c\"d"#);
        out.clear();
        requote(r#"a"b\'c"#, b'\'', &mut out);
        assert_eq!(out, r#"a"b\'c"#);
    }

    #[test]
    fn null_escape_needs_an_odd_backslash_run() {
        assert!(ends_in_null_escape(r"a\0"));
        assert!(!ends_in_null_escape(r"a\\0"));
        assert!(ends_in_null_escape(r"a\\\0"));
        assert!(!ends_in_null_escape("a0"));
    }

    #[test]
    fn unescaped_skips_escaped_quotes() {
        assert_eq!(unescaped(r#"a"b\"c"#, b'"'), 1);
        assert_eq!(unescaped(r#"\\"x"#, b'"'), 1);
    }
}
