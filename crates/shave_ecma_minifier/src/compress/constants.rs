//! Copy a short numeric constant into every place that reads it, then do the
//! arithmetic: `var w=132,x=w/2;f(w+4)` becomes `f(136)`.
//!
//! The name must have one declaration, at the top of a function body (or of a
//! module), and no writes. Each read must run after that declaration. Reads
//! later in the same body do, and so do reads in a function written later,
//! since the function doesn't exist before then. A function declaration does
//! exist before then, so its reads count only when no earlier statement can
//! reach it: none names it, or names another declaration that names it.

use super::inline::Node;
use super::*;

/// The longest number worth repeating: 6 beat 4 by 16 B of brotli over the 40
/// study scripts (2026-12-16).
const CONSTANT_BYTES_MAX: usize = 6;

/// Past this, a double can't hold every integer, so the arithmetic could round.
const INTEGER_MAX: i64 = 1 << 53;

impl Compressor<'_> {
    /// Quick pre-check before rebuilding `Facts` solely for `copy_constants`.
    pub(super) fn has_short_number_var(&self) -> bool {
        self.ast.stmts.iter().any(|&s| {
            let Stmt::Var(_, decls) = s else { return false };
            self.ast
                .declarators_of(decls)
                .iter()
                .any(|d| matches!(self.ast.expr(d.target), Expr::Ident(_)) && d.init.is_some_and(|init| self.short_number(init).is_some()))
        })
    }

    /// True when a constant was copied.
    pub(super) fn copy_constants(&mut self, facts: &super::inline::Facts) -> bool {
        let mut symbol_at: Option<FxHashMap<u32, u32>> = None;
        let mut reads: Option<Vec<Vec<u32>>> = None;
        let mut removed: FxHashSet<u32> = FxHashSet::default();
        let mut bodies = vec![self.ast.body];
        bodies.extend(self.ast.fns.iter().enumerate().filter_map(|(i, f)| match f.body {
            FnBody::Block(body) if facts.scopes.fn_scope[i] != shave_ecma_scope::NO_SCOPE => Some(body),
            _ => None,
        }));
        for body in bodies {
            let ids = self.ast.stmts_of(body).to_vec();
            let mut order: Option<Order> = None;
            for (i, &id) in ids.iter().enumerate() {
                let Stmt::Var(_, decls) = self.ast.stmt(id) else { continue };
                for (j, d) in self.ast.declarators_of(decls).to_vec().into_iter().enumerate() {
                    let (Expr::Ident(name), Some(init)) = (self.ast.expr(d.target), d.init) else { continue };
                    let Some(value) = self.short_number(init) else { continue };
                    let Some(&symbol) = facts.declares.get(&name.start) else { continue };
                    if facts.reads[symbol as usize] == 0 {
                        continue;
                    }
                    let reads_ref = reads.get_or_insert_with(|| {
                        let mut sa = FxHashMap::default();
                        let mut r: Vec<Vec<u32>> = vec![Vec::new(); facts.scopes.symbol_scope.len()];
                        for o in &facts.scopes.occurrences {
                            sa.insert(o.span.start, o.symbol);
                            if !o.is_decl {
                                r[o.symbol as usize].push(o.span.start);
                            }
                        }
                        symbol_at = Some(sa);
                        r
                    });
                    let spans = &reads_ref[symbol as usize];
                    if spans.is_empty() || !spans.iter().all(|s| facts.steady.contains(s)) {
                        continue;
                    }
                    let Some(targets) = spans.iter().map(|s| facts.ident_at.get(s).copied()).collect::<Option<Vec<ExprId>>>() else { continue };
                    if targets.iter().any(|t| facts.shorthand_values[t.index()]) {
                        continue;
                    }
                    let sa = symbol_at.as_ref().expect("populated with reads");
                    let order = order.get_or_insert_with(|| self.order(&ids, sa));
                    let early = self.reachable_before((i, j), order);
                    let runs_later = |t: &ExprId| match order.position.get(t) {
                        Some(&at) => at > (i, j),
                        None => order.declaration_of.get(t).is_some_and(|f| !early.contains(f)),
                    };
                    if !targets.iter().all(runs_later) {
                        continue;
                    }
                    for target in targets {
                        self.ast.set_expr(target, value);
                    }
                    removed.insert(name.start);
                }
            }
        }
        if removed.is_empty() {
            return false;
        }
        self.drop_declarators(&removed);
        true
    }

    fn short_number(&self, id: ExprId) -> Option<Expr> {
        match self.ast.expr(id) {
            Expr::Num(n) if n.text(self.text).len() <= CONSTANT_BYTES_MAX => Some(self.ast.expr(id)),
            Expr::Unary(UnaryOp::Minus, n) if matches!(self.ast.expr(n), Expr::Num(s) if s.text(self.text).len() < CONSTANT_BYTES_MAX) => {
                Some(self.ast.expr(id))
            }
            _ => None,
        }
    }

    /// Where each identifier under a body's statements sits.
    fn order(&self, ids: &[StmtId], symbol_at: &FxHashMap<u32, u32>) -> Order {
        let mut order = Order { position: self.positions(ids), ..Order::default() };
        let symbol_of = |e: ExprId| match self.ast.expr(e) {
            Expr::Ident(s) => symbol_at.get(&s.start).copied(),
            _ => None,
        };
        order.names = order.position.iter().filter_map(|(&e, &at)| Some((at, symbol_of(e)?))).collect();
        for &id in ids {
            let Stmt::FnDecl(f) = self.ast.stmt(id) else { continue };
            let mut inside = FxHashMap::default();
            let mut stack = vec![Node::Stmt(id)];
            self.collect_idents(&mut stack, (0, 0), &mut inside);
            order.declaration_of.extend(inside.keys().map(|&e| (e, f)));
            let declares = self.ast.function(f).name.and_then(|n| symbol_at.get(&n.start).copied());
            order.declarations.push((f, declares, inside.keys().filter_map(|&e| symbol_of(e)).collect()));
        }
        order
    }

    /// The function declarations that code before `at` could call.
    fn reachable_before(&self, at: (usize, usize), order: &Order) -> FxHashSet<FnId> {
        let mut names: FxHashSet<u32> = order.names.iter().filter(|(p, _)| *p <= at).map(|&(_, s)| s).collect();
        let mut reached = FxHashSet::default();
        loop {
            let before = reached.len();
            for (f, declares, uses) in &order.declarations {
                // A name this analysis can't see counts as called.
                if declares.is_none_or(|d| names.contains(&d)) && reached.insert(*f) {
                    names.extend(uses);
                }
            }
            if reached.len() == before {
                return reached;
            }
        }
    }

    /// Arithmetic on integers, when the answer is an exact integer that prints
    /// no longer than the operands.
    pub(super) fn arithmetic(&mut self) {
        // Children precede parents in the arena except where a fold rewired
        // them, and the next round picks those up.
        for index in 0..self.ast.exprs.len() {
            let Expr::Binary(op, a, b) = self.ast.exprs[index] else { continue };
            let (Some(x), Some(y)) = (self.integer(a), self.integer(b)) else { continue };
            let value = match op {
                BinaryOp::Add => x.checked_add(y),
                BinaryOp::Sub => x.checked_sub(y),
                // -0 isn't 0.
                BinaryOp::Mul if x != 0 && y != 0 => x.checked_mul(y),
                BinaryOp::Div if x != 0 && y != 0 && x % y == 0 => Some(x / y),
                _ => None,
            };
            let Some(value) = value.filter(|v| v.abs() < INTEGER_MAX) else { continue };
            let digits = value.unsigned_abs().to_string();
            let minus = usize::from(value < 0);
            let printed = |v: i64| v.to_string().len();
            if digits.len() + minus > printed(x) + printed(y) + 1 {
                continue;
            }
            let span = self.synth(&digits);
            self.ast.exprs[index] = if value < 0 { Expr::Unary(UnaryOp::Minus, self.add(Expr::Num(span))) } else { Expr::Num(span) };
        }
    }

    fn integer(&self, id: ExprId) -> Option<i64> {
        match self.ast.expr(id) {
            Expr::Num(n) => {
                let text = n.text(self.text);
                // `010` is octal, and `1e3` and `0x10` don't parse here.
                if text.len() > 1 && text.starts_with('0') {
                    return None;
                }
                text.parse().ok().filter(|v: &i64| *v < INTEGER_MAX)
            }
            // `-0` isn't 0.
            Expr::Unary(UnaryOp::Minus, n) => self.integer(n).filter(|&v| v != 0).map(|v| -v),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Order {
    /// Each identifier outside function declarations, by statement and declarator.
    position: FxHashMap<ExprId, (usize, usize)>,
    /// The symbols those identifiers name.
    names: Vec<((usize, usize), u32)>,
    /// Each identifier inside a function declaration, by that declaration.
    declaration_of: FxHashMap<ExprId, FnId>,
    /// Each function declaration, the symbol it declares, and those it names.
    declarations: Vec<(FnId, Option<u32>, Vec<u32>)>,
}
