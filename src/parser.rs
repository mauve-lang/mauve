use crate::ast::EffectKind;
use crate::ast::untyped::{
    self, Assign, BinaryOp, Bind, Expr, Ident, List, Num, Param, Stmt, Str, UnaryOp,
};
use crate::lexer::{Token, TokenIter, TokenKind};
use crate::span::Span;
use crate::types::Type;
use bumpalo::Bump;
use bumpalo::collections::Vec;

use miette::{Diagnostic, SourceSpan};

#[derive(thiserror::Error, Diagnostic, Debug)]
#[diagnostic(code(mauve::parser))]
pub enum Error {
    #[error("unexpected token (expected {expected:?}, found {found:?})")]
    UnexpectedToken {
        expected: TokenKind,
        found: TokenKind,
        #[label]
        span: SourceSpan,
    },
    #[error("expected number, found {found:?}")]
    ExpectedNumber {
        found: TokenKind,
        #[label]
        span: SourceSpan,
    },
    #[error("expected string, found {found:?}")]
    ExpectedString {
        found: TokenKind,
        #[label]
        span: SourceSpan,
    },
    #[error("expected identifier, found {found:?}")]
    ExpectedIdentifier {
        found: TokenKind,
        #[label]
        span: SourceSpan,
    },
    #[error("invalid number")]
    InvalidNumber {
        #[label]
        span: SourceSpan,
    },
    #[error("expected EOF, found {found:?}")]
    ExpectedEof {
        found: TokenKind,
        #[label]
        span: SourceSpan,
    },
    #[error("expected expression, found {found:?}")]
    ExpectedExpr {
        found: TokenKind,
        #[label]
        span: SourceSpan,
    },
}

#[derive(Clone)]
pub struct Parser<'src, 'ast> {
    source: &'src str,
    lexer: TokenIter<'src>,
    current_token: Token,
    next_token: Token,
    bump: &'ast Bump,
    type_vars: std::vec::Vec<untyped::TypeVar<'ast>>,
}

pub struct Defs<'ast> {
    pub structs: Vec<'ast, untyped::StructDef<'ast>>,
    pub fns: Vec<'ast, untyped::FnDef<'ast>>,
    pub effects: Vec<'ast, untyped::EffectDef<'ast>>,
}

impl<'src: 'ast, 'ast> Parser<'src, 'ast> {
    pub fn new(lexer: TokenIter<'src>, source: &'src str, bump: &'ast Bump) -> Self {
        let mut parser = Self {
            source,
            lexer,
            current_token: Token::NONE,
            next_token: Token::NONE,
            bump,
            type_vars: vec![],
        };

        parser.advance();
        parser.advance();
        parser
    }

    pub fn parse(&mut self) -> Result<untyped::Program<'ast>, Error> {
        let defs = self.defs()?;

        let expr = self.seq()?;
        self.expect_eof()?;

        Ok(untyped::Program {
            structs: defs.structs,
            fns: defs.fns,
            effects: defs.effects,
            expr,
        })
    }

    pub fn defs(&mut self) -> Result<Defs<'ast>, Error> {
        let mut defs = Defs {
            structs: Vec::new_in(self.bump),
            fns: Vec::new_in(self.bump),
            effects: Vec::new_in(self.bump),
        };

        loop {
            if self.check(&TokenKind::Struct) {
                defs.structs.push(self.struct_def()?);
            } else if self.check(&TokenKind::Fn) {
                defs.fns.push(self.fn_def()?);
            } else if self.check(&TokenKind::Effect) {
                defs.effects.push(self.effect_def()?);
            } else {
                break;
            }
        }

        Ok(defs)
    }

    #[inline]
    fn advance(&mut self) {
        std::mem::swap(&mut self.next_token, &mut self.current_token);
        self.next_token = self.lexer.next().unwrap_or(Token {
            kind: TokenKind::Eof,
            span: self.token_span(),
        });
    }

    #[inline]
    pub fn current(&self) -> &Token {
        &self.current_token
    }

    #[inline]
    pub fn next(&self) -> &Token {
        &self.next_token
    }

    #[inline]
    pub fn check(&self, kind: &crate::lexer::TokenKind) -> bool {
        &self.current_token.kind == kind
    }

    #[inline]
    pub fn check_next(&self, kind: &crate::lexer::TokenKind) -> bool {
        &self.next_token.kind == kind
    }

    pub fn check_consume(&mut self, kind: &crate::lexer::TokenKind) -> Option<Token> {
        if self.check(kind) {
            let token = self.consume();
            Some(token)
        } else {
            None
        }
    }

    #[inline]
    pub fn consume(&mut self) -> Token {
        let mut token = Token::NONE;
        std::mem::swap(&mut token, &mut self.current_token);
        std::mem::swap(&mut self.next_token, &mut self.current_token);
        self.next_token = self.lexer.next().unwrap_or(Token {
            kind: TokenKind::Eof,
            span: self.token_span(),
        });
        token
    }

    #[inline]
    pub fn is_eof(&self) -> bool {
        self.current().kind == TokenKind::Eof && self.next().kind == TokenKind::Eof
    }

    #[inline]
    fn token_kind(&self) -> TokenKind {
        self.current().kind
    }

    #[inline]
    fn token_span(&self) -> Span {
        self.current().span
    }

    fn binary_op(&self) -> Option<BinaryOp> {
        match self.token_kind() {
            TokenKind::Add => Some(BinaryOp::Add),
            TokenKind::Sub => Some(BinaryOp::Sub),
            TokenKind::Mul => Some(BinaryOp::Mul),
            TokenKind::Div => Some(BinaryOp::Div),
            TokenKind::Eq => Some(BinaryOp::Eq),
            TokenKind::NotEq => Some(BinaryOp::NotEq),
            TokenKind::Lt => Some(BinaryOp::Lt),
            TokenKind::Gt => Some(BinaryOp::Gt),
            TokenKind::LtEq => Some(BinaryOp::LtEq),
            TokenKind::GtEq => Some(BinaryOp::GtEq),
            _ => None,
        }
    }

    fn unary_op(&self) -> Option<UnaryOp> {
        match self.token_kind() {
            TokenKind::Sub => Some(UnaryOp::Neg),
            TokenKind::Not => Some(UnaryOp::Not),
            _ => None,
        }
    }

    fn expect(&mut self, kind: TokenKind) -> Result<Token, Error> {
        match self.check_consume(&kind) {
            Some(token) => Ok(token),
            None => Err(Error::UnexpectedToken {
                expected: kind,
                found: self.token_kind(),
                span: self.token_span().into(),
            }),
        }
    }

    fn number(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        let token = self.expect(TokenKind::Number)?;
        let span = token.span;
        let lexeme = &self.source[span.range()];
        let value = lexeme
            .parse::<f64>()
            .map_err(|_| Error::InvalidNumber { span: span.into() })?;
        Ok(self.bump.alloc(Expr::Number(Num(value, span))))
    }

    fn string(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        let token = self.expect(TokenKind::String)?;
        let span = token.span;
        let lexeme = &self.source[span.range()];

        // remove quotes
        let content = &lexeme[1..lexeme.len() - 1];
        Ok(self.bump.alloc(Expr::String(Str(content, span))))
    }

    fn ident(&mut self) -> Result<Ident<'ast>, Error> {
        let token = self.expect(TokenKind::Ident)?;
        let span = token.span;
        let name = &self.source[span.range()];

        Ok(untyped::Ident { name, span })
    }

    fn ident_expr(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        let ident = self.ident()?;
        Ok(self.bump.alloc(Expr::Ident(ident)))
    }

    fn type_ident(&mut self) -> Result<Type, Error> {
        let token = self.expect(TokenKind::TypeIdent)?;
        let span = token.span;
        let name = &self.source[span.range()];

        Ok(match name {
            "Number" => Type::Number,
            "String" => Type::String,
            "Bool" => Type::Bool,
            _ => Type::Struct(name.to_string()),
        })
    }

    fn list_type(&mut self) -> Result<Type, Error> {
        self.expect(TokenKind::BracketL)?;
        let ty = self.type_expr()?;
        self.expect(TokenKind::BracketR)?;
        Ok(Type::List(Box::new(ty)))
    }

    fn lambda_type(&mut self) -> Result<Type, Error> {
        self.expect(TokenKind::Fn)?;
        self.expect(TokenKind::ParenL)?;

        let mut params = vec![];
        while !self.check(&TokenKind::ParenR) {
            params.push(self.type_expr()?);

            if self.check_consume(&TokenKind::Comma).is_none() {
                break;
            }
        }

        self.expect(TokenKind::ParenR)?;
        self.expect(TokenKind::Arrow)?;
        let ret_ty = self.type_expr()?;

        if params.is_empty() {
            params.push(Type::Unit);
        }

        // desugar multi param lambdas
        let ty = params.into_iter().rev().fold(ret_ty, |ret, param| {
            Type::Lambda(Box::new(param), Box::new(ret))
        });

        Ok(ty)
    }

    fn type_expr(&mut self) -> Result<Type, Error> {
        match self.token_kind() {
            TokenKind::ParenL => {
                self.advance();

                if self.check_consume(&TokenKind::ParenR).is_some() {
                    return Ok(Type::Unit);
                }

                let ty = self.type_expr()?;
                self.expect(TokenKind::ParenR)?;
                Ok(ty)
            }
            TokenKind::Ident => {
                let ident = self.ident()?;

                let var = match self.type_vars.iter().position(|var| var.name == ident.name) {
                    Some(var) => var,
                    None => {
                        self.type_vars.push(untyped::TypeVar {
                            name: ident.name,
                            span: ident.span,
                        });
                        self.type_vars.len() - 1
                    }
                };

                Ok(Type::Var(var as u32))
            }
            TokenKind::Amp => {
                self.advance();
                Ok(Type::Ref(Box::new(self.type_expr()?)))
            }
            TokenKind::TypeIdent => self.type_ident(),
            TokenKind::BracketL => self.list_type(),
            TokenKind::Fn => self.lambda_type(),
            _ => Err(Error::UnexpectedToken {
                expected: TokenKind::TypeIdent,
                found: self.token_kind(),
                span: self.token_span().into(),
            }),
        }
    }

    fn expect_eof(&mut self) -> Result<(), Error> {
        if self.current().kind == TokenKind::Eof {
            Ok(())
        } else {
            let token = self.current();
            Err(Error::ExpectedEof {
                found: token.kind,
                span: token.span.into(),
            })
        }
    }

    fn if_expr(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        let if_token = self.expect(TokenKind::If)?;

        let cond = self.expr()?;
        self.expect(TokenKind::Colon)?;

        let then_expr = self.group()?;
        self.expect(TokenKind::Else)?;

        let else_expr = if self.check(&TokenKind::If) {
            self.if_expr()?
        } else {
            self.group()?
        };

        Ok(self.bump.alloc(Expr::If {
            cond,
            then_expr,
            else_expr,
            span: if_token.span.to(else_expr.span()),
        }))
    }

    fn while_expr(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        let while_token = self.expect(TokenKind::While)?;

        let cond = self.expr()?;
        self.expect(TokenKind::Colon)?;

        let body = self.group()?;

        Ok(self.bump.alloc(Expr::While {
            cond,
            body,
            span: while_token.span.to(body.span()),
        }))
    }

    fn constraint(&mut self) -> Result<Option<Type>, Error> {
        if self.expect(TokenKind::Colon).is_err() {
            return Ok(None);
        };

        Ok(Some(self.type_expr()?))
    }

    fn bind(&mut self) -> Result<Bind<'ast>, Error> {
        let start = self.expect(TokenKind::Let)?.span;

        let mutable = self.check_consume(&TokenKind::Mut).is_some();
        let ident = self.ident()?;
        let constraint = self.constraint()?;

        self.expect(TokenKind::Assign)?;
        let expr = self.expr()?;

        Ok(Bind {
            ident,
            constraint,
            expr,
            span: start.to(expr.span()),
            mutable,
        })
    }

    fn assign(&mut self) -> Result<Assign<'ast>, Error> {
        let ident = self.ident()?;
        self.expect(TokenKind::Assign)?;
        let expr = self.expr()?;

        Ok(Assign {
            ident,
            expr,
            span: ident.span.to(expr.span()),
        })
    }

    fn stmt(&mut self) -> Result<Option<Stmt<'ast>>, Error> {
        if self.check(&TokenKind::Let) && self.check_next(&TokenKind::Tilde) {
            Ok(Some(Stmt::Handle(self.handle()?)))
        } else if self.check(&TokenKind::Let) {
            Ok(Some(Stmt::Bind(self.bind()?)))
        } else if self.check(&TokenKind::Ident) && self.check_next(&TokenKind::Assign) {
            Ok(Some(Stmt::Assign(self.assign()?)))
        } else {
            Ok(None)
        }
    }

    fn store(&mut self, lhs: &'ast Expr<'ast>) -> Result<&'ast Expr<'ast>, Error> {
        let &Expr::Deref { expr: target, .. } = lhs else {
            return Ok(lhs);
        };

        if self.check_consume(&TokenKind::Assign).is_none() {
            return Ok(lhs);
        };

        let value = self.expr()?;

        Ok(self.bump.alloc(Expr::Store {
            target,
            value,
            span: lhs.span().to(value.span()),
        }))
    }

    fn seq(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        let start = self.current().span.start;
        let mut stmts = Vec::new_in(self.bump);

        let expr_result = loop {
            if self.check(&TokenKind::ParenR) || self.check(&TokenKind::Eof) {
                break &*self.bump.alloc(Expr::Unit(self.token_span()));
            }

            let stmt = if let Some(stmt) = self.stmt()? {
                stmt
            } else {
                let expr = self.expr()?;
                let expr = self.store(expr)?;
                if !self.check(&TokenKind::Semicolon) {
                    break expr;
                }

                Stmt::Expr(expr)
            };

            self.expect(TokenKind::Semicolon)?;
            stmts.push(stmt);
        };

        let end = expr_result.span().end;

        Ok(self.bump.alloc(Expr::Seq {
            stmts,
            expr: expr_result,
            span: Span::new(start, end),
        }))
    }

    fn group(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        let open = self.expect(TokenKind::ParenL)?;
        if let Some(close) = self.check_consume(&TokenKind::ParenR) {
            return Ok(self.bump.alloc(Expr::Unit(open.span.to(close.span))));
        }

        let seq = self.seq()?;
        self.expect(TokenKind::ParenR)?;

        Ok(seq)
    }

    fn struct_expr(
        &mut self,
        type_name: untyped::TypeIdent<'ast>,
    ) -> Result<&'ast Expr<'ast>, Error> {
        let start = self.expect(TokenKind::BraceL)?.span.start;
        let mut fields = Vec::new_in(self.bump);

        while !self.check(&TokenKind::BraceR) {
            let ident = self.ident()?;
            let constraint = self.constraint()?;

            let expr = if self.check_consume(&TokenKind::Assign).is_some() {
                self.expr()?
            } else {
                self.bump.alloc(Expr::Ident(ident))
            };

            fields.push(untyped::Bind {
                span: ident.span.to(expr.span()),
                constraint,
                ident,
                expr,
                mutable: false,
            });

            if self.check_consume(&TokenKind::Comma).is_none() && !self.check(&TokenKind::BraceR) {
                return Err(Error::UnexpectedToken {
                    expected: TokenKind::Comma,
                    found: self.token_kind(),
                    span: self.token_span().into(),
                });
            }
        }

        let end = self.expect(TokenKind::BraceR)?.span.end;

        Ok(self.bump.alloc(Expr::Struct {
            type_name,
            fields,
            span: Span::new(start, end),
        }))
    }

    fn lambda(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        let start = self.expect(TokenKind::Pipe)?.span.start;
        self.type_vars.clear();

        let mut params = Vec::new_in(self.bump);
        if !self.check(&TokenKind::Pipe) {
            loop {
                let ident = self.ident()?;
                let constraint = self.constraint()?;

                params.push(Param {
                    span: ident.span,
                    constraint,
                    ident,
                });

                if self.check_consume(&TokenKind::Comma).is_none() {
                    break;
                }
            }
        }

        if params.is_empty() {
            let span = Span::new(start, start + 1);
            params.push(Param {
                ident: Ident { name: "_", span },
                constraint: Some(Type::Unit),
                span,
            });
        }

        self.expect(TokenKind::Pipe)?;
        self.expect(TokenKind::Colon)?;

        let body = self.expr()?;
        let span = Span::new(start, body.span().end);

        Ok(self.bump.alloc(Expr::Lambda { params, body, span }))
    }

    fn list(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        let start = self.expect(TokenKind::BracketL)?.span.start;

        let mut exprs = Vec::new_in(self.bump);

        while !self.check(&TokenKind::BracketR) {
            let expr = self.expr()?;
            exprs.push(expr);
            if self.check_consume(&TokenKind::Comma).is_none() && !self.check(&TokenKind::BracketR)
            {
                return Err(Error::UnexpectedToken {
                    expected: TokenKind::Comma,
                    found: self.token_kind(),
                    span: self.token_span().into(),
                });
            }
        }

        let span = Span::new(start, self.expect(TokenKind::BracketR)?.span.end);

        Ok(self.bump.alloc(Expr::List(List { exprs, span })))
    }

    fn atom(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        if self.check(&TokenKind::TypeIdent) && self.check_next(&TokenKind::BraceL) {
            let type_ident_token = self.expect(TokenKind::TypeIdent)?;
            let type_name = untyped::TypeIdent {
                name: &self.source[type_ident_token.span.range()],
                span: type_ident_token.span,
            };
            return self.struct_expr(type_name);
        }

        let expr_result = match self.token_kind() {
            TokenKind::Number => self.number(),
            TokenKind::String => self.string(),
            TokenKind::True => {
                self.consume();
                let expr: &'ast Expr<'ast> = self.bump.alloc(Expr::Bool(true));
                Ok(expr)
            }
            TokenKind::False => {
                self.consume();
                let expr: &'ast Expr<'ast> = self.bump.alloc(Expr::Bool(false));
                Ok(expr)
            }
            TokenKind::Tilde => {
                self.consume();
                let ident = self.ident()?;

                let expr: &'ast Expr<'ast> = self.bump.alloc(Expr::Effect(ident));
                Ok(expr)
            }
            TokenKind::Ident => self.ident_expr(),
            TokenKind::BracketL => self.list(),
            TokenKind::ParenL => self.group(),
            TokenKind::Pipe => self.lambda(),
            _ => Err(Error::ExpectedExpr {
                found: self.token_kind(),
                span: self.token_span().into(),
            }),
        }?;

        Ok(expr_result)
    }

    pub fn expr(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        if self.is_eof() {
            return Err(Error::ExpectedExpr {
                found: self.current().kind,
                span: self.token_span().into(),
            });
        }
        self.binary_expr(0)
    }

    fn call(&mut self, mut lhs: &'ast Expr<'ast>) -> Result<&'ast Expr<'ast>, Error> {
        let start = self.expect(TokenKind::ParenL)?;

        if let Some(close) = self.check_consume(&TokenKind::ParenR) {
            let rhs = self.bump.alloc(Expr::Unit(start.span.to(close.span)));
            return Ok(self.bump.alloc(Expr::App {
                span: lhs.span().to(close.span),
                lhs,
                rhs,
            }));
        }

        loop {
            let arg = self.expr()?;

            lhs = self.bump.alloc(Expr::App {
                span: lhs.span().to(arg.span()),
                lhs,
                rhs: arg,
            });

            if self.check_consume(&TokenKind::Comma).is_none() || self.check(&TokenKind::ParenR) {
                break;
            }
        }

        self.expect(TokenKind::ParenR)?;
        Ok(lhs)
    }

    fn postfix_expr(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        let mut expr = self.atom()?;

        loop {
            if self.check(&TokenKind::ParenL) {
                expr = self.call(expr)?;
            } else if self.check_consume(&TokenKind::Dot).is_some() {
                let ident = self.ident()?;
                expr = self.bump.alloc(Expr::StructAccess {
                    span: expr.span().to(ident.span),
                    expr,
                    ident,
                });
            } else if let Some(caret) = self.check_consume(&TokenKind::Caret) {
                expr = self.bump.alloc(Expr::Deref {
                    expr,
                    span: expr.span().to(caret.span),
                });
            } else {
                break;
            }
        }

        Ok(expr)
    }

    fn binary_expr(&mut self, min_precedence: u8) -> Result<&'ast Expr<'ast>, Error> {
        let mut lhs = self.unary_expr()?;

        while let Some(op) = self.binary_op() {
            let op_precedence = op.precedence();

            if op_precedence < min_precedence {
                break;
            }

            self.consume();

            let rhs = self.binary_expr(op_precedence + 1)?;
            lhs = self.bump.alloc(Expr::Binary {
                op,
                span: rhs.span(),
                lhs,
                rhs,
            });
        }

        Ok(lhs)
    }

    fn unary_expr(&mut self) -> Result<&'ast Expr<'ast>, Error> {
        if self.check(&TokenKind::If) {
            return self.if_expr();
        }

        if self.check(&TokenKind::While) {
            return self.while_expr();
        }

        if let Some(amp) = self.check_consume(&TokenKind::Amp) {
            let expr = self.unary_expr()?;

            return Ok(self.bump.alloc(Expr::Ref {
                expr,
                span: amp.span.to(expr.span()),
            }));
        }

        if let Some(op) = self.unary_op() {
            let op_token = self.consume();
            let expr = self.unary_expr()?;
            let span = op_token.span.to(expr.span());

            return Ok(self.bump.alloc(Expr::Unary { op, expr, span }));
        }

        self.postfix_expr()
    }

    fn struct_def(&mut self) -> Result<untyped::StructDef<'ast>, Error> {
        let start = self.expect(TokenKind::Struct)?.span.start;
        self.type_vars.clear();
        let ident = self.expect(TokenKind::TypeIdent)?;
        let name = untyped::TypeIdent {
            name: &self.source[ident.span.range()],
            span: ident.span,
        };

        self.expect(TokenKind::BraceL)?;

        let mut fields = Vec::new_in(self.bump);
        while !self.check(&TokenKind::BraceR) {
            fields.push(self.struct_field()?);
            if self.check_consume(&TokenKind::Comma).is_none() && !self.check(&TokenKind::BraceR) {
                return Err(Error::UnexpectedToken {
                    expected: TokenKind::Comma,
                    found: self.token_kind(),
                    span: self.token_span().into(),
                });
            }
        }
        let end = self.expect(TokenKind::BraceR)?.span.end;

        Ok(untyped::StructDef {
            name,
            fields,
            span: Span::new(start, end),
        })
    }

    fn struct_field(&mut self) -> Result<untyped::StructField<'ast>, Error> {
        let ident = self.ident()?;
        self.expect(TokenKind::Colon)?;
        let ty = self.type_expr()?;
        let span = ident.span;
        Ok(untyped::StructField { ident, ty, span })
    }

    fn effect_def(&mut self) -> Result<untyped::EffectDef<'ast>, Error> {
        let start = self.expect(TokenKind::Effect)?.span.start;
        let kind = self.effect_kind()?;

        self.type_vars.clear();

        let name = self.ident()?;
        let params = self.fn_params(name.span)?;

        self.expect(TokenKind::Arrow)?;

        let ret = self.type_expr()?;
        let end = self.expect(TokenKind::Semicolon)?.span.end;

        Ok(untyped::EffectDef {
            kind,
            name,
            params,
            ret,
            type_vars: self.bump.alloc_slice_copy(&self.type_vars),
            span: Span::new(start, end),
        })
    }

    fn effect_kind(&mut self) -> Result<EffectKind, Error> {
        if self.check_consume(&TokenKind::Ctl).is_some() {
            return Ok(EffectKind::Ctl);
        }

        self.expect(TokenKind::Fn)?;
        Ok(EffectKind::Fn)
    }

    fn fn_def(&mut self) -> Result<untyped::FnDef<'ast>, Error> {
        let start = self.expect(TokenKind::Fn)?.span.start;
        self.type_vars.clear();

        let name = self.ident()?;
        let params = self.fn_params(name.span)?;

        let ret = if self.check_consume(&TokenKind::Arrow).is_some() {
            self.type_expr()?
        } else {
            Type::Unit
        };

        self.expect(TokenKind::Colon)?;
        let body = self.expr()?;

        let end = self.expect(TokenKind::Semicolon)?.span.end;

        Ok(untyped::FnDef {
            name,
            params,
            ret,
            body,
            span: Span::new(start, end),
        })
    }

    fn fn_params(&mut self, span: Span) -> Result<Vec<'ast, Param<'ast>>, Error> {
        self.expect(TokenKind::ParenL)?;

        let mut params = Vec::new_in(self.bump);

        while !self.check(&TokenKind::ParenR) {
            let ident = self.ident()?;

            // not optional
            self.expect(TokenKind::Colon)?;
            let constraint = Some(self.type_expr()?);

            params.push(Param {
                ident,
                constraint,
                span: ident.span,
            });

            if self.check_consume(&TokenKind::Comma).is_none() && !self.check(&TokenKind::ParenR) {
                return Err(Error::UnexpectedToken {
                    expected: TokenKind::Comma,
                    found: self.token_kind(),
                    span: self.token_span().into(),
                });
            }
        }

        if params.is_empty() {
            params.push(Param {
                ident: Ident { name: "_", span },
                constraint: Some(Type::Unit),
                span,
            });
        }

        self.expect(TokenKind::ParenR)?;

        Ok(params)
    }

    fn handle(&mut self) -> Result<untyped::Handle<'ast>, Error> {
        let start = self.expect(TokenKind::Let)?.span;

        self.expect(TokenKind::Tilde)?;
        let ident = self.ident()?;

        self.expect(TokenKind::Assign)?;
        let expr = self.expr()?;

        Ok(untyped::Handle {
            ident,
            expr,
            span: start.to(expr.span()),
        })
    }
}
