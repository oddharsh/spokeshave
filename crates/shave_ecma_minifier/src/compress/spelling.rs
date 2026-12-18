//! Shorter spellings that mean the same thing: `let` for a `const` nothing
//! writes, and `Error(x)` for `new Error(x)`.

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
        let facts = self.facts();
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
}

impl Compressor<'_> {
    /// `a["name"]` to `a.name`, when the string spells an identifier name with
    /// no escapes. Reserved words count: `a.catch` has been legal since ES5.
    pub(super) fn dot_names(&mut self) {
        for index in 0..self.ast.exprs.len() {
            let Expr::Index { obj, prop, optional } = self.ast.exprs[index] else { continue };
            let Expr::Str(s) = self.ast.expr(prop) else { continue };
            if is_identifier_name(s.text(self.text)) {
                let name = Span::new(s.start + 1, s.end - 1);
                self.ast.exprs[index] = Expr::Member { obj, prop: name, optional };
            }
        }
    }
}

/// A quoted string whose inside is an ASCII identifier name.
fn is_identifier_name(quoted: &str) -> bool {
    let [quote, inside @ .., end] = quoted.as_bytes() else { return false };
    let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'$';
    matches!(quote, b'"' | b'\'') && quote == end && inside.first().is_some_and(|b| word(b) && !b.is_ascii_digit()) && inside.iter().all(word)
}

#[cfg(test)]
mod tests {
    use super::is_identifier_name;

    #[test]
    fn identifier_names() {
        for yes in [r#""catch""#, "'x'", r#""$""#, r#""_a1""#] {
            assert!(is_identifier_name(yes), "{yes}");
        }
        for no in [r#""1a""#, r#""a-b""#, r#""\x61""#, r#""""#, r#""é""#, r#""a b""#, r#""a'"#] {
            assert!(!is_identifier_name(no), "{no}");
        }
    }
}

impl Compressor<'_> {
    /// `typeof x === "s"` to `typeof x == "s"`: both sides are strings, so
    /// loose and strict equality agree.
    pub(super) fn loose_typeof(&mut self) {
        for index in 0..self.ast.exprs.len() {
            let Expr::Binary(op, a, b) = self.ast.exprs[index] else { continue };
            let loose = match op {
                BinaryOp::StrictEq => BinaryOp::Eq,
                BinaryOp::StrictNotEq => BinaryOp::NotEq,
                _ => continue,
            };
            if matches!(
                (self.ast.expr(a), self.ast.expr(b)),
                (Expr::Unary(UnaryOp::Typeof, _), Expr::Str(_)) | (Expr::Str(_), Expr::Unary(UnaryOp::Typeof, _))
            ) {
                self.ast.exprs[index] = Expr::Binary(loose, a, b);
            }
        }
    }
}
