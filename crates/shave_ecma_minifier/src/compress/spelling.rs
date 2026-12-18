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
