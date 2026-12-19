//! Inline a binding that's read exactly once, then drop its declaration.
//!
//! Three moves, each with the condition that makes it safe:
//!
//! - A literal (`0`, `"x"`, `!0`, `null`) moves anywhere: it has no effects,
//!   no free names and no identity. Regexes stay, because a regex object
//!   carries `lastIndex`.
//! - A function (a declaration, or a function or arrow in an initializer)
//!   moves into a call position: `f()` becomes `(function(){...})()`. A called
//!   closure can't escape, so making a new one per call is unobservable. The
//!   function's free names must mean the same at the call: no scope between
//!   the call and the declaration may declare one of them. An arrow that uses
//!   `this` stays, since its `this` comes from where it's written.
//!   A function read once as a value (`f(cb)`) also moves, when the read runs at
//!   most once per run of the declaring body: in that body, outside any loop or
//!   nested function. It's still one function object either way.
//! - Anything else moves only when its single read is the first thing the
//!   next declarator or statement evaluates (terser's `collapse_vars`), past
//!   parts the move can't affect: literals, closures, and local names with one
//!   declaration and no writes. So `var a=g();f(a,1)` becomes `f(g(),1)` when
//!   `f` is such a name.
//!
//! In every case the symbol has one declaration, one read, no writes, and
//! isn't pinned. One function moves per round: a move changes which scopes
//! hold which code, and the next move's free-name check needs fresh scopes.

use shave_ecma_scope::{NO_SCOPE, Scopes};

use super::*;

/// The facts one round decides from.
pub(super) struct Facts {
    pub(super) scopes: Scopes,
    /// Each symbol's single read, when it has exactly one read and no writes.
    single_read: Vec<Option<shave_ecma_scope::Occurrence>>,
    /// Each identifier node in the tree, by its span's start.
    pub(super) ident_at: FxHashMap<u32, ExprId>,
    /// The symbol a declaration span declares.
    pub(super) declares: FxHashMap<u32, u32>,
    callees: FxHashSet<ExprId>,
    pub(super) shorthand_values: FxHashSet<ExprId>,
    /// Reads, by span start, of a name no running code can change: one
    /// declaration, no writes, and not visible to other files.
    pub(super) steady: FxHashSet<u32>,
}

/// What evaluating an expression does before it reaches the target.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// The target comes next, and nothing before it matters to the move.
    Found,
    /// No target here, and nothing the move could change or be changed by.
    Clear,
    Blocked,
}

impl Compressor<'_> {
    pub(super) fn inline_single_use(&mut self, facts: &super::inline::Facts) -> bool {
        let lists = self.live_lists();
        let mut bodies: FxHashSet<u32> = FxHashSet::default();
        bodies.insert(self.ast.body.start);
        for f in &self.ast.fns {
            if let FnBody::Block(body) = f.body {
                bodies.insert(body.start);
            }
        }
        let mut removed: FxHashSet<u32> = FxHashSet::default();
        let mut moved_function = self.choices.keep_functions;
        let mut changed = false;
        for list in lists {
            let ids = self.ast.stmts_of(list).to_vec();
            // Where each identifier sits in this list, for a body list only.
            let mut order: Option<FxHashMap<ExprId, (usize, usize)>> = None;
            for (i, &id) in ids.iter().enumerate() {
                match self.ast.stmt(id) {
                    Stmt::FnDecl(f) if !moved_function => {
                        let Some(name) = self.ast.function(f).name else { continue };
                        // Read only by itself, so nothing outside can call it.
                        if let Some(&symbol) = facts.declares.get(&name.start)
                            && let Some(read) = facts.single_read[symbol as usize]
                            && Self::is_descendant(&facts.scopes, read.scope, facts.scopes.fn_scope[f.index()])
                        {
                            self.ast.set_stmt(id, Stmt::Empty);
                            changed = true;
                            continue;
                        }
                        let found = self.single_call(facts, name).or_else(|| {
                            let &symbol = facts.declares.get(&name.start)?;
                            let &target = facts.ident_at.get(&facts.single_read[symbol as usize]?.span.start)?;
                            let once = bodies.contains(&list.start) && !facts.shorthand_values.contains(&target);
                            (once && self.runs_once(&ids).contains(&target)).then_some((symbol, target))
                        });
                        let Some((symbol, call)) = found else { continue };
                        let read = facts.single_read[symbol as usize].expect("it has one read");
                        // An earlier move this round may have carried the read elsewhere.
                        if self.ast.expr(call) != Expr::Ident(read.span) {
                            continue;
                        }
                        if !self.can_move_function(facts, f, read.scope, facts.scopes.symbol_scope[symbol as usize]) {
                            continue;
                        }
                        self.ast.fns[f.index()].name = None;
                        self.ast.set_expr(call, Expr::Fn(f));
                        self.ast.set_stmt(id, Stmt::Empty);
                        moved_function = true;
                        changed = true;
                    }
                    Stmt::Var(_, decls) => {
                        let decls = self.ast.declarators_of(decls).to_vec();
                        for (j, d) in decls.iter().enumerate() {
                            let (Expr::Ident(name), Some(init)) = (self.ast.expr(d.target), d.init) else { continue };
                            let Some(&symbol) = facts.declares.get(&name.start) else { continue };
                            let Some(read) = facts.single_read[symbol as usize] else { continue };
                            let Some(&target) = facts.ident_at.get(&read.span.start) else { continue };
                            // An earlier move this round may have carried the read elsewhere.
                            if self.ast.expr(target) != Expr::Ident(read.span) || facts.shorthand_values.contains(&target) || removed.contains(&name.start) {
                                continue;
                            }
                            let init_expr = self.ast.expr(init);
                            let anywhere_later = bodies.contains(&list.start) && {
                                let order = order.get_or_insert_with(|| self.positions(&ids));
                                matches!(order.get(&target), Some(&(k, jj)) if k > i || (k == i && jj > j))
                            };
                            let movable = if let Expr::Fn(f) | Expr::Arrow(f) = init_expr {
                                anywhere_later
                                    && !moved_function
                                    && (facts.callees.contains(&target) && !(self.ast.function(f).is_arrow && self.uses_this(f))
                                        || self.runs_once(&ids).contains(&target))
                                    && self.can_move_function(facts, f, read.scope, facts.scopes.symbol_scope[symbol as usize])
                                    && {
                                        moved_function = true;
                                        true
                                    }
                            } else if anywhere_later && self.is_constant(init) {
                                true
                            } else {
                                let next = match decls.get(j + 1) {
                                    Some(next) => next.init,
                                    None => ids.get(i + 1).and_then(|&next| self.evaluated_first_in(next)),
                                };
                                // While `init` awaits, other code can run an outer
                                // function's own assignments.
                                let steady = if self.awaits(init) { &FxHashSet::default() } else { &facts.steady };
                                next.is_some_and(|next| self.reach(next, target, steady) == Reach::Found)
                            };
                            if movable {
                                self.ast.set_expr(target, init_expr);
                                // The old node must not keep a copy of an identifier.
                                self.ast.set_expr(init, Expr::Null);
                                removed.insert(name.start);
                                changed = true;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if !removed.is_empty() {
            self.drop_declarators(&removed);
        }
        changed
    }

    /// The `var` names an unreachable statement declares, as one `var` with no
    /// initializers; the statement itself when a name is a pattern.
    pub(super) fn dead_vars(&mut self, id: StmtId) -> Option<StmtId> {
        let mut targets = Vec::new();
        let mut stack = vec![Node::Stmt(id)];
        while let Some(node) = stack.pop() {
            // Expressions hold no `var` outside a function, which has its own.
            let Node::Stmt(s) = node else { continue };
            if let Stmt::Var(VarKind::Var, decls) = self.ast.stmt(s) {
                for d in self.ast.declarators_of(decls) {
                    if !matches!(self.ast.expr(d.target), Expr::Ident(_)) {
                        return Some(id);
                    }
                    targets.push(Declarator { target: d.target, init: None });
                }
            }
            self.push_stmt_children(s, &mut stack);
        }
        if targets.is_empty() {
            return None;
        }
        let list = self.ast.push_declarators(&targets);
        Some(self.ast.add_stmt(Stmt::Var(VarKind::Var, list), Span::default()))
    }

    /// Each identifier under `ids`, with the index of its statement and, in a
    /// `var`, of its declarator. Function declarations are left out: they
    /// hoist, so their reads can run before any statement here.
    pub(super) fn positions(&self, ids: &[StmtId]) -> FxHashMap<ExprId, (usize, usize)> {
        let mut out = FxHashMap::default();
        let mut stack = Vec::new();
        for (i, &id) in ids.iter().enumerate() {
            match self.ast.stmt(id) {
                Stmt::FnDecl(_) => continue,
                Stmt::Var(_, decls) => {
                    for (j, d) in self.ast.declarators_of(decls).iter().enumerate() {
                        stack.push(Node::Expr(d.target));
                        stack.extend(d.init.map(Node::Expr));
                        self.collect_idents(&mut stack, (i, j), &mut out);
                    }
                }
                _ => {
                    stack.push(Node::Stmt(id));
                    self.collect_idents(&mut stack, (i, 0), &mut out);
                }
            }
        }
        out
    }

    /// The identifiers under `ids` that run at most once each time the list
    /// does: outside loops and nested functions.
    fn runs_once(&self, ids: &[StmtId]) -> FxHashSet<ExprId> {
        let mut out = FxHashSet::default();
        let mut stack: Vec<Node> = ids.iter().map(|&s| Node::Stmt(s)).collect();
        while let Some(node) = stack.pop() {
            match node {
                Node::Expr(e) => match self.ast.expr(e) {
                    Expr::Ident(_) => {
                        out.insert(e);
                    }
                    Expr::Fn(_) | Expr::Arrow(_) => {}
                    expr => self.push_children(expr, &mut stack),
                },
                Node::Stmt(s) => match self.ast.stmt(s) {
                    Stmt::FnDecl(_) | Stmt::For(_) | Stmt::ForIn { .. } | Stmt::ForOf { .. } | Stmt::While(..) | Stmt::DoWhile(..) => {}
                    _ => self.push_stmt_children(s, &mut stack),
                },
            }
        }
        out
    }

    pub(super) fn collect_idents(&self, stack: &mut Vec<Node>, at: (usize, usize), out: &mut FxHashMap<ExprId, (usize, usize)>) {
        while let Some(node) = stack.pop() {
            match node {
                Node::Expr(e) => match self.ast.expr(e) {
                    Expr::Ident(_) => {
                        out.insert(e, at);
                    }
                    expr => self.push_children(expr, stack),
                },
                Node::Stmt(s) => self.push_stmt_children(s, stack),
            }
        }
    }

    /// A function can replace its one call when the call isn't inside it and
    /// every free name of it means the same at the call.
    fn can_move_function(&self, facts: &Facts, f: FnId, from: u32, home: u32) -> bool {
        !Self::is_descendant(&facts.scopes, from, facts.scopes.fn_scope[f.index()]) && !self.free_names_shadowed(facts, f, from, home)
    }

    pub(super) fn facts(&self, scopes: Scopes) -> Facts {
        let count = scopes.symbol_scope.len();
        let mut reads = vec![0u32; count];
        let mut decls = vec![0u32; count];
        let mut last_read = vec![None; count];
        let mut declares = FxHashMap::default();
        for o in &scopes.occurrences {
            if o.is_decl {
                decls[o.symbol as usize] += 1;
                declares.insert(o.span.start, o.symbol);
            } else {
                reads[o.symbol as usize] += 1;
                last_read[o.symbol as usize] = Some(*o);
            }
        }
        let mut ident_at = FxHashMap::default();
        let mut ambiguous = FxHashSet::default();
        let mut written = FxHashSet::default();
        let mut callees = FxHashSet::default();
        let mut shorthand_values = FxHashSet::default();
        for (index, &expr) in self.ast.exprs.iter().enumerate() {
            let id = ExprId(index as u32);
            match expr {
                Expr::Ident(span) => {
                    if ident_at.insert(span.start, id).is_some() {
                        ambiguous.insert(span.start);
                    }
                }
                Expr::Assign(_, target, _) => self.pattern_idents(target, &mut written),
                Expr::Update { arg, .. } | Expr::Unary(UnaryOp::Delete, arg) => self.pattern_idents(arg, &mut written),
                Expr::Call { callee, .. } | Expr::New { callee, .. } => {
                    callees.insert(callee);
                }
                Expr::Object(props) => {
                    for p in self.ast.props_of(props) {
                        if p.kind == PropKind::Shorthand {
                            shorthand_values.insert(p.value);
                        }
                    }
                }
                _ => {}
            }
        }
        for &stmt in &self.ast.stmts {
            if let Stmt::ForIn { left, .. } | Stmt::ForOf { left, .. } = stmt
                && let Stmt::Expr(target) = self.ast.stmt(left)
            {
                self.pattern_idents(target, &mut written);
            }
        }
        for start in ambiguous {
            ident_at.remove(&start);
        }
        let mut symbol_written = vec![false; count];
        for o in &scopes.occurrences {
            symbol_written[o.symbol as usize] |= !o.is_decl && written.contains(&o.span.start);
        }
        let steady = scopes
            .occurrences
            .iter()
            .filter(|o| {
                let s = o.symbol as usize;
                !o.is_decl && decls[s] == 1 && !symbol_written[s] && !scopes.symbol_pinned[s]
            })
            .map(|o| o.span.start)
            .collect();
        let single_read = (0..count)
            .map(|s| {
                let read: shave_ecma_scope::Occurrence = last_read[s]?;
                let ok = reads[s] == 1 && decls[s] == 1 && !scopes.symbol_pinned[s] && !written.contains(&read.span.start);
                ok.then_some(read)
            })
            .collect();
        Facts { scopes, single_read, ident_at, declares, callees, shorthand_values, steady }
    }

    /// The span starts of the identifiers an assignment target writes.
    pub(super) fn pattern_idents(&self, id: ExprId, out: &mut FxHashSet<u32>) {
        match self.ast.expr(id) {
            Expr::Ident(s) => {
                out.insert(s.start);
            }
            Expr::Array(items) => {
                for &item in self.ast.exprs_of(items) {
                    self.pattern_idents(item, out);
                }
            }
            Expr::Object(props) => {
                for p in self.ast.props_of(props) {
                    self.pattern_idents(p.value, out);
                }
            }
            Expr::Assign(_, target, _) | Expr::Spread(target) => self.pattern_idents(target, out),
            _ => {}
        }
    }

    /// The symbol `name` declares and the call that is its one read.
    fn single_call(&self, facts: &Facts, name: Span) -> Option<(u32, ExprId)> {
        let &symbol = facts.declares.get(&name.start)?;
        let read = facts.single_read[symbol as usize]?;
        let &target = facts.ident_at.get(&read.span.start)?;
        facts.callees.contains(&target).then_some((symbol, target))
    }

    pub(super) fn is_descendant(scopes: &Scopes, mut scope: u32, ancestor: u32) -> bool {
        while scope != NO_SCOPE {
            if scope == ancestor {
                return true;
            }
            scope = scopes.parent[scope as usize];
        }
        false
    }

    /// True when a scope between `from` (the call) and `home` (the declaring
    /// scope, exclusive) declares a name function `f` reads from outside itself.
    fn free_names_shadowed(&self, facts: &Facts, f: FnId, from: u32, home: u32) -> bool {
        let scopes = &facts.scopes;
        let inner = scopes.fn_scope[f.index()];
        assert_ne!(inner, NO_SCOPE, "a function in the tree has a scope");
        let mut free: FxHashSet<&str> = FxHashSet::default();
        for o in &scopes.occurrences {
            if Self::is_descendant(scopes, o.scope, inner) && !Self::is_descendant(scopes, scopes.symbol_scope[o.symbol as usize], inner) {
                free.insert(o.span.text(self.text));
            }
        }
        for u in &scopes.unresolved {
            if Self::is_descendant(scopes, u.scope, inner) {
                free.insert(u.span.text(self.text));
            }
        }
        let mut between = FxHashSet::default();
        let mut scope = from;
        while scope != home {
            assert_ne!(scope, NO_SCOPE, "the call sits inside the declaring scope");
            between.insert(scope);
            scope = scopes.parent[scope as usize];
        }
        (0..scopes.symbol_scope.len()).any(|s| between.contains(&scopes.symbol_scope[s]) && free.contains(scopes.symbol_decl[s].text(self.text)))
    }

    /// A value with no effects, no free names and no identity.
    fn is_constant(&self, id: ExprId) -> bool {
        match self.ast.expr(id) {
            Expr::Null | Expr::Num(_) | Expr::BigInt(_) | Expr::Str(_) => true,
            Expr::Unary(UnaryOp::Not | UnaryOp::Minus | UnaryOp::Void, arg) => matches!(self.ast.expr(arg), Expr::Num(_)),
            _ => false,
        }
    }

    /// The expression a statement evaluates before anything else, when it
    /// evaluates one in the scope it sits in.
    fn evaluated_first_in(&self, id: StmtId) -> Option<ExprId> {
        match self.ast.stmt(id) {
            Stmt::Expr(e) | Stmt::Throw(e) | Stmt::Return(Some(e)) | Stmt::If(e, ..) | Stmt::Switch(e, _) => Some(e),
            Stmt::Var(_, decls) => self.ast.declarators_of(decls).first()?.init,
            _ => None,
        }
    }

    /// Walk `id` in evaluation order up to `target`, not looking inside
    /// functions. A part that can run code, or that reads something code can
    /// change, blocks everything after it.
    fn reach(&self, id: ExprId, target: ExprId, steady: &FxHashSet<u32>) -> Reach {
        // Evaluates `ids` in order, then something the move can't cross.
        let then_blocks = |ids: &[ExprId]| match self.reach_all(ids, target, steady) {
            Reach::Clear => Reach::Blocked,
            reach => reach,
        };
        match self.ast.expr(id) {
            Expr::Ident(span) => {
                if id == target {
                    Reach::Found
                } else if steady.contains(&span.start) {
                    Reach::Clear
                } else {
                    Reach::Blocked
                }
            }
            Expr::This | Expr::Null | Expr::Bool(_) | Expr::Num(_) | Expr::BigInt(_) | Expr::Str(_) | Expr::Regex(_) | Expr::Hole => Reach::Clear,
            Expr::Fn(_) | Expr::Arrow(_) => Reach::Clear,
            Expr::Binary(BinaryOp::StrictEq | BinaryOp::StrictNotEq, a, b) => self.reach_all(&[a, b], target, steady),
            // The right side may not run.
            Expr::Binary(BinaryOp::And | BinaryOp::Or | BinaryOp::Nullish, a, _) | Expr::Cond(a, ..) => then_blocks(&[a]),
            Expr::Binary(_, a, b) => then_blocks(&[a, b]),
            Expr::Unary(UnaryOp::Not | UnaryOp::Typeof | UnaryOp::Void, a) | Expr::Chain(a) => self.reach(a, target, steady),
            Expr::Unary(UnaryOp::Delete, _) | Expr::Update { .. } | Expr::ImportMeta | Expr::NewTarget => Reach::Blocked,
            Expr::Unary(_, a) | Expr::Await(a) | Expr::Spread(a) | Expr::ImportCall(a) | Expr::Member { obj: a, .. } => then_blocks(&[a]),
            // After `?.`, the key or the arguments may not run.
            Expr::Index { obj, optional: true, .. } | Expr::Call { callee: obj, optional: true, .. } => then_blocks(&[obj]),
            Expr::Index { obj, prop, .. } => then_blocks(&[obj, prop]),
            Expr::Call { callee, args, .. } | Expr::New { callee, args } => match self.reach(callee, target, steady) {
                Reach::Clear => then_blocks(self.ast.exprs_of(args)),
                reach => reach,
            },
            Expr::Tagged { tag, .. } => then_blocks(&[tag]),
            // Each substitution becomes a string before the next one runs.
            Expr::Template { exprs, .. } => self.ast.exprs_of(exprs).first().map_or(Reach::Clear, |&first| then_blocks(&[first])),
            Expr::Array(items) | Expr::Seq(items) => self.reach_all(self.ast.exprs_of(items), target, steady),
            Expr::Object(props) => {
                for p in self.ast.props_of(props) {
                    if matches!(p.key, PropKey::Computed(_)) && p.kind != PropKind::Spread {
                        return Reach::Blocked;
                    }
                    match self.reach(p.value, target, steady) {
                        Reach::Clear if p.kind == PropKind::Spread => return Reach::Blocked,
                        Reach::Clear => {}
                        reach => return reach,
                    }
                }
                Reach::Clear
            }
            Expr::Assign(AssignOp::Assign, to, value) => match self.ast.expr(to) {
                Expr::Ident(_) => then_blocks(&[value]),
                Expr::Member { obj, .. } => then_blocks(&[obj, value]),
                Expr::Index { obj, prop, .. } => then_blocks(&[obj, prop, value]),
                _ => Reach::Blocked,
            },
            Expr::Assign(..) => Reach::Blocked,
        }
    }

    fn reach_all(&self, ids: &[ExprId], target: ExprId, steady: &FxHashSet<u32>) -> Reach {
        ids.iter().map(|&e| self.reach(e, target, steady)).find(|&reach| reach != Reach::Clear).unwrap_or(Reach::Clear)
    }

    /// True when evaluating `id` can pause the function it's in.
    fn awaits(&self, id: ExprId) -> bool {
        let mut stack = vec![Node::Expr(id)];
        while let Some(node) = stack.pop() {
            let Node::Expr(e) = node else { continue };
            match self.ast.expr(e) {
                Expr::Await(_) => return true,
                Expr::Fn(_) | Expr::Arrow(_) => {}
                expr => self.push_children(expr, &mut stack),
            }
        }
        false
    }

    /// True when a function body reads `this` or `new.target`, looking into nested arrows,
    /// which share it, and not into functions, which have their own.
    pub(super) fn uses_this(&self, f: FnId) -> bool {
        let mut stack = Vec::new();
        self.push_body(f, &mut stack);
        while let Some(node) = stack.pop() {
            match node {
                Node::Expr(e) => match self.ast.expr(e) {
                    Expr::This | Expr::NewTarget => return true,
                    Expr::Fn(_) => {}
                    Expr::Arrow(inner) => self.push_body(inner, &mut stack),
                    expr => self.push_children(expr, &mut stack),
                },
                Node::Stmt(s) => self.push_stmt_children(s, &mut stack),
            }
        }
        false
    }

    /// Every statement list in the tree: the program, and each function body
    /// reachable from it.
    fn live_lists(&self) -> Vec<List<StmtId>> {
        let mut lists = vec![self.ast.body];
        let mut stack: Vec<Node> = self.ast.stmts_of(self.ast.body).iter().map(|&s| Node::Stmt(s)).collect();
        while let Some(node) = stack.pop() {
            match node {
                Node::Expr(e) => match self.ast.expr(e) {
                    Expr::Fn(f) | Expr::Arrow(f) => {
                        if let FnBody::Block(body) = self.ast.function(f).body {
                            lists.push(body);
                        }
                        self.push_body(f, &mut stack);
                    }
                    expr => self.push_children(expr, &mut stack),
                },
                Node::Stmt(s) => {
                    match self.ast.stmt(s) {
                        Stmt::FnDecl(f) | Stmt::ExportDefaultFn(f) => {
                            if let FnBody::Block(body) = self.ast.function(f).body {
                                lists.push(body);
                            }
                        }
                        Stmt::Block(list) => lists.push(list),
                        Stmt::Try(index) => {
                            let t = self.ast.tries[index as usize];
                            lists.extend([Some(t.block), t.handler, t.finalizer].into_iter().flatten());
                        }
                        Stmt::Switch(_, cases) => lists.extend(self.ast.cases_of(cases).iter().map(|c| c.body)),
                        _ => {}
                    }
                    self.push_stmt_children(s, &mut stack);
                }
            }
        }
        lists
    }

    fn push_body(&self, f: FnId, stack: &mut Vec<Node>) {
        let function = *self.ast.function(f);
        stack.extend(self.ast.exprs_of(function.params).iter().map(|&e| Node::Expr(e)));
        match function.body {
            FnBody::Block(body) => stack.extend(self.ast.stmts_of(body).iter().map(|&s| Node::Stmt(s))),
            FnBody::Expr(e) => stack.push(Node::Expr(e)),
        }
    }

    fn push_children(&self, expr: Expr, stack: &mut Vec<Node>) {
        let mut list = |items: List<ExprId>| stack.extend(self.ast.exprs_of(items).iter().map(|&e| Node::Expr(e)));
        match expr {
            Expr::Template { exprs, .. } | Expr::Array(exprs) | Expr::Seq(exprs) => list(exprs),
            Expr::Tagged { tag, exprs, .. } => {
                list(exprs);
                stack.push(Node::Expr(tag));
            }
            Expr::Call { callee, args, .. } | Expr::New { callee, args } => {
                list(args);
                stack.push(Node::Expr(callee));
            }
            Expr::Object(props) => {
                for p in self.ast.props_of(props) {
                    if let PropKey::Computed(key) = p.key {
                        stack.push(Node::Expr(key));
                    }
                    stack.push(Node::Expr(p.value));
                }
            }
            Expr::Unary(_, a) | Expr::Await(a) | Expr::Spread(a) | Expr::Chain(a) | Expr::ImportCall(a) | Expr::Update { arg: a, .. } => stack.push(Node::Expr(a)),
            Expr::Member { obj, .. } => stack.push(Node::Expr(obj)),
            Expr::Binary(_, a, b) | Expr::Assign(_, a, b) | Expr::Index { obj: a, prop: b, .. } => stack.extend([Node::Expr(a), Node::Expr(b)]),
            Expr::Cond(a, b, c) => stack.extend([Node::Expr(a), Node::Expr(b), Node::Expr(c)]),
            Expr::Fn(f) | Expr::Arrow(f) => self.push_body(f, stack),
            Expr::Ident(_) | Expr::This | Expr::Null | Expr::Bool(_) | Expr::Num(_) | Expr::BigInt(_) | Expr::Str(_) | Expr::Regex(_) | Expr::Hole => {}
            Expr::ImportMeta | Expr::NewTarget => {}
        }
    }

    pub(super) fn push_stmt_children(&self, id: StmtId, stack: &mut Vec<Node>) {
        let stmts = |list: List<StmtId>, stack: &mut Vec<Node>| stack.extend(self.ast.stmts_of(list).iter().map(|&s| Node::Stmt(s)));
        match self.ast.stmt(id) {
            Stmt::Block(list) => stmts(list, stack),
            Stmt::Try(index) => {
                let t = self.ast.tries[index as usize];
                for list in [Some(t.block), t.handler, t.finalizer].into_iter().flatten() {
                    stmts(list, stack);
                }
                stack.extend(t.param.map(Node::Expr));
            }
            Stmt::Switch(disc, cases) => {
                for case in self.ast.cases_of(cases) {
                    stmts(case.body, stack);
                    stack.extend(case.test.map(Node::Expr));
                }
                stack.push(Node::Expr(disc));
            }
            Stmt::Expr(e) | Stmt::Throw(e) | Stmt::ExportDefaultExpr(e) | Stmt::Return(Some(e)) => stack.push(Node::Expr(e)),
            Stmt::Var(_, decls) => {
                for d in self.ast.declarators_of(decls) {
                    stack.push(Node::Expr(d.target));
                    stack.extend(d.init.map(Node::Expr));
                }
            }
            Stmt::FnDecl(f) | Stmt::ExportDefaultFn(f) => self.push_body(f, stack),
            Stmt::If(test, cons, alt) => {
                stack.extend([Node::Expr(test), Node::Stmt(cons)]);
                stack.extend(alt.map(Node::Stmt));
            }
            Stmt::For(index) => {
                let f = self.ast.fors[index as usize];
                stack.extend(f.init.map(Node::Stmt));
                stack.extend(f.test.map(Node::Expr));
                stack.extend(f.update.map(Node::Expr));
                stack.push(Node::Stmt(f.body));
            }
            Stmt::ForIn { left, right, body } | Stmt::ForOf { left, right, body, .. } => stack.extend([Node::Stmt(left), Node::Expr(right), Node::Stmt(body)]),
            Stmt::While(test, body) | Stmt::DoWhile(body, test) => stack.extend([Node::Expr(test), Node::Stmt(body)]),
            Stmt::ExportDecl(decl) => stack.push(Node::Stmt(decl)),
            Stmt::Return(None) | Stmt::Empty | Stmt::Debugger | Stmt::Break | Stmt::Continue | Stmt::Import { .. } | Stmt::ExportNamed { .. } | Stmt::ExportAll { .. } => {}
        }
    }

    /// Drop the declarators whose target starts at one of `removed`.
    pub(super) fn drop_declarators(&mut self, removed: &FxHashSet<u32>) {
        for index in 0..self.ast.stmts.len() {
            let id = StmtId(index as u32);
            let Stmt::Var(kind, decls) = self.ast.stmt(id) else { continue };
            let all = self.ast.declarators_of(decls).to_vec();
            let kept: Vec<Declarator> = all.iter().copied().filter(|d| !matches!(self.ast.expr(d.target), Expr::Ident(s) if removed.contains(&s.start))).collect();
            if kept.len() < all.len() {
                let stmt = if kept.is_empty() { Stmt::Empty } else { Stmt::Var(kind, self.ast.push_declarators(&kept)) };
                self.ast.set_stmt(id, stmt);
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Node {
    Expr(ExprId),
    Stmt(StmtId),
}

impl Compressor<'_> {
    // A directly called arrow has no arguments object or observable length.
    // Missing simple parameters start undefined. Only fold tests when every
    // read resolves to that binding and there are no writes or redeclarations.
    pub(super) fn compact_calls(&mut self) {
        let mut pending: Vec<_> = self.ast.stmts_of(self.ast.body).iter().copied().map(Node::Stmt).collect();
        let mut missing = Vec::new();
        while let Some(node) = pending.pop() {
            match node {
                Node::Stmt(s) => self.push_stmt_children(s, &mut pending),
                Node::Expr(e) => {
                    let expr = self.ast.expr(e);
                    self.push_children(expr, &mut pending);
                    let Expr::Call { callee, args, .. } = expr else { continue };
                    // Only the call observes this anonymous function. The
                    // dialect rejects arguments, and simple parameters have
                    // no initializers that could capture this or new.target.
                    if let Expr::Fn(f) = self.ast.expr(callee) {
                        let fun = self.ast.function(f);
                        // Sloppy functions can repeat a parameter. Arrows cannot.
                        let mut seen = FxHashSet::default();
                        if fun.name.is_none()
                            && !fun.is_async
                            && self.ast.exprs_of(fun.params).iter().all(|&e| {
                                matches!(self.ast.expr(e), Expr::Ident(s) if seen.insert(s.text(self.text)))
                            })
                            && !self.uses_this(f)
                        {
                            self.ast.fns[f.index()].is_arrow = true;
                            self.ast.set_expr(callee, Expr::Arrow(f));
                        }
                    }
                    let Expr::Arrow(f) = self.ast.expr(callee) else { continue };
                    let params = self.ast.exprs_of(self.ast.function(f).params);
                    let actual = self.ast.exprs_of(args);
                    // An expression returning a constructor result cannot
                    // expose a reference or change the receiver at the call.
                    let fun = self.ast.function(f);
                    if params.is_empty()
                        && actual.is_empty()
                        && !fun.is_async
                        && let FnBody::Expr(body) = fun.body
                        && let new @ Expr::New { .. } = self.ast.expr(body)
                    {
                        self.ast.set_expr(e, new);
                        continue;
                    }
                    if params.len() > actual.len()
                        && actual.iter().all(|&e| !matches!(self.ast.expr(e), Expr::Spread(_)))
                        && params.iter().all(|&e| matches!(self.ast.expr(e), Expr::Ident(_)))
                    {
                        missing.push((f, actual.len()));
                    }
                }
            }
        }
        if missing.is_empty() {
            return;
        }
        let facts = self.facts(shave_ecma_scope::analyze(self.ast, self.text));
        let mut absent = FxHashSet::default();
        for &(f, n) in &missing {
            for &p in &self.ast.exprs_of(self.ast.function(f).params)[n..] {
                let Expr::Ident(s) = self.ast.expr(p) else { unreachable!() };
                absent.insert(facts.declares[&s.start]);
            }
        }
        let tests: FxHashSet<_> = facts
            .scopes
            .occurrences
            .iter()
            .filter(|o| absent.contains(&o.symbol) && facts.steady.contains(&o.span.start))
            .map(|o| o.span.start)
            .collect();
        for i in 0..self.ast.exprs.len() {
            if let Expr::Cond(test, _, alt) = self.ast.exprs[i]
                && let Expr::Ident(s) = self.ast.expr(test)
                && tests.contains(&s.start)
                && let Expr::Ident(u) = self.ast.expr(alt)
                && u.text(self.text) == "undefined"
                && facts.scopes.unresolved.iter().any(|o| o.span == u)
            {
                let zero = self.synth("0");
                self.ast.exprs[i] = Expr::Unary(UnaryOp::Void, self.add(Expr::Num(zero)));
            }
        }
        let scopes = shave_ecma_scope::analyze(self.ast, self.text);
        let used: FxHashSet<_> = scopes.occurrences.iter().filter(|o| !o.is_decl).map(|o| o.symbol).collect();
        let needed: FxHashSet<_> = scopes
            .occurrences
            .iter()
            .filter(|o| o.is_decl && used.contains(&o.symbol))
            .map(|o| o.span.start)
            .collect();
        for (f, n) in missing {
            let mut params = self.ast.exprs_of(self.ast.function(f).params).to_vec();
            while params.len() > n
                && matches!(self.ast.expr(*params.last().unwrap()), Expr::Ident(s) if !needed.contains(&s.start))
            {
                params.pop();
            }
            self.ast.fns[f.index()].params = self.ast.push_exprs(&params);
        }
    }
}
