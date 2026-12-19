//! The dialect checker: refuse a file that uses what the site's JavaScript
//! leaves out, and report the names it shares with other files.
//!
//! The parser already refuses what the tree has no node for (classes,
//! generators, getters, labels, `with`, private names). This crate walks the
//! tree with scopes and refuses what a minifier can't see through: `eval`,
//! the `Function` constructor, `Proxy`, `Reflect`, `Object.defineProperty`,
//! `toString` on a function, `arguments`, and function declarations in blocks
//! of a script (Annex B hoists them out of the block, site gotcha 121). A
//! name counts as one of these only when no enclosing scope binds it, so
//! `function f(eval) {}` would pass.
//!
//! The 19 cases in tests/fixtures are the spec. A refusal's message is
//! [`shave_ecma_parser::OUTSIDE`] then the reason the fixture names.

use std::collections::BTreeSet;

use rustc_hash::FxHashMap;
pub use shave_diagnostics::Diagnostic;
pub use shave_ecma_ast::Ast;
use shave_ecma_ast::*;
use shave_ecma_parser::OUTSIDE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Script,
    Module,
}

/// What one file says about names other files can see.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileFacts {
    /// `window.X = ...`, `globalThis.X = ...` and `self.X = ...` targets.
    pub global_writes: BTreeSet<String>,
    /// `window.X` and `window["X"]` reads, through the same three names.
    pub global_reads: BTreeSet<String>,
    /// A `window[expr]` read, which could reach any global.
    pub dynamic_global_read: bool,
}

pub fn check(source: &str, kind: SourceKind) -> Result<FileFacts, Vec<Diagnostic>> {
    parse_and_check(source, kind).map(|(_, facts)| facts)
}

/// Parse and check a JS source file once, returning both the AST and its facts.
pub fn parse_and_check(source: &str, kind: SourceKind) -> Result<(Ast, FileFacts), Vec<Diagnostic>> {
    let ast = shave_ecma_parser::parse(source, kind == SourceKind::Module)?;
    let facts = check_ast(&ast, source).map_err(|refusal| vec![refusal])?;
    Ok((ast, facts))
}

/// Check a tree the caller already parsed.
pub fn check_ast(ast: &Ast, source: &str) -> Result<FileFacts, Diagnostic> {
    let mut checker = Checker { ast, source, scopes: Vec::new(), in_block: false, facts: FileFacts::default() };
    let mut program = Scope::default();
    checker.hoist(ast.body, &mut program);
    checker.lexical(ast.body, &mut program);
    checker.scopes.push(program);
    checker.stmts(ast.body)?;
    Ok(checker.facts)
}

type R<T = ()> = Result<T, Diagnostic>;

/// Each bound name, and whether it's bound to a function declaration (the
/// only binding whose `toString` the checker can see is a function's).
type Scope<'a> = FxHashMap<&'a str, bool>;

const GLOBAL_OBJECTS: [&str; 3] = ["window", "globalThis", "self"];

/// A global the dialect refuses on sight, read bare or off a global object.
fn refused_global(name: &str) -> Option<&'static str> {
    match name {
        "eval" => Some("eval"),
        "Function" => Some("Function constructor"),
        "Proxy" => Some("Proxy"),
        "Reflect" => Some("Reflect"),
        _ => None,
    }
}

fn refuse(reason: &str, span: Span) -> Diagnostic {
    Diagnostic::new(format!("{OUTSIDE}{reason}"), span.start, span.end)
}

struct Checker<'a> {
    ast: &'a Ast,
    source: &'a str,
    scopes: Vec<Scope<'a>>,
    /// Inside a block or statement position of the current function, where a
    /// function declaration would be an Annex B block function in a script.
    in_block: bool,
    facts: FileFacts,
}

impl<'a> Checker<'a> {
    fn text(&self, span: Span) -> &'a str {
        span.text(self.source)
    }

    /// `Some(is_function)` when a scope binds `name`, `None` for a global.
    fn resolve(&self, name: &str) -> Option<bool> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name).copied())
    }

    fn is_global(&self, id: ExprId, names: &[&str]) -> bool {
        matches!(self.ast.expr(id), Expr::Ident(s) if names.contains(&self.text(s)) && self.resolve(self.text(s)).is_none())
    }

    // ----- declarations -----

    fn bind_pattern(&self, id: ExprId, scope: &mut Scope<'a>) {
        match self.ast.expr(id) {
            Expr::Ident(s) => {
                scope.insert(self.text(s), false);
            }
            Expr::Array(items) => {
                for &item in self.ast.exprs_of(items) {
                    self.bind_pattern(item, scope);
                }
            }
            Expr::Object(props) => {
                for prop in self.ast.props_of(props) {
                    self.bind_pattern(prop.value, scope);
                }
            }
            Expr::Assign(_, target, _) => self.bind_pattern(target, scope),
            Expr::Spread(arg) => self.bind_pattern(arg, scope),
            _ => {}
        }
    }

    fn bind_declarators(&self, decls: List<Declarator>, scope: &mut Scope<'a>) {
        for d in self.ast.declarators_of(decls) {
            self.bind_pattern(d.target, scope);
        }
    }

    /// The `var` names a function body declares at any depth, and the
    /// function declarations at its top level.
    fn hoist(&self, list: List<StmtId>, scope: &mut Scope<'a>) {
        for &id in self.ast.stmts_of(list) {
            if let Stmt::FnDecl(f) = self.ast.stmt(id)
                && let Some(name) = self.ast.function(f).name
            {
                scope.insert(self.text(name), true);
            }
            self.hoist_vars(id, scope);
        }
    }

    fn hoist_vars(&self, id: StmtId, scope: &mut Scope<'a>) {
        match self.ast.stmt(id) {
            Stmt::Var(VarKind::Var, decls) => self.bind_declarators(decls, scope),
            Stmt::Block(list) => {
                for &s in self.ast.stmts_of(list) {
                    self.hoist_vars(s, scope);
                }
            }
            Stmt::If(_, cons, alt) => {
                self.hoist_vars(cons, scope);
                if let Some(alt) = alt {
                    self.hoist_vars(alt, scope);
                }
            }
            Stmt::For(index) => {
                let f = self.ast.fors[index as usize];
                if let Some(init) = f.init {
                    self.hoist_vars(init, scope);
                }
                self.hoist_vars(f.body, scope);
            }
            Stmt::ForIn { left, body, .. } | Stmt::ForOf { left, body, .. } => {
                self.hoist_vars(left, scope);
                self.hoist_vars(body, scope);
            }
            Stmt::While(_, body) | Stmt::DoWhile(body, _) => self.hoist_vars(body, scope),
            Stmt::Try(index) => {
                let t = self.ast.tries[index as usize];
                for list in [Some(t.block), t.handler, t.finalizer].into_iter().flatten() {
                    for &s in self.ast.stmts_of(list) {
                        self.hoist_vars(s, scope);
                    }
                }
            }
            Stmt::Switch(_, cases) => {
                for case in self.ast.cases_of(cases) {
                    for &s in self.ast.stmts_of(case.body) {
                        self.hoist_vars(s, scope);
                    }
                }
            }
            Stmt::ExportDecl(decl) => self.hoist_vars(decl, scope),
            _ => {}
        }
    }

    /// The `let`, `const`, function and import names a block declares directly.
    fn lexical(&self, list: List<StmtId>, scope: &mut Scope<'a>) {
        for &id in self.ast.stmts_of(list) {
            let stmt = match self.ast.stmt(id) {
                Stmt::ExportDecl(decl) => self.ast.stmt(decl),
                stmt => stmt,
            };
            match stmt {
                Stmt::Var(VarKind::Let | VarKind::Const, decls) => self.bind_declarators(decls, scope),
                Stmt::FnDecl(f) | Stmt::ExportDefaultFn(f) => {
                    if let Some(name) = self.ast.function(f).name {
                        scope.insert(self.text(name), true);
                    }
                }
                Stmt::Import { specifiers, .. } => {
                    for s in self.ast.specifiers_of(specifiers) {
                        scope.insert(self.text(s.local), false);
                    }
                }
                _ => {}
            }
        }
    }

    fn scoped(&mut self, scope: Scope<'a>, walk: impl FnOnce(&mut Self) -> R) -> R {
        self.scopes.push(scope);
        let result = walk(self);
        self.scopes.pop();
        result
    }

    /// Walk with `in_block` set, restoring it after.
    fn in_block(&mut self, walk: impl FnOnce(&mut Self) -> R) -> R {
        let outer = std::mem::replace(&mut self.in_block, true);
        let result = walk(self);
        self.in_block = outer;
        result
    }

    // ----- statements -----

    fn stmts(&mut self, list: List<StmtId>) -> R {
        for &id in self.ast.stmts_of(list) {
            self.stmt(id)?;
        }
        Ok(())
    }

    fn block(&mut self, list: List<StmtId>) -> R {
        let mut scope = Scope::default();
        self.lexical(list, &mut scope);
        self.in_block(|c| c.scoped(scope, |c| c.stmts(list)))
    }

    /// A statement in a body position (`if (a) stmt`), a block in all but name.
    fn nested(&mut self, id: StmtId) -> R {
        self.in_block(|c| c.stmt(id))
    }

    fn declarators(&mut self, decls: List<Declarator>) -> R {
        for &d in self.ast.declarators_of(decls) {
            self.pattern(d.target)?;
            if let Some(init) = d.init {
                self.expr(init)?;
            }
        }
        Ok(())
    }

    /// A for head's own scope for `let` and `const`.
    fn head_scope(&self, head: Option<StmtId>) -> Scope<'a> {
        let mut scope = Scope::default();
        if let Some(head) = head
            && let Stmt::Var(VarKind::Let | VarKind::Const, decls) = self.ast.stmt(head)
        {
            self.bind_declarators(decls, &mut scope);
        }
        scope
    }

    fn head(&mut self, id: StmtId) -> R {
        match self.ast.stmt(id) {
            Stmt::Var(_, decls) => self.declarators(decls),
            Stmt::Expr(e) => self.target(e, false),
            _ => self.stmt(id),
        }
    }

    fn stmt(&mut self, id: StmtId) -> R {
        match self.ast.stmt(id) {
            Stmt::Expr(e) | Stmt::Throw(e) | Stmt::ExportDefaultExpr(e) => self.expr(e),
            Stmt::Var(_, decls) => self.declarators(decls),
            Stmt::FnDecl(f) => {
                if self.in_block && !self.ast.is_module {
                    return Err(refuse("block function in a script", self.ast.stmt_span(id)));
                }
                self.function(f)
            }
            Stmt::ExportDefaultFn(f) => self.function(f),
            Stmt::Return(arg) => arg.map_or(Ok(()), |arg| self.expr(arg)),
            Stmt::If(test, cons, alt) => {
                self.expr(test)?;
                self.nested(cons)?;
                alt.map_or(Ok(()), |alt| self.nested(alt))
            }
            Stmt::Block(list) => self.block(list),
            Stmt::Empty | Stmt::Debugger | Stmt::Break | Stmt::Continue | Stmt::Import { .. } | Stmt::ExportAll { .. } => Ok(()),
            Stmt::For(index) => {
                let f = self.ast.fors[index as usize];
                let scope = self.head_scope(f.init);
                self.scoped(scope, |c| {
                    if let Some(init) = f.init {
                        c.head(init)?;
                    }
                    if let Some(test) = f.test {
                        c.expr(test)?;
                    }
                    if let Some(update) = f.update {
                        c.expr(update)?;
                    }
                    c.nested(f.body)
                })
            }
            Stmt::ForIn { left, right, body } | Stmt::ForOf { left, right, body, .. } => {
                let scope = self.head_scope(Some(left));
                self.scoped(scope, |c| {
                    c.head(left)?;
                    c.expr(right)?;
                    c.nested(body)
                })
            }
            Stmt::While(test, body) | Stmt::DoWhile(body, test) => {
                self.expr(test)?;
                self.nested(body)
            }
            Stmt::Try(index) => {
                let t = self.ast.tries[index as usize];
                self.block(t.block)?;
                if let Some(handler) = t.handler {
                    let mut scope = Scope::default();
                    if let Some(param) = t.param {
                        self.bind_pattern(param, &mut scope);
                    }
                    self.scoped(scope, |c| {
                        if let Some(param) = t.param {
                            c.pattern(param)?;
                        }
                        c.block(handler)
                    })?;
                }
                t.finalizer.map_or(Ok(()), |finalizer| self.block(finalizer))
            }
            Stmt::Switch(disc, cases) => {
                self.expr(disc)?;
                let mut scope = Scope::default();
                for case in self.ast.cases_of(cases) {
                    self.lexical(case.body, &mut scope);
                }
                self.in_block(|c| {
                    c.scoped(scope, |c| {
                        for &case in c.ast.cases_of(cases) {
                            if let Some(test) = case.test {
                                c.expr(test)?;
                            }
                            c.stmts(case.body)?;
                        }
                        Ok(())
                    })
                })
            }
            Stmt::ExportNamed { specifiers, source } => {
                // `export { eval }` with no `from` exports a local or a global.
                if source.is_none() {
                    for s in self.ast.specifiers_of(specifiers) {
                        self.reference(s.local)?;
                    }
                }
                Ok(())
            }
            Stmt::ExportDecl(decl) => self.stmt(decl),
        }
    }

    // ----- functions -----

    fn function(&mut self, f: FnId) -> R {
        let function = *self.ast.function(f);
        let mut scope = Scope::default();
        for &param in self.ast.exprs_of(function.params) {
            self.bind_pattern(param, &mut scope);
        }
        if let FnBody::Block(body) = function.body {
            self.hoist(body, &mut scope);
            self.lexical(body, &mut scope);
        }
        // A named function expression sees its own name, in a scope just
        // outside its body's.
        let mut own = Scope::default();
        if let Some(name) = function.name {
            own.insert(self.text(name), true);
        }
        let outer = std::mem::replace(&mut self.in_block, false);
        self.scopes.push(own);
        let result = self.scoped(scope, |c| {
            for &param in c.ast.exprs_of(function.params) {
                c.pattern(param)?;
            }
            match function.body {
                FnBody::Block(body) => c.stmts(body),
                FnBody::Expr(e) => c.expr(e),
            }
        });
        self.scopes.pop();
        self.in_block = outer;
        result
    }

    // ----- expressions -----

    fn reference(&mut self, name: Span) -> R {
        let text = self.text(name);
        if self.resolve(text).is_some() {
            return Ok(());
        }
        if let Some(reason) = refused_global(text) {
            return Err(refuse(reason, name));
        }
        if text == "arguments" {
            return Err(refuse("arguments", name));
        }
        Ok(())
    }

    /// The expressions inside a binding pattern: defaults and computed keys.
    fn pattern(&mut self, id: ExprId) -> R {
        match self.ast.expr(id) {
            Expr::Ident(_) | Expr::Hole => Ok(()),
            Expr::Array(items) => {
                for &item in self.ast.exprs_of(items) {
                    self.pattern(item)?;
                }
                Ok(())
            }
            Expr::Object(props) => {
                for &prop in self.ast.props_of(props) {
                    if let PropKey::Computed(key) = prop.key
                        && prop.kind != PropKind::Spread
                    {
                        self.expr(key)?;
                    }
                    self.pattern(prop.value)?;
                }
                Ok(())
            }
            Expr::Assign(_, target, default) => {
                self.pattern(target)?;
                self.expr(default)
            }
            Expr::Spread(arg) => self.pattern(arg),
            _ => self.expr(id),
        }
    }

    fn global_write(&mut self, name: &str, compound: bool) {
        self.facts.global_writes.insert(name.to_owned());
        if compound {
            self.facts.global_reads.insert(name.to_owned());
        }
    }

    /// An assignment, update or `delete` target. A write through a global
    /// object records the name; `compound` targets (`+=`, `++`) read it too.
    fn target(&mut self, id: ExprId, compound: bool) -> R {
        match self.ast.expr(id) {
            Expr::Ident(name) => self.reference(name),
            Expr::Member { obj, prop, .. } if self.is_global(obj, &GLOBAL_OBJECTS) => {
                let name = self.text(prop);
                if let Some(reason) = refused_global(name) {
                    return Err(refuse(reason, prop));
                }
                self.global_write(name, compound);
                Ok(())
            }
            Expr::Index { obj, prop, .. } if self.is_global(obj, &GLOBAL_OBJECTS) => {
                let Some(name) = self.string_key(prop) else {
                    return Err(refuse("computed global write", self.ast.expr_span(id)));
                };
                self.global_write(name, compound);
                Ok(())
            }
            Expr::Array(items) => {
                for &item in self.ast.exprs_of(items) {
                    self.target(item, false)?;
                }
                Ok(())
            }
            Expr::Object(props) => {
                for &prop in self.ast.props_of(props) {
                    if let PropKey::Computed(key) = prop.key
                        && prop.kind != PropKind::Spread
                    {
                        self.expr(key)?;
                    }
                    self.target(prop.value, false)?;
                }
                Ok(())
            }
            Expr::Assign(AssignOp::Assign, target, default) => {
                self.target(target, false)?;
                self.expr(default)
            }
            Expr::Spread(arg) => self.target(arg, false),
            Expr::Hole => Ok(()),
            _ => self.expr(id),
        }
    }

    /// The name in `window["X"]`, when it's a plain string with no escapes.
    fn string_key(&self, id: ExprId) -> Option<&'a str> {
        let Expr::Str(span) = self.ast.expr(id) else { return None };
        let text = self.text(span);
        let inner = &text[1..text.len() - 1];
        (!inner.contains('\\')).then_some(inner)
    }

    fn global_read(&mut self, name: &str, span: Span) -> R {
        if let Some(reason) = refused_global(name) {
            return Err(refuse(reason, span));
        }
        self.facts.global_reads.insert(name.to_owned());
        Ok(())
    }

    fn is_function(&self, id: ExprId) -> bool {
        match self.ast.expr(id) {
            Expr::Fn(_) | Expr::Arrow(_) => true,
            Expr::Ident(s) => self.resolve(self.text(s)) == Some(true),
            _ => false,
        }
    }

    fn exprs(&mut self, list: List<ExprId>) -> R {
        for &e in self.ast.exprs_of(list) {
            self.expr(e)?;
        }
        Ok(())
    }

    fn expr(&mut self, id: ExprId) -> R {
        match self.ast.expr(id) {
            Expr::Ident(name) => self.reference(name),
            Expr::This | Expr::Null | Expr::Bool(_) | Expr::Num(_) | Expr::BigInt(_) | Expr::Str(_) | Expr::Regex(_) | Expr::Hole => Ok(()),
            Expr::ImportMeta | Expr::NewTarget => Ok(()),
            Expr::Template { exprs, .. } => self.exprs(exprs),
            Expr::Tagged { tag, exprs, .. } => {
                self.expr(tag)?;
                self.exprs(exprs)
            }
            Expr::Array(items) | Expr::Seq(items) => self.exprs(items),
            Expr::Object(props) => {
                for &prop in self.ast.props_of(props) {
                    if let PropKey::Computed(key) = prop.key
                        && prop.kind != PropKind::Spread
                    {
                        self.expr(key)?;
                    }
                    self.expr(prop.value)?;
                }
                Ok(())
            }
            Expr::Fn(f) | Expr::Arrow(f) => self.function(f),
            Expr::Unary(UnaryOp::Delete, arg) => self.target(arg, false),
            Expr::Unary(_, arg) | Expr::Await(arg) | Expr::Spread(arg) | Expr::Chain(arg) | Expr::ImportCall(arg) => self.expr(arg),
            Expr::Update { arg, .. } => self.target(arg, true),
            Expr::Binary(_, left, right) => {
                self.expr(left)?;
                self.expr(right)
            }
            Expr::Assign(op, target, value) => {
                self.target(target, op != AssignOp::Assign)?;
                self.expr(value)
            }
            Expr::Cond(test, cons, alt) => {
                self.expr(test)?;
                self.expr(cons)?;
                self.expr(alt)
            }
            Expr::Call { callee, args, .. } | Expr::New { callee, args } => {
                self.expr(callee)?;
                self.exprs(args)
            }
            Expr::Member { obj, prop, .. } => {
                let name = self.text(prop);
                if self.is_global(obj, &GLOBAL_OBJECTS) {
                    return self.global_read(name, prop);
                }
                if matches!(name, "defineProperty" | "defineProperties") && self.is_global(obj, &["Object"]) {
                    return Err(refuse("Object.defineProperty", self.ast.expr_span(id)));
                }
                if name == "toString" && self.is_function(obj) {
                    return Err(refuse("toString on a function", self.ast.expr_span(id)));
                }
                self.expr(obj)
            }
            Expr::Index { obj, prop, .. } => {
                if self.is_global(obj, &GLOBAL_OBJECTS) {
                    match self.string_key(prop) {
                        Some(name) => return self.global_read(name, self.ast.expr_span(prop)),
                        None => self.facts.dynamic_global_read = true,
                    }
                } else {
                    self.expr(obj)?;
                }
                self.expr(prop)
            }
        }
    }
}
