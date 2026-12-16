//! Remove jumps to where control goes anyway.
//!
//! `return` at the end of a function and `continue` at the end of a loop body
//! do nothing, including at the end of a last `if`. An `if` that jumps there
//! early turns into one that holds the rest: `if(a)return;b()` is `a||b()`.
//!
//! The rest moves into a block, so a `let` or `const` in it stops the move: a
//! closure written earlier could read it. Function declarations stay outside
//! the block, where they still hoist.

use super::*;

impl Compressor<'_> {
    /// A function's or loop body's statements with every `jump` in tail
    /// position gone. `None` when there was none.
    pub(super) fn without_tail_jumps(&mut self, list: List<StmtId>, jump: Stmt) -> Option<List<StmtId>> {
        let mut ids = self.ast.stmts_of(list).to_vec();
        let mut changed = false;
        let mut at = ids.len();
        while at > 0 {
            at -= 1;
            let Stmt::If(test, cons, None) = self.ast.stmt(ids[at]) else { continue };
            let Some(before_jump) = self.without_last_jump(cons, jump) else { continue };
            let (declared, rest): (Vec<StmtId>, Vec<StmtId>) = ids[at + 1..].iter().partition(|&&s| matches!(self.ast.stmt(s), Stmt::FnDecl(_)));
            if rest.iter().any(|&s| self.declares_lexically(s)) {
                continue;
            }
            let rest = self.block(&rest);
            let folded = if before_jump.is_empty() {
                let test = self.negated(test).0;
                Stmt::If(test, rest, None)
            } else {
                let before_jump = self.ast.add_stmt(Stmt::Block(before_jump), Span::default());
                Stmt::If(test, before_jump, Some(rest))
            };
            ids.truncate(at);
            ids.push(self.ast.add_stmt(folded, Span::default()));
            ids.extend(declared);
            changed = true;
        }
        // Declarations don't run, so the last statement is the last that isn't one.
        if let Some(last) = ids.iter().rposition(|&s| !matches!(self.ast.stmt(s), Stmt::FnDecl(_))) {
            if self.ast.stmt(ids[last]) == jump {
                ids.remove(last);
                changed = true;
            } else if let Some(stmt) = self.without_tail_jumps_in(ids[last], jump) {
                ids[last] = stmt;
                changed = true;
            }
        }
        changed.then(|| self.ast.push_stmts(&ids))
    }

    fn without_tail_jumps_in(&mut self, id: StmtId, jump: Stmt) -> Option<StmtId> {
        let stmt = match self.ast.stmt(id) {
            stmt if stmt == jump => Stmt::Empty,
            Stmt::Block(list) => Stmt::Block(self.without_tail_jumps(list, jump)?),
            Stmt::If(test, cons, alt) => {
                let new_cons = self.without_tail_jumps_in(cons, jump);
                let new_alt = alt.and_then(|alt| self.without_tail_jumps_in(alt, jump));
                if new_cons.is_none() && new_alt.is_none() {
                    return None;
                }
                Stmt::If(test, new_cons.unwrap_or(cons), new_alt.or(alt))
            }
            _ => return None,
        };
        Some(self.ast.add_stmt(stmt, Span::default()))
    }

    /// What a statement runs before it ends in `jump`, when it does.
    fn without_last_jump(&mut self, id: StmtId, jump: Stmt) -> Option<List<StmtId>> {
        match self.ast.stmt(id) {
            stmt if stmt == jump => Some(List::EMPTY),
            Stmt::Block(list) => {
                let ids = self.ast.stmts_of(list).to_vec();
                let (&last, before) = ids.split_last()?;
                (self.ast.stmt(last) == jump).then(|| self.ast.push_stmts(before))
            }
            _ => None,
        }
    }

    fn block(&mut self, ids: &[StmtId]) -> StmtId {
        let list = self.ast.push_stmts(ids);
        self.ast.add_stmt(Stmt::Block(list), Span::default())
    }

    /// `!e` for a place that only asks whether it's truthy, and how many bytes
    /// longer it prints than `e`.
    pub(super) fn negated(&mut self, e: ExprId) -> (ExprId, i32) {
        let flipped = match self.ast.expr(e) {
            Expr::Unary(UnaryOp::Not, inner) => return (inner, -1),
            Expr::Binary(op, a, b) => {
                let op = match op {
                    BinaryOp::Eq => BinaryOp::NotEq,
                    BinaryOp::NotEq => BinaryOp::Eq,
                    BinaryOp::StrictEq => BinaryOp::StrictNotEq,
                    BinaryOp::StrictNotEq => BinaryOp::StrictEq,
                    BinaryOp::And | BinaryOp::Or => return self.negated_logical(op, a, b, e),
                    _ => return self.not(e),
                };
                Expr::Binary(op, a, b)
            }
            _ => return self.not(e),
        };
        (self.add(flipped), 0)
    }

    fn not(&mut self, e: ExprId) -> (ExprId, i32) {
        let parens = matches!(self.ast.expr(e), Expr::Binary(..) | Expr::Assign(..) | Expr::Cond(..) | Expr::Seq(_) | Expr::Arrow(_));
        (self.add(Expr::Unary(UnaryOp::Not, e)), if parens { 3 } else { 1 })
    }

    /// `!(a && b)` as `!a || !b` when that's shorter, and the same for `||`.
    fn negated_logical(&mut self, op: BinaryOp, a: ExprId, b: ExprId, e: ExprId) -> (ExprId, i32) {
        let (not_a, cost_a) = self.negated(a);
        let (not_b, cost_b) = self.negated(b);
        let flipped = if op == BinaryOp::And { BinaryOp::Or } else { BinaryOp::And };
        // Parentheses a side needs under the new operator and not the old, and back.
        let parens = |c: &Self, side: ExprId, under: BinaryOp| match c.ast.expr(side) {
            Expr::Binary(BinaryOp::Or, ..) if under == BinaryOp::And => 2,
            _ => 0,
        };
        let cost = cost_a + cost_b + parens(self, not_a, flipped) + parens(self, not_b, flipped) - parens(self, a, op) - parens(self, b, op);
        if cost < 3 { (self.add(Expr::Binary(flipped, not_a, not_b)), cost) } else { self.not(e) }
    }
}
