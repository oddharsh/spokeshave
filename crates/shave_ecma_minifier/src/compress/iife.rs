//! Splice an immediately called function's body into the list that calls it:
//! `(function(){if(a)return;b()})();` becomes `if(!a){b()}`.
//!
//! The call statement must sit directly in a function body (or a module's top
//! level), so it runs at most once per call of its home and never in a loop,
//! where each call's fresh bindings would matter. The function must take no
//! arguments and declare no parameters or name, must not be async, and, unless
//! it's an arrow, must not read `this` or `new.target`, which it would take
//! from its home once spliced. Its only exits may be top-level `if(t)return;`,
//! each rewritten to guard the statements after it. Its declarations move up
//! into the home scope, so none of their names may appear anywhere else in the
//! home. A script's top level is skipped: names declared there are globals.

use shave_ecma_scope::{NO_SCOPE, Scopes};

use super::inline::Node;
use super::*;

impl Compressor<'_> {
    pub(super) fn flatten_iifes(&mut self) -> bool {
        let scopes = shave_ecma_scope::analyze(self.ast, self.text);
        // Functions whose scope this round already changed: their scope facts
        // are stale, so they don't move again until the next round.
        let mut touched: FxHashSet<usize> = FxHashSet::default();
        let mut changed = false;
        if self.ast.is_module {
            assert_eq!(scopes.parent[0], NO_SCOPE, "scope 0 is the program");
            if let Some(list) = self.flatten_in(self.ast.body, 0, &scopes, &mut touched) {
                self.ast.body = list;
                changed = true;
            }
        }
        for index in 0..self.ast.fns.len() {
            let home = scopes.fn_scope[index];
            if home == NO_SCOPE || touched.contains(&index) {
                continue;
            }
            let FnBody::Block(body) = self.ast.fns[index].body else { continue };
            if let Some(list) = self.flatten_in(body, home, &scopes, &mut touched) {
                self.ast.fns[index].body = FnBody::Block(list);
                touched.insert(index);
                changed = true;
            }
        }
        changed
    }

    fn flatten_in(&mut self, list: List<StmtId>, home: u32, scopes: &Scopes, touched: &mut FxHashSet<usize>) -> Option<List<StmtId>> {
        let ids = self.ast.stmts_of(list).to_vec();
        let mut out = Vec::with_capacity(ids.len());
        let mut any = false;
        for id in ids {
            match self.flatten_one(id, home, scopes, touched) {
                Some(body) => {
                    out.extend(body);
                    any = true;
                }
                None => out.push(id),
            }
        }
        any.then(|| self.ast.push_stmts(&out))
    }

    /// The statements that replace `id`, when it's a call this pass can
    /// splice, alone or as items of a sequence (which runs left to right, the
    /// same as separate statements).
    fn flatten_one(&mut self, id: StmtId, home: u32, scopes: &Scopes, touched: &mut FxHashSet<usize>) -> Option<Vec<StmtId>> {
        let Stmt::Expr(expr) = self.ast.stmt(id) else { return None };
        let Expr::Seq(items) = self.ast.expr(expr) else { return self.flatten_call(expr, home, scopes, touched) };
        let items = self.ast.exprs_of(items).to_vec();
        let mut out = Vec::new();
        let mut pending: Vec<ExprId> = Vec::new();
        let mut any = false;
        for item in items {
            let Some(body) = self.flatten_call(item, home, scopes, touched) else {
                pending.push(item);
                continue;
            };
            self.flush(&mut pending, &mut out);
            out.extend(body);
            any = true;
        }
        self.flush(&mut pending, &mut out);
        any.then_some(out)
    }

    /// `pending` as one expression statement, if it holds any.
    fn flush(&mut self, pending: &mut Vec<ExprId>, out: &mut Vec<StmtId>) {
        let expr = match pending[..] {
            [] => return,
            [only] => only,
            _ => {
                let list = self.ast.push_exprs(pending);
                self.add(Expr::Seq(list))
            }
        };
        pending.clear();
        out.push(self.ast.add_stmt(Stmt::Expr(expr), Span::default()));
    }

    fn flatten_call(&mut self, call: ExprId, home: u32, scopes: &Scopes, touched: &mut FxHashSet<usize>) -> Option<Vec<StmtId>> {
        let Expr::Call { callee, args, optional: false } = self.ast.expr(call) else { return None };
        let (Expr::Fn(f) | Expr::Arrow(f)) = self.ast.expr(callee) else { return None };
        let function = *self.ast.function(f);
        if !self.ast.exprs_of(args).is_empty()
            || !self.ast.exprs_of(function.params).is_empty()
            || function.name.is_some()
            || function.is_async
            || touched.contains(&f.index())
            || (!function.is_arrow && self.uses_this(f))
        {
            return None;
        }
        let body = match function.body {
            // A string would become a directive if it landed first in the list.
            FnBody::Expr(value) if matches!(self.ast.expr(value), Expr::Str(_)) => return None,
            FnBody::Expr(value) => {
                touched.insert(f.index());
                return Some(vec![self.ast.add_stmt(Stmt::Expr(value), Span::default())]);
            }
            FnBody::Block(body) => self.ast.stmts_of(body).to_vec(),
        };
        if self.prologue(&body) > 0 || self.declares_clash(scopes, home, scopes.fn_scope[f.index()]) {
            return None;
        }
        let body = self.guard_early_exits(&body);
        if self.returns(&body) {
            return None;
        }
        touched.insert(f.index());
        Some(body)
    }

    /// True when a name declared in `inner` appears in `home` outside `inner`.
    fn declares_clash(&self, scopes: &Scopes, home: u32, inner: u32) -> bool {
        assert_ne!(inner, NO_SCOPE, "a function in the tree has a scope");
        let names: FxHashSet<&str> = (0..scopes.symbol_scope.len())
            .filter(|&s| scopes.symbol_scope[s] == inner)
            .map(|s| scopes.symbol_decl[s].text(self.text))
            .collect();
        if names.is_empty() {
            return false;
        }
        let outside = |scope: u32| Self::is_descendant(scopes, scope, home) && !Self::is_descendant(scopes, scope, inner);
        scopes.occurrences.iter().any(|o| outside(o.scope) && names.contains(o.span.text(self.text)))
            || scopes.unresolved.iter().any(|u| outside(u.scope) && names.contains(u.span.text(self.text)))
    }

    /// `if(t)return; rest` to `if(!t){rest}`, for each top-level early exit.
    /// Function declarations in `rest` stay outside the block: they hoist to
    /// the top either way, and inside a block they'd become block-scoped. A
    /// `let` or `const` in `rest` stops the rewrite: in the block, a closure
    /// written before the exit would no longer see it.
    fn guard_early_exits(&mut self, ids: &[StmtId]) -> Vec<StmtId> {
        let exit = ids.iter().position(|&s| matches!(self.ast.stmt(s), Stmt::If(_, cons, None) if self.ast.stmt(cons) == Stmt::Return(None)));
        let Some(k) = exit else { return ids.to_vec() };
        let Stmt::If(test, ..) = self.ast.stmt(ids[k]) else { unreachable!("position matched an if") };
        let mut out = ids[..k].to_vec();
        let (functions, rest): (Vec<StmtId>, Vec<StmtId>) = ids[k + 1..].iter().copied().partition(|&s| matches!(self.ast.stmt(s), Stmt::FnDecl(_)));
        if rest.iter().any(|&s| matches!(self.ast.stmt(s), Stmt::Var(VarKind::Let | VarKind::Const, _))) {
            return ids.to_vec();
        }
        out.extend(functions);
        let rest = self.guard_early_exits(&rest);
        let stmt = if rest.is_empty() {
            // The test still runs.
            Stmt::Expr(test)
        } else {
            let list = self.ast.push_stmts(&rest);
            let block = self.ast.add_stmt(Stmt::Block(list), Span::default());
            let test = match self.ast.expr(test) {
                Expr::Unary(UnaryOp::Not, inner) => inner,
                _ => self.add(Expr::Unary(UnaryOp::Not, test)),
            };
            Stmt::If(test, block, None)
        };
        out.push(self.ast.add_stmt(stmt, Span::default()));
        out
    }

    /// True when a `return` sits in these statements, outside nested functions.
    fn returns(&self, ids: &[StmtId]) -> bool {
        let mut stack: Vec<Node> = ids.iter().map(|&s| Node::Stmt(s)).collect();
        while let Some(node) = stack.pop() {
            // A return inside an expression belongs to a nested function.
            let Node::Stmt(s) = node else { continue };
            if let Stmt::Return(_) = self.ast.stmt(s) {
                return true;
            }
            self.push_stmt_children(s, &mut stack);
        }
        false
    }
}
