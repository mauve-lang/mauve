use crate::ast::EffectKind;
use crate::span::Span;
use crate::{lexer::TokenKind, types::Type};
use bumpalo::collections::Vec;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ident<'ast> {
    pub name: &'ast str,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeIdent<'ast> {
    pub name: &'ast str,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeVar<'ast> {
    pub name: &'ast str,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bind<'ast> {
    pub ident: Ident<'ast>,
    pub mutable: bool,
    pub constraint: Option<Type>,
    pub expr: &'ast Expr<'ast>,
    pub span: Span,
}

impl<'ast> Bind<'ast> {
    pub fn new(
        ident: Ident<'ast>,
        constraint: Option<Type>,
        expr: &'ast Expr<'ast>,
        span: Span,
        mutable: bool,
    ) -> Self {
        Self {
            ident,
            constraint,
            expr,
            span,
            mutable,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Assign<'ast> {
    pub ident: Ident<'ast>,
    pub expr: &'ast Expr<'ast>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt<'ast> {
    Bind(Bind<'ast>),
    Assign(Assign<'ast>),
    Handle(Handle<'ast>),
    Expr(&'ast Expr<'ast>),
}

impl Stmt<'_> {
    pub fn span(&self) -> Span {
        match self {
            Stmt::Bind(binding) => binding.span,
            Stmt::Assign(assign) => assign.span,
            Stmt::Handle(handle) => handle.span,
            Stmt::Expr(expr) => expr.span(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param<'ast> {
    pub ident: Ident<'ast>,
    pub constraint: Option<Type>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructField<'ast> {
    pub ident: Ident<'ast>,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructDef<'ast> {
    pub name: TypeIdent<'ast>,
    pub fields: Vec<'ast, StructField<'ast>>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnDef<'ast> {
    pub name: Ident<'ast>,
    pub params: Vec<'ast, Param<'ast>>,
    pub ret: Type,
    pub body: &'ast Expr<'ast>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EffectDef<'ast> {
    pub kind: EffectKind,
    pub name: Ident<'ast>,
    pub params: Vec<'ast, Param<'ast>>,
    pub ret: Type,
    pub type_vars: &'ast [TypeVar<'ast>],
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Handle<'ast> {
    pub ident: Ident<'ast>,
    pub expr: &'ast Expr<'ast>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program<'ast> {
    pub structs: Vec<'ast, StructDef<'ast>>,
    pub fns: Vec<'ast, FnDef<'ast>>,
    pub effects: Vec<'ast, EffectDef<'ast>>,
    pub expr: &'ast Expr<'ast>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Str<'ast>(pub &'ast str, pub Span);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Num(pub f64, pub Span);

#[derive(Debug, Clone, PartialEq)]
pub struct List<'ast> {
    pub exprs: Vec<'ast, &'ast Expr<'ast>>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr<'ast> {
    Number(Num),
    String(Str<'ast>),
    Bool(bool),
    Unit(Span),
    List(List<'ast>),
    Ident(Ident<'ast>),
    TypeIdent(TypeIdent<'ast>),
    Unary {
        op: UnaryOp,
        expr: &'ast Expr<'ast>,
        span: Span,
    },
    Binary {
        op: BinaryOp,
        lhs: &'ast Expr<'ast>,
        rhs: &'ast Expr<'ast>,
        span: Span,
    },
    StructAccess {
        expr: &'ast Expr<'ast>,
        ident: Ident<'ast>,
        span: Span,
    },
    Lambda {
        params: Vec<'ast, Param<'ast>>,
        body: &'ast Expr<'ast>,
        span: Span,
    },
    Seq {
        stmts: Vec<'ast, Stmt<'ast>>,
        expr: &'ast Expr<'ast>,
        span: Span,
    },
    Struct {
        type_name: TypeIdent<'ast>,
        fields: Vec<'ast, Bind<'ast>>,
        span: Span,
    },
    App {
        lhs: &'ast Expr<'ast>,
        rhs: &'ast Expr<'ast>,
        span: Span,
    },
    If {
        cond: &'ast Expr<'ast>,
        then_expr: &'ast Expr<'ast>,
        else_expr: &'ast Expr<'ast>,
        span: Span,
    },
    While {
        cond: &'ast Expr<'ast>,
        body: &'ast Expr<'ast>,
        span: Span,
    },
    Ref {
        expr: &'ast Expr<'ast>,
        span: Span,
    },
    Deref {
        expr: &'ast Expr<'ast>,
        span: Span,
    },
    Store {
        target: &'ast Expr<'ast>,
        value: &'ast Expr<'ast>,
        span: Span,
    },
    Effect(Ident<'ast>),
}

impl<'ast> Expr<'ast> {
    pub fn span(&self) -> Span {
        match self {
            Expr::Number(n) => n.1,
            Expr::String(s) => s.1,
            Expr::Bool(_) => Span::default(),
            Expr::List(list) => list.span,
            Expr::Ident(ident) => ident.span,
            Expr::Unary { span, .. } => *span,
            Expr::Binary { span, .. } => *span,
            Expr::StructAccess { span, .. } => *span,
            Expr::Lambda { span, .. } => *span,
            Expr::Seq { span, .. } => *span,
            Expr::Struct { span, .. } => *span,
            Expr::App { span, .. } => *span,
            Expr::If { span, .. } => *span,
            Expr::TypeIdent(TypeIdent { span, .. }) => *span,
            Expr::Unit(span) => *span,
            Expr::While { span, .. } => *span,
            Expr::Effect(ident) => ident.span,
            Expr::Ref { expr, span } => *span,
            Expr::Deref { expr, span } => *span,
            Expr::Store {
                target,
                value,
                span,
            } => *span,
        }
    }
}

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

impl BinaryOp {
    pub fn precedence(&self) -> u8 {
        match self {
            BinaryOp::Mul | BinaryOp::Div => 4,
            BinaryOp::Add | BinaryOp::Sub => 3,
            BinaryOp::Eq
            | BinaryOp::NotEq
            | BinaryOp::Lt
            | BinaryOp::Gt
            | BinaryOp::LtEq
            | BinaryOp::GtEq => 2,
        }
    }

    pub fn token_kind(&self) -> TokenKind {
        match self {
            BinaryOp::Add => TokenKind::Add,
            BinaryOp::Sub => TokenKind::Sub,
            BinaryOp::Mul => TokenKind::Mul,
            BinaryOp::Div => TokenKind::Div,
            BinaryOp::Eq => TokenKind::Eq,
            BinaryOp::NotEq => TokenKind::NotEq,
            BinaryOp::Lt => TokenKind::Lt,
            BinaryOp::Gt => TokenKind::Gt,
            BinaryOp::LtEq => TokenKind::LtEq,
            BinaryOp::GtEq => TokenKind::GtEq,
        }
    }
}
