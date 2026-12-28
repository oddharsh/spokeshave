//! The JS syntax tree for the site's dialect.
//!
//! Every node lives in a typed table on [`Ast`] and refers to its children by
//! `u32` id, so the tree needs no allocator crate and no lifetimes, and every
//! node has an id that analysis can key side tables by (design.md, "AST").
//! Child lists are ranges into shared pools, pushed in one piece once a list
//! is complete.
//!
//! Names and literals hold the span of their source text and no decoded
//! value: the site's scripts are nearly all ASCII without escapes, so a span
//! is the value, and the few that need decoding get it on demand.
//!
//! The dialect has no classes, generators, getters, setters, labels or `with`,
//! so the tree has no nodes for them; the parser refuses them.

use std::marker::PhantomData;

/// A byte range into the source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub const fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }

    /// The source text this span covers.
    pub fn text(self, source: &str) -> &str {
        &source[self.start as usize..self.end as usize]
    }
}

macro_rules! id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u32);
        impl $name {
            pub const fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}
id!(ExprId);
id!(StmtId);
id!(FnId);

/// A run of `len` items starting at `start` in one of [`Ast`]'s pools.
pub struct List<T> {
    pub start: u32,
    pub len: u32,
    marker: PhantomData<T>,
}

impl<T> List<T> {
    pub const EMPTY: Self = Self { start: 0, len: 0, marker: PhantomData };

    pub const fn new(start: u32, len: u32) -> Self {
        Self { start, len, marker: PhantomData }
    }

    pub const fn is_empty(self) -> bool {
        self.len == 0
    }

    fn range(self) -> std::ops::Range<usize> {
        self.start as usize..(self.start + self.len) as usize
    }
}

// Derives would demand `T: Copy`; a List is two integers whatever it names.
impl<T> Clone for List<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for List<T> {}
impl<T> Default for List<T> {
    fn default() -> Self {
        Self::EMPTY
    }
}
impl<T> PartialEq for List<T> {
    fn eq(&self, other: &Self) -> bool {
        self.start == other.start && self.len == other.len
    }
}
impl<T> Eq for List<T> {}
impl<T> std::fmt::Debug for List<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "List({}..+{})", self.start, self.len)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Minus,
    Plus,
    Not,
    BitNot,
    Typeof,
    Void,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateOp {
    Increment,
    Decrement,
}

/// Binary and logical operators, one enum because they print and bind alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Eq,
    NotEq,
    StrictEq,
    StrictNotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Shl,
    Shr,
    UShr,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Exp,
    BitOr,
    BitXor,
    BitAnd,
    In,
    Instanceof,
    And,
    Or,
    Nullish,
}

impl BinaryOp {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Eq => "==",
            Self::NotEq => "!=",
            Self::StrictEq => "===",
            Self::StrictNotEq => "!==",
            Self::Lt => "<",
            Self::LtEq => "<=",
            Self::Gt => ">",
            Self::GtEq => ">=",
            Self::Shl => "<<",
            Self::Shr => ">>",
            Self::UShr => ">>>",
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Rem => "%",
            Self::Exp => "**",
            Self::BitOr => "|",
            Self::BitXor => "^",
            Self::BitAnd => "&",
            Self::In => "in",
            Self::Instanceof => "instanceof",
            Self::And => "&&",
            Self::Or => "||",
            Self::Nullish => "??",
        }
    }

    /// Binding power, higher binds tighter. `??` sits with `||`; mixing them
    /// unparenthesized is a syntax error the printer guards separately.
    pub const fn precedence(self) -> u8 {
        match self {
            Self::Nullish | Self::Or => 4,
            Self::And => 5,
            Self::BitOr => 6,
            Self::BitXor => 7,
            Self::BitAnd => 8,
            Self::Eq | Self::NotEq | Self::StrictEq | Self::StrictNotEq => 9,
            Self::Lt | Self::LtEq | Self::Gt | Self::GtEq | Self::In | Self::Instanceof => 10,
            Self::Shl | Self::Shr | Self::UShr => 11,
            Self::Add | Self::Sub => 12,
            Self::Mul | Self::Div | Self::Rem => 13,
            Self::Exp => 14,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Exp,
    Shl,
    Shr,
    UShr,
    BitOr,
    BitXor,
    BitAnd,
    And,
    Or,
    Nullish,
}

impl AssignOp {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Assign => "=",
            Self::Add => "+=",
            Self::Sub => "-=",
            Self::Mul => "*=",
            Self::Div => "/=",
            Self::Rem => "%=",
            Self::Exp => "**=",
            Self::Shl => "<<=",
            Self::Shr => ">>=",
            Self::UShr => ">>>=",
            Self::BitOr => "|=",
            Self::BitXor => "^=",
            Self::BitAnd => "&=",
            Self::And => "&&=",
            Self::Or => "||=",
            Self::Nullish => "??=",
        }
    }
}

/// An expression. Destructuring patterns are expressions too (an `Array`,
/// `Object`, `Assign` for a default, `Spread` for a rest), the way the
/// grammar's cover rules read them; a pattern's position says it binds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Expr {
    Ident(Span),
    This,
    Null,
    Bool(bool),
    /// Numbers, bigints, strings and regexes keep their source text.
    Num(Span),
    BigInt(Span),
    Str(Span),
    Regex(Span),
    /// `quasis` are the raw text between substitutions: one more than `exprs`.
    Template {
        quasis: List<Span>,
        exprs: List<ExprId>,
    },
    Tagged {
        tag: ExprId,
        quasis: List<Span>,
        exprs: List<ExprId>,
    },
    Array(List<ExprId>),
    /// An elision in an array literal or pattern: `[, a]`.
    Hole,
    Object(List<Prop>),
    Fn(FnId),
    Arrow(FnId),
    Unary(UnaryOp, ExprId),
    Update {
        op: UpdateOp,
        prefix: bool,
        arg: ExprId,
    },
    Binary(BinaryOp, ExprId, ExprId),
    Assign(AssignOp, ExprId, ExprId),
    Cond(ExprId, ExprId, ExprId),
    Call {
        callee: ExprId,
        args: List<ExprId>,
        optional: bool,
    },
    New {
        callee: ExprId,
        args: List<ExprId>,
    },
    Member {
        obj: ExprId,
        prop: Span,
        optional: bool,
    },
    Index {
        obj: ExprId,
        prop: ExprId,
        optional: bool,
    },
    /// The end of an optional chain: `a?.b.c` is one chain, and parentheses
    /// end it, so `(a?.b).c` is a member of a chain.
    Chain(ExprId),
    Seq(List<ExprId>),
    Spread(ExprId),
    Await(ExprId),
    /// `import(x)`.
    ImportCall(ExprId),
    ImportMeta,
    NewTarget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKey {
    Ident(Span),
    Str(Span),
    Num(Span),
    Computed(ExprId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    /// `key: value`
    Init,
    /// `key`, or `key = default` in a pattern, where `value` is an `Assign`.
    Shorthand,
    /// `key() {}`, where `value` is an `Expr::Fn`.
    Method,
    /// `get key() {}`, where `value` is an `Expr::Fn`.
    Get,
    /// `...value`
    Spread,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prop {
    pub kind: PropKind,
    /// Unused for `Spread`.
    pub key: PropKey,
    pub value: ExprId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FnBody {
    Block(List<StmtId>),
    /// An arrow's expression body.
    Expr(ExprId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Function {
    pub name: Option<Span>,
    /// Patterns, the last possibly a `Spread` for a rest parameter.
    pub params: List<ExprId>,
    pub body: FnBody,
    pub is_async: bool,
    pub is_arrow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarKind {
    Var,
    Let,
    Const,
}

impl VarKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Var => "var",
            Self::Let => "let",
            Self::Const => "const",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declarator {
    pub target: ExprId,
    pub init: Option<ExprId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Case {
    /// `None` for `default:`.
    pub test: Option<ExprId>,
    pub body: List<StmtId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecifierKind {
    /// `import x from` / `export default`
    Default,
    /// `import * as x from` / `export * as x from`
    Namespace,
    /// `{ imported as local }`
    Named,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Specifier {
    pub kind: SpecifierKind,
    /// The name on the module's side: an identifier, or a string for
    /// `export { x as "y" }`. Equal to `local` when there's no `as`.
    pub imported: Span,
    pub local: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stmt {
    Expr(ExprId),
    Var(VarKind, List<Declarator>),
    FnDecl(FnId),
    Return(Option<ExprId>),
    If(ExprId, StmtId, Option<StmtId>),
    Block(List<StmtId>),
    Empty,
    Debugger,
    /// An index into [`Ast::fors`].
    For(u32),
    /// `left` is a `Var` with one declarator and no init, or an `Expr` target.
    ForIn {
        left: StmtId,
        right: ExprId,
        body: StmtId,
    },
    ForOf {
        left: StmtId,
        right: ExprId,
        body: StmtId,
        is_await: bool,
    },
    While(ExprId, StmtId),
    DoWhile(StmtId, ExprId),
    Break,
    Continue,
    Throw(ExprId),
    /// An index into [`Ast::tries`].
    Try(u32),
    Switch(ExprId, List<Case>),
    Import {
        specifiers: List<Specifier>,
        source: Span,
    },
    /// `export { a, b as c }`, with `source` for `export { a } from "m"`.
    ExportNamed {
        specifiers: List<Specifier>,
        source: Option<Span>,
    },
    /// `export var ...` / `export function ...`
    ExportDecl(StmtId),
    ExportDefaultExpr(ExprId),
    ExportDefaultFn(FnId),
    /// `export * from "m"` / `export * as x from "m"`
    ExportAll {
        exported: Option<Span>,
        source: Span,
    },
}

/// `for (init; test; update) body`. Rare and wide, so it lives beside [`Stmt`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct For {
    /// A `Var` or `Expr` statement.
    pub init: Option<StmtId>,
    pub test: Option<ExprId>,
    pub update: Option<ExprId>,
    pub body: StmtId,
}

/// `try {} catch (param) {} finally {}`, beside [`Stmt`] for the same reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Try {
    pub block: List<StmtId>,
    pub param: Option<ExprId>,
    pub handler: Option<List<StmtId>>,
    pub finalizer: Option<List<StmtId>>,
}

/// One parsed file.
#[derive(Clone, Debug, Default)]
pub struct Ast {
    pub exprs: Vec<Expr>,
    pub expr_spans: Vec<Span>,
    pub stmts: Vec<Stmt>,
    pub stmt_spans: Vec<Span>,
    pub fns: Vec<Function>,
    pub fn_spans: Vec<Span>,
    pub expr_pool: Vec<ExprId>,
    pub stmt_pool: Vec<StmtId>,
    pub span_pool: Vec<Span>,
    pub props: Vec<Prop>,
    pub declarators: Vec<Declarator>,
    pub cases: Vec<Case>,
    pub specifiers: Vec<Specifier>,
    pub fors: Vec<For>,
    pub tries: Vec<Try>,
    /// The program's top-level statements.
    pub body: List<StmtId>,
    /// Every comment's span, in source order, off the tree.
    pub comments: Vec<Span>,
    pub is_module: bool,
}

impl Ast {
    pub fn expr(&self, id: ExprId) -> Expr {
        self.exprs[id.index()]
    }

    pub fn expr_span(&self, id: ExprId) -> Span {
        self.expr_spans[id.index()]
    }

    pub fn stmt(&self, id: StmtId) -> Stmt {
        self.stmts[id.index()]
    }

    pub fn stmt_span(&self, id: StmtId) -> Span {
        self.stmt_spans[id.index()]
    }

    pub fn function(&self, id: FnId) -> &Function {
        &self.fns[id.index()]
    }

    pub fn add_expr(&mut self, expr: Expr, span: Span) -> ExprId {
        let id = ExprId(u32::try_from(self.exprs.len()).expect("under 4G nodes"));
        self.exprs.push(expr);
        self.expr_spans.push(span);
        id
    }

    pub fn add_stmt(&mut self, stmt: Stmt, span: Span) -> StmtId {
        let id = StmtId(u32::try_from(self.stmts.len()).expect("under 4G nodes"));
        self.stmts.push(stmt);
        self.stmt_spans.push(span);
        id
    }

    pub fn add_fn(&mut self, function: Function, span: Span) -> FnId {
        let id = FnId(u32::try_from(self.fns.len()).expect("under 4G nodes"));
        self.fns.push(function);
        self.fn_spans.push(span);
        id
    }

    /// Rewrite a node in place: the parser does this when a parenthesized
    /// expression turns out to be an arrow's parameters.
    pub fn set_expr(&mut self, id: ExprId, expr: Expr) {
        self.exprs[id.index()] = expr;
    }

    /// Rewrite a statement in place: the compressor folds `if (a) b;` into
    /// `a && b;` without touching the statement's parent.
    pub fn set_stmt(&mut self, id: StmtId, stmt: Stmt) {
        self.stmts[id.index()] = stmt;
    }
}

macro_rules! pool {
    ($push:ident, $get:ident, $field:ident, $ty:ty) => {
        impl Ast {
            pub fn $push(&mut self, items: &[$ty]) -> List<$ty> {
                let start = u32::try_from(self.$field.len()).expect("under 4G items");
                // Most lists hold 1 to 3 items, where `extend_from_slice` pays a
                // `memmove` call for a few bytes (2.9% of a parse, 2026-12-08).
                if items.len() <= 4 {
                    for &item in items {
                        self.$field.push(item);
                    }
                } else {
                    self.$field.extend_from_slice(items);
                }
                List::new(start, u32::try_from(items.len()).expect("under 4G items"))
            }

            pub fn $get(&self, list: List<$ty>) -> &[$ty] {
                &self.$field[list.range()]
            }
        }
    };
}
pool!(push_exprs, exprs_of, expr_pool, ExprId);
pool!(push_stmts, stmts_of, stmt_pool, StmtId);
pool!(push_spans, spans_of, span_pool, Span);
pool!(push_props, props_of, props, Prop);
pool!(push_declarators, declarators_of, declarators, Declarator);
pool!(push_cases, cases_of, cases, Case);
pool!(push_specifiers, specifiers_of, specifiers, Specifier);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_stay_small() {
        // Each table row is one of these; growth here multiplies across the tree.
        assert_eq!(std::mem::size_of::<Expr>(), 24);
        assert_eq!(std::mem::size_of::<Stmt>(), 24);
        assert_eq!(std::mem::size_of::<Span>(), 8);
    }
}
