//! The parser: tokens to [`Ast`], recursive descent for statements and
//! precedence climbing for binary operators.
//!
//! Destructuring patterns go through the expression parser (the grammar's
//! cover rules), and the two places where JS only knows later what it read,
//! arrow parameters and `async (...)`, are settled by rewriting the parsed
//! nodes when `=>` arrives. The parser stops at the first error: its input
//! is the site's own shipped code, so an error means the dialect or the parser
//! is wrong, never that recovery would help.
//!
//! Refused while parsing, since the tree has no node for them: classes,
//! `#private` names, generators and `yield`, getters and setters, labels,
//! `with`, decorators, `super`, and import attributes.

use shave_diagnostics::Diagnostic;
use shave_ecma_ast::*;

use crate::lexer::{Kind, Lexer, Token};

/// A parse step's result. The error side carries nothing: the diagnostic
/// waits in [`Parser::failure`], so a result is a word or two in registers
/// on every return of the descent, where a `Diagnostic` made it 32 bytes in
/// memory. A parse stops at its first error, so one slot holds it.
type R<T> = Result<T, Failed>;

/// The parse failed; [`Parser::failure`] says why.
#[derive(Debug)]
struct Failed;

pub(crate) struct Parser<'a> {
    lexer: Lexer<'a>,
    source: &'a str,
    tok: Token,
    prev_end: u32,
    ast: Ast,
    /// False inside a `for (` head, where `in` ends the init expression.
    allow_in: bool,
    in_async: bool,
    fn_depth: u32,
    /// The last parenthesized expression and where its `)` ended, so `=>` can
    /// tell that what it follows was a parameter list. `()` and `(...rest)`
    /// are only legal as parameters; they get a placeholder `Seq`.
    paren: Option<(ExprId, u32)>,
    /// The last `async(...)` call and where it ended, for `async (a) => a`.
    async_call: Option<(ExprId, u32)>,
    /// Lists under construction, one stack per element type: a list starts
    /// at the stack's height, and `exprs_from` / `stmts_from` move its items
    /// into the pool. Nested lists sit above their parent's items, so one
    /// stack serves them all and no list allocates on its own.
    expr_stack: Vec<ExprId>,
    stmt_stack: Vec<StmtId>,
    prop_stack: Vec<Prop>,
    declarator_stack: Vec<Declarator>,
    quasi_stack: Vec<Span>,
    /// Binary operators still waiting for their right side, each with its
    /// left operand and that operand's start; see [`Parser::binary`].
    op_stack: Vec<(BinaryOp, ExprId, u32)>,
    /// The diagnostic behind the `Failed` a step returned.
    failure: Option<Diagnostic>,
}

fn bin_op(kind: Kind) -> Option<BinaryOp> {
    Some(match kind {
        Kind::EqEq => BinaryOp::Eq,
        Kind::NotEq => BinaryOp::NotEq,
        Kind::EqEqEq => BinaryOp::StrictEq,
        Kind::NotEqEq => BinaryOp::StrictNotEq,
        Kind::Lt => BinaryOp::Lt,
        Kind::LtEq => BinaryOp::LtEq,
        Kind::Gt => BinaryOp::Gt,
        Kind::GtEq => BinaryOp::GtEq,
        Kind::Shl => BinaryOp::Shl,
        Kind::Shr => BinaryOp::Shr,
        Kind::UShr => BinaryOp::UShr,
        Kind::Plus => BinaryOp::Add,
        Kind::Minus => BinaryOp::Sub,
        Kind::Star => BinaryOp::Mul,
        Kind::Slash => BinaryOp::Div,
        Kind::Percent => BinaryOp::Rem,
        Kind::StarStar => BinaryOp::Exp,
        Kind::Pipe => BinaryOp::BitOr,
        Kind::Caret => BinaryOp::BitXor,
        Kind::Amp => BinaryOp::BitAnd,
        Kind::In => BinaryOp::In,
        Kind::Instanceof => BinaryOp::Instanceof,
        Kind::AmpAmp => BinaryOp::And,
        Kind::PipePipe => BinaryOp::Or,
        Kind::QuestionQuestion => BinaryOp::Nullish,
        _ => return None,
    })
}

fn assign_op(kind: Kind) -> Option<AssignOp> {
    Some(match kind {
        Kind::Eq => AssignOp::Assign,
        Kind::PlusEq => AssignOp::Add,
        Kind::MinusEq => AssignOp::Sub,
        Kind::StarEq => AssignOp::Mul,
        Kind::SlashEq => AssignOp::Div,
        Kind::PercentEq => AssignOp::Rem,
        Kind::StarStarEq => AssignOp::Exp,
        Kind::ShlEq => AssignOp::Shl,
        Kind::ShrEq => AssignOp::Shr,
        Kind::UShrEq => AssignOp::UShr,
        Kind::PipeEq => AssignOp::BitOr,
        Kind::CaretEq => AssignOp::BitXor,
        Kind::AmpEq => AssignOp::BitAnd,
        Kind::AmpAmpEq => AssignOp::And,
        Kind::PipePipeEq => AssignOp::Or,
        Kind::QuestionQuestionEq => AssignOp::Nullish,
        _ => return None,
    })
}

impl<'a> Parser<'a> {
    pub(crate) fn new(source: &'a str, is_module: bool) -> Self {
        let mut lexer = Lexer::new(source);
        let tok = lexer.next_token();
        // Sized from the corpus (2026-12-08), so the tables rarely grow and
        // copy: per B of source, comments included, one expression per 14 B
        // (8 in the densest file), one statement per 86 B (46), one function
        // per 525 B (265), one property per 384 B (68), one declarator per
        // 332 B (105), one template quasi per 2,398 B (215).
        let (exprs, stmts) = (source.len() / 12, source.len() / 64);
        let ast = Ast {
            is_module,
            exprs: Vec::with_capacity(exprs),
            expr_spans: Vec::with_capacity(exprs),
            expr_pool: Vec::with_capacity(exprs / 2),
            stmts: Vec::with_capacity(stmts),
            stmt_spans: Vec::with_capacity(stmts),
            stmt_pool: Vec::with_capacity(stmts),
            fns: Vec::with_capacity(source.len() / 256),
            fn_spans: Vec::with_capacity(source.len() / 256),
            props: Vec::with_capacity(source.len() / 64),
            declarators: Vec::with_capacity(source.len() / 64),
            span_pool: Vec::with_capacity(source.len() / 256),
            ..Ast::default()
        };
        Self {
            lexer,
            source,
            tok,
            prev_end: 0,
            ast,
            allow_in: true,
            in_async: false,
            fn_depth: 0,
            paren: None,
            async_call: None,
            expr_stack: Vec::new(),
            stmt_stack: Vec::new(),
            prop_stack: Vec::new(),
            declarator_stack: Vec::new(),
            quasi_stack: Vec::new(),
            op_stack: Vec::new(),
            failure: None,
        }
    }

    pub(crate) fn parse(mut self) -> Result<Ast, Vec<Diagnostic>> {
        match self.program() {
            Ok(body) => {
                self.ast.body = body;
                self.ast.comments = std::mem::take(&mut self.lexer.comments);
                Ok(self.ast)
            }
            Err(Failed) => Err(vec![self.failure.take().expect("a failure records its diagnostic")]),
        }
    }

    // ----- tokens -----

    fn text(&self, tok: Token) -> &'a str {
        &self.source[tok.start as usize..tok.end as usize]
    }

    fn check_lexer(&mut self) -> R<()> {
        if self.tok.kind == Kind::Error {
            return Err(self.lexer_error());
        }
        Ok(())
    }

    /// Out of line, so `bump` stays small enough to inline everywhere.
    #[cold]
    #[inline(never)]
    fn lexer_error(&mut self) -> Failed {
        let error = self.lexer.errors.pop().unwrap_or_else(|| Diagnostic::new("lexer error", self.tok.start, self.tok.end));
        self.fail(error)
    }

    /// Record why the parse stops, for `parse` to return.
    #[cold]
    fn fail(&mut self, error: Diagnostic) -> Failed {
        self.failure = Some(error);
        Failed
    }

    fn bump(&mut self) -> R<Token> {
        let tok = self.tok;
        self.prev_end = tok.end;
        self.tok = self.lexer.next_token();
        self.check_lexer()?;
        Ok(tok)
    }

    fn at(&self, kind: Kind) -> bool {
        self.tok.kind == kind
    }

    fn at_word(&self, word: &str) -> bool {
        self.tok.kind == Kind::Ident && self.spells(self.tok, word)
    }

    /// `tok`'s text is `word`: lengths first, then bytes, with no `str`
    /// slice and its char-boundary checks, since most tokens fail on length.
    fn spells(&self, tok: Token, word: &str) -> bool {
        (tok.end - tok.start) as usize == word.len() && &self.source.as_bytes()[tok.start as usize..tok.end as usize] == word.as_bytes()
    }

    fn eat(&mut self, kind: Kind) -> R<bool> {
        if self.at(kind) {
            self.bump()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn expect(&mut self, kind: Kind) -> R<Token> {
        if self.at(kind) { self.bump() } else { Err(self.unexpected()) }
    }

    #[cold]
    fn unexpected(&mut self) -> Failed {
        let what = if self.tok.kind == Kind::Eof { "end of file".to_owned() } else { format!("`{}`", self.text(self.tok)) };
        let error = Diagnostic::new(format!("unexpected {what}"), self.tok.start, self.tok.end);
        self.fail(error)
    }

    #[cold]
    fn refuse(&mut self, reason: &str, start: u32, end: u32) -> Failed {
        self.fail(Diagnostic::new(format!("{}{reason}", crate::OUTSIDE), start, end))
    }

    /// The token after the current one, without consuming anything.
    fn peek(&mut self) -> Token {
        let at = self.lexer.checkpoint();
        let next = self.lexer.next_token();
        self.lexer.restore(at);
        next
    }

    /// A semicolon, or a place automatic semicolon insertion puts one.
    fn semicolon(&mut self) -> R<()> {
        if self.eat(Kind::Semi)? || self.at(Kind::RBrace) || self.at(Kind::Eof) || self.tok.newline_before { Ok(()) } else { Err(self.unexpected()) }
    }

    /// The items pushed on `expr_stack` since height `base`, as a pooled list.
    fn exprs_from(&mut self, base: usize) -> List<ExprId> {
        let list = self.ast.push_exprs(&self.expr_stack[base..]);
        self.expr_stack.truncate(base);
        list
    }

    fn stmts_from(&mut self, base: usize) -> List<StmtId> {
        let list = self.ast.push_stmts(&self.stmt_stack[base..]);
        self.stmt_stack.truncate(base);
        list
    }

    fn span_from(&self, start: u32) -> Span {
        Span::new(start, self.prev_end)
    }

    fn expr(&mut self, expr: Expr, start: u32) -> ExprId {
        let span = self.span_from(start);
        self.ast.add_expr(expr, span)
    }

    fn stmt(&mut self, stmt: Stmt, start: u32) -> StmtId {
        let span = self.span_from(start);
        self.ast.add_stmt(stmt, span)
    }

    /// Run `f` with `in` allowed again, as inside any bracket.
    fn with_in<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        let saved = std::mem::replace(&mut self.allow_in, true);
        let out = f(self);
        self.allow_in = saved;
        out
    }

    // ----- statements -----

    fn program(&mut self) -> R<List<StmtId>> {
        let base = self.stmt_stack.len();
        while !self.at(Kind::Eof) {
            let item = self.statement_list_item(true)?;
            self.stmt_stack.push(item);
        }
        Ok(self.stmts_from(base))
    }

    fn block_body(&mut self) -> R<List<StmtId>> {
        self.expect(Kind::LBrace)?;
        let base = self.stmt_stack.len();
        while !self.at(Kind::RBrace) {
            let item = self.statement_list_item(false)?;
            self.stmt_stack.push(item);
        }
        self.bump()?;
        Ok(self.stmts_from(base))
    }

    fn statement_list_item(&mut self, top_level: bool) -> R<StmtId> {
        let start = self.tok.start;
        let kind = self.tok.kind;
        match kind {
            Kind::Function => {
                let f = self.function(false, true)?;
                Ok(self.stmt(Stmt::FnDecl(f), start))
            }
            Kind::Ident if self.at_word("async") && self.async_function_follows() => {
                self.bump()?;
                let f = self.function(true, true)?;
                Ok(self.stmt(Stmt::FnDecl(f), start))
            }
            Kind::Var | Kind::Const => self.var_statement(),
            Kind::Ident if self.at_word("let") && self.let_declaration_follows() => self.var_statement(),
            Kind::Class => Err(self.refuse("class", self.tok.start, self.tok.end)),
            Kind::Import if top_level && self.ast.is_module && !matches!(self.peek().kind, Kind::LParen | Kind::Dot) => self.import_declaration(),
            Kind::Export if top_level && self.ast.is_module => self.export_declaration(),
            _ => self.statement(),
        }
    }

    fn async_function_follows(&mut self) -> bool {
        let next = self.peek();
        next.kind == Kind::Function && !next.newline_before
    }

    fn let_declaration_follows(&mut self) -> bool {
        let next = self.peek();
        matches!(next.kind, Kind::LBracket | Kind::LBrace) || next.kind == Kind::Ident || next.kind == Kind::Yield
    }

    fn var_kind(&mut self) -> R<VarKind> {
        let kind = match self.tok.kind {
            Kind::Var => VarKind::Var,
            Kind::Const => VarKind::Const,
            _ => VarKind::Let,
        };
        self.bump()?;
        Ok(kind)
    }

    fn var_statement(&mut self) -> R<StmtId> {
        let start = self.tok.start;
        let kind = self.var_kind()?;
        let decls = self.declarators()?;
        self.semicolon()?;
        Ok(self.stmt(Stmt::Var(kind, decls), start))
    }

    fn declarators(&mut self) -> R<List<Declarator>> {
        let base = self.declarator_stack.len();
        loop {
            let target = self.binding_target()?;
            let init = if self.eat(Kind::Eq)? { Some(self.assign()?) } else { None };
            self.declarator_stack.push(Declarator { target, init });
            if !self.eat(Kind::Comma)? {
                break;
            }
        }
        let list = self.ast.push_declarators(&self.declarator_stack[base..]);
        self.declarator_stack.truncate(base);
        Ok(list)
    }

    /// A name, or an array or object pattern.
    fn binding_target(&mut self) -> R<ExprId> {
        match self.tok.kind {
            Kind::LBracket | Kind::LBrace => self.primary(),
            Kind::Ident => {
                let tok = self.bump()?;
                Ok(self.ast.add_expr(Expr::Ident(tok.span()), tok.span()))
            }
            Kind::Yield => Err(self.refuse("generator", self.tok.start, self.tok.end)),
            _ => Err(self.unexpected()),
        }
    }

    /// A binding with an optional default, or a rest element: one parameter.
    fn binding_element(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        if self.eat(Kind::Ellipsis)? {
            let target = self.binding_target()?;
            return Ok(self.expr(Expr::Spread(target), start));
        }
        let target = self.binding_target()?;
        if self.eat(Kind::Eq)? {
            let default = self.with_in(Self::assign)?;
            return Ok(self.expr(Expr::Assign(AssignOp::Assign, target, default), start));
        }
        Ok(target)
    }

    fn statement(&mut self) -> R<StmtId> {
        let start = self.tok.start;
        match self.tok.kind {
            Kind::LBrace => {
                let body = self.block_body()?;
                Ok(self.stmt(Stmt::Block(body), start))
            }
            Kind::Semi => {
                self.bump()?;
                Ok(self.stmt(Stmt::Empty, start))
            }
            Kind::If => {
                self.bump()?;
                let test = self.paren_expression()?;
                let cons = self.statement_or_function()?;
                let alt = if self.eat(Kind::Else)? { Some(self.statement_or_function()?) } else { None };
                Ok(self.stmt(Stmt::If(test, cons, alt), start))
            }
            Kind::For => self.for_statement(),
            Kind::While => {
                self.bump()?;
                let test = self.paren_expression()?;
                let body = self.statement()?;
                Ok(self.stmt(Stmt::While(test, body), start))
            }
            Kind::Do => {
                self.bump()?;
                let body = self.statement()?;
                self.expect(Kind::While)?;
                let test = self.paren_expression()?;
                // `do x; while (y)` takes a semicolon even with none written.
                self.eat(Kind::Semi)?;
                Ok(self.stmt(Stmt::DoWhile(body, test), start))
            }
            Kind::Return => {
                if self.fn_depth == 0 {
                    return Err(self.fail(Diagnostic::new("return outside a function", self.tok.start, self.tok.end)));
                }
                self.bump()?;
                let arg =
                    if self.at(Kind::Semi) || self.at(Kind::RBrace) || self.at(Kind::Eof) || self.tok.newline_before { None } else { Some(self.expression()?) };
                self.semicolon()?;
                Ok(self.stmt(Stmt::Return(arg), start))
            }
            Kind::Break | Kind::Continue => {
                let tok = self.bump()?;
                if self.at(Kind::Ident) && !self.tok.newline_before {
                    return Err(self.refuse("label", self.tok.start, self.tok.end));
                }
                self.semicolon()?;
                Ok(self.stmt(if tok.kind == Kind::Break { Stmt::Break } else { Stmt::Continue }, start))
            }
            Kind::Throw => {
                self.bump()?;
                if self.tok.newline_before {
                    return Err(self.fail(Diagnostic::new("a line break after throw", self.tok.start, self.tok.end)));
                }
                let arg = self.expression()?;
                self.semicolon()?;
                Ok(self.stmt(Stmt::Throw(arg), start))
            }
            Kind::Try => self.try_statement(),
            Kind::Switch => self.switch_statement(),
            Kind::Debugger => {
                self.bump()?;
                self.semicolon()?;
                Ok(self.stmt(Stmt::Debugger, start))
            }
            Kind::With => Err(self.refuse("with", self.tok.start, self.tok.end)),
            Kind::Class => Err(self.refuse("class", self.tok.start, self.tok.end)),
            Kind::Function => {
                let f = self.function(false, true)?;
                Ok(self.stmt(Stmt::FnDecl(f), start))
            }
            Kind::Var | Kind::Const => self.var_statement(),
            _ => {
                let expr = self.expression()?;
                if self.at(Kind::Colon) && matches!(self.ast.expr(expr), Expr::Ident(_)) {
                    return Err(self.refuse("label", start, self.tok.end));
                }
                self.semicolon()?;
                Ok(self.stmt(Stmt::Expr(expr), start))
            }
        }
    }

    /// `if (x) function f() {}` is Annex B; the checker reports it as a block
    /// function, so it parses here as a declaration.
    fn statement_or_function(&mut self) -> R<StmtId> {
        self.statement()
    }

    fn paren_expression(&mut self) -> R<ExprId> {
        self.expect(Kind::LParen)?;
        let expr = self.with_in(Self::expression)?;
        self.expect(Kind::RParen)?;
        Ok(expr)
    }

    fn for_statement(&mut self) -> R<StmtId> {
        let start = self.tok.start;
        self.bump()?;
        let is_await = if self.at_word("await") {
            if !self.in_async && !(self.ast.is_module && self.fn_depth == 0) {
                return Err(self.unexpected());
            }
            self.bump()?;
            true
        } else {
            false
        };
        self.expect(Kind::LParen)?;

        let init = if self.at(Kind::Semi) {
            None
        } else {
            let init_start = self.tok.start;
            let saved = std::mem::replace(&mut self.allow_in, false);
            let init = if self.at(Kind::Var) || self.at(Kind::Const) || (self.at_word("let") && self.let_declaration_follows()) {
                let kind = self.var_kind();
                let decls = kind.and_then(|kind| self.declarators().map(|d| (kind, d)));
                decls.map(|(kind, decls)| self.stmt(Stmt::Var(kind, decls), init_start))
            } else {
                self.expression().map(|e| self.stmt(Stmt::Expr(e), init_start))
            };
            self.allow_in = saved;
            Some(init?)
        };

        if let Some(left) = init {
            let of = self.at_word("of");
            if of || self.at(Kind::In) {
                self.bump()?;
                let right = if of { self.with_in(Self::assign)? } else { self.with_in(Self::expression)? };
                self.expect(Kind::RParen)?;
                let body = self.statement()?;
                let stmt = if of { Stmt::ForOf { left, right, body, is_await } } else { Stmt::ForIn { left, right, body } };
                return Ok(self.stmt(stmt, start));
            }
        }
        if is_await {
            return Err(self.unexpected());
        }
        self.expect(Kind::Semi)?;
        let test = if self.at(Kind::Semi) { None } else { Some(self.with_in(Self::expression)?) };
        self.expect(Kind::Semi)?;
        let update = if self.at(Kind::RParen) { None } else { Some(self.with_in(Self::expression)?) };
        self.expect(Kind::RParen)?;
        let body = self.statement()?;
        let index = u32::try_from(self.ast.fors.len()).expect("under 4G loops");
        self.ast.fors.push(For { init, test, update, body });
        Ok(self.stmt(Stmt::For(index), start))
    }

    fn try_statement(&mut self) -> R<StmtId> {
        let start = self.tok.start;
        self.bump()?;
        let block = self.block_body()?;
        let (mut param, mut handler, mut finalizer) = (None, None, None);
        if self.eat(Kind::Catch)? {
            if self.eat(Kind::LParen)? {
                param = Some(self.binding_target()?);
                self.expect(Kind::RParen)?;
            }
            handler = Some(self.block_body()?);
        }
        if self.eat(Kind::Finally)? {
            finalizer = Some(self.block_body()?);
        }
        if handler.is_none() && finalizer.is_none() {
            return Err(self.unexpected());
        }
        let index = u32::try_from(self.ast.tries.len()).expect("under 4G try statements");
        self.ast.tries.push(Try { block, param, handler, finalizer });
        Ok(self.stmt(Stmt::Try(index), start))
    }

    fn switch_statement(&mut self) -> R<StmtId> {
        let start = self.tok.start;
        self.bump()?;
        let disc = self.paren_expression()?;
        self.expect(Kind::LBrace)?;
        let mut cases = Vec::new();
        while !self.eat(Kind::RBrace)? {
            let test = if self.eat(Kind::Default)? {
                None
            } else {
                self.expect(Kind::Case)?;
                Some(self.with_in(Self::expression)?)
            };
            self.expect(Kind::Colon)?;
            let base = self.stmt_stack.len();
            while !matches!(self.tok.kind, Kind::Case | Kind::Default | Kind::RBrace) {
                let item = self.statement_list_item(false)?;
                self.stmt_stack.push(item);
            }
            let body = self.stmts_from(base);
            cases.push(Case { test, body });
        }
        let cases = self.ast.push_cases(&cases);
        Ok(self.stmt(Stmt::Switch(disc, cases), start))
    }

    // ----- modules -----

    fn module_source(&mut self) -> R<Span> {
        let tok = self.expect(Kind::Str)?;
        if self.at(Kind::With) || (self.at_word("assert") && !self.tok.newline_before) {
            return Err(self.refuse("import attribute", self.tok.start, self.tok.end));
        }
        Ok(tok.span())
    }

    /// `name` or `name as local` inside braces; `as` names may be strings.
    fn specifier_list(&mut self, kind: SpecifierKind) -> R<Vec<Specifier>> {
        self.expect(Kind::LBrace)?;
        let mut specifiers = Vec::new();
        while !self.eat(Kind::RBrace)? {
            if !self.tok.kind.is_word() && !self.at(Kind::Str) {
                return Err(self.unexpected());
            }
            let imported = self.bump()?.span();
            let local = if self.at_word("as") {
                self.bump()?;
                if !self.tok.kind.is_word() && !self.at(Kind::Str) {
                    return Err(self.unexpected());
                }
                self.bump()?.span()
            } else {
                imported
            };
            specifiers.push(Specifier { kind, imported, local });
            if !self.at(Kind::RBrace) {
                self.expect(Kind::Comma)?;
            }
        }
        Ok(specifiers)
    }

    fn import_declaration(&mut self) -> R<StmtId> {
        let start = self.tok.start;
        self.bump()?;
        let mut specifiers = Vec::new();
        if !self.at(Kind::Str) {
            if self.at(Kind::Ident) {
                let local = self.bump()?.span();
                specifiers.push(Specifier { kind: SpecifierKind::Default, imported: local, local });
                self.eat(Kind::Comma)?;
            }
            if self.at(Kind::Star) {
                self.bump()?;
                if !self.at_word("as") {
                    return Err(self.unexpected());
                }
                self.bump()?;
                let local = self.expect(Kind::Ident)?.span();
                specifiers.push(Specifier { kind: SpecifierKind::Namespace, imported: local, local });
            } else if self.at(Kind::LBrace) {
                specifiers.extend(self.specifier_list(SpecifierKind::Named)?);
            }
            if !self.at_word("from") {
                return Err(self.unexpected());
            }
            self.bump()?;
        }
        let source = self.module_source()?;
        self.semicolon()?;
        let specifiers = self.ast.push_specifiers(&specifiers);
        Ok(self.stmt(Stmt::Import { specifiers, source }, start))
    }

    fn export_declaration(&mut self) -> R<StmtId> {
        let start = self.tok.start;
        self.bump()?;
        match self.tok.kind {
            Kind::Default => {
                self.bump()?;
                if self.at(Kind::Function) || (self.at_word("async") && self.async_function_follows()) {
                    let is_async = self.at_word("async");
                    if is_async {
                        self.bump()?;
                    }
                    let f = self.function(is_async, false)?;
                    return Ok(self.stmt(Stmt::ExportDefaultFn(f), start));
                }
                if self.at(Kind::Class) {
                    return Err(self.refuse("class", self.tok.start, self.tok.end));
                }
                let expr = self.assign()?;
                self.semicolon()?;
                Ok(self.stmt(Stmt::ExportDefaultExpr(expr), start))
            }
            Kind::Star => {
                self.bump()?;
                let exported = if self.at_word("as") {
                    self.bump()?;
                    if !self.tok.kind.is_word() && !self.at(Kind::Str) {
                        return Err(self.unexpected());
                    }
                    Some(self.bump()?.span())
                } else {
                    None
                };
                if !self.at_word("from") {
                    return Err(self.unexpected());
                }
                self.bump()?;
                let source = self.module_source()?;
                self.semicolon()?;
                Ok(self.stmt(Stmt::ExportAll { exported, source }, start))
            }
            Kind::LBrace => {
                let specifiers = self.specifier_list(SpecifierKind::Named)?;
                let source = if self.at_word("from") {
                    self.bump()?;
                    Some(self.module_source()?)
                } else {
                    None
                };
                self.semicolon()?;
                let specifiers = self.ast.push_specifiers(&specifiers);
                Ok(self.stmt(Stmt::ExportNamed { specifiers, source }, start))
            }
            _ => {
                let decl = self.statement_list_item(false)?;
                if !matches!(self.ast.stmt(decl), Stmt::Var(..) | Stmt::FnDecl(_)) {
                    return Err(self.fail(Diagnostic::new("export needs a declaration", start, self.prev_end)));
                }
                Ok(self.stmt(Stmt::ExportDecl(decl), start))
            }
        }
    }

    // ----- functions -----

    /// From `function` on: name, parameters and body. `is_async` means the
    /// caller already took `async`.
    fn function(&mut self, is_async: bool, needs_name: bool) -> R<FnId> {
        let start = if is_async { self.prev_end - 5 } else { self.tok.start };
        self.expect(Kind::Function)?;
        if self.at(Kind::Star) {
            return Err(self.refuse("generator", self.tok.start, self.tok.end));
        }
        let name = if self.at(Kind::Ident) {
            Some(self.bump()?.span())
        } else if needs_name {
            return Err(self.unexpected());
        } else {
            None
        };
        self.function_rest(start, name, is_async)
    }

    /// Parameters and a block body, for functions and methods.
    fn function_rest(&mut self, start: u32, name: Option<Span>, is_async: bool) -> R<FnId> {
        let saved_async = std::mem::replace(&mut self.in_async, is_async);
        self.fn_depth += 1;
        let out = self.with_in(|p| {
            p.expect(Kind::LParen)?;
            let base = p.expr_stack.len();
            while !p.eat(Kind::RParen)? {
                let param = p.binding_element()?;
                p.expr_stack.push(param);
                if !p.at(Kind::RParen) {
                    p.expect(Kind::Comma)?;
                }
            }
            let params = p.exprs_from(base);
            let body = p.block_body()?;
            Ok((params, body))
        });
        self.fn_depth -= 1;
        self.in_async = saved_async;
        let (params, body) = out?;
        let span = self.span_from(start);
        Ok(self.ast.add_fn(Function { name, params, body: FnBody::Block(body), is_async, is_arrow: false }, span))
    }

    /// `=>` and the body, once the parameters are known.
    fn arrow_body(&mut self, start: u32, params: List<ExprId>, is_async: bool) -> R<ExprId> {
        if self.tok.newline_before {
            return Err(self.fail(Diagnostic::new("a line break before =>", self.tok.start, self.tok.end)));
        }
        self.expect(Kind::Arrow)?;
        let saved_async = std::mem::replace(&mut self.in_async, is_async);
        self.fn_depth += 1;
        let body = if self.at(Kind::LBrace) { self.with_in(Self::block_body).map(FnBody::Block) } else { self.assign().map(FnBody::Expr) };
        self.fn_depth -= 1;
        self.in_async = saved_async;
        let body = body?;
        let span = self.span_from(start);
        let f = self.ast.add_fn(Function { name: None, params, body, is_async, is_arrow: true }, span);
        Ok(self.ast.add_expr(Expr::Arrow(f), span))
    }

    /// What a parenthesized expression held, as a parameter list.
    fn params_from(&mut self, expr: ExprId) -> List<ExprId> {
        match self.ast.expr(expr) {
            Expr::Seq(items) => items,
            _ => self.ast.push_exprs(&[expr]),
        }
    }

    // ----- expressions -----

    fn expression(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        let first = self.assign()?;
        if !self.at(Kind::Comma) {
            return Ok(first);
        }
        let base = self.expr_stack.len();
        self.expr_stack.push(first);
        while self.eat(Kind::Comma)? {
            let item = self.assign()?;
            self.expr_stack.push(item);
        }
        let list = self.exprs_from(base);
        Ok(self.expr(Expr::Seq(list), start))
    }

    fn assign(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        if self.at(Kind::Yield) {
            return Err(self.refuse("generator", self.tok.start, self.tok.end));
        }
        let lhs = self.conditional()?;
        if self.at(Kind::Arrow) {
            // `x => ...`: a lone name before `=>`, found after the fact, so no
            // expression pays a lookahead to rule it out.
            if let Expr::Ident(name) = self.ast.expr(lhs)
                && name.start == start
                && name.end == self.prev_end
                && !self.tok.newline_before
            {
                let params = self.ast.push_exprs(&[lhs]);
                return self.arrow_body(start, params, false);
            }
            if let Some((paren, end)) = self.paren
                && paren == lhs
                && end == self.prev_end
            {
                let params = self.params_from(lhs);
                return self.arrow_body(start, params, false);
            }
            if let Some((call, end)) = self.async_call
                && call == lhs
                && end == self.prev_end
                && let Expr::Call { args, .. } = self.ast.expr(lhs)
            {
                return self.arrow_body(start, args, true);
            }
            return Err(self.unexpected());
        }
        if let Some(op) = assign_op(self.tok.kind) {
            self.bump()?;
            let rhs = self.assign()?;
            return Ok(self.expr(Expr::Assign(op, lhs, rhs), start));
        }
        Ok(lhs)
    }

    fn conditional(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        let test = self.binary()?;
        if !self.eat(Kind::Question)? {
            return Ok(test);
        }
        let cons = self.with_in(Self::assign)?;
        self.expect(Kind::Colon)?;
        let alt = self.assign()?;
        Ok(self.expr(Expr::Cond(test, cons, alt), start))
    }

    /// Precedence climbing with the recursion unrolled onto `op_stack`: an
    /// operator arriving after a waiting one extends the waiting one's right
    /// side when it binds tighter, or when both are the right-associative
    /// `**`; otherwise the waiting one folds first. Nodes come out in the
    /// order the recursive form made them, inner first.
    fn binary(&mut self) -> R<ExprId> {
        let base = self.op_stack.len();
        let mut start = self.tok.start;
        let mut left = self.unary()?;
        loop {
            let op = bin_op(self.tok.kind).filter(|&op| op != BinaryOp::In || self.allow_in);
            while let Some(&(waiting, waiting_left, waiting_start)) = self.op_stack[base..].last() {
                if let Some(op) = op
                    && (op.precedence() > waiting.precedence() || (op == BinaryOp::Exp && waiting == BinaryOp::Exp))
                {
                    break;
                }
                self.op_stack.pop();
                left = self.expr(Expr::Binary(waiting, waiting_left, left), waiting_start);
                start = waiting_start;
            }
            let Some(op) = op else { break };
            self.bump()?;
            self.op_stack.push((op, left, start));
            start = self.tok.start;
            left = self.unary()?;
        }
        Ok(left)
    }

    fn unary(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        let op = match self.tok.kind {
            Kind::Minus => Some(UnaryOp::Minus),
            Kind::Plus => Some(UnaryOp::Plus),
            Kind::Bang => Some(UnaryOp::Not),
            Kind::Tilde => Some(UnaryOp::BitNot),
            Kind::Typeof => Some(UnaryOp::Typeof),
            Kind::Void => Some(UnaryOp::Void),
            Kind::Delete => Some(UnaryOp::Delete),
            _ => None,
        };
        if let Some(op) = op {
            self.bump()?;
            let arg = self.unary()?;
            return Ok(self.expr(Expr::Unary(op, arg), start));
        }
        if matches!(self.tok.kind, Kind::PlusPlus | Kind::MinusMinus) {
            let op = if self.bump()?.kind == Kind::PlusPlus { UpdateOp::Increment } else { UpdateOp::Decrement };
            let arg = self.unary()?;
            return Ok(self.expr(Expr::Update { op, prefix: true, arg }, start));
        }
        if self.at_word("await") && (self.in_async || (self.ast.is_module && self.fn_depth == 0)) {
            self.bump()?;
            let arg = self.unary()?;
            return Ok(self.expr(Expr::Await(arg), start));
        }
        let arg = self.left_hand_side()?;
        if matches!(self.tok.kind, Kind::PlusPlus | Kind::MinusMinus) && !self.tok.newline_before {
            let op = if self.bump()?.kind == Kind::PlusPlus { UpdateOp::Increment } else { UpdateOp::Decrement };
            return Ok(self.expr(Expr::Update { op, prefix: false, arg }, start));
        }
        Ok(arg)
    }

    fn arguments(&mut self) -> R<List<ExprId>> {
        self.with_in(|p| {
            p.expect(Kind::LParen)?;
            let base = p.expr_stack.len();
            while !p.eat(Kind::RParen)? {
                let start = p.tok.start;
                let arg = if p.eat(Kind::Ellipsis)? {
                    let inner = p.assign()?;
                    p.expr(Expr::Spread(inner), start)
                } else {
                    p.assign()?
                };
                p.expr_stack.push(arg);
                if !p.at(Kind::RParen) {
                    p.expect(Kind::Comma)?;
                }
            }
            Ok(p.exprs_from(base))
        })
    }

    /// A property name after `.` or `?.`: any word, keywords included.
    fn member_name(&mut self) -> R<Span> {
        if self.at(Kind::Private) {
            return Err(self.refuse("#private", self.tok.start, self.tok.end));
        }
        if !self.tok.kind.is_word() {
            return Err(self.unexpected());
        }
        Ok(self.bump()?.span())
    }

    fn left_hand_side(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        let mut expr = if self.at(Kind::New) { self.new_expression()? } else { self.primary()? };
        let mut chained = false;
        loop {
            match self.tok.kind {
                Kind::Dot => {
                    self.bump()?;
                    let prop = self.member_name()?;
                    expr = self.expr(Expr::Member { obj: expr, prop, optional: false }, start);
                }
                Kind::QuestionDot => {
                    self.bump()?;
                    chained = true;
                    expr = match self.tok.kind {
                        Kind::LParen => {
                            let args = self.arguments()?;
                            self.expr(Expr::Call { callee: expr, args, optional: true }, start)
                        }
                        Kind::LBracket => {
                            self.bump()?;
                            let prop = self.with_in(Self::expression)?;
                            self.expect(Kind::RBracket)?;
                            self.expr(Expr::Index { obj: expr, prop, optional: true }, start)
                        }
                        _ => {
                            let prop = self.member_name()?;
                            self.expr(Expr::Member { obj: expr, prop, optional: true }, start)
                        }
                    };
                }
                Kind::LBracket => {
                    self.bump()?;
                    let prop = self.with_in(Self::expression)?;
                    self.expect(Kind::RBracket)?;
                    expr = self.expr(Expr::Index { obj: expr, prop, optional: false }, start);
                }
                Kind::LParen => {
                    let is_async_call = matches!(self.ast.expr(expr), Expr::Ident(s) if s.text(self.source) == "async") && !self.tok.newline_before;
                    let args = self.arguments()?;
                    expr = self.expr(Expr::Call { callee: expr, args, optional: false }, start);
                    if is_async_call {
                        self.async_call = Some((expr, self.prev_end));
                    }
                }
                Kind::Template | Kind::TemplateHead => {
                    if chained {
                        return Err(self.fail(Diagnostic::new("a tagged template in an optional chain", self.tok.start, self.tok.end)));
                    }
                    let (quasis, exprs) = self.template_parts()?;
                    expr = self.expr(Expr::Tagged { tag: expr, quasis, exprs }, start);
                }
                _ => break,
            }
        }
        if chained {
            expr = self.expr(Expr::Chain(expr), start);
        }
        Ok(expr)
    }

    /// `new X(args)`, `new X`, `new new X()()`, `new.target`. The callee is
    /// a member expression: calls are not part of it.
    fn new_expression(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        self.bump()?;
        if self.eat(Kind::Dot)? {
            if !self.at_word("target") {
                return Err(self.unexpected());
            }
            self.bump()?;
            return Ok(self.expr(Expr::NewTarget, start));
        }
        let mut callee = if self.at(Kind::New) { self.new_expression()? } else { self.primary()? };
        loop {
            match self.tok.kind {
                Kind::Dot => {
                    self.bump()?;
                    let prop = self.member_name()?;
                    callee = self.expr(Expr::Member { obj: callee, prop, optional: false }, start + 4);
                }
                Kind::LBracket => {
                    self.bump()?;
                    let prop = self.with_in(Self::expression)?;
                    self.expect(Kind::RBracket)?;
                    callee = self.expr(Expr::Index { obj: callee, prop, optional: false }, start + 4);
                }
                Kind::QuestionDot => return Err(self.fail(Diagnostic::new("an optional chain in a `new` callee", self.tok.start, self.tok.end))),
                _ => break,
            }
        }
        let args = if self.at(Kind::LParen) { self.arguments()? } else { List::EMPTY };
        Ok(self.expr(Expr::New { callee, args }, start))
    }

    /// The raw text of each quasi, and the substitutions between them.
    fn template_parts(&mut self) -> R<(List<Span>, List<ExprId>)> {
        let quasi_base = self.quasi_stack.len();
        let base = self.expr_stack.len();
        let head = self.tok;
        if head.kind == Kind::Template {
            self.quasi_stack.push(Span::new(head.start + 1, head.end - 1));
            self.bump()?;
        } else {
            self.quasi_stack.push(Span::new(head.start + 1, head.end - 2));
            self.bump()?;
            loop {
                let expr = self.with_in(Self::expression)?;
                self.expr_stack.push(expr);
                if !self.at(Kind::RBrace) {
                    return Err(self.unexpected());
                }
                self.tok = self.lexer.rescan_template_continuation(self.tok);
                self.check_lexer()?;
                let part = self.tok;
                let tail = part.kind == Kind::TemplateTail;
                self.quasi_stack.push(Span::new(part.start + 1, part.end - if tail { 1 } else { 2 }));
                self.bump()?;
                if tail {
                    break;
                }
            }
        }
        let quasis = self.ast.push_spans(&self.quasi_stack[quasi_base..]);
        self.quasi_stack.truncate(quasi_base);
        Ok((quasis, self.exprs_from(base)))
    }

    fn primary(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        let tok = self.tok;
        match tok.kind {
            Kind::Ident => {
                if self.spells(tok, "async") {
                    let next = self.peek();
                    if next.kind == Kind::Function && !next.newline_before {
                        self.bump()?;
                        let f = self.function(true, false)?;
                        return Ok(self.expr(Expr::Fn(f), start));
                    }
                    if next.kind == Kind::Ident && !next.newline_before {
                        // `async x => ...`
                        self.bump()?;
                        let param_tok = self.bump()?;
                        let param = self.ast.add_expr(Expr::Ident(param_tok.span()), param_tok.span());
                        let params = self.ast.push_exprs(&[param]);
                        return self.arrow_body(start, params, true);
                    }
                }
                self.bump()?;
                Ok(self.expr(Expr::Ident(tok.span()), start))
            }
            Kind::This => self.leaf(Expr::This),
            Kind::Null => self.leaf(Expr::Null),
            Kind::True => self.leaf(Expr::Bool(true)),
            Kind::False => self.leaf(Expr::Bool(false)),
            Kind::Num => self.leaf(Expr::Num(tok.span())),
            Kind::BigInt => self.leaf(Expr::BigInt(tok.span())),
            Kind::Str => self.leaf(Expr::Str(tok.span())),
            Kind::Slash | Kind::SlashEq => {
                self.tok = self.lexer.rescan_regex(tok);
                self.check_lexer()?;
                let regex = self.tok;
                self.leaf(Expr::Regex(regex.span()))
            }
            Kind::Template | Kind::TemplateHead => {
                let (quasis, exprs) = self.template_parts()?;
                Ok(self.expr(Expr::Template { quasis, exprs }, start))
            }
            Kind::LBracket => self.array_literal(),
            Kind::LBrace => self.object_literal(),
            Kind::LParen => self.parenthesized(),
            Kind::Function => {
                let f = self.function(false, false)?;
                Ok(self.expr(Expr::Fn(f), start))
            }
            Kind::Import => {
                self.bump()?;
                if self.eat(Kind::Dot)? {
                    if !self.at_word("meta") || !self.ast.is_module {
                        return Err(self.unexpected());
                    }
                    self.bump()?;
                    return Ok(self.expr(Expr::ImportMeta, start));
                }
                let args = self.arguments()?;
                let items = self.ast.exprs_of(args).to_vec();
                let [arg] = items.as_slice() else {
                    return Err(self.refuse("import() option", start, self.prev_end));
                };
                Ok(self.expr(Expr::ImportCall(*arg), start))
            }
            Kind::Class => Err(self.refuse("class", tok.start, tok.end)),
            Kind::Super => Err(self.refuse("super", tok.start, tok.end)),
            Kind::Private => Err(self.refuse("#private", tok.start, tok.end)),
            Kind::At => Err(self.refuse("decorator", tok.start, tok.end)),
            Kind::Yield => Err(self.refuse("generator", tok.start, tok.end)),
            _ => Err(self.unexpected()),
        }
    }

    fn leaf(&mut self, expr: Expr) -> R<ExprId> {
        let start = self.tok.start;
        self.bump()?;
        Ok(self.expr(expr, start))
    }

    /// `( ... )`: an expression in parentheses, or an arrow's parameter list,
    /// which only `=>` after it tells apart.
    fn parenthesized(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        self.bump()?;
        let inner = self.with_in(|p| {
            let base = p.expr_stack.len();
            let mut params_only = false;
            while !p.at(Kind::RParen) {
                let item_start = p.tok.start;
                if p.eat(Kind::Ellipsis)? {
                    let target = p.binding_target()?;
                    let spread = p.expr(Expr::Spread(target), item_start);
                    p.expr_stack.push(spread);
                    params_only = true;
                    break;
                }
                let item = p.assign()?;
                p.expr_stack.push(item);
                if !p.eat(Kind::Comma)? {
                    break;
                }
                // `(a, b,) => 1` is legal only as parameters.
                if p.at(Kind::RParen) {
                    params_only = true;
                }
            }
            p.expect(Kind::RParen)?;
            if p.expr_stack.len() == base {
                params_only = true;
            }
            Ok((base, params_only))
        })?;
        let (base, params_only) = inner;
        let id = if self.expr_stack.len() == base + 1 && !params_only {
            self.expr_stack.pop().expect("one item")
        } else {
            let list = self.exprs_from(base);
            self.expr(Expr::Seq(list), start)
        };
        if params_only && !self.at(Kind::Arrow) {
            return Err(self.unexpected());
        }
        self.paren = Some((id, self.prev_end));
        Ok(id)
    }

    fn array_literal(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        self.bump()?;
        let items = self.with_in(|p| {
            let base = p.expr_stack.len();
            while !p.at(Kind::RBracket) {
                let item_start = p.tok.start;
                if p.at(Kind::Comma) {
                    p.bump()?;
                    let hole = p.expr(Expr::Hole, item_start);
                    p.expr_stack.push(hole);
                    continue;
                }
                let item = if p.eat(Kind::Ellipsis)? {
                    let inner = p.assign()?;
                    p.expr(Expr::Spread(inner), item_start)
                } else {
                    p.assign()?
                };
                p.expr_stack.push(item);
                if !p.at(Kind::RBracket) {
                    p.expect(Kind::Comma)?;
                }
            }
            p.bump()?;
            Ok(base)
        })?;
        let list = self.exprs_from(items);
        Ok(self.expr(Expr::Array(list), start))
    }

    fn property_key(&mut self) -> R<PropKey> {
        let tok = self.tok;
        match tok.kind {
            Kind::Str => {
                self.bump()?;
                Ok(PropKey::Str(tok.span()))
            }
            Kind::Num | Kind::BigInt => {
                self.bump()?;
                Ok(PropKey::Num(tok.span()))
            }
            Kind::LBracket => {
                self.bump()?;
                let key = self.with_in(Self::assign)?;
                self.expect(Kind::RBracket)?;
                Ok(PropKey::Computed(key))
            }
            Kind::Private => Err(self.refuse("#private", tok.start, tok.end)),
            kind if kind.is_word() => {
                self.bump()?;
                Ok(PropKey::Ident(tok.span()))
            }
            _ => Err(self.unexpected()),
        }
    }

    fn object_literal(&mut self) -> R<ExprId> {
        let start = self.tok.start;
        self.bump()?;
        let props = self.with_in(|p| {
            let base = p.prop_stack.len();
            while !p.eat(Kind::RBrace)? {
                let prop = p.property()?;
                p.prop_stack.push(prop);
                if !p.at(Kind::RBrace) {
                    p.expect(Kind::Comma)?;
                }
            }
            Ok(base)
        })?;
        let list = self.ast.push_props(&self.prop_stack[props..]);
        self.prop_stack.truncate(props);
        Ok(self.expr(Expr::Object(list), start))
    }

    fn property(&mut self) -> R<Prop> {
        let start = self.tok.start;
        if self.eat(Kind::Ellipsis)? {
            let value = self.assign()?;
            let value = self.expr(Expr::Spread(value), start);
            return Ok(Prop { kind: PropKind::Spread, key: PropKey::Ident(Span::default()), value });
        }
        if self.at(Kind::Star) {
            return Err(self.refuse("generator", self.tok.start, self.tok.end));
        }
        // `get x() {}`, `set x(v) {}` and `async x() {}`: a word, then a key.
        let mut is_async = false;
        let mut is_get = false;
        if self.at(Kind::Ident) && matches!(self.text(self.tok), "get" | "set" | "async") {
            let next = self.peek();
            let key_follows = !next.newline_before || self.text(self.tok) != "async";
            let key_follows = key_follows && !matches!(next.kind, Kind::LParen | Kind::Comma | Kind::Colon | Kind::RBrace | Kind::Eq);
            if key_follows {
                match self.text(self.tok) {
                    "set" => return Err(self.refuse("getter or setter", self.tok.start, next.end)),
                    "get" => {
                        self.bump()?;
                        is_get = true;
                    }
                    _ => {
                        self.bump()?;
                        if self.at(Kind::Star) {
                            return Err(self.refuse("generator", self.tok.start, self.tok.end));
                        }
                        is_async = true;
                    }
                }
            }
        }
        let key_tok = self.tok;
        let key = self.property_key()?;
        if self.at(Kind::LParen) {
            let f = self.function_rest(start, None, is_async)?;
            let value = self.expr(Expr::Fn(f), start);
            return Ok(Prop { kind: if is_get { PropKind::Get } else { PropKind::Method }, key, value });
        }
        if is_async || is_get {
            return Err(self.unexpected());
        }
        if self.eat(Kind::Colon)? {
            let value = self.assign()?;
            return Ok(Prop { kind: PropKind::Init, key, value });
        }
        // Shorthand: `{ a }`, or `{ a = 1 }` as a pattern.
        let PropKey::Ident(name) = key else { return Err(self.unexpected()) };
        if key_tok.kind != Kind::Ident {
            return Err(self.fail(Diagnostic::new("a reserved word as a shorthand property", key_tok.start, key_tok.end)));
        }
        let ident = self.ast.add_expr(Expr::Ident(name), name);
        let value = if self.eat(Kind::Eq)? {
            let default = self.assign()?;
            self.expr(Expr::Assign(AssignOp::Assign, ident, default), start)
        } else {
            ident
        };
        Ok(Prop { kind: PropKind::Shorthand, key, value })
    }
}
