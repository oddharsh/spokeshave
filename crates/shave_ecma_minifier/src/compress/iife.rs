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

use super::inline::{Facts, Node, Reach};
use super::*;

impl Compressor<'_> {
    /// Quick pre-check before rebuilding `Facts` solely for `flatten_iifes`.
    pub(super) fn has_iife_candidate(&self) -> bool {
        self.ast.exprs.iter().any(|&e| {
            matches!(
                e,
                Expr::Call { callee, optional: false, .. }
                    if matches!(self.ast.expr(callee), Expr::Fn(_) | Expr::Arrow(_))
            )
        })
    }

    /// Beta-reduce expression-position single-return IIFEs:
    /// - `(function(){return E})()` / `(() => E)()` -> `E`
    /// - `(function(p1, ...){return E})(a1, ...)` when every parameter is
    ///   unwritten and each argument is either an unused pure expression, a
    ///   short constant, an unshadowed steady local identifier, or (for a
    ///   single-param, single-read IIFE) immediately evaluated at the read.
    pub(super) fn flatten_expr_iifes(&mut self, facts: &Facts) -> bool {
        let scopes = &facts.scopes;
        let mut reads_of: Option<Vec<Vec<shave_ecma_scope::Occurrence>>> = None;
        let mut unresolved_starts: Option<FxHashSet<u32>> = None;
        let mut ready: Option<Ready> = None;
        let mut touched_scopes: Vec<u32> = Vec::new();
        let mut changed = false;

        for index in 0..self.ast.exprs.len() {
            let Expr::Call { callee, args, optional: false } = self.ast.exprs[index] else { continue };
            let (Expr::Fn(f) | Expr::Arrow(f)) = self.ast.expr(callee) else { continue };
            let inner = scopes.fn_scope[f.index()];
            if inner == NO_SCOPE {
                continue;
            }
            if touched_scopes
                .iter()
                .any(|&s| Self::is_descendant(scopes, inner, s) || Self::is_descendant(scopes, s, inner))
            {
                continue;
            }
            let function = *self.ast.function(f);
            if function.is_async || function.name.is_some() || (!function.is_arrow && self.uses_this(f)) {
                continue;
            }
            let ret_expr = match function.body {
                FnBody::Expr(e) => e,
                FnBody::Block(body) => match *self.ast.stmts_of(body) {
                    [only] => match self.ast.stmt(only) {
                        Stmt::Return(Some(e)) => e,
                        _ => continue,
                    },
                    _ => continue,
                },
            };
            // Avoid creating a directive if this call sits alone in a statement,
            // or binding `this` when the call result is itself called/tagged.
            if matches!(self.ast.expr(ret_expr), Expr::Str(_)) {
                continue;
            }
            if facts.callees[index] {
                continue;
            }
            let params = self.ast.exprs_of(function.params).to_vec();
            let args = self.ast.exprs_of(args).to_vec();
            if params.len() != args.len() {
                continue;
            }
            if args.iter().any(|&a| matches!(self.ast.expr(a), Expr::Spread(_))) {
                continue;
            }
            if params.is_empty() {
                self.ast.exprs[index] = self.ast.expr(ret_expr);
                self.ast.set_expr(callee, Expr::Null);
                touched_scopes.push(inner);
                changed = true;
                continue;
            }

            // Collect parameter symbols; require distinct plain identifiers, none written.
            let mut param_syms: Vec<u32> = Vec::with_capacity(params.len());
            let mut valid_params = true;
            for &p in &params {
                let Expr::Ident(p_span) = self.ast.expr(p) else {
                    valid_params = false;
                    break;
                };
                let Some(&sym) = facts.declares.get(&p_span.start) else {
                    valid_params = false;
                    break;
                };
                if facts.symbol_written[sym as usize] || param_syms.contains(&sym) {
                    valid_params = false;
                    break;
                }
                param_syms.push(sym);
            }
            if !valid_params {
                continue;
            }

            let reads_map = reads_of.get_or_insert_with(|| {
                let mut r: Vec<Vec<shave_ecma_scope::Occurrence>> = vec![Vec::new(); scopes.symbol_scope.len()];
                for o in &scopes.occurrences {
                    if !o.is_decl {
                        r[o.symbol as usize].push(*o);
                    }
                }
                r
            });

            // Plan substitutions for every param before mutating anything.
            enum Sub {
                Drop,
                Constant(Expr),
                SteadyIdent(Span),
                SingleExpr(ExprId, ExprId),
            }
            let mut plan: Vec<(Vec<ExprId>, Sub)> = Vec::with_capacity(params.len());
            let mut all_ok = true;
            for (&sym, &arg) in param_syms.iter().zip(args.iter()) {
                let occs = &reads_map[sym as usize];
                if occs.is_empty() {
                    if self.is_pure(arg) {
                        plan.push((Vec::new(), Sub::Drop));
                        continue;
                    }
                    all_ok = false;
                    break;
                }
                let Some(targets) = occs.iter().map(|o| facts.ident_at.get(&o.span.start).copied()).collect::<Option<Vec<ExprId>>>() else {
                    all_ok = false;
                    break;
                };
                if targets.iter().any(|t| facts.shorthand_values[t.index()]) {
                    all_ok = false;
                    break;
                }
                let arg_expr = self.ast.expr(arg);
                if self.is_constant(arg) {
                    let short_enough = targets.len() == 1
                        || match arg_expr {
                            Expr::Str(s) | Expr::Num(s) | Expr::BigInt(s) => s.text(self.text).len() <= 6,
                            _ => true,
                        };
                    if short_enough {
                        plan.push((targets, Sub::Constant(arg_expr)));
                        continue;
                    }
                }
                // The body reads the name when its closures run, the call read
                // it once up front: the two agree only if the binding already
                // holds its one value at the call, out of its TDZ (and, for a
                // `var`, past its initializer).
                if let Expr::Ident(a_span) = arg_expr
                    && facts.steady.contains(&a_span.start)
                    && self.initialized_at(scopes, a_span, ExprId(index as u32), &mut ready)
                {
                    let a_name = a_span.text(self.text);
                    let shadowed = occs.iter().any(|o| {
                        let mut sc = o.scope;
                        while sc != inner && sc != NO_SCOPE {
                            if (0..scopes.symbol_scope.len()).any(|s| scopes.symbol_scope[s] == sc && scopes.symbol_decl[s].text(self.text) == a_name) {
                                return true;
                            }
                            sc = scopes.parent[sc as usize];
                        }
                        false
                    });
                    if !shadowed {
                        plan.push((targets, Sub::SteadyIdent(a_span)));
                        continue;
                    }
                }
                // Single-param, single-read, immediately evaluated argument.
                if params.len() == 1 && occs.len() == 1 && occs[0].scope == inner {
                    let target = targets[0];
                    let unsafe_call_this = facts.callees[target.index()]
                        && matches!(arg_expr, Expr::Member { .. } | Expr::Index { .. } | Expr::Chain(_));
                    let unresolved_arg = if let Expr::Ident(a_span) = arg_expr {
                        let u = unresolved_starts.get_or_insert_with(|| scopes.unresolved.iter().map(|u| u.span.start).collect());
                        u.contains(&a_span.start)
                    } else {
                        false
                    };
                    if !unsafe_call_this && !unresolved_arg && self.reach(ret_expr, target, &facts.steady) == Reach::Found {
                        plan.push((targets, Sub::SingleExpr(target, arg)));
                        continue;
                    }
                }
                all_ok = false;
                break;
            }
            if !all_ok {
                continue;
            }

            // Apply every planned substitution, then replace the call with `ret_expr`.
            for (targets, sub) in plan {
                match sub {
                    Sub::Drop => {}
                    Sub::Constant(expr) => {
                        for t in targets {
                            self.ast.set_expr(t, expr);
                        }
                    }
                    Sub::SteadyIdent(a_span) => {
                        let name = a_span.text(self.text).to_owned();
                        for t in targets {
                            let fresh = self.synth(&name);
                            self.ast.set_expr(t, Expr::Ident(fresh));
                        }
                    }
                    Sub::SingleExpr(target, arg) => {
                        let expr = self.ast.expr(arg);
                        self.ast.set_expr(target, expr);
                        self.ast.set_expr(arg, Expr::Null);
                    }
                }
            }
            self.ast.exprs[index] = self.ast.expr(ret_expr);
            self.ast.set_expr(callee, Expr::Null);
            touched_scopes.push(inner);
            changed = true;
        }
        changed
    }

    /// True when the binding `read` names holds its value whenever `call`
    /// runs: it's a parameter and `call` sits in that function's body,
    /// or it's declared by a `var`, `let` or `const` statement and `call` sits
    /// in a later declarator of that statement or a later statement of the
    /// same list, outside any function declaration (which hoists, so it could
    /// run first). Anything else, including a declaration in a `for` head or
    /// a `switch` case the call can jump past, answers false.
    fn initialized_at(&self, scopes: &Scopes, read: Span, call: ExprId, ready: &mut Option<Ready>) -> bool {
        let ready = ready.get_or_insert_with(|| self.ready(scopes));
        let Some(&symbol) = ready.read_symbol.get(&read.start) else { return false };
        let decl = scopes.symbol_decl[symbol as usize].start;
        if let Some(&f) = ready.params.get(&decl) {
            let mut stack = Vec::new();
            match self.ast.function(f).body {
                FnBody::Block(body) => stack.extend(self.ast.stmts_of(body).iter().map(|&s| Node::Stmt(s))),
                FnBody::Expr(e) => stack.push(Node::Expr(e)),
            }
            return self.encloses(stack, call);
        }
        let Some(&Some(place)) = ready.statements.get(&decl) else { return false };
        let Place { list, at, decls, declarator } = place;
        let mut later: Vec<Node> = self.ast.stmts_of(list)[at + 1..].iter().map(|&s| Node::Stmt(s)).collect();
        later.extend(self.ast.declarators_of(decls)[declarator + 1..].iter().filter_map(|d| d.init).map(Node::Expr));
        self.encloses(later, call)
    }

    /// True when `target` sits under `stack`, outside function declarations.
    fn encloses(&self, mut stack: Vec<Node>, target: ExprId) -> bool {
        while let Some(node) = stack.pop() {
            match node {
                Node::Expr(e) if e == target => return true,
                Node::Expr(e) => self.push_children(self.ast.expr(e), &mut stack),
                Node::Stmt(s) => match self.ast.stmt(s) {
                    Stmt::FnDecl(_) | Stmt::ExportDefaultFn(_) => {}
                    _ => self.push_stmt_children(s, &mut stack),
                },
            }
        }
        false
    }

    /// Where each binding in the live tree gets its value, for `initialized_at`.
    fn ready(&self, scopes: &Scopes) -> Ready {
        let read_symbol = scopes.occurrences.iter().filter(|o| !o.is_decl).map(|o| (o.span.start, o.symbol)).collect();
        let mut params = FxHashMap::default();
        let mut statements: FxHashMap<u32, Option<Place>> = FxHashMap::default();
        let mut lists = vec![self.ast.body];
        let mut stack: Vec<Node> = self.ast.stmts_of(self.ast.body).iter().map(|&s| Node::Stmt(s)).collect();
        while let Some(node) = stack.pop() {
            let function = match node {
                Node::Expr(e) => match self.ast.expr(e) {
                    Expr::Fn(f) | Expr::Arrow(f) => Some(f),
                    _ => None,
                },
                Node::Stmt(s) => match self.ast.stmt(s) {
                    Stmt::FnDecl(f) | Stmt::ExportDefaultFn(f) => Some(f),
                    Stmt::Block(list) => {
                        lists.push(list);
                        None
                    }
                    Stmt::Try(index) => {
                        let t = self.ast.tries[index as usize];
                        lists.extend([Some(t.block), t.handler, t.finalizer].into_iter().flatten());
                        None
                    }
                    Stmt::Switch(_, cases) => {
                        lists.extend(self.ast.cases_of(cases).iter().map(|c| c.body));
                        None
                    }
                    _ => None,
                },
            };
            if let Some(f) = function {
                let function = self.ast.function(f);
                let mut names = FxHashSet::default();
                for &p in self.ast.exprs_of(function.params) {
                    self.pattern_idents(p, &mut names);
                }
                params.extend(names.into_iter().map(|name| (name, f)));
                if let FnBody::Block(body) = function.body {
                    lists.push(body);
                }
            }
            match node {
                Node::Expr(e) => self.push_children(self.ast.expr(e), &mut stack),
                Node::Stmt(s) => self.push_stmt_children(s, &mut stack),
            }
        }
        for list in lists {
            for (at, &s) in self.ast.stmts_of(list).iter().enumerate() {
                let declaration = match self.ast.stmt(s) {
                    Stmt::ExportDecl(inner) => self.ast.stmt(inner),
                    other => other,
                };
                let Stmt::Var(_, decls) = declaration else { continue };
                for (declarator, d) in self.ast.declarators_of(decls).iter().enumerate() {
                    let mut names = FxHashSet::default();
                    self.pattern_idents(d.target, &mut names);
                    let place = Place { list, at, decls, declarator };
                    for name in names {
                        // A statement the tree holds in two lists has no one place.
                        statements.entry(name).and_modify(|known| *known = None).or_insert(Some(place));
                    }
                }
            }
        }
        Ready { read_symbol, params, statements }
    }

    pub(super) fn flatten_iifes(&mut self, scopes: &Scopes) -> bool {
        // Functions whose scope this round already changed: their scope facts
        // are stale, so they don't move again until the next round.
        let mut touched: FxHashSet<usize> = FxHashSet::default();
        let mut changed = false;
        if self.ast.is_module {
            assert_eq!(scopes.parent[0], NO_SCOPE, "scope 0 is the program");
            if let Some(list) = self.flatten_in(self.ast.body, 0, scopes, &mut touched) {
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
            if let Some(list) = self.flatten_in(body, home, scopes, &mut touched) {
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

/// Where the bindings of one tree get their values.
struct Ready {
    /// The symbol each read names, by its span's start.
    read_symbol: FxHashMap<u32, u32>,
    /// The function each parameter name belongs to, by its declaration's
    /// start.
    params: FxHashMap<u32, FnId>,
    /// Where the `var`, `let` or `const` statement that declares each name
    /// sits, by its declaration's start.
    statements: FxHashMap<u32, Option<Place>>,
}

/// A declarator's place: statement `at` of `list`, declarator `declarator`
/// of that statement's `decls`.
#[derive(Clone, Copy)]
struct Place {
    list: List<StmtId>,
    at: usize,
    decls: List<Declarator>,
    declarator: usize,
}
