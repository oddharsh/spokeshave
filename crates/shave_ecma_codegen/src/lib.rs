//! Print a [`shave_ecma_ast::Ast`] back to compact JavaScript.
//!
//! Correctness first: every statement ends in `;`, so no newline is ever
//! needed, and parentheses come from binding power alone. A space is written
//! only where two tokens would otherwise fuse (`a in b`, `a- -b`, `a/ /re/`).
//! Literals print their source text unchanged; choosing shorter spellings is
//! the minifier's job, not the printer's.
//!
//! tasks/js/roundtrip.ts holds it to acorn: acorn's tree for the output must
//! equal acorn's tree for the source.

use rustc_hash::FxHashMap;
use shave_ecma_ast::*;

/// Binding power, higher binds tighter.
mod prec {
    pub const SEQ: u8 = 1;
    pub const ASSIGN: u8 = 2;
    pub const COND: u8 = 3;
    pub const UNARY: u8 = 15;
    pub const POSTFIX: u8 = 16;
    /// An optional chain as a whole: below member level, so a chain used as an
    /// object or callee gets parentheses, which end it.
    pub const CHAIN: u8 = 17;
    pub const CALL: u8 = 18;
    pub const PRIMARY: u8 = 20;
}

trait Sink {
    fn push_byte(&mut self, b: u8);
    fn push_str(&mut self, s: &str);
    fn last_byte(&self) -> Option<u8>;
}

impl Sink for String {
    #[inline]
    fn push_byte(&mut self, b: u8) {
        self.push(b as char);
    }
    #[inline]
    fn push_str(&mut self, s: &str) {
        String::push_str(self, s);
    }
    #[inline]
    fn last_byte(&self) -> Option<u8> {
        self.as_bytes().last().copied()
    }
}

struct CountSink {
    counts: [i64; 128],
    last: Option<u8>,
}

impl Sink for CountSink {
    #[inline]
    fn push_byte(&mut self, b: u8) {
        if b < 128 {
            self.counts[b as usize] += 1;
        }
        self.last = Some(b);
    }
    #[inline]
    fn push_str(&mut self, s: &str) {
        let bytes = s.as_bytes();
        if let Some(&last) = bytes.last() {
            for &b in bytes {
                if b < 128 {
                    self.counts[b as usize] += 1;
                }
            }
            self.last = Some(last);
        }
    }
    #[inline]
    fn last_byte(&self) -> Option<u8> {
        self.last
    }
}

pub fn print(ast: &Ast, source: &str) -> String {
    print_renamed(ast, source, &FxHashMap::default())
}

/// Count ASCII byte frequencies as [`print`] would emit them, without
/// allocating an output buffer.
pub fn ascii_counts(ast: &Ast, source: &str) -> [i64; 128] {
    let empty = FxHashMap::default();
    let mut printer = Printer { ast, source, renames: &empty, out: CountSink { counts: [0; 128], last: None }, semicolon: false };
    printer.stmts(ast.body);
    if printer.semicolon {
        printer.out.push_byte(b';');
    }
    printer.out.counts
}

/// Print with each identifier whose byte offset is a key of `renames` spelled
/// as its value (shave_ecma_mangler builds the map).
pub fn print_renamed(ast: &Ast, source: &str, renames: &FxHashMap<u32, String>) -> String {
    let mut printer = Printer { ast, source, renames, out: String::with_capacity(source.len()), semicolon: false };
    printer.stmts(ast.body);
    if printer.semicolon {
        printer.out.push_byte(b';');
    }
    printer.out
}

struct Printer<'a, S: Sink> {
    ast: &'a Ast,
    source: &'a str,
    renames: &'a FxHashMap<u32, String>,
    out: S,
    /// A statement ended and its `;` isn't written yet: the next `push`
    /// writes it, unless the next text is the `}` closing the list, where
    /// automatic semicolon insertion supplies it.
    semicolon: bool,
}

const fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b == b'\\' || b >= 0x80
}

/// True when `a` then `b` with nothing between would lex differently.
const fn fuses(a: u8, b: u8) -> bool {
    (is_word_byte(a) && is_word_byte(b)) || matches!((a, b), (b'+', b'+') | (b'-', b'-') | (b'/', b'/') | (b'<', b'!'))
}

const fn expr_prec(expr: Expr) -> u8 {
    match expr {
        Expr::Seq(_) => prec::SEQ,
        Expr::Assign(..) | Expr::Arrow(_) | Expr::Spread(_) => prec::ASSIGN,
        Expr::Cond(..) => prec::COND,
        Expr::Binary(op, ..) => op.precedence(),
        Expr::Unary(..) | Expr::Await(_) | Expr::Update { prefix: true, .. } => prec::UNARY,
        Expr::Update { prefix: false, .. } => prec::POSTFIX,
        Expr::Chain(_) => prec::CHAIN,
        // `new` always prints its argument list, so it binds like a call.
        Expr::New { .. } | Expr::Call { .. } | Expr::Member { .. } | Expr::Index { .. } | Expr::Tagged { .. } | Expr::ImportCall(_) => prec::CALL,
        _ => prec::PRIMARY,
    }
}

impl<S: Sink> Printer<'_, S> {
    fn push(&mut self, text: &str) {
        if std::mem::take(&mut self.semicolon) && !text.starts_with('}') {
            self.out.push_byte(b';');
        }
        if let (Some(a), Some(&b)) = (self.out.last_byte(), text.as_bytes().first())
            && fuses(a, b)
        {
            self.out.push_byte(b' ');
        }
        self.out.push_str(text);
    }

    fn span(&mut self, span: Span) {
        let text = span.text(self.source);
        self.push(text);
    }

    /// An identifier, renamed if the mangler renamed it.
    fn name(&mut self, span: Span) {
        let renames = self.renames;
        match renames.get(&span.start) {
            Some(name) => self.push(name),
            None => self.span(span),
        }
    }

    fn name_text(&self, span: Span) -> &str {
        self.renames.get(&span.start).map_or_else(|| span.text(self.source), String::as_str)
    }

    // ----- statements -----

    fn stmts(&mut self, list: List<StmtId>) {
        for &id in self.ast.stmts_of(list) {
            self.stmt(id);
        }
    }

    fn block(&mut self, list: List<StmtId>) {
        self.push("{");
        self.stmts(list);
        self.push("}");
    }

    fn stmt(&mut self, id: StmtId) {
        match self.ast.stmt(id) {
            Stmt::Expr(e) => {
                if self.starts_ambiguously(e) {
                    self.push("(");
                    self.expr(e, prec::SEQ);
                    self.push(")");
                } else {
                    self.expr(e, prec::SEQ);
                }
                self.end();
            }
            Stmt::Var(kind, decls) => {
                self.var(kind, decls, false);
                self.end();
            }
            Stmt::FnDecl(f) => self.function(f),
            Stmt::Return(arg) => {
                self.push("return");
                if let Some(arg) = arg {
                    self.expr(arg, prec::SEQ);
                }
                self.end();
            }
            Stmt::Throw(arg) => {
                self.push("throw");
                self.expr(arg, prec::SEQ);
                self.end();
            }
            Stmt::If(test, cons, alt) => {
                self.push("if(");
                self.expr(test, prec::SEQ);
                self.push(")");
                // `if (a) { if (b) x } else y`: without the braces the else
                // would bind to the inner if.
                if alt.is_some() && self.ends_in_open_if(cons) {
                    self.push("{");
                    self.stmt(cons);
                    self.push("}");
                } else {
                    self.stmt(cons);
                }
                if let Some(alt) = alt {
                    self.push("else");
                    self.stmt(alt);
                }
            }
            Stmt::Block(list) => self.block(list),
            // Never deferred: `if(a);}` needs it.
            Stmt::Empty => self.push(";"),
            Stmt::Debugger => {
                self.push("debugger");
                self.end();
            }
            Stmt::For(index) => {
                let f = self.ast.fors[index as usize];
                self.push("for(");
                if let Some(init) = f.init {
                    self.for_head(init);
                }
                self.push(";");
                if let Some(test) = f.test {
                    self.expr(test, prec::SEQ);
                }
                self.push(";");
                if let Some(update) = f.update {
                    self.expr(update, prec::SEQ);
                }
                self.push(")");
                self.stmt(f.body);
            }
            Stmt::ForIn { left, right, body } => {
                self.push("for(");
                self.for_head(left);
                self.push("in");
                self.expr(right, prec::SEQ);
                self.push(")");
                self.stmt(body);
            }
            Stmt::ForOf { left, right, body, is_await } => {
                self.push(if is_await { "for await(" } else { "for(" });
                self.for_head(left);
                self.push("of");
                self.expr(right, prec::ASSIGN);
                self.push(")");
                self.stmt(body);
            }
            Stmt::While(test, body) => {
                self.push("while(");
                self.expr(test, prec::SEQ);
                self.push(")");
                self.stmt(body);
            }
            Stmt::DoWhile(body, test) => {
                self.push("do");
                self.stmt(body);
                self.push("while(");
                self.expr(test, prec::SEQ);
                self.push(")");
                self.end();
            }
            Stmt::Break => {
                self.push("break");
                self.end();
            }
            Stmt::Continue => {
                self.push("continue");
                self.end();
            }
            Stmt::Try(index) => {
                let t = self.ast.tries[index as usize];
                self.push("try");
                self.block(t.block);
                if let Some(handler) = t.handler {
                    self.push("catch");
                    if let Some(param) = t.param {
                        self.push("(");
                        self.expr(param, prec::ASSIGN);
                        self.push(")");
                    }
                    self.block(handler);
                }
                if let Some(finalizer) = t.finalizer {
                    self.push("finally");
                    self.block(finalizer);
                }
            }
            Stmt::Switch(disc, cases) => {
                self.push("switch(");
                self.expr(disc, prec::SEQ);
                self.push("){");
                for &case in self.ast.cases_of(cases) {
                    match case.test {
                        Some(test) => {
                            self.push("case");
                            self.expr(test, prec::SEQ);
                            self.push(":");
                        }
                        None => self.push("default:"),
                    }
                    self.stmts(case.body);
                }
                self.push("}");
            }
            Stmt::Import { specifiers, source } => {
                self.push("import");
                let list = self.ast.specifiers_of(specifiers);
                if !list.is_empty() {
                    let mut named = Vec::new();
                    let mut first = true;
                    for &s in list {
                        match s.kind {
                            SpecifierKind::Default => {
                                self.name(s.local);
                                first = false;
                            }
                            SpecifierKind::Namespace => {
                                if !first {
                                    self.push(",");
                                }
                                self.push("*as");
                                self.name(s.local);
                                first = false;
                            }
                            SpecifierKind::Named => named.push(s),
                        }
                    }
                    if !named.is_empty() || first {
                        if !first {
                            self.push(",");
                        }
                        self.specifiers(&named, false);
                    }
                    self.push("from");
                }
                self.span(source);
                self.end();
            }
            Stmt::ExportNamed { specifiers, source } => {
                self.push("export");
                let list = self.ast.specifiers_of(specifiers).to_vec();
                self.specifiers(&list, true);
                if let Some(source) = source {
                    self.push("from");
                    self.span(source);
                }
                self.end();
            }
            Stmt::ExportDecl(decl) => {
                self.push("export");
                self.stmt(decl);
            }
            Stmt::ExportDefaultExpr(e) => {
                self.push("export default");
                // A leading `function` would make it a declaration.
                if self.starts_ambiguously(e) || matches!(self.ast.expr(e), Expr::Seq(_)) {
                    self.push("(");
                    self.expr(e, prec::SEQ);
                    self.push(")");
                } else {
                    self.expr(e, prec::ASSIGN);
                }
                self.end();
            }
            Stmt::ExportDefaultFn(f) => {
                self.push("export default");
                self.function(f);
            }
            Stmt::ExportAll { exported, source } => {
                self.push("export*");
                if let Some(exported) = exported {
                    self.push("as");
                    self.span(exported);
                }
                self.push("from");
                self.span(source);
                self.end();
            }
        }
    }

    /// End a statement; its `;` waits for the next token (see `semicolon`).
    fn end(&mut self) {
        assert!(!self.semicolon, "one statement ends at a time");
        self.semicolon = true;
    }

    /// `{ a as b }`. An import names the module's side first, an export the
    /// local side.
    fn specifiers(&mut self, list: &[Specifier], is_export: bool) {
        self.push("{");
        for (i, s) in list.iter().enumerate() {
            if i > 0 {
                self.push(",");
            }
            // The local side is the one a rename reaches.
            let (first, second) = if is_export {
                (self.name_text(s.local).to_owned(), s.imported.text(self.source).to_owned())
            } else {
                (s.imported.text(self.source).to_owned(), self.name_text(s.local).to_owned())
            };
            self.push(&first);
            if first != second {
                self.push("as");
                self.push(&second);
            }
        }
        self.push("}");
    }

    /// A for head's init or left side: a declaration, or an expression in
    /// which a bare `in` would end the init.
    fn for_head(&mut self, id: StmtId) {
        match self.ast.stmt(id) {
            Stmt::Var(kind, decls) => self.var(kind, decls, true),
            Stmt::Expr(e) => {
                let wrap = self.contains_in(e) || self.starts_with_let(e);
                if wrap {
                    self.push("(");
                }
                self.expr(e, prec::SEQ);
                if wrap {
                    self.push(")");
                }
            }
            other => unreachable!("a for head holds a Var or an Expr, not {other:?}"),
        }
    }

    fn var(&mut self, kind: VarKind, decls: List<Declarator>, in_for_head: bool) {
        self.push(kind.as_str());
        for (i, &d) in self.ast.declarators_of(decls).iter().enumerate() {
            if i > 0 {
                self.push(",");
            }
            self.expr(d.target, prec::ASSIGN);
            if let Some(init) = d.init {
                self.push("=");
                let wrap = in_for_head && self.contains_in(init);
                if wrap {
                    self.push("(");
                }
                self.expr(init, prec::ASSIGN);
                if wrap {
                    self.push(")");
                }
            }
        }
    }

    fn ends_in_open_if(&self, id: StmtId) -> bool {
        match self.ast.stmt(id) {
            Stmt::If(_, _, None) => true,
            Stmt::If(_, _, Some(alt)) => self.ends_in_open_if(alt),
            Stmt::While(_, body) | Stmt::ForIn { body, .. } | Stmt::ForOf { body, .. } => self.ends_in_open_if(body),
            Stmt::For(index) => self.ends_in_open_if(self.ast.fors[index as usize].body),
            _ => false,
        }
    }

    // ----- expression context checks -----

    /// The expression a printed `id` starts with, when no parentheses wrap it.
    fn leftmost(&self, id: ExprId) -> ExprId {
        let expr = self.ast.expr(id);
        let left = match expr {
            Expr::Member { obj, .. } | Expr::Index { obj, .. } => obj,
            Expr::Call { callee, .. } => callee,
            Expr::Tagged { tag, .. } => tag,
            Expr::Binary(_, left, _) | Expr::Assign(_, left, _) | Expr::Cond(left, ..) => left,
            Expr::Update { prefix: false, arg, .. } => arg,
            Expr::Chain(inner) => inner,
            Expr::Seq(items) => match self.ast.exprs_of(items).first() {
                Some(&first) => first,
                None => return id,
            },
            _ => return id,
        };
        // A child the printer parenthesizes starts with `(`, not with itself.
        if expr_prec(self.ast.expr(left)) < expr_prec(expr) { id } else { self.leftmost(left) }
    }

    /// `{`, `function` or `async function` first would read as a block or a
    /// declaration; `let [` as a declaration.
    fn starts_ambiguously(&self, id: ExprId) -> bool {
        let first = self.leftmost(id);
        matches!(self.ast.expr(first), Expr::Object(_) | Expr::Fn(_)) || self.starts_with_let(id)
    }

    fn starts_with_let(&self, id: ExprId) -> bool {
        let first = self.leftmost(id);
        first != id && matches!(self.ast.expr(first), Expr::Ident(s) if s.text(self.source) == "let")
    }

    /// An `in` operator outside any bracket, which a for head would misread.
    fn contains_in(&self, id: ExprId) -> bool {
        match self.ast.expr(id) {
            Expr::Binary(BinaryOp::In, ..) => true,
            Expr::Binary(_, a, b) | Expr::Assign(_, a, b) => self.contains_in(a) || self.contains_in(b),
            Expr::Cond(a, b, c) => self.contains_in(a) || self.contains_in(b) || self.contains_in(c),
            Expr::Unary(_, a) | Expr::Await(a) | Expr::Update { arg: a, .. } | Expr::Spread(a) | Expr::Chain(a) => self.contains_in(a),
            Expr::Member { obj, .. } => self.contains_in(obj),
            Expr::Seq(items) => self.ast.exprs_of(items).iter().any(|&e| self.contains_in(e)),
            Expr::Arrow(f) => match self.ast.function(f).body {
                FnBody::Expr(body) => self.contains_in(body),
                FnBody::Block(_) => false,
            },
            _ => false,
        }
    }

    /// A `new` callee may not contain a call outside parentheses, or the call
    /// would take the `new`'s arguments.
    fn callee_has_call(&self, id: ExprId) -> bool {
        match self.ast.expr(id) {
            Expr::Call { .. } | Expr::ImportCall(_) | Expr::Chain(_) => true,
            Expr::Member { obj, .. } | Expr::Index { obj, .. } => self.callee_has_call(obj),
            Expr::Tagged { tag, .. } => self.callee_has_call(tag),
            _ => false,
        }
    }

    // ----- expressions -----

    fn expr(&mut self, id: ExprId, min: u8) {
        let expr = self.ast.expr(id);
        if expr_prec(expr) < min {
            self.push("(");
            self.expr_inner(expr);
            self.push(")");
        } else {
            self.expr_inner(expr);
        }
    }

    fn list(&mut self, items: List<ExprId>) {
        for (i, &item) in self.ast.exprs_of(items).iter().enumerate() {
            if i > 0 {
                self.push(",");
            }
            self.expr(item, prec::ASSIGN);
        }
    }

    fn args(&mut self, args: List<ExprId>) {
        self.push("(");
        self.list(args);
        self.push(")");
    }

    /// An object or callee position: member level, with a bare integer
    /// wrapped so its `.` can't read as a decimal point.
    fn object(&mut self, obj: ExprId) {
        if let Expr::Num(span) = self.ast.expr(obj)
            && span.text(self.source).bytes().all(|b| b.is_ascii_digit() || b == b'_')
        {
            self.push("(");
            self.span(span);
            self.push(")");
            return;
        }
        self.expr(obj, prec::CALL);
    }

    fn template(&mut self, quasis: List<Span>, exprs: List<ExprId>) {
        self.push("`");
        let quasis = self.ast.spans_of(quasis);
        let exprs = self.ast.exprs_of(exprs);
        for (i, &quasi) in quasis.iter().enumerate() {
            self.out.push_str(quasi.text(self.source));
            if let Some(&e) = exprs.get(i) {
                self.out.push_str("${");
                self.expr(e, prec::SEQ);
                self.out.push_byte(b'}');
            }
        }
        self.out.push_byte(b'`');
    }

    fn expr_inner(&mut self, expr: Expr) {
        match expr {
            Expr::Ident(s) => self.name(s),
            Expr::Num(s) | Expr::BigInt(s) | Expr::Str(s) | Expr::Regex(s) => self.span(s),
            Expr::This => self.push("this"),
            Expr::Null => self.push("null"),
            Expr::Bool(b) => self.push(if b { "true" } else { "false" }),
            Expr::Template { quasis, exprs } => self.template(quasis, exprs),
            Expr::Tagged { tag, quasis, exprs } => {
                self.object(tag);
                self.template(quasis, exprs);
            }
            Expr::Array(items) => {
                self.push("[");
                let trailing_hole = self.ast.exprs_of(items).last().is_some_and(|&last| self.ast.expr(last) == Expr::Hole);
                self.list(items);
                if trailing_hole {
                    self.push(",");
                }
                self.push("]");
            }
            Expr::Hole => {}
            Expr::Object(props) => {
                self.push("{");
                for (i, &prop) in self.ast.props_of(props).iter().enumerate() {
                    if i > 0 {
                        self.push(",");
                    }
                    self.prop(prop);
                }
                self.push("}");
            }
            Expr::Fn(f) => self.function(f),
            Expr::Arrow(f) => self.arrow(f),
            Expr::Unary(op, arg) => {
                self.push(match op {
                    UnaryOp::Minus => "-",
                    UnaryOp::Plus => "+",
                    UnaryOp::Not => "!",
                    UnaryOp::BitNot => "~",
                    UnaryOp::Typeof => "typeof",
                    UnaryOp::Void => "void",
                    UnaryOp::Delete => "delete",
                });
                self.expr(arg, prec::UNARY);
            }
            Expr::Update { op, prefix, arg } => {
                let text = if op == UpdateOp::Increment { "++" } else { "--" };
                if prefix {
                    self.push(text);
                    self.expr(arg, prec::POSTFIX);
                } else {
                    self.expr(arg, prec::CALL);
                    self.push(text);
                }
            }
            Expr::Binary(op, left, right) => {
                let p = op.precedence();
                // `a ?? b || c` is a syntax error, so mixing needs parentheses.
                let mixes = |child: Expr| {
                    matches!(
                        (op, child),
                        (BinaryOp::Nullish, Expr::Binary(BinaryOp::And | BinaryOp::Or, ..))
                            | (BinaryOp::And | BinaryOp::Or, Expr::Binary(BinaryOp::Nullish, ..))
                    )
                };
                // `**` is right-associative and refuses a unary on its left.
                let (left_min, right_min) = if op == BinaryOp::Exp { (prec::POSTFIX, p) } else { (p, p + 1) };
                let left_min = if mixes(self.ast.expr(left)) { prec::PRIMARY } else { left_min };
                let right_min = if mixes(self.ast.expr(right)) { prec::PRIMARY } else { right_min };
                self.expr(left, left_min);
                self.push(op.as_str());
                self.expr(right, right_min);
            }
            Expr::Assign(op, target, value) => {
                self.expr(target, prec::CALL);
                self.push(op.as_str());
                self.expr(value, prec::ASSIGN);
            }
            Expr::Cond(test, cons, alt) => {
                self.expr(test, prec::COND + 1);
                self.push("?");
                self.expr(cons, prec::ASSIGN);
                self.push(":");
                self.expr(alt, prec::ASSIGN);
            }
            Expr::Call { callee, args, optional } => {
                self.object(callee);
                if optional {
                    self.push("?.");
                }
                self.args(args);
            }
            Expr::New { callee, args } => {
                self.push("new");
                if self.callee_has_call(callee) {
                    self.push("(");
                    self.expr(callee, prec::SEQ);
                    self.push(")");
                } else {
                    self.object(callee);
                }
                self.args(args);
            }
            Expr::Member { obj, prop, optional } => {
                self.object(obj);
                self.push(if optional { "?." } else { "." });
                self.span(prop);
            }
            Expr::Index { obj, prop, optional } => {
                self.object(obj);
                self.push(if optional { "?.[" } else { "[" });
                self.expr(prop, prec::SEQ);
                self.push("]");
            }
            Expr::Chain(inner) => self.expr_inner(self.ast.expr(inner)),
            Expr::Seq(items) => self.list(items),
            Expr::Spread(arg) => {
                self.push("...");
                self.expr(arg, prec::ASSIGN);
            }
            Expr::Await(arg) => {
                self.push("await");
                self.expr(arg, prec::UNARY);
            }
            Expr::ImportCall(arg) => {
                self.push("import(");
                self.expr(arg, prec::ASSIGN);
                self.push(")");
            }
            Expr::ImportMeta => self.push("import.meta"),
            Expr::NewTarget => self.push("new.target"),
        }
    }

    fn prop_key(&mut self, key: PropKey) {
        match key {
            PropKey::Ident(s) | PropKey::Str(s) | PropKey::Num(s) => self.span(s),
            PropKey::Computed(e) => {
                self.push("[");
                self.expr(e, prec::ASSIGN);
                self.push("]");
            }
        }
    }

    fn prop(&mut self, prop: Prop) {
        match prop.kind {
            PropKind::Init => {
                self.prop_key(prop.key);
                self.push(":");
                self.expr(prop.value, prec::ASSIGN);
            }
            // A shorthand's value is its name, or `name = default` in a
            // pattern; a spread's value is the Spread itself.
            PropKind::Shorthand => {
                // `{a}` and `{a = 1}` name the key once; a renamed `a` needs
                // the key spelled out (`{a:x}`, `{a:x=1}`).
                let ident = match self.ast.expr(prop.value) {
                    Expr::Assign(_, target, _) => target,
                    _ => prop.value,
                };
                if let Expr::Ident(s) = self.ast.expr(ident)
                    && self.renames.contains_key(&s.start)
                {
                    self.prop_key(prop.key);
                    self.push(":");
                }
                self.expr(prop.value, prec::ASSIGN);
            }
            PropKind::Spread => self.expr(prop.value, prec::ASSIGN),
            PropKind::Method | PropKind::Get => {
                let Expr::Fn(f) = self.ast.expr(prop.value) else { unreachable!("a method's value is a function") };
                let function = *self.ast.function(f);
                if prop.kind == PropKind::Get {
                    self.push("get");
                } else if function.is_async {
                    self.push("async");
                }
                self.prop_key(prop.key);
                self.params(function.params);
                self.body(function.body);
            }
        }
    }

    fn params(&mut self, params: List<ExprId>) {
        self.push("(");
        self.list(params);
        self.push(")");
    }

    fn body(&mut self, body: FnBody) {
        match body {
            FnBody::Block(list) => self.block(list),
            FnBody::Expr(e) => {
                if matches!(self.ast.expr(self.leftmost(e)), Expr::Object(_)) {
                    self.push("(");
                    self.expr(e, prec::SEQ);
                    self.push(")");
                } else {
                    self.expr(e, prec::ASSIGN);
                }
            }
        }
    }

    fn function(&mut self, f: FnId) {
        let function = *self.ast.function(f);
        if function.is_async {
            self.push("async");
        }
        self.push("function");
        if let Some(name) = function.name {
            self.name(name);
        }
        self.params(function.params);
        self.body(function.body);
    }

    fn arrow(&mut self, f: FnId) {
        let function = *self.ast.function(f);
        if function.is_async {
            self.push("async");
        }
        match self.ast.exprs_of(function.params) {
            &[only] if matches!(self.ast.expr(only), Expr::Ident(_)) => self.expr(only, prec::PRIMARY),
            _ => self.params(function.params),
        }
        self.push("=>");
        self.body(function.body);
    }
}
