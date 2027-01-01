use crate::ast::EffectKind;
use crate::span::Span;
use crate::types::{TypeId, Types};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ident<'ast> {
    pub name: &'ast str,
    pub span: Span,
    pub ty: TypeId,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Str<'ast>(pub &'ast str, pub Span, pub TypeId);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Eq,
    NotEq,
    Lt,
    Gt,
    LtEq,
    GtEq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeIdent<'ast> {
    pub name: &'ast str,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StructField<'ast> {
    pub ident: Ident<'ast>,
    pub ty: TypeId,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StructDef<'ast> {
    pub name: TypeIdent<'ast>,
    pub fields: &'ast [StructField<'ast>],
    pub span: Span,
    pub ty: TypeId,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FnDef<'ast> {
    pub name: Ident<'ast>,
    pub params: &'ast [Param<'ast>],
    pub ret: TypeId,
    pub body: &'ast Expr<'ast>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectDef<'ast> {
    pub name: Ident<'ast>,
    pub params: &'ast [Param<'ast>],
    pub ret: TypeId,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bind<'ast> {
    pub ident: Ident<'ast>,
    pub mutable: bool,
    pub expr: &'ast Expr<'ast>,
    pub span: Span,
    pub ty: TypeId,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Param<'ast> {
    pub ident: Ident<'ast>,
    pub ty: TypeId,
    pub span: Span,
}

#[derive(Debug)]
pub struct Program<'ast> {
    pub expr: &'ast Expr<'ast>,
    pub structs: &'ast [StructDef<'ast>],
    pub fns: &'ast [FnDef<'ast>],
    pub types: Types<'ast>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Num(pub f64, pub Span, pub TypeId);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct List<'ast> {
    pub exprs: &'ast [Expr<'ast>],
    pub span: Span,
    pub ty: TypeId,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Expr<'ast> {
    pub kind: ExprKind<'ast>,
    pub span: Span,
    pub ty: TypeId,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Handle<'ast> {
    pub kind: EffectKind,
    pub ident: Ident<'ast>,
    pub expr: &'ast Expr<'ast>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Assign<'ast> {
    pub ident: Ident<'ast>,
    pub expr: &'ast Expr<'ast>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stmt<'ast> {
    Bind(Bind<'ast>),
    Assign(Assign<'ast>),
    Handle(Handle<'ast>),
    Expr(&'ast Expr<'ast>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExprKind<'ast> {
    Number(Num),
    String(Str<'ast>),
    Bool(bool),
    Unit,
    List(List<'ast>),
    Ident(Ident<'ast>),
    Unary {
        op: UnaryOp,
        expr: &'ast Expr<'ast>,
    },
    Binary {
        op: BinaryOp,
        lhs: &'ast Expr<'ast>,
        rhs: &'ast Expr<'ast>,
        ty: TypeId,
    },
    StructAccess {
        expr: &'ast Expr<'ast>,
        ident: Ident<'ast>,
    },
    Lambda {
        params: &'ast [Param<'ast>],
        body: &'ast Expr<'ast>,
    },
    Seq {
        stmts: &'ast [Stmt<'ast>],
        expr: &'ast Expr<'ast>,
    },
    Struct {
        name: TypeIdent<'ast>,
        fields: &'ast [Bind<'ast>],
    },
    App {
        lhs: &'ast Expr<'ast>,
        rhs: &'ast Expr<'ast>,
    },
    RefVar(Ident<'ast>),
    RefNew(&'ast Expr<'ast>),
    Deref(&'ast Expr<'ast>),
    Store {
        target: &'ast Expr<'ast>,
        value: &'ast Expr<'ast>,
    },
    If {
        cond: &'ast Expr<'ast>,
        then_expr: &'ast Expr<'ast>,
        else_expr: &'ast Expr<'ast>,
    },
    While {
        cond: &'ast Expr<'ast>,
        body: &'ast Expr<'ast>,
    },
    Effect {
        ident: Ident<'ast>,
        arity: usize,
    },
}
