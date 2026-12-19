//! Drop declarations nothing reads: function declarations, the names of
//! function expressions that never call themselves, and `var`, `let` and
//! `const` declarators whose initializer has no effect.
//!
//! A symbol is unread when every occurrence scope analysis found is a
//! declaration. The dialect makes that count complete: with no `eval` or
//! `with`, every read is in the tree. Pinned symbols (a script's top-level
//! names, a module's exports) are visible to other files and stay.

use super::*;

impl Compressor<'_> {
    /// One round; true when something was dropped.
    pub(super) fn drop_unused(&mut self, scopes: &shave_ecma_scope::Scopes) -> bool {
        let mut reads = vec![0u32; scopes.symbol_scope.len()];
        let mut declared_at = FxHashMap::default();
        for o in &scopes.occurrences {
            if o.is_decl {
                declared_at.insert(o.span.start, o.symbol);
            } else {
                reads[o.symbol as usize] += 1;
            }
        }
        let unread = |span: Span| declared_at.get(&span.start).is_some_and(|&s| reads[s as usize] == 0 && !scopes.symbol_pinned[s as usize]);

        // A `for` head's declaration can't become an empty statement.
        let mut heads = FxHashSet::default();
        heads.extend(self.ast.fors.iter().filter_map(|f| f.init));
        let mut declared_fns = FxHashSet::default();
        for &stmt in &self.ast.stmts {
            match stmt {
                Stmt::ForIn { left, .. } | Stmt::ForOf { left, .. } => {
                    heads.insert(left);
                }
                Stmt::FnDecl(f) | Stmt::ExportDefaultFn(f) => {
                    declared_fns.insert(f);
                }
                _ => {}
            }
        }

        let mut changed = false;
        // The arena still holds statements earlier folds replaced; rewriting
        // one of those is harmless, because nothing points at it.
        for index in 0..self.ast.stmts.len() {
            let id = StmtId(index as u32);
            match self.ast.stmt(id) {
                Stmt::FnDecl(f) if self.ast.function(f).name.is_some_and(&unread) => {
                    self.ast.set_stmt(id, Stmt::Empty);
                    changed = true;
                }
                Stmt::Var(kind, decls) if !heads.contains(&id) => {
                    let all = self.ast.declarators_of(decls).to_vec();
                    let kept: Vec<Declarator> = all
                        .iter()
                        .copied()
                        .filter(|d| {
                            let Expr::Ident(name) = self.ast.expr(d.target) else { return true };
                            !(unread(name) && d.init.is_none_or(|init| self.is_pure(init)))
                        })
                        .collect();
                    if kept.len() < all.len() {
                        changed = true;
                        let stmt = if kept.is_empty() { Stmt::Empty } else { Stmt::Var(kind, self.ast.push_declarators(&kept)) };
                        self.ast.set_stmt(id, stmt);
                    }
                }
                _ => {}
            }
        }
        // Destructuring can invoke getters even when no binding is used.
        // A var of the same name in the handler can initialize the catch
        // binding. Keep the parameter when another declaration could alias it.
        if self.choices.compact_guards {
            for t in &mut self.ast.tries {
                if let Some(id) = t.param
                    && let Expr::Ident(s) = self.ast.exprs[id.index()]
                    && unread(s)
                    && !scopes.occurrences.iter().any(|o| {
                        o.is_decl && o.scope != scopes.symbol_scope[o.symbol as usize] && o.span.text(self.text) == s.text(self.text)
                    })
                {
                    t.param = None;
                    changed = true;
                }
            }
        }
        for index in 0..self.ast.fns.len() {
            let f = FnId(index as u32);
            let function = self.ast.fns[index];
            if !function.is_arrow && !declared_fns.contains(&f) && function.name.is_some_and(&unread) {
                self.ast.fns[index].name = None;
                changed = true;
            }
        }
        changed
    }

    /// True when evaluating `id` can't throw, call anything, or write.
    /// Property reads aren't pure (a getter, or a read off null); neither is
    /// arithmetic on a name (it can call `valueOf`) or a read of a global
    /// (it can throw).
    pub(super) fn is_pure(&self, id: ExprId) -> bool {
        match self.ast.expr(id) {
            Expr::Null | Expr::Bool(_) | Expr::Num(_) | Expr::BigInt(_) | Expr::Str(_) | Expr::Regex(_) | Expr::This => true,
            Expr::Fn(_) | Expr::Arrow(_) => true,
            Expr::Unary(UnaryOp::Not | UnaryOp::Void | UnaryOp::Minus, arg) => self.is_literal(arg) || matches!(self.ast.expr(arg), Expr::Unary(..)) && self.is_pure(arg),
            Expr::Array(items) => self.ast.exprs_of(items).iter().all(|&e| !matches!(self.ast.expr(e), Expr::Spread(_)) && (self.ast.expr(e) == Expr::Hole || self.is_pure(e))),
            Expr::Object(props) => self.ast.props_of(props).iter().all(|p| {
                matches!(p.kind, PropKind::Init | PropKind::Method) && !matches!(p.key, PropKey::Computed(_)) && self.is_pure(p.value)
            }),
            Expr::Template { exprs, .. } => self.ast.exprs_of(exprs).is_empty(),
            Expr::Cond(a, b, c) => self.is_pure(a) && self.is_pure(b) && self.is_pure(c),
            Expr::Seq(items) => self.ast.exprs_of(items).iter().all(|&e| self.is_pure(e)),
            _ => false,
        }
    }

    fn is_literal(&self, id: ExprId) -> bool {
        matches!(self.ast.expr(id), Expr::Null | Expr::Bool(_) | Expr::Num(_) | Expr::BigInt(_) | Expr::Str(_))
    }
}
