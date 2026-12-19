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
        let mut statements: Option<FxHashSet<ExprId>> = None;
        let mut changed = false;
        for _ in 0..MAX_PASSES {
            let mut joined = false;
            for index in 0..self.ast.exprs.len() {
                let id = ExprId(index as u32);
                let Expr::Binary(BinaryOp::Add, left, right) = self.ast.expr(id) else { continue };
                let (l, r) = (self.ast.expr(left), self.ast.expr(right));
                let candidate = matches!(
                    (l, r),
                    (Expr::Str(_), Expr::Str(_))
                        | (Expr::Binary(BinaryOp::Add, _, _), Expr::Str(_))
                        | (Expr::Str(_), Expr::Binary(BinaryOp::Add, _, _))
                );
                if !candidate {
                    continue;
                }
                let stmts = statements.get_or_insert_with(|| {
                    self.ast.stmts.iter().filter_map(|&s| if let Stmt::Expr(e) = s { Some(e) } else { None }).collect()
                });
                if stmts.contains(&id) {
                    continue;
                }
                let folded = match (l, r) {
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
