//! Rewrite the tree into a smaller one that does the same thing.
//!
//! Every rule here is local and holds for any JavaScript, so each one is safe
//! on its own; the dialect only matters for the rules that need scope.
//! Statements fold bottom-up: a statement's children first, then the
//! statement, then the list that holds it.
//!
//! New literal text (the `0` in `!0`) is appended to `text`, a copy of the
//! source, so every span still names text the printer can read.

use rustc_hash::{FxHashMap, FxHashSet};
use shave_ecma_ast::*;

mod constants;
mod exits;
mod iife;
mod inline;
mod numbers;
mod spelling;
mod strings;
mod unused;

pub struct Compressor<'a> {
    ast: &'a mut Ast,
    text: &'a mut String,
    /// Whether `fold` may wrap the statements after an early exit in an `if`.
    /// Off at first: the passes between folds look for declarations at the top
    /// of a function, and the wrapping hides them.
    wrap_exits: bool,
    /// Set whenever `wrap_exits` rewrites a function or loop body.
    wrapped_any: bool,
    choices: Choices,
}

/// Passes a per-file pick can turn off. Each one saves bytes over the corpus
/// but can cost brotli on a given file; the default runs them all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    /// Leave function declarations where they are instead of moving them to
    /// the end of their body.
    pub keep_declaration_order: bool,
    /// Don't move a function called once into its call site.
    pub keep_functions: bool,
    /// Don't wrap the statements after an early exit in an `if`.
    pub keep_exits: bool,
    /// Don't respell `const` as `let`.
    pub keep_const: bool,
}

impl Choices {
    /// Variants number the 16 combinations, one bit per field in the order
    /// above; 0 is the default.
    pub const VARIANTS: u8 = 16;

    pub fn from_variant(variant: u8) -> Option<Self> {
        (variant < Self::VARIANTS).then_some(Self {
            keep_declaration_order: variant & 1 != 0,
            keep_functions: variant & 2 != 0,
            keep_exits: variant & 4 != 0,
            keep_const: variant & 8 != 0,
        })
    }
}

/// Rounds of unused-binding removal before giving up on a fixed point; each
/// round moves at most one function, and 8 rounds cut lens.js short (124 B of
/// brotli over the 27 tuned scripts, 2026-12-15).
const MAX_ROUNDS: usize = 64;

pub fn compress(ast: &mut Ast, text: &mut String) -> Option<shave_ecma_scope::Scopes> {
    compress_with(ast, text, Choices::default())
}

pub fn compress_with(ast: &mut Ast, text: &mut String, choices: Choices) -> Option<shave_ecma_scope::Scopes> {
    let mut c = Compressor { ast, text, wrap_exits: false, wrapped_any: false, choices };
    c.literals();
    c.bare_keys();
    c.raw_non_ascii();
    let facts = c.facts();
    if !choices.keep_const {
        c.lets(&facts);
    }
    c.drop_new(&facts.scopes);
    drop(facts);
    c.nullish();
    c.typeof_undefined();
    c.join_strings();
    c.fold();
    let scopes = c.rounds();
    c.wrap_exits = !choices.keep_exits;
    c.wrapped_any = false;
    c.fold();
    let scopes = if c.wrapped_any { c.rounds() } else { scopes };
    c.numbers();
    scopes
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Body {
    Program,
    Function,
    Block,
}

impl Compressor<'_> {
    fn rounds(&mut self) -> Option<shave_ecma_scope::Scopes> {
        let mut facts: Option<inline::Facts> = None;
        for _ in 0..MAX_ROUNDS {
            let f = facts.get_or_insert_with(|| self.facts());
            let dropped = self.drop_unused(f);
            // `drop_unused` only deletes unread declarations, so existing
            // symbol facts remain sound for `inline_single_use` in this round.
            let inlined = self.inline_single_use(f);
            if inlined {
                facts = None;
            }
            let flattened = if facts.is_some() || self.has_iife_candidate() {
                let f = facts.get_or_insert_with(|| self.facts());
                let mut hit = self.flatten_iifes(&f.scopes);
                if hit {
                    facts = None;
                }
                if facts.is_some() || self.has_iife_candidate() {
                    let f = facts.get_or_insert_with(|| self.facts());
                    if self.flatten_expr_iifes(f) {
                        hit = true;
                        facts = None;
                    }
                }
                hit
            } else {
                false
            };
            let copied = if facts.is_some() || self.has_short_number_var() {
                let f = facts.get_or_insert_with(|| self.facts());
                let hit = self.copy_constants(f);
                if hit {
                    facts = None;
                }
                hit
            } else {
                false
            };
            let logic_assigned = if facts.is_some() || self.has_logical_assign_candidate() {
                let f = facts.get_or_insert_with(|| self.facts());
                let hit = self.logical_assign(f);
                if hit {
                    facts = None;
                }
                hit
            } else {
                false
            };
            self.arithmetic();
            if !(self.join_strings() || flattened || copied || logic_assigned || inlined || dropped) {
                return facts.map(|f| f.scopes);
            }
            self.fold();
            facts = None;
        }
        None
    }

    /// Fold the program and every function body.
    fn fold(&mut self) {
        let body = self.ast.body;
        self.ast.body = self.list(body, Body::Program);
        for index in 0..self.ast.fns.len() {
            if let FnBody::Block(body) = self.ast.fns[index].body {
                let mut folded = self.list(body, Body::Function);
                if self.wrap_exits && let Some(shorter) = self.without_tail_jumps(folded, Stmt::Return(None)) {
                    folded = self.list(shorter, Body::Function);
                    self.wrapped_any = true;
                }
                self.ast.fns[index].body = match *self.ast.stmts_of(folded) {
                    // `=>{return x}` to `=>x`; the printer parenthesizes an
                    // object or a sequence.
                    [only] if self.ast.fns[index].is_arrow && let Stmt::Return(Some(value)) = self.ast.stmt(only) => FnBody::Expr(value),
                    _ => FnBody::Block(folded),
                };
            }
        }
    }

    fn synth(&mut self, literal: &str) -> Span {
        let start = u32::try_from(self.text.len()).expect("under 4 GiB");
        self.text.push_str(literal);
        Span::new(start, start + literal.len() as u32)
    }

    fn add(&mut self, expr: Expr) -> ExprId {
        self.ast.add_expr(expr, Span::default())
    }

    /// `true` to `!0` and `false` to `!1`, everywhere.
    fn literals(&mut self) {
        let zero = self.synth("0");
        let one = self.synth("1");
        for index in 0..self.ast.exprs.len() {
            if let Expr::Bool(value) = self.ast.exprs[index] {
                let digit = self.add(Expr::Num(if value { zero } else { one }));
                self.ast.exprs[index] = Expr::Unary(UnaryOp::Not, digit);
            }
        }
    }

    /// `typeof x !== "undefined"` to `"u" > typeof x`. Every other `typeof`
    /// answer sorts before "u", and "undefined" after it.
    fn typeof_undefined(&mut self) {
        let u = self.synth("\"u\"");
        for index in 0..self.ast.exprs.len() {
            let Expr::Binary(op, a, b) = self.ast.exprs[index] else { continue };
            let (t, s) = match (self.ast.expr(a), self.ast.expr(b)) {
                (Expr::Unary(UnaryOp::Typeof, _), Expr::Str(s)) => (a, s),
                (Expr::Str(s), Expr::Unary(UnaryOp::Typeof, _)) => (b, s),
                _ => continue,
            };
            if !matches!(s.text(self.text), "\"undefined\"" | "'undefined'") {
                continue;
            }
            let u = self.add(Expr::Str(u));
            self.ast.exprs[index] = match op {
                BinaryOp::StrictNotEq | BinaryOp::NotEq => Expr::Binary(BinaryOp::Gt, u, t),
                BinaryOp::StrictEq | BinaryOp::Eq => Expr::Binary(BinaryOp::Lt, u, t),
                _ => continue,
            };
        }
    }

    /// `x == null ? y : x` to `x ?? y`.
    fn nullish(&mut self) {
        for index in 0..self.ast.exprs.len() {
            let Expr::Cond(test, yes, no) = self.ast.exprs[index] else { continue };
            let Expr::Binary(op, a, b) = self.ast.expr(test) else { continue };
            let (kept, other) = match op {
                BinaryOp::Eq => (no, yes),
                BinaryOp::NotEq => (yes, no),
                _ => continue,
            };
            if self.ast.expr(b) == Expr::Null && matches!(self.ast.expr(a), Expr::Ident(_)) && self.same_leaf(a, kept) {
                self.ast.exprs[index] = Expr::Binary(BinaryOp::Nullish, a, other);
            }
        }
    }

    // ----- expressions built by the folds -----

    /// `a, b` with nested sequences flattened.
    fn seq(&mut self, a: ExprId, b: ExprId) -> ExprId {
        let mut items = Vec::new();
        for e in [a, b] {
            match self.ast.expr(e) {
                Expr::Seq(list) => items.extend_from_slice(self.ast.exprs_of(list)),
                _ => items.push(e),
            }
        }
        let list = self.ast.push_exprs(&items);
        self.add(Expr::Seq(list))
    }

    /// `test ? yes : no`, the other way round when the negated test is shorter.
    fn cond(&mut self, test: ExprId, yes: ExprId, no: ExprId) -> ExprId {
        // `a ? x = b : x = c` to `x = a ? b : c`
        if let (Expr::Assign(AssignOp::Assign, x, b), Expr::Assign(AssignOp::Assign, other, c)) = (self.ast.expr(yes), self.ast.expr(no))
            && matches!(self.ast.expr(x), Expr::Ident(_))
            && self.same_leaf(x, other)
        {
            let value = self.cond(test, b, c);
            return self.add(Expr::Assign(AssignOp::Assign, x, value));
        }
        let (test, yes, no) = match self.ast.expr(test) {
            _ if let (negated, cost) = self.negated(test) && cost < 0 => (negated, no, yes),
            _ => (test, yes, no),
        };
        self.add(Expr::Cond(test, yes, no))
    }

    /// Two names or constants spelled the same.
    fn same_leaf(&self, a: ExprId, b: ExprId) -> bool {
        match (self.ast.expr(a), self.ast.expr(b)) {
            (Expr::Ident(a), Expr::Ident(b)) | (Expr::Num(a), Expr::Num(b)) | (Expr::Str(a), Expr::Str(b)) => a.text(self.text) == b.text(self.text),
            (Expr::Unary(op, a), Expr::Unary(other, b)) => op == other && matches!(self.ast.expr(a), Expr::Num(_)) && self.same_leaf(a, b),
            (Expr::Null, Expr::Null) => true,
            _ => false,
        }
    }

    /// `test && then`, or `negated || then` when that's shorter. A statement,
    /// so nothing reads the value.
    fn guard(&mut self, test: ExprId, then: ExprId) -> ExprId {
        let (negated, cost) = self.negated(test);
        if cost < 0 { self.add(Expr::Binary(BinaryOp::Or, negated, then)) } else { self.add(Expr::Binary(BinaryOp::And, test, then)) }
    }

    // ----- statements -----

    /// A block holding one statement that can stand alone, unwrapped.
    fn unwrap(&mut self, id: StmtId) -> StmtId {
        let Stmt::Block(list) = self.ast.stmt(id) else { return id };
        match *self.ast.stmts_of(list) {
            [] => self.ast.add_stmt(Stmt::Empty, Span::default()),
            [only] if !self.declares_lexically(only) => only,
            _ => id,
        }
    }

    /// `let`, `const` and function declarations, which a block scopes.
    fn declares_lexically(&self, id: StmtId) -> bool {
        matches!(self.ast.stmt(id), Stmt::Var(VarKind::Let | VarKind::Const, _) | Stmt::FnDecl(_))
    }

    /// Fold a loop's body.
    fn loop_body(&mut self, body: StmtId) -> StmtId {
        self.stmt(body);
        if self.wrap_exits
            && let Stmt::Block(list) = self.ast.stmt(body)
            && let Some(shorter) = self.without_tail_jumps(list, Stmt::Continue)
        {
            let shorter = self.list(shorter, Body::Block);
            self.ast.set_stmt(body, Stmt::Block(shorter));
            self.wrapped_any = true;
        }
        self.unwrap(body)
    }

    /// Fold one statement's children, then the statement.
    fn stmt(&mut self, id: StmtId) {
        match self.ast.stmt(id) {
            Stmt::Block(list) => {
                let folded = self.list(list, Body::Block);
                self.ast.set_stmt(id, Stmt::Block(folded));
            }
            Stmt::If(test, cons, alt) => {
                self.stmt(cons);
                let cons = self.unwrap(cons);
                let alt = alt.map(|alt| {
                    self.stmt(alt);
                    self.unwrap(alt)
                });
                let alt = alt.filter(|&alt| self.ast.stmt(alt) != Stmt::Empty);
                let folded = match (self.ast.stmt(cons), alt.map(|alt| self.ast.stmt(alt))) {
                    (Stmt::Empty, None) => Stmt::Expr(test),
                    (Stmt::Expr(then), None) => Stmt::Expr(self.guard(test, then)),
                    (Stmt::Expr(yes), Some(Stmt::Expr(no))) => Stmt::Expr(self.cond(test, yes, no)),
                    (Stmt::Return(Some(yes)), Some(Stmt::Return(Some(no)))) => Stmt::Return(Some(self.cond(test, yes, no))),
                    _ => Stmt::If(test, cons, alt),
                };
                self.ast.set_stmt(id, folded);
            }
            Stmt::For(index) => {
                let body = self.ast.fors[index as usize].body;
                self.ast.fors[index as usize].body = self.loop_body(body);
            }
            Stmt::ForIn { left, right, body } => {
                let body = self.loop_body(body);
                self.ast.set_stmt(id, Stmt::ForIn { left, right, body });
            }
            Stmt::ForOf { left, right, body, is_await } => {
                let body = self.loop_body(body);
                self.ast.set_stmt(id, Stmt::ForOf { left, right, body, is_await });
            }
            Stmt::While(test, body) => {
                let body = self.loop_body(body);
                self.ast.set_stmt(id, Stmt::While(test, body));
            }
            Stmt::DoWhile(body, test) => {
                let body = self.loop_body(body);
                self.ast.set_stmt(id, Stmt::DoWhile(body, test));
            }
            Stmt::Try(index) => {
                let t = self.ast.tries[index as usize];
                let block = self.list(t.block, Body::Block);
                let handler = t.handler.map(|h| self.list(h, Body::Block));
                let finalizer = t.finalizer.map(|f| self.list(f, Body::Block));
                self.ast.tries[index as usize] = Try { block, handler, finalizer, ..t };
            }
            Stmt::Switch(disc, cases) => {
                let mut folded = self.ast.cases_of(cases).to_vec();
                for case in &mut folded {
                    case.body = self.list(case.body, Body::Block);
                }
                let cases = self.ast.push_cases(&folded);
                self.ast.set_stmt(id, Stmt::Switch(disc, cases));
            }
            Stmt::ExportDecl(decl) => self.stmt(decl),
            Stmt::Expr(_)
            | Stmt::Var(..)
            | Stmt::FnDecl(_)
            | Stmt::Return(_)
            | Stmt::Empty
            | Stmt::Debugger
            | Stmt::Break
            | Stmt::Continue
            | Stmt::Throw(_)
            | Stmt::Import { .. }
            | Stmt::ExportNamed { .. }
            | Stmt::ExportDefaultExpr(_)
            | Stmt::ExportDefaultFn(_)
            | Stmt::ExportAll { .. } => {}
        }
    }

    /// Fold every statement in a list, then the list: drop empties and
    /// unreachable code, splice blocks that scope nothing, and merge
    /// neighbors.
    fn list(&mut self, list: List<StmtId>, body: Body) -> List<StmtId> {
        let ids = self.ast.stmts_of(list).to_vec();
        let mut out: Vec<StmtId> = Vec::with_capacity(ids.len());
        // A directive prologue (`"use strict"`) must stay statements of its own.
        let floor = if body == Body::Block { 0 } else { self.prologue(&ids) };
        let mut prologue = floor;
        let mut dead = false;
        let mut queue: std::collections::VecDeque<StmtId> = ids.into();
        while let Some(id) = queue.pop_front() {
            if prologue > 0 {
                prologue -= 1;
                out.push(id);
                continue;
            }
            self.stmt(id);
            let stmt = self.ast.stmt(id);
            if dead {
                // Unreachable, but declarations still hoist or reserve a name,
                // including a `var` nested in a dead `if` or block.
                if matches!(stmt, Stmt::FnDecl(_) | Stmt::Var(..)) {
                    out.push(id);
                } else if let Some(hoisted) = self.dead_vars(id) {
                    out.push(hoisted);
                }
                continue;
            }
            match stmt {
                Stmt::Empty => continue,
                // A string statement past the prologue does nothing, and moved to
                // the top of a body (once what precedes it folds away) it would
                // become a directive, such as "use strict".
                Stmt::Expr(e) if matches!(self.ast.expr(e), Expr::Str(_)) => continue,
                Stmt::Block(inner) if !self.ast.stmts_of(inner).iter().any(|&s| self.declares_lexically(s)) => {
                    // Splice its statements in, so they merge with neighbors.
                    // They get folded a second time when popped, which changes
                    // nothing: every fold's output is a fixed point of `stmt`.
                    let inner = self.ast.stmts_of(inner).to_vec();
                    for (offset, s) in inner.into_iter().enumerate() {
                        queue.insert(offset, s);
                    }
                    continue;
                }
                // `if (a) { ... return/throw/break/continue; } else { B }` -> `if (a) { ... } B`
                Stmt::If(test, cons, Some(alt)) if self.always_exits(cons) && !self.has_top_lexical_decl(alt) => {
                    self.ast.set_stmt(id, Stmt::If(test, cons, None));
                    queue.push_front(alt);
                }
                Stmt::Return(_) | Stmt::Throw(_) | Stmt::Break | Stmt::Continue => dead = true,
                _ => {}
            }
            out.push(id);
            self.merge_tail(&mut out, floor);
        }
        if body == Body::Function
            && let Some(&last) = out.last()
            && self.ast.stmt(last) == Stmt::Return(None)
        {
            out.pop();
        }
        if body != Body::Block && !self.choices.keep_declaration_order {
            // Declarations hoist, so where they sit doesn't matter; together, the
            // statements they separated merge.
            let (declared, rest): (Vec<StmtId>, Vec<StmtId>) = out[floor..].iter().partition(|&&s| matches!(self.ast.stmt(s), Stmt::FnDecl(_)));
            out.truncate(floor);
            
            for id in rest {
                out.push(id);
                self.merge_tail(&mut out, floor);
            }
            out.extend(declared);
        }
        self.ast.push_stmts(&out)
    }

    /// Merge the last two statements while a rule applies, never reaching
    /// below `floor`: a directive merged into a sequence stops being one.
    fn merge_tail(&mut self, out: &mut Vec<StmtId>, floor: usize) {
        while out.len() >= floor + 2 {
            let (prev, cur) = (out[out.len() - 2], out[out.len() - 1]);
            let Some(merged) = self.merge(prev, cur) else { break };
            out.truncate(out.len() - 2);
            out.push(merged);
        }
    }

    fn prologue(&self, ids: &[StmtId]) -> usize {
        ids.iter().take_while(|&&id| matches!(self.ast.stmt(id), Stmt::Expr(e) if matches!(self.ast.expr(e), Expr::Str(_)))).count()
    }

    fn always_exits(&self, id: StmtId) -> bool {
        match self.ast.stmt(id) {
            Stmt::Return(_) | Stmt::Throw(_) | Stmt::Break | Stmt::Continue => true,
            Stmt::Block(list) => self.ast.stmts_of(list).last().is_some_and(|&s| self.always_exits(s)),
            Stmt::If(_, cons, Some(alt)) => self.always_exits(cons) && self.always_exits(alt),
            _ => false,
        }
    }

    fn has_top_lexical_decl(&self, id: StmtId) -> bool {
        match self.ast.stmt(id) {
            Stmt::Block(list) => self.ast.stmts_of(list).iter().any(|&s| self.declares_lexically(s)),
            _ => self.declares_lexically(id),
        }
    }

    /// Two neighboring statements as one, when a rule applies.
    fn merge(&mut self, prev: StmtId, cur: StmtId) -> Option<StmtId> {
        let stmt = match (self.ast.stmt(prev), self.ast.stmt(cur)) {
            (Stmt::Expr(a), Stmt::Expr(b)) => Stmt::Expr(self.seq(a, b)),
            (Stmt::Var(k1, a), Stmt::Var(k2, b)) if k1 == k2 => {
                let mut decls = self.ast.declarators_of(a).to_vec();
                decls.extend_from_slice(self.ast.declarators_of(b));
                Stmt::Var(k1, self.ast.push_declarators(&decls))
            }
            (Stmt::Expr(a), Stmt::Return(Some(b))) => Stmt::Return(Some(self.seq(a, b))),
            (Stmt::Expr(a), Stmt::Throw(b)) => Stmt::Throw(self.seq(a, b)),
            (Stmt::Expr(a), Stmt::If(test, cons, alt)) => Stmt::If(self.seq(a, test), cons, alt),
            (Stmt::Expr(a), Stmt::Switch(disc, cases)) => Stmt::Switch(self.seq(a, disc), cases),
            // `if (a) return; if (b) return;` -> `if (a || b) return;` (same for break/continue/same-leaf return)
            (Stmt::If(t1, c1, None), Stmt::If(t2, c2, None)) if self.same_jump(c1, c2) => {
                let test = self.add(Expr::Binary(BinaryOp::Or, t1, t2));
                Stmt::If(test, c1, None)
            }
            // `if (a) return x; return y;`
            (Stmt::If(test, cons, None), Stmt::Return(no)) => {
                let Stmt::Return(yes) = self.ast.stmt(cons) else { return None };
                // One bare `return` is cheaper as an `if` (exits.rs) than as `void 0`.
                let (yes, no) = (yes?, no?);
                Stmt::Return(Some(self.cond(test, yes, no)))
            }
            _ => return None,
        };
        Some(self.ast.add_stmt(stmt, Span::default()))
    }

    fn same_jump(&self, a: StmtId, b: StmtId) -> bool {
        match (self.ast.stmt(a), self.ast.stmt(b)) {
            (Stmt::Return(None), Stmt::Return(None)) | (Stmt::Break, Stmt::Break) | (Stmt::Continue, Stmt::Continue) => true,
            (Stmt::Return(Some(x)), Stmt::Return(Some(y))) => self.same_leaf(x, y),
            _ => false,
        }
    }
}
