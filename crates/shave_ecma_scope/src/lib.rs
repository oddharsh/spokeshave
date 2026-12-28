//! Scope analysis for the site's dialect: every identifier occurrence resolved
//! to a symbol or left global, in one walk after parsing.
//!
//! The dialect has no `with` and no direct `eval`, so every binding is visible
//! in the tree. Each scope declares all of its names on entry (hoisted `var`
//! and function names for a function, `let`, `const` and imports for a block),
//! and each reference resolves on the spot by searching the open scopes from
//! the innermost out.
//!
//! Tables are flat and indexed by `u32` ids. tasks/js/scope.ts holds the
//! resolution to terser's `figure_out_scope`.

use rustc_hash::FxHashMap;
use shave_ecma_ast::*;

pub const NO_SCOPE: u32 = u32::MAX;

/// One identifier in the text that names a symbol: a declaration or a use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub span: Span,
    pub symbol: u32,
    /// The scope the occurrence sits in, for liveness.
    pub scope: u32,
    /// A declaration, as opposed to a use.
    pub is_decl: bool,
}

/// A reference no scope binds: a global, or an implicit one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unresolved {
    pub span: Span,
    pub scope: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Scopes {
    /// Each scope's parent, `NO_SCOPE` for the program.
    pub parent: Vec<u32>,
    /// Each symbol's declaring scope.
    pub symbol_scope: Vec<u32>,
    /// Each symbol's first declaration.
    pub symbol_decl: Vec<Span>,
    /// A symbol other code can see by name: a classic script's top-level
    /// name (a global), or a module's `export var`/`export function`.
    pub symbol_pinned: Vec<bool>,
    /// In source order.
    pub occurrences: Vec<Occurrence>,
    pub unresolved: Vec<Unresolved>,
    /// The scope holding each function's parameters and body, by `FnId`;
    /// `NO_SCOPE` for a function no longer in the tree.
    pub fn_scope: Vec<u32>,
}

pub fn analyze(ast: &Ast, source: &str) -> Scopes {
    // Sized from the corpus (2026-12-09), so the tables rarely grow: per B
    // of source, one use per 54 B, one declaration and one symbol per 176 B,
    // one scope per 304 B, one unresolved name per 484 B.
    let bytes = source.len();
    let (symbols, scopes) = (bytes / 160, bytes / 256);
    let out = Scopes {
        parent: Vec::with_capacity(scopes),
        symbol_scope: Vec::with_capacity(symbols),
        symbol_decl: Vec::with_capacity(symbols),
        symbol_pinned: Vec::with_capacity(symbols),
        occurrences: Vec::with_capacity(symbols),
        unresolved: Vec::with_capacity(bytes / 384),
        fn_scope: Vec::new(),
    };
    let mut builder = Builder {
        ast,
        source,
        out,
        open: Vec::new(),
        scope: NO_SCOPE,
        short_ids: FxHashMap::with_capacity_and_hasher(symbols, Default::default()),
        name_ids: FxHashMap::default(),
        binding: Vec::with_capacity(symbols),
        shadowed: Vec::with_capacity(symbols),
        uses: Vec::with_capacity(bytes / 48),
        decl_at: FxHashMap::default(),
    };
    builder.out.fn_scope = vec![NO_SCOPE; ast.fns.len()];
    let program = builder.open_scope();
    builder.hoist(ast.body);
    builder.lexical(ast.body);
    builder.pin_program(program);
    builder.stmts(ast.body);
    builder.close_scope();
    let Builder { mut out, mut uses, .. } = builder;
    out.occurrences = merge_by_start(out.occurrences, &mut uses);
    out
}

/// Hoisting declares names ahead of their place in the text, so
/// declarations arrive out of order; uses arrive in walk order, which is
/// source order. Sorting the declarations alone and merging is linear in the
/// uses, where sorting everything cost 18% of the pass (2026-12-09).
fn merge_by_start(mut decls: Vec<Occurrence>, uses: &mut [Occurrence]) -> Vec<Occurrence> {
    decls.sort_by_key(|o| o.span.start);
    if !uses.is_sorted_by_key(|o| o.span.start) {
        uses.sort_by_key(|o| o.span.start);
    }
    let mut merged = Vec::with_capacity(decls.len() + uses.len());
    let (mut d, mut u) = (0, 0);
    while d < decls.len() && u < uses.len() {
        if uses[u].span.start < decls[d].span.start {
            merged.push(uses[u]);
            u += 1;
        } else {
            merged.push(decls[d]);
            d += 1;
        }
    }
    merged.extend_from_slice(&decls[d..]);
    merged.extend_from_slice(&uses[u..]);
    merged
}

/// An identifier of up to 15 bytes as one integer: its bytes, little-endian,
/// with its length in the top byte, so equal keys mean equal text. Hashing
/// and comparing it skips the `memcmp` call a `&str` key costs, 8% of the
/// pass (2026-12-09).
fn short_key(source: &[u8], name: Span) -> Option<u128> {
    let (start, len) = (name.start as usize, (name.end - name.start) as usize);
    if len > 15 {
        return None;
    }
    let bytes = match source.get(start..start + 16) {
        Some(window) => u128::from_le_bytes(window.try_into().expect("a 16-byte window")),
        None => {
            let mut padded = [0u8; 16];
            padded[..len].copy_from_slice(&source[start..start + len]);
            u128::from_le_bytes(padded)
        }
    };
    Some(bytes & ((1u128 << (len * 8)) - 1) | (len as u128) << 120)
}

/// No symbol: a name nothing open declares.
const UNBOUND: u32 = u32::MAX;

struct Builder<'a> {
    ast: &'a Ast,
    source: &'a str,
    out: Scopes,
    /// The open scopes, innermost last: each scope's id and the length
    /// `shadowed` had when it opened.
    open: Vec<(u32, usize)>,
    /// The innermost open scope, `open`'s last id, kept apart so a
    /// reference reads it without touching `open`.
    scope: u32,
    /// Each distinct identifier of up to 15 bytes, by [`short_key`],
    /// numbered in first-seen order with `name_ids`.
    short_ids: FxHashMap<u128, u32>,
    /// Each distinct longer identifier, by its text.
    name_ids: FxHashMap<&'a str, u32>,
    /// By name id, the symbol that name resolves to in the open scopes, or
    /// `UNBOUND`. Every scope declares its names on entry, before any
    /// reference inside it, so this always holds the innermost binding.
    binding: Vec<u32>,
    /// Each binding a declaration replaced, as (name id, previous symbol),
    /// undone when the declaring scope closes.
    shadowed: Vec<(u32, u32)>,
    /// Resolved references, in walk order; declarations go straight to
    /// `out.occurrences`. [`merge_by_start`] joins them.
    uses: Vec<Occurrence>,
    /// Each declaration's index in `out.occurrences`, by its start offset.
    /// A hoisted `var` is declared where its function opens; `pattern` moves
    /// it to the scope it's written in, so liveness covers the blocks between.
    decl_at: FxHashMap<u32, usize>,
}

impl<'a> Builder<'a> {
    fn text(&self, span: Span) -> &'a str {
        span.text(self.source)
    }

    fn name_id(&mut self, name: Span) -> u32 {
        let next = self.binding.len() as u32;
        let id = match short_key(self.source.as_bytes(), name) {
            Some(key) => *self.short_ids.entry(key).or_insert(next),
            None => *self.name_ids.entry(self.text(name)).or_insert(next),
        };
        if id == next {
            self.binding.push(UNBOUND);
        }
        id
    }

    fn open_scope(&mut self) -> u32 {
        let id = self.out.parent.len() as u32;
        self.out.parent.push(self.scope);
        self.open.push((id, self.shadowed.len()));
        self.scope = id;
        id
    }

    fn close_scope(&mut self) {
        let (id, mark) = self.open.pop().expect("a scope is open");
        debug_assert_eq!(id, self.scope);
        self.scope = self.out.parent[id as usize];
        for (name, previous) in self.shadowed.drain(mark..).rev() {
            self.binding[name as usize] = previous;
        }
    }

    fn current(&self) -> u32 {
        debug_assert_ne!(self.scope, NO_SCOPE, "a scope is open");
        self.scope
    }

    /// Declare `name` in the innermost scope; a second declaration of the
    /// same name there (`var a; var a;`) is another occurrence of one symbol.
    fn declare(&mut self, name: Span) {
        let scope = self.current();
        let id = self.name_id(name);
        let bound = self.binding[id as usize];
        let symbol = if bound != UNBOUND && self.out.symbol_scope[bound as usize] == scope {
            bound
        } else {
            let symbol = self.out.symbol_scope.len() as u32;
            self.out.symbol_scope.push(scope);
            self.out.symbol_decl.push(name);
            self.out.symbol_pinned.push(false);
            self.shadowed.push((id, bound));
            self.binding[id as usize] = symbol;
            symbol
        };
        self.decl_at.insert(name.start, self.out.occurrences.len());
        self.out.occurrences.push(Occurrence { span: name, symbol, scope, is_decl: true });
    }

    fn reference(&mut self, name: Span) {
        let scope = self.current();
        let id = match short_key(self.source.as_bytes(), name) {
            Some(key) => self.short_ids.get(&key),
            None => self.name_ids.get(self.text(name)),
        };
        let symbol = id.map_or(UNBOUND, |&id| self.binding[id as usize]);
        if symbol == UNBOUND {
            self.out.unresolved.push(Unresolved { span: name, scope });
        } else {
            self.uses.push(Occurrence { span: name, symbol, scope, is_decl: false });
        }
    }

    /// Runs while the program scope is the only one open.
    fn pin_program(&mut self, program: u32) {
        if !self.ast.is_module {
            for (symbol, &scope) in self.out.symbol_scope.iter().enumerate() {
                if scope == program {
                    self.out.symbol_pinned[symbol] = true;
                }
            }
            return;
        }
        let mut pinned = Vec::new();
        for &id in self.ast.stmts_of(self.ast.body) {
            let Stmt::ExportDecl(decl) = self.ast.stmt(id) else { continue };
            match self.ast.stmt(decl) {
                Stmt::Var(_, decls) => {
                    for d in self.ast.declarators_of(decls) {
                        self.pattern_names(d.target, &mut pinned);
                    }
                }
                Stmt::FnDecl(f) => pinned.extend(self.ast.function(f).name),
                other => unreachable!("export declares a Var or a function, not {other:?}"),
            }
        }
        for span in pinned {
            let id = self.name_id(span);
            let symbol = self.binding[id as usize];
            debug_assert_eq!(self.out.symbol_scope[symbol as usize], program);
            self.out.symbol_pinned[symbol as usize] = true;
        }
    }

    // ----- declarations -----

    fn pattern_names(&self, id: ExprId, out: &mut Vec<Span>) {
        match self.ast.expr(id) {
            Expr::Ident(s) => out.push(s),
            Expr::Array(items) => {
                for &item in self.ast.exprs_of(items) {
                    self.pattern_names(item, out);
                }
            }
            Expr::Object(props) => {
                for prop in self.ast.props_of(props) {
                    self.pattern_names(prop.value, out);
                }
            }
            Expr::Assign(_, target, _) => self.pattern_names(target, out),
            Expr::Spread(arg) => self.pattern_names(arg, out),
            _ => {}
        }
    }

    /// [`Self::pattern_names`], declaring each name as it's found.
    fn declare_pattern(&mut self, id: ExprId) {
        match self.ast.expr(id) {
            Expr::Ident(s) => self.declare(s),
            Expr::Array(items) => {
                for &item in self.ast.exprs_of(items) {
                    self.declare_pattern(item);
                }
            }
            Expr::Object(props) => {
                for prop in self.ast.props_of(props) {
                    self.declare_pattern(prop.value);
                }
            }
            Expr::Assign(_, target, _) => self.declare_pattern(target),
            Expr::Spread(arg) => self.declare_pattern(arg),
            _ => {}
        }
    }

    fn declare_declarators(&mut self, decls: List<Declarator>) {
        for &d in self.ast.declarators_of(decls) {
            self.declare_pattern(d.target);
        }
    }

    /// A function body's top-level function names and its `var`s at any depth.
    fn hoist(&mut self, list: List<StmtId>) {
        for &id in self.ast.stmts_of(list) {
            let stmt = match self.ast.stmt(id) {
                Stmt::ExportDecl(decl) => self.ast.stmt(decl),
                stmt => stmt,
            };
            if let Stmt::FnDecl(f) | Stmt::ExportDefaultFn(f) = stmt
                && let Some(name) = self.ast.function(f).name
            {
                self.declare(name);
            }
            self.hoist_vars(id);
        }
    }

    fn hoist_vars(&mut self, id: StmtId) {
        match self.ast.stmt(id) {
            Stmt::Var(VarKind::Var, decls) => self.declare_declarators(decls),
            Stmt::Block(list) => self.hoist_list(list),
            Stmt::If(_, cons, alt) => {
                self.hoist_vars(cons);
                if let Some(alt) = alt {
                    self.hoist_vars(alt);
                }
            }
            Stmt::For(index) => {
                let f = self.ast.fors[index as usize];
                if let Some(init) = f.init {
                    self.hoist_vars(init);
                }
                self.hoist_vars(f.body);
            }
            Stmt::ForIn { left, body, .. } | Stmt::ForOf { left, body, .. } => {
                self.hoist_vars(left);
                self.hoist_vars(body);
            }
            Stmt::While(_, body) | Stmt::DoWhile(body, _) => self.hoist_vars(body),
            Stmt::Try(index) => {
                let t = self.ast.tries[index as usize];
                for list in [Some(t.block), t.handler, t.finalizer].into_iter().flatten() {
                    self.hoist_list(list);
                }
            }
            Stmt::Switch(_, cases) => {
                for &case in self.ast.cases_of(cases) {
                    self.hoist_list(case.body);
                }
            }
            Stmt::ExportDecl(decl) => self.hoist_vars(decl),
            _ => {}
        }
    }

    fn hoist_list(&mut self, list: List<StmtId>) {
        for &s in self.ast.stmts_of(list) {
            self.hoist_vars(s);
        }
    }

    /// The `let`, `const`, nested function and import names a block declares
    /// directly. Function names at a function body's top level were hoisted.
    fn lexical(&mut self, list: List<StmtId>) {
        self.lexical_inner(list, false);
    }

    fn lexical_inner(&mut self, list: List<StmtId>, functions: bool) {
        for &id in self.ast.stmts_of(list) {
            let stmt = match self.ast.stmt(id) {
                Stmt::ExportDecl(decl) => self.ast.stmt(decl),
                stmt => stmt,
            };
            match stmt {
                Stmt::Var(VarKind::Let | VarKind::Const, decls) => self.declare_declarators(decls),
                Stmt::FnDecl(f) if functions => {
                    if let Some(name) = self.ast.function(f).name {
                        self.declare(name);
                    }
                }
                Stmt::Import { specifiers, .. } => {
                    for s in self.ast.specifiers_of(specifiers).to_vec() {
                        self.declare(s.local);
                    }
                }
                _ => {}
            }
        }
    }

    // ----- statements -----

    fn stmts(&mut self, list: List<StmtId>) {
        for &id in self.ast.stmts_of(list) {
            self.stmt(id);
        }
    }

    /// A block: its own scope, holding its lexical names and (in a module,
    /// where they're block scoped) its function declarations.
    fn block(&mut self, list: List<StmtId>) {
        self.open_scope();
        self.lexical_inner(list, true);
        self.stmts(list);
        self.close_scope();
    }

    fn declarators(&mut self, decls: List<Declarator>) {
        for &d in self.ast.declarators_of(decls) {
            self.pattern(d.target);
            if let Some(init) = d.init {
                self.expr(init);
            }
        }
    }

    /// A for head opens a scope for `let` and `const`; a `var` head was hoisted.
    fn for_head(&mut self, head: Option<StmtId>) {
        self.open_scope();
        if let Some(head) = head
            && let Stmt::Var(VarKind::Let | VarKind::Const, decls) = self.ast.stmt(head)
        {
            self.declare_declarators(decls);
        }
    }

    fn head(&mut self, id: StmtId) {
        match self.ast.stmt(id) {
            Stmt::Var(_, decls) => self.declarators(decls),
            Stmt::Expr(e) => self.expr(e),
            _ => self.stmt(id),
        }
    }

    fn stmt(&mut self, id: StmtId) {
        match self.ast.stmt(id) {
            Stmt::Expr(e) | Stmt::Throw(e) | Stmt::ExportDefaultExpr(e) => self.expr(e),
            Stmt::Var(_, decls) => self.declarators(decls),
            Stmt::FnDecl(f) | Stmt::ExportDefaultFn(f) => self.function(f, false),
            Stmt::Return(arg) => {
                if let Some(arg) = arg {
                    self.expr(arg);
                }
            }
            Stmt::If(test, cons, alt) => {
                self.expr(test);
                self.stmt(cons);
                if let Some(alt) = alt {
                    self.stmt(alt);
                }
            }
            Stmt::Block(list) => self.block(list),
            Stmt::Empty | Stmt::Debugger | Stmt::Break | Stmt::Continue | Stmt::Import { .. } | Stmt::ExportAll { .. } => {}
            Stmt::For(index) => {
                let f = self.ast.fors[index as usize];
                self.for_head(f.init);
                if let Some(init) = f.init {
                    self.head(init);
                }
                if let Some(test) = f.test {
                    self.expr(test);
                }
                if let Some(update) = f.update {
                    self.expr(update);
                }
                self.stmt(f.body);
                self.close_scope();
            }
            Stmt::ForIn { left, right, body } | Stmt::ForOf { left, right, body, .. } => {
                self.for_head(Some(left));
                self.head(left);
                self.expr(right);
                self.stmt(body);
                self.close_scope();
            }
            Stmt::While(test, body) | Stmt::DoWhile(body, test) => {
                self.expr(test);
                self.stmt(body);
            }
            Stmt::Try(index) => {
                let t = self.ast.tries[index as usize];
                self.block(t.block);
                if let Some(handler) = t.handler {
                    self.open_scope();
                    if let Some(param) = t.param {
                        self.declare_pattern(param);
                        self.pattern(param);
                    }
                    self.block(handler);
                    self.close_scope();
                }
                if let Some(finalizer) = t.finalizer {
                    self.block(finalizer);
                }
            }
            Stmt::Switch(disc, cases) => {
                self.expr(disc);
                self.open_scope();
                for &case in self.ast.cases_of(cases) {
                    self.lexical_inner(case.body, true);
                }
                for &case in self.ast.cases_of(cases) {
                    if let Some(test) = case.test {
                        self.expr(test);
                    }
                    self.stmts(case.body);
                }
                self.close_scope();
            }
            Stmt::ExportNamed { specifiers, source } => {
                // With a `from`, the names belong to the other module.
                if source.is_none() {
                    for s in self.ast.specifiers_of(specifiers).to_vec() {
                        self.reference(s.local);
                    }
                }
            }
            Stmt::ExportDecl(decl) => self.stmt(decl),
        }
    }

    // ----- functions -----

    /// A function expression's name lives in a scope of its own, just outside
    /// the one holding its parameters and body.
    fn function(&mut self, f: FnId, is_expression: bool) {
        let function = *self.ast.function(f);
        let named_expression = is_expression && function.name.is_some();
        if named_expression {
            self.open_scope();
            self.declare(function.name.expect("checked just above"));
        }
        let scope = self.open_scope();
        self.out.fn_scope[f.index()] = scope;
        for &param in self.ast.exprs_of(function.params) {
            self.declare_pattern(param);
        }
        if let FnBody::Block(body) = function.body {
            self.hoist(body);
            self.lexical(body);
        }
        for &param in self.ast.exprs_of(function.params) {
            self.pattern(param);
        }
        match function.body {
            FnBody::Block(body) => self.stmts(body),
            FnBody::Expr(e) => self.expr(e),
        }
        self.close_scope();
        if named_expression {
            self.close_scope();
        }
    }

    // ----- expressions -----

    /// The expressions inside a binding pattern: defaults and computed keys.
    fn pattern(&mut self, id: ExprId) {
        match self.ast.expr(id) {
            Expr::Ident(name) => {
                let index = *self.decl_at.get(&name.start).expect("every binding name is declared before the walk reaches it");
                self.out.occurrences[index].scope = self.current();
            }
            Expr::Hole => {}
            Expr::Array(items) => {
                for &item in self.ast.exprs_of(items) {
                    self.pattern(item);
                }
            }
            Expr::Object(props) => {
                for &prop in self.ast.props_of(props) {
                    if let PropKey::Computed(key) = prop.key
                        && prop.kind != PropKind::Spread
                    {
                        self.expr(key);
                    }
                    self.pattern(prop.value);
                }
            }
            Expr::Assign(_, target, default) => {
                self.pattern(target);
                self.expr(default);
            }
            Expr::Spread(arg) => self.pattern(arg),
            _ => self.expr(id),
        }
    }

    fn exprs(&mut self, list: List<ExprId>) {
        for &e in self.ast.exprs_of(list) {
            self.expr(e);
        }
    }

    /// Each case that ends on one child walks it by looping, not calling:
    /// member chains and right operands go round again in this frame.
    fn expr(&mut self, mut id: ExprId) {
        loop {
            id = match self.ast.expr(id) {
                Expr::Unary(_, arg) | Expr::Await(arg) | Expr::Spread(arg) | Expr::Chain(arg) | Expr::ImportCall(arg) | Expr::Update { arg, .. } => arg,
                Expr::Member { obj, .. } => obj,
                Expr::Binary(_, left, right) | Expr::Assign(_, left, right) => {
                    self.expr(left);
                    right
                }
                Expr::Cond(test, cons, alt) => {
                    self.expr(test);
                    self.expr(cons);
                    alt
                }
                Expr::Index { obj, prop, .. } => {
                    self.expr(obj);
                    prop
                }
                _ => return self.expr_leaf(id),
            };
        }
    }

    /// The cases [`Self::expr`] doesn't loop on.
    fn expr_leaf(&mut self, id: ExprId) {
        match self.ast.expr(id) {
            Expr::Ident(name) => self.reference(name),
            Expr::This | Expr::Null | Expr::Bool(_) | Expr::Num(_) | Expr::BigInt(_) | Expr::Str(_) | Expr::Regex(_) | Expr::Hole => {}
            Expr::ImportMeta | Expr::NewTarget => {}
            Expr::Template { exprs, .. } => self.exprs(exprs),
            Expr::Tagged { tag, exprs, .. } => {
                self.expr(tag);
                self.exprs(exprs);
            }
            Expr::Array(items) | Expr::Seq(items) => self.exprs(items),
            Expr::Object(props) => {
                for &prop in self.ast.props_of(props) {
                    if let PropKey::Computed(key) = prop.key
                        && prop.kind != PropKind::Spread
                    {
                        self.expr(key);
                    }
                    match self.ast.expr(prop.value) {
                        Expr::Fn(f) if matches!(prop.kind, PropKind::Method | PropKind::Get) => self.function(f, false),
                        _ => self.expr(prop.value),
                    }
                }
            }
            Expr::Fn(f) => self.function(f, true),
            Expr::Arrow(f) => self.function(f, false),
            Expr::Unary(..)
            | Expr::Await(_)
            | Expr::Spread(_)
            | Expr::Chain(_)
            | Expr::ImportCall(_)
            | Expr::Update { .. }
            | Expr::Binary(..)
            | Expr::Assign(..)
            | Expr::Cond(..)
            | Expr::Member { .. }
            | Expr::Index { .. } => unreachable!("Self::expr loops on these"),
            Expr::Call { callee, args, .. } | Expr::New { callee, args } => {
                self.expr(callee);
                self.exprs(args);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Equal keys exactly when the text is equal, for names of every length
    /// up to 17 bytes and at every distance from the end of the source, where
    /// the 16-byte window falls back to a copy.
    #[test]
    fn short_key_matches_text_equality() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut source = String::new();
        let mut names = Vec::new();
        for _ in 0..2000 {
            let len = 1 + (next() % 17) as usize;
            let start = source.len();
            // A 3-letter alphabet, so equal names of one length repeat often.
            source.extend((0..len).map(|_| (b'a' + (next() % 3) as u8) as char));
            names.push(Span { start: start as u32, end: source.len() as u32 });
            source.push(' ');
        }
        source.pop();
        let bytes = source.as_bytes();
        for (i, &a) in names.iter().enumerate() {
            for &b in &names[i.saturating_sub(40)..i] {
                let same_text = a.text(&source) == b.text(&source);
                match (short_key(bytes, a), short_key(bytes, b)) {
                    (Some(x), Some(y)) => assert_eq!(x == y, same_text, "{:?} {:?}", a.text(&source), b.text(&source)),
                    (x, y) => assert_eq!(x.is_none(), a.end - a.start > 15, "{x:?} {y:?}"),
                }
            }
        }
        let last = *names.last().expect("2000 names");
        assert_eq!(last.end as usize, source.len(), "the last name ends the source, so the copy path runs");
    }
}
