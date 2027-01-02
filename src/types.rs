use crate::ast::untyped::{
    Assign, BinaryOp, Bind, EffectDef, Expr, Handle, Ident, List, Num, Param, Program, Stmt, Str,
    UnaryOp,
};
use crate::ast::{EffectKind, typed, untyped};
use crate::span::Span;
use bumpalo::Bump;
use bumpalo::collections::Vec as BumpVec;
use std::collections::{HashMap, HashSet};
use std::fmt::{self};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Var(u32),
    Lambda(Box<Type>, Box<Type>),
    List(Box<Type>),
    Struct(String),
    Ref(Box<Type>),
    Number,
    String,
    Bool,
    Unit,
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Type::Var(n) => write!(f, "t{}", n),
            Type::Lambda(arg, ret) => {
                let mut params: Vec<&Type> = vec![arg];
                let mut ret: &Type = ret;
                while let Type::Lambda(arg, next) = ret {
                    params.push(arg);
                    ret = next;
                }

                write!(f, "fn(")?;
                if !matches!(params[..], [Type::Unit]) {
                    for (i, param) in params.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{param}")?;
                    }
                }
                write!(f, ") -> {ret}")
            }
            Type::List(t) => write!(f, "[{}]", t),
            Type::Struct(name) => write!(f, "{}", name),
            Type::Number => write!(f, "Number"),
            Type::String => write!(f, "String"),
            Type::Bool => write!(f, "Bool"),
            Type::Unit => write!(f, "()"),
            Type::Ref(t) => write!(f, "&{}", t),
        }
    }
}

use miette::{Diagnostic, SourceSpan};
use thiserror::Error;

#[derive(Debug, PartialEq, Error, Diagnostic)]
pub enum Error {
    #[error("Unexpected type: {t1} != {t2}")]
    UnexpectedType {
        t1: String,
        t2: String,
        #[label]
        span: SourceSpan,
    },
    #[error("Unexpected type: {found} != {name}")]
    NotGeneric {
        name: String,
        found: String,
        #[label]
        span: SourceSpan,
    },
    #[error("Infinite type")]
    InfiniteType {
        #[label]
        span: SourceSpan,
    },
    #[error("Identifier {name} is undefined")]
    UndefinedIdent {
        name: String,
        #[label]
        span: SourceSpan,
    },
    #[error("Unknown type: {name}")]
    UnknownType {
        name: String,
        #[label]
        span: SourceSpan,
    },
    #[error("Duplicate definition: {name}")]
    DuplicateDef {
        name: String,
        #[label]
        span: SourceSpan,
    },
    #[error("closures can't capture mutable {name}")]
    CapturedMut {
        name: String,
        #[label]
        span: SourceSpan,
    },
    #[error("{name} is not mutable")]
    NotMutable {
        name: String,
        #[label]
        span: SourceSpan,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeId(u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeKind<'ast> {
    Var(u32),
    Lambda(TypeId, TypeId),
    List(TypeId),
    Rigid(&'ast str),
    Struct(&'ast str),
    Ref(TypeId),
    Number,
    String,
    Bool,
    Unit,
}

#[derive(Debug, Clone, Copy)]
struct TypeVar {
    binding: Option<TypeId>,
    level: u32,
}

#[derive(Debug)]
pub struct Types<'ast> {
    kinds: Vec<TypeKind<'ast>>,
    interned: HashMap<TypeKind<'ast>, TypeId>,
    vars: Vec<TypeVar>,
}

impl<'ast> Types<'ast> {
    pub const NUMBER: TypeId = TypeId(0);
    pub const STRING: TypeId = TypeId(1);
    pub const BOOL: TypeId = TypeId(2);
    pub const UNIT: TypeId = TypeId(3);

    fn new() -> Self {
        let mut types = Self {
            kinds: Vec::new(),
            interned: HashMap::new(),
            vars: Vec::new(),
        };
        for kind in [
            TypeKind::Number,
            TypeKind::String,
            TypeKind::Bool,
            TypeKind::Unit,
        ] {
            types.intern(kind);
        }
        types
    }

    fn push(&mut self, kind: TypeKind<'ast>) -> TypeId {
        let id = TypeId(self.kinds.len() as u32);
        self.kinds.push(kind);
        id
    }

    fn intern(&mut self, kind: TypeKind<'ast>) -> TypeId {
        if let Some(&id) = self.interned.get(&kind) {
            return id;
        }
        let id = self.push(kind);
        self.interned.insert(kind, id);
        id
    }

    fn new_var(&mut self, level: u32) -> TypeId {
        let var = self.vars.len() as u32;
        self.vars.push(TypeVar {
            binding: None,
            level,
        });
        self.push(TypeKind::Var(var))
    }

    fn new_rigid(&mut self, name: &'ast str) -> TypeId {
        self.push(TypeKind::Rigid(name))
    }

    pub fn resolve(&self, mut ty: TypeId) -> TypeId {
        while let TypeKind::Var(var) = self.kinds[ty.0 as usize]
            && let Some(binding) = self.vars[var as usize].binding
        {
            ty = binding;
        }
        ty
    }

    pub fn kind(&self, ty: TypeId) -> TypeKind<'ast> {
        self.kinds[self.resolve(ty).0 as usize]
    }

    pub fn to_type(&self, ty: TypeId) -> Type {
        match self.kind(ty) {
            TypeKind::Var(var) => Type::Var(var),
            TypeKind::Rigid(name) => Type::Struct(name.to_string()),
            TypeKind::Lambda(arg, ret) => {
                Type::Lambda(Box::new(self.to_type(arg)), Box::new(self.to_type(ret)))
            }
            TypeKind::List(ty) => Type::List(Box::new(self.to_type(ty))),
            TypeKind::Struct(name) => Type::Struct(name.to_string()),
            TypeKind::Number => Type::Number,
            TypeKind::String => Type::String,
            TypeKind::Bool => Type::Bool,
            TypeKind::Unit => Type::Unit,
            TypeKind::Ref(ty) => Type::Ref(Box::new(self.to_type(ty))),
        }
    }

    fn occurs(&mut self, var: u32, level: u32, ty: TypeId) -> bool {
        match self.kind(ty) {
            TypeKind::Var(other) => {
                if other == var {
                    return true;
                }
                let other = &mut self.vars[other as usize];
                other.level = other.level.min(level);
                false
            }
            TypeKind::Lambda(arg, ret) => {
                self.occurs(var, level, arg) || self.occurs(var, level, ret)
            }
            TypeKind::List(ty) => self.occurs(var, level, ty),
            TypeKind::Ref(ty) => self.occurs(var, level, ty),
            _ => false,
        }
    }

    fn free_vars(&self, ty: TypeId, level: u32, vars: &mut Vec<u32>) {
        match self.kind(ty) {
            TypeKind::Var(var) => {
                if self.vars[var as usize].level > level && !vars.contains(&var) {
                    vars.push(var);
                }
            }
            TypeKind::Lambda(arg, ret) => {
                self.free_vars(arg, level, vars);
                self.free_vars(ret, level, vars);
            }
            TypeKind::List(ty) => self.free_vars(ty, level, vars),
            TypeKind::Ref(ty) => self.free_vars(ty, level, vars),
            _ => (),
        }
    }

    fn substitute(&mut self, ty: TypeId, subst: &[(u32, TypeId)]) -> TypeId {
        let ty = self.resolve(ty);
        match self.kind(ty) {
            TypeKind::Var(var) => subst
                .iter()
                .find(|(from, _)| *from == var)
                .map_or(ty, |&(_, to)| to),
            TypeKind::Lambda(arg, ret) => {
                let arg = self.substitute(arg, subst);
                let ret = self.substitute(ret, subst);
                self.intern(TypeKind::Lambda(arg, ret))
            }
            TypeKind::List(ty) => {
                let ty = self.substitute(ty, subst);
                self.intern(TypeKind::List(ty))
            }
            TypeKind::Ref(ty) => {
                let ty = self.substitute(ty, subst);
                self.intern(TypeKind::Ref(ty))
            }
            _ => ty,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Scheme<'ast> {
    vars: &'ast [u32],
    ty: TypeId,
}

struct FnSig {
    params: Vec<TypeId>,
    ret: TypeId,
    ty: TypeId,
}

impl Scheme<'_> {
    fn mono(ty: TypeId) -> Self {
        Self { vars: &[], ty }
    }
}

#[derive(Debug, Clone, Copy)]
struct Binding<'ast> {
    scheme: Scheme<'ast>,
    mutable: Option<u32>,
}

#[derive(Default)]
struct Scope<'ast> {
    bindings: HashMap<&'ast str, Vec<Binding<'ast>>>,
    history: Vec<&'ast str>,
}

impl<'ast> Scope<'ast> {
    fn push(&mut self, name: &'ast str, binding: Binding<'ast>) {
        self.bindings.entry(name).or_default().push(binding);
        self.history.push(name);
    }

    fn extend(&mut self, name: &'ast str, scheme: Scheme<'ast>) {
        self.push(
            name,
            Binding {
                scheme,
                mutable: None,
            },
        );
    }

    fn extend_mut(&mut self, name: &'ast str, ty: TypeId, depth: u32) {
        self.push(
            name,
            Binding {
                scheme: Scheme::mono(ty),
                mutable: Some(depth),
            },
        );
    }

    fn get(&self, name: &str) -> Option<Binding<'ast>> {
        self.bindings.get(name).and_then(|s| s.last()).copied()
    }

    fn mark(&self) -> usize {
        self.history.len()
    }

    fn restore(&mut self, mark: usize) {
        for name in self.history.drain(mark..) {
            if let Some(bindings) = self.bindings.get_mut(name) {
                bindings.pop();
            }
        }
    }
}

pub struct TypeChecker<'ast> {
    bump: &'ast Bump,
    types: Types<'ast>,
    scope: Scope<'ast>,
    struct_defs: HashMap<&'ast str, typed::StructDef<'ast>>,
    structs: &'ast [typed::StructDef<'ast>],
    fns: &'ast [typed::FnDef<'ast>],
    effects: HashMap<&'ast str, &'ast untyped::EffectDef<'ast>>,
    level: u32,
    last_expr: Option<typed::Expr<'ast>>,
    last_binding: Option<typed::Bind<'ast>>,
    lambda_depth: u32,
}

impl<'ast> TypeChecker<'ast> {
    pub fn new(bump: &'ast Bump) -> Self {
        Self {
            bump,
            types: Types::new(),
            scope: Scope::default(),
            struct_defs: HashMap::new(),
            structs: &[],
            fns: &[],
            effects: HashMap::new(),
            level: 0,
            last_expr: None,
            last_binding: None,
            lambda_depth: 0,
        }
    }

    pub fn new_with_native(bump: &'ast Bump, native_types: HashMap<String, Type>) -> Self {
        let mut checker = TypeChecker::new(bump);
        for (name, ty) in native_types {
            checker.level += 1;
            let ty = checker.lower_type(&ty, &mut Vec::new());
            checker.level -= 1;

            let scheme = checker.generalize(ty);
            checker.scope.extend(bump.alloc_str(&name), scheme);
        }
        checker
    }

    pub fn consume(mut self) -> Result<typed::Program<'ast>, Error> {
        let expr = self.alloc_expr();
        Ok(typed::Program {
            expr,
            structs: self.structs,
            fns: self.fns,
            types: self.types,
        })
    }

    fn new_var(&mut self) -> TypeId {
        self.types.new_var(self.level)
    }

    fn scope<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        let mark = self.scope.mark();
        let result = f(self);
        self.scope.restore(mark);
        result
    }

    fn level<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        self.level += 1;
        let result = f(self);
        self.level -= 1;
        result
    }

    fn closure<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        self.lambda_depth += 1;
        let result = f(self);
        self.lambda_depth -= 1;
        result
    }

    fn check_capture(&self, ident: &Ident<'ast>, binding: Binding<'ast>) -> Result<(), Error> {
        match binding.mutable {
            Some(depth) if depth != self.lambda_depth => Err(Error::CapturedMut {
                name: ident.name.to_string(),
                span: ident.span.into(),
            }),
            _ => Ok(()),
        }
    }

    fn take_expr(&mut self) -> typed::Expr<'ast> {
        self.last_expr.take().unwrap()
    }

    fn alloc_expr(&mut self) -> &'ast typed::Expr<'ast> {
        let expr = self.take_expr();
        self.bump.alloc(expr)
    }

    fn set_expr(&mut self, kind: typed::ExprKind<'ast>, span: Span, ty: TypeId) {
        self.last_expr = Some(typed::Expr { kind, span, ty });
    }

    fn type_error(&self, t1: TypeId, t2: TypeId, span: Span) -> Error {
        Error::UnexpectedType {
            t1: self.types.to_type(t1).to_string(),
            t2: self.types.to_type(t2).to_string(),
            span: span.into(),
        }
    }

    fn not_generic(&self, name: &str, found: TypeId, span: Span) -> Error {
        Error::NotGeneric {
            name: name.to_string(),
            found: self.types.to_type(found).to_string(),
            span: span.into(),
        }
    }

    fn check_type(&self, ty: &Type, span: Span) -> Result<(), Error> {
        match ty {
            Type::Struct(name) if !self.struct_defs.contains_key(name.as_str()) => {
                Err(Error::UnknownType {
                    name: name.clone(),
                    span: span.into(),
                })
            }
            Type::Lambda(arg, ret) => {
                self.check_type(arg, span)?;
                self.check_type(ret, span)
            }
            Type::List(ty) => self.check_type(ty, span),
            Type::Ref(ty) => self.check_type(ty, span),
            _ => Ok(()),
        }
    }

    fn lower_type(&mut self, ty: &Type, vars: &mut Vec<(u32, TypeId)>) -> TypeId {
        match ty {
            Type::Var(var) => {
                if let Some(&(_, ty)) = vars.iter().find(|(from, _)| from == var) {
                    return ty;
                }
                let ty = self.new_var();
                vars.push((*var, ty));
                ty
            }
            Type::Lambda(arg, ret) => {
                let arg = self.lower_type(arg, vars);
                let ret = self.lower_type(ret, vars);
                self.types.intern(TypeKind::Lambda(arg, ret))
            }
            Type::List(ty) => {
                let ty = self.lower_type(ty, vars);
                self.types.intern(TypeKind::List(ty))
            }
            Type::Struct(name) => {
                let name = match self.struct_defs.get_key_value(name.as_str()) {
                    Some((name, _)) => *name,
                    None => self.bump.alloc_str(name),
                };
                self.types.intern(TypeKind::Struct(name))
            }
            Type::Ref(ty) => {
                let ty = self.lower_type(ty, vars);
                self.types.intern(TypeKind::Ref(ty))
            }
            Type::Number => Types::NUMBER,
            Type::String => Types::STRING,
            Type::Bool => Types::BOOL,
            Type::Unit => Types::UNIT,
        }
    }

    fn unify(&mut self, t1: TypeId, t2: TypeId, span: Span) -> Result<TypeId, Error> {
        let t1 = self.types.resolve(t1);
        let t2 = self.types.resolve(t2);

        if t1 == t2 {
            return Ok(t1);
        }

        match (self.types.kind(t1), self.types.kind(t2)) {
            (TypeKind::Var(var), _) => {
                self.bind_var(var, t2, span)?;
                Ok(t2)
            }
            (_, TypeKind::Var(var)) => {
                self.bind_var(var, t1, span)?;
                Ok(t1)
            }
            (TypeKind::Lambda(arg1, ret1), TypeKind::Lambda(arg2, ret2)) => {
                self.unify(arg1, arg2, span)?;
                self.unify(ret1, ret2, span)?;
                Ok(t1)
            }
            (TypeKind::List(elem1), TypeKind::List(elem2)) => {
                self.unify(elem1, elem2, span)?;
                Ok(t1)
            }
            (_, TypeKind::Rigid(name)) => Err(self.not_generic(name, t1, span)),
            (TypeKind::Rigid(name), _) => Err(self.not_generic(name, t2, span)),
            (TypeKind::Ref(a), TypeKind::Ref(b)) => {
                self.unify(a, b, span)?;
                Ok(t1)
            }
            _ => Err(self.type_error(t1, t2, span)),
        }
    }

    fn bind_var(&mut self, var: u32, ty: TypeId, span: Span) -> Result<(), Error> {
        let level = self.types.vars[var as usize].level;
        if self.types.occurs(var, level, ty) {
            return Err(Error::InfiniteType { span: span.into() });
        }
        self.types.vars[var as usize].binding = Some(ty);
        Ok(())
    }

    fn generalize(&mut self, ty: TypeId) -> Scheme<'ast> {
        let mut vars = Vec::new();
        self.types.free_vars(ty, self.level, &mut vars);

        Scheme {
            vars: self.bump.alloc_slice_copy(&vars),
            ty,
        }
    }

    fn instantiate(&mut self, scheme: Scheme<'ast>) -> TypeId {
        if scheme.vars.is_empty() {
            return scheme.ty;
        }

        let subst: Vec<(u32, TypeId)> = scheme
            .vars
            .iter()
            .map(|&var| (var, self.new_var()))
            .collect();

        self.types.substitute(scheme.ty, &subst)
    }

    fn effect(&mut self, ident: &untyped::Ident) -> Result<&'ast untyped::EffectDef<'ast>, Error> {
        self.effects
            .get(ident.name)
            .copied()
            .ok_or_else(|| Error::UndefinedIdent {
                name: format!("~{}", ident.name),
                span: ident.span.into(),
            })
    }

    fn effect_signature(&mut self, effect: &EffectDef<'ast>, rigid: bool) -> (Vec<TypeId>, TypeId) {
        let mut vars = Vec::new();

        let params = effect
            .params
            .iter()
            .map(|param| self.lower_type(param.constraint.as_ref().unwrap(), &mut vars))
            .collect();

        let ret = self.lower_type(&effect.ret, &mut vars);

        if rigid {
            for (from, ty) in vars {
                if let TypeKind::Var(var) = self.types.kind(ty) {
                    let rigid = self.types.new_rigid(effect.type_vars[from as usize].name);
                    self.types.vars[var as usize].binding = Some(rigid);
                }
            }
        }

        (params, ret)
    }

    fn lambda_type(&mut self, params: &[TypeId], ret: TypeId) -> TypeId {
        params.iter().rev().fold(ret, |ret, &param| {
            self.types.intern(TypeKind::Lambda(param, ret))
        })
    }

    fn visit_handle(
        &mut self,
        handle: &'ast Handle<'ast>,
        answer: TypeId,
    ) -> Result<typed::Handle<'ast>, Error> {
        let effect = self.effect(&handle.ident)?;

        self.visit_expr(handle.expr)?;
        let expr = self.alloc_expr();

        let (mut params, mut ret) = self.effect_signature(effect, true);
        if effect.kind == EffectKind::Ctl {
            params.push(self.types.intern(TypeKind::Lambda(ret, answer)));
            ret = answer;
        }

        let ty = self.lambda_type(&params, ret);
        self.unify(expr.ty, ty, handle.span)?;

        Ok(typed::Handle {
            kind: effect.kind,
            ident: typed::Ident {
                name: handle.ident.name,
                span: handle.ident.span,
                ty,
            },
            expr,
            span: handle.span,
        })
    }

    pub fn visit_program(&mut self, program: &'ast Program<'ast>) -> Result<(), Error> {
        self.visit_struct_defs(&program.structs)?;
        self.visit_effect_defs(&program.effects)?;
        let sigs = self.visit_fn_sigs(&program.fns)?;
        self.visit_fn_bodies(&program.fns, sigs)?;

        self.visit_expr(program.expr)
    }

    fn visit_struct_defs(&mut self, defs: &'ast [untyped::StructDef<'ast>]) -> Result<(), Error> {
        let mut structs = BumpVec::with_capacity_in(defs.len(), self.bump);

        for s in defs {
            self.visit_struct_def(s)?;
            structs.push(self.struct_defs[s.name.name]);
        }

        self.structs = structs.into_bump_slice();

        for s in defs {
            for field in s.fields.iter() {
                self.check_type(&field.ty, field.span)?;
            }
        }

        Ok(())
    }

    fn visit_effect_defs(&mut self, defs: &'ast [EffectDef<'ast>]) -> Result<(), Error> {
        for e in defs {
            if self.effects.insert(e.name.name, e).is_some() {
                return Err(Error::DuplicateDef {
                    name: e.name.name.to_string(),
                    span: e.span.into(),
                });
            }

            for p in e.params.iter() {
                self.check_type(p.constraint.as_ref().unwrap(), p.span)?;
            }

            self.check_type(&e.ret, e.name.span)?;
        }

        Ok(())
    }

    fn visit_fn_sigs(&mut self, defs: &'ast [untyped::FnDef<'ast>]) -> Result<Vec<FnSig>, Error> {
        let mut seen = HashSet::new();
        let mut sigs = Vec::with_capacity(defs.len());

        for f in defs {
            if !seen.insert(f.name.name) {
                return Err(Error::DuplicateDef {
                    name: f.name.name.to_string(),
                    span: f.span.into(),
                });
            }

            let sig = self.visit_fn_sig(f)?;
            self.scope.extend(f.name.name, Scheme::mono(sig.ty));
            sigs.push(sig);
        }

        Ok(sigs)
    }

    fn visit_fn_sig(&mut self, f: &'ast untyped::FnDef<'ast>) -> Result<FnSig, Error> {
        let mut vars = Vec::new();
        let mut params = Vec::with_capacity(f.params.len());

        for p in f.params.iter() {
            let constraint = p.constraint.as_ref().unwrap();
            self.check_type(constraint, p.span)?;
            params.push(self.lower_type(constraint, &mut vars));
        }

        self.check_type(&f.ret, f.name.span)?;
        let ret = self.lower_type(&f.ret, &mut vars);
        let ty = self.lambda_type(&params, ret);

        Ok(FnSig { params, ret, ty })
    }

    fn visit_fn_bodies(
        &mut self,
        defs: &'ast [untyped::FnDef<'ast>],
        sigs: Vec<FnSig>,
    ) -> Result<(), Error> {
        let mut fns = BumpVec::with_capacity_in(defs.len(), self.bump);
        for (f, sig) in defs.iter().zip(sigs) {
            fns.push(self.visit_fn_body(f, sig)?);
        }
        self.fns = fns.into_bump_slice();

        Ok(())
    }

    fn visit_fn_body(
        &mut self,
        f: &'ast untyped::FnDef<'ast>,
        sig: FnSig,
    ) -> Result<typed::FnDef<'ast>, Error> {
        let params = self.closure(|this| {
            this.scope(|this| {
                let mut params = BumpVec::with_capacity_in(f.params.len(), this.bump);
                for (p, &ty) in f.params.iter().zip(&sig.params) {
                    this.scope.extend(p.ident.name, Scheme::mono(ty));
                    params.push(typed::Param {
                        ident: typed::Ident {
                            name: p.ident.name,
                            span: p.ident.span,
                            ty,
                        },
                        ty,
                        span: p.span,
                    });
                }

                this.visit_expr(f.body)?;
                Ok(params)
            })
        })?;

        let body = self.alloc_expr();
        self.unify(body.ty, sig.ret, body.span)?;

        Ok(typed::FnDef {
            name: typed::Ident {
                name: f.name.name,
                span: f.name.span,
                ty: sig.ty,
            },
            params: params.into_bump_slice(),
            ret: sig.ret,
            body,
            span: f.span,
        })
    }

    fn visit_expr(&mut self, expr: &'ast Expr<'ast>) -> Result<(), Error> {
        match expr {
            Expr::Number(n) => self.visit_num(n),
            Expr::String(s) => self.visit_str(s),
            Expr::Bool(b) => self.visit_bool(*b),
            Expr::Unary { op, expr, span: _ } => self.visit_unary_op(op, expr),
            Expr::Binary {
                op,
                lhs,
                rhs,
                span: _,
            } => self.visit_binary_op(op, lhs, rhs),
            Expr::Lambda {
                params,
                body,
                span: _,
            } => self.visit_lambda(params, body, None),
            Expr::Seq {
                stmts,
                expr,
                span: _,
            } => self.visit_seq(stmts, expr),
            Expr::Struct {
                type_name,
                fields,
                span: _,
            } => self.visit_struct_expr(type_name, fields),
            Expr::App { lhs, rhs, span: _ } => self.visit_app(lhs, rhs),
            Expr::Ident(ident) => self.visit_ident(ident),
            Expr::List(list) => self.visit_list(list),
            Expr::StructAccess {
                expr,
                ident,
                span: _,
            } => self.visit_struct_access(expr, ident),
            Expr::If {
                cond,
                then_expr,
                else_expr,
                span: _,
            } => self.visit_if_expr(cond, then_expr, else_expr),
            Expr::Unit(span) => self.visit_unit(*span),
            Expr::TypeIdent(_) => todo!(),
            Expr::While {
                cond,
                body,
                span: _,
            } => self.visit_while(cond, body),
            Expr::Effect(ident) => self.visit_effect(ident),
            Expr::Ref { expr, span } => self.visit_ref(expr, *span),
            Expr::Deref { expr, span } => self.visit_deref(expr, *span),
            Expr::Store {
                target,
                value,
                span,
            } => self.visit_store(target, value, *span),
        }
    }

    fn visit_ident(&mut self, ident: &'ast Ident<'ast>) -> Result<(), Error> {
        let Some(binding) = self.scope.get(ident.name) else {
            return Err(Error::UndefinedIdent {
                name: ident.name.to_string(),
                span: ident.span.into(),
            });
        };

        self.check_capture(ident, binding)?;
        let ty = self.instantiate(binding.scheme);

        self.set_expr(
            typed::ExprKind::Ident(typed::Ident {
                name: ident.name,
                span: ident.span,
                ty,
            }),
            ident.span,
            ty,
        );
        Ok(())
    }

    fn bind_expr(
        &mut self,
        bind: &'ast untyped::Bind<'ast>,
        expected: Option<TypeId>,
    ) -> Result<(typed::Expr<'ast>, TypeId), Error> {
        let constraint = match &bind.constraint {
            Some(constraint) => {
                self.check_type(constraint, bind.ident.span)?;
                Some(self.lower_type(constraint, &mut Vec::new()))
            }
            None => None,
        };

        self.visit_expected(bind.expr, constraint.or(expected))?;
        let expr = self.take_expr();

        let ty = match constraint {
            Some(constraint) => self.unify(expr.ty, constraint, bind.ident.span)?,
            None => expr.ty,
        };

        Ok((expr, ty))
    }

    fn is_value(expr: &Expr) -> bool {
        match expr {
            Expr::Number(_)
            | Expr::String(_)
            | Expr::Bool(_)
            | Expr::Unit(_)
            | Expr::Ident(_)
            | Expr::Lambda { .. }
            | Expr::Effect(_) => true,
            Expr::List(list) => list.exprs.iter().all(|e| Self::is_value(e)),
            Expr::Struct { fields, .. } => fields.iter().all(|f| Self::is_value(f.expr)),
            _ => false,
        }
    }

    fn visit_bind(
        &mut self,
        bind: &'ast untyped::Bind<'ast>,
        expected: Option<TypeId>,
    ) -> Result<(), Error> {
        let generalize = !bind.mutable && Self::is_value(bind.expr);

        let (expr, ty) = if generalize {
            self.level(|this| this.bind_expr(bind, expected))?
        } else {
            self.bind_expr(bind, expected)?
        };

        if bind.mutable {
            self.scope
                .extend_mut(bind.ident.name, ty, self.lambda_depth);
        } else if generalize {
            let scheme = self.generalize(ty);
            self.scope.extend(bind.ident.name, scheme);
        } else {
            self.scope.extend(bind.ident.name, Scheme::mono(ty));
        }

        self.last_binding = Some(typed::Bind {
            ident: typed::Ident {
                name: bind.ident.name,
                span: bind.ident.span,
                ty,
            },
            mutable: bind.mutable,
            expr: self.bump.alloc(expr),
            span: bind.span,
            ty,
        });

        Ok(())
    }

    fn visit_assign(&mut self, assign: &'ast Assign<'ast>) -> Result<typed::Assign<'ast>, Error> {
        let Some(binding) = self.scope.get(assign.ident.name) else {
            return Err(Error::UndefinedIdent {
                name: assign.ident.name.to_string(),
                span: assign.ident.span.into(),
            });
        };

        if binding.mutable.is_none() {
            return Err(Error::NotMutable {
                name: assign.ident.name.to_string(),
                span: assign.ident.span.into(),
            });
        }

        self.check_capture(&assign.ident, binding)?;

        self.visit_expr(assign.expr)?;
        let expr = self.alloc_expr();
        let ty = binding.scheme.ty;

        self.unify(expr.ty, ty, assign.ident.span)?;

        Ok(typed::Assign {
            ident: typed::Ident {
                name: assign.ident.name,
                span: assign.ident.span,
                ty,
            },
            expr,
            span: assign.span,
        })
    }

    fn visit_num(&mut self, num: &'ast Num) -> Result<(), Error> {
        self.set_expr(
            typed::ExprKind::Number(typed::Num(num.0, num.1, Types::NUMBER)),
            num.1,
            Types::NUMBER,
        );
        Ok(())
    }

    fn visit_str(&mut self, s: &'ast Str<'ast>) -> Result<(), Error> {
        self.set_expr(
            typed::ExprKind::String(typed::Str(s.0, s.1, Types::STRING)),
            s.1,
            Types::STRING,
        );
        Ok(())
    }

    fn visit_bool(&mut self, b: bool) -> Result<(), Error> {
        self.set_expr(typed::ExprKind::Bool(b), Span::default(), Types::BOOL);
        Ok(())
    }

    fn visit_unit(&mut self, span: Span) -> Result<(), Error> {
        self.set_expr(typed::ExprKind::Unit, span, Types::UNIT);
        Ok(())
    }

    fn visit_unary_op(&mut self, op: &'ast UnaryOp, expr: &'ast Expr<'ast>) -> Result<(), Error> {
        self.visit_expr(expr)?;
        let ty_expr = self.alloc_expr();

        let span = ty_expr.span.to(expr.span());
        let inferred_ty = match op {
            UnaryOp::Neg => self.unify(ty_expr.ty, Types::NUMBER, span)?,
            UnaryOp::Not => self.unify(ty_expr.ty, Types::BOOL, span)?,
        };

        self.set_expr(
            typed::ExprKind::Unary {
                op: match op {
                    untyped::UnaryOp::Neg => typed::UnaryOp::Neg,
                    untyped::UnaryOp::Not => typed::UnaryOp::Not,
                },
                expr: ty_expr,
            },
            expr.span(),
            inferred_ty,
        );
        Ok(())
    }

    fn visit_binary_op(
        &mut self,
        op: &'ast BinaryOp,
        lhs: &'ast Expr<'ast>,
        rhs: &'ast Expr<'ast>,
    ) -> Result<(), Error> {
        self.visit_expr(lhs)?;
        let ty_lhs = self.alloc_expr();
        self.visit_expr(rhs)?;
        let ty_rhs = self.alloc_expr();

        let span = lhs.span().to(rhs.span());

        let (operand_ty, result_ty) = match op {
            BinaryOp::Add => {
                let operand_ty = if self.types.resolve(ty_lhs.ty) == Types::STRING
                    || self.types.resolve(ty_rhs.ty) == Types::STRING
                {
                    Types::STRING
                } else {
                    Types::NUMBER
                };
                self.unify(ty_lhs.ty, operand_ty, span)?;
                self.unify(ty_rhs.ty, operand_ty, span)?;
                (operand_ty, operand_ty)
            }
            BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div => {
                self.unify(ty_lhs.ty, Types::NUMBER, span)?;
                self.unify(ty_rhs.ty, Types::NUMBER, span)?;
                (Types::NUMBER, Types::NUMBER)
            }
            BinaryOp::Eq
            | BinaryOp::NotEq
            | BinaryOp::Lt
            | BinaryOp::Gt
            | BinaryOp::LtEq
            | BinaryOp::GtEq => (self.unify(ty_lhs.ty, ty_rhs.ty, span)?, Types::BOOL),
        };

        self.set_expr(
            typed::ExprKind::Binary {
                op: match op {
                    untyped::BinaryOp::Add => typed::BinaryOp::Add,
                    untyped::BinaryOp::Sub => typed::BinaryOp::Sub,
                    untyped::BinaryOp::Mul => typed::BinaryOp::Mul,
                    untyped::BinaryOp::Div => typed::BinaryOp::Div,
                    untyped::BinaryOp::Eq => typed::BinaryOp::Eq,
                    untyped::BinaryOp::NotEq => typed::BinaryOp::NotEq,
                    untyped::BinaryOp::Lt => typed::BinaryOp::Lt,
                    untyped::BinaryOp::Gt => typed::BinaryOp::Gt,
                    untyped::BinaryOp::LtEq => typed::BinaryOp::LtEq,
                    untyped::BinaryOp::GtEq => typed::BinaryOp::GtEq,
                },
                lhs: ty_lhs,
                rhs: ty_rhs,
                ty: operand_ty,
            },
            span,
            result_ty,
        );
        Ok(())
    }

    fn visit_struct_expr(
        &mut self,
        type_name: &'ast untyped::TypeIdent<'ast>,
        fields: &'ast [Bind<'ast>],
    ) -> Result<(), Error> {
        let Some(struct_def) = self.struct_defs.get(type_name.name).copied() else {
            return Err(Error::UnknownType {
                name: type_name.name.to_string(),
                span: type_name.span.into(),
            });
        };

        let mut expected_fields: HashMap<&str, TypeId> = struct_def
            .fields
            .iter()
            .map(|f| (f.ident.name, f.ty))
            .collect();

        let mut ty_fields = BumpVec::with_capacity_in(fields.len(), self.bump);

        for bind in fields {
            let Some(expected_ty) = expected_fields.remove(bind.ident.name) else {
                return Err(Error::UndefinedIdent {
                    name: bind.ident.name.to_string(),
                    span: bind.ident.span.into(),
                });
            };

            self.scope(|this| this.visit_bind(bind, Some(expected_ty)))?;
            let ty_bind = self.last_binding.take().unwrap();
            self.unify(ty_bind.ty, expected_ty, bind.ident.span)?;
            ty_fields.push(ty_bind);
        }

        if !expected_fields.is_empty() {
            return Err(Error::UnexpectedType {
                t1: "Missing fields".to_string(),
                t2: format!("Expected: {:?}", expected_fields.keys()),
                span: type_name.span.into(),
            });
        }

        self.set_expr(
            typed::ExprKind::Struct {
                name: typed::TypeIdent {
                    name: struct_def.name.name,
                    span: type_name.span,
                },
                fields: ty_fields.into_bump_slice(),
            },
            type_name
                .span
                .to(fields.last().map_or(type_name.span, |b| b.span)),
            struct_def.ty,
        );
        Ok(())
    }

    fn visit_struct_def(
        &mut self,
        struct_def: &'ast untyped::StructDef<'ast>,
    ) -> Result<(), Error> {
        let name = struct_def.name.name;
        if self.struct_defs.contains_key(name) {
            return Err(Error::DuplicateDef {
                name: name.to_string(),
                span: struct_def.span.into(),
            });
        }

        let mut ty_fields = BumpVec::with_capacity_in(struct_def.fields.len(), self.bump);
        for field in struct_def.fields.iter() {
            let field_ty = self.lower_type(&field.ty, &mut Vec::new());
            ty_fields.push(typed::StructField {
                ident: typed::Ident {
                    name: field.ident.name,
                    span: field.ident.span,
                    ty: field_ty,
                },
                ty: field_ty,
                span: field.span,
            });
        }

        let ty = self.types.intern(TypeKind::Struct(name));
        self.struct_defs.insert(
            name,
            typed::StructDef {
                name: typed::TypeIdent {
                    name,
                    span: struct_def.name.span,
                },
                fields: ty_fields.into_bump_slice(),
                span: struct_def.span,
                ty,
            },
        );

        Ok(())
    }

    fn visit_seq(
        &mut self,
        stmts: &'ast [Stmt<'ast>],
        expr: &'ast Expr<'ast>,
    ) -> Result<(), Error> {
        let answer = self.new_var();
        let ty_stmts = self.scope(|this| {
            let mut ty_stmts = BumpVec::with_capacity_in(stmts.len(), this.bump);
            for stmt in stmts {
                let ty_stmt = match stmt {
                    Stmt::Bind(bind) => {
                        this.visit_bind(bind, None)?;
                        typed::Stmt::Bind(this.last_binding.take().unwrap())
                    }
                    Stmt::Assign(assign) => typed::Stmt::Assign(this.visit_assign(assign)?),
                    Stmt::Handle(handle) => typed::Stmt::Handle(this.visit_handle(handle, answer)?),
                    Stmt::Expr(expr) => {
                        this.visit_expr(expr)?;
                        typed::Stmt::Expr(this.alloc_expr())
                    }
                };

                ty_stmts.push(ty_stmt);
            }

            this.visit_expr(expr)?;
            Ok(ty_stmts)
        })?;

        let ty_expr = self.alloc_expr();
        self.unify(ty_expr.ty, answer, expr.span())?;

        self.set_expr(
            typed::ExprKind::Seq {
                stmts: ty_stmts.into_bump_slice(),
                expr: ty_expr,
            },
            stmts
                .first()
                .map_or(expr.span(), |s| s.span())
                .to(expr.span()),
            ty_expr.ty,
        );
        Ok(())
    }

    fn visit_app(&mut self, lhs: &'ast Expr<'ast>, rhs: &'ast Expr<'ast>) -> Result<(), Error> {
        self.visit_expr(lhs)?;
        let ty_lhs = self.alloc_expr();

        if let TypeKind::List(elem) = self.types.kind(ty_lhs.ty) {
            self.visit_expr(rhs)?;
            let ty_rhs = self.alloc_expr();
            self.unify(ty_rhs.ty, Types::NUMBER, rhs.span())?;
            self.set_expr(
                typed::ExprKind::App {
                    lhs: ty_lhs,
                    rhs: ty_rhs,
                },
                lhs.span().to(rhs.span()),
                elem,
            );
            return Ok(());
        }

        let expected = match self.types.kind(ty_lhs.ty) {
            TypeKind::Lambda(param, _) => Some(param),
            _ => None,
        };
        self.visit_expected(rhs, expected)?;
        let ty_rhs = self.alloc_expr();

        let ret_ty = self.new_var();
        let expected_func_ty = self.types.intern(TypeKind::Lambda(ty_rhs.ty, ret_ty));
        self.unify(ty_lhs.ty, expected_func_ty, lhs.span())?;

        self.set_expr(
            typed::ExprKind::App {
                lhs: ty_lhs,
                rhs: ty_rhs,
            },
            lhs.span().to(rhs.span()),
            ret_ty,
        );
        Ok(())
    }

    fn visit_expected(
        &mut self,
        expr: &'ast Expr<'ast>,
        expected: Option<TypeId>,
    ) -> Result<(), Error> {
        match expr {
            Expr::Lambda { params, body, .. } => self.visit_lambda(params, body, expected),
            _ => self.visit_expr(expr),
        }
    }

    fn visit_lambda(
        &mut self,
        params: &'ast [Param<'ast>],
        body: &'ast Expr<'ast>,
        mut expected: Option<TypeId>,
    ) -> Result<(), Error> {
        let ty_params = self.closure(|this| {
            this.scope(|this| {
                let mut ty_params = BumpVec::with_capacity_in(params.len(), this.bump);
                let mut vars = Vec::new();
                for param in params {
                    let tv = this.new_var();
                    if let Some(constraint) = &param.constraint {
                        this.check_type(constraint, param.ident.span)?;
                        let constraint = this.lower_type(constraint, &mut vars);
                        this.unify(tv, constraint, param.ident.span)?;
                    }

                    expected = match expected.map(|ty| this.types.kind(ty)) {
                        Some(TypeKind::Lambda(expected_param, rest)) => {
                            this.unify(tv, expected_param, param.ident.span)?;
                            Some(rest)
                        }
                        _ => None,
                    };

                    this.scope.extend(param.ident.name, Scheme::mono(tv));
                    ty_params.push(typed::Param {
                        ident: typed::Ident {
                            name: param.ident.name,
                            span: param.ident.span,
                            ty: tv,
                        },
                        ty: tv,
                        span: param.span,
                    });
                }

                this.visit_expr(body)?;
                Ok(ty_params)
            })
        })?;
        let ty_body = self.alloc_expr();

        let mut lambda_ty = ty_body.ty;
        for param in ty_params.iter().rev() {
            lambda_ty = self.types.intern(TypeKind::Lambda(param.ty, lambda_ty));
        }

        self.set_expr(
            typed::ExprKind::Lambda {
                params: ty_params.into_bump_slice(),
                body: ty_body,
            },
            params
                .first()
                .map_or(body.span(), |p| p.span)
                .to(body.span()),
            lambda_ty,
        );
        Ok(())
    }

    fn visit_list(&mut self, list: &'ast List<'ast>) -> Result<(), Error> {
        let elem_ty = self.new_var();
        let mut ty_exprs = BumpVec::with_capacity_in(list.exprs.len(), self.bump);

        for expr in list.exprs.iter() {
            self.visit_expr(expr)?;
            let ty_expr = self.take_expr();
            self.unify(elem_ty, ty_expr.ty, expr.span())?;
            ty_exprs.push(ty_expr);
        }

        let ty = self.types.intern(TypeKind::List(elem_ty));
        self.set_expr(
            typed::ExprKind::List(typed::List {
                exprs: ty_exprs.into_bump_slice(),
                span: list.span,
                ty,
            }),
            list.span,
            ty,
        );
        Ok(())
    }

    fn visit_struct_access(
        &mut self,
        expr: &'ast Expr<'ast>,
        ident: &'ast Ident<'ast>,
    ) -> Result<(), Error> {
        self.visit_expr(expr)?;
        let ty_expr = self.alloc_expr();

        let TypeKind::Struct(name) = self.types.kind(ty_expr.ty) else {
            return Err(Error::UnexpectedType {
                t1: format!(
                    "Expected struct type, found {}",
                    self.types.to_type(ty_expr.ty)
                ),
                t2: "Struct".to_string(),
                span: expr.span().into(),
            });
        };

        let struct_def = self
            .struct_defs
            .get(name)
            .ok_or_else(|| Error::UnknownType {
                name: name.to_string(),
                span: expr.span().into(),
            })?;

        let field_ty = struct_def
            .fields
            .iter()
            .find(|f| f.ident.name == ident.name)
            .map(|f| f.ty)
            .ok_or_else(|| Error::UndefinedIdent {
                name: ident.name.to_string(),
                span: ident.span.into(),
            })?;

        self.set_expr(
            typed::ExprKind::StructAccess {
                expr: ty_expr,
                ident: typed::Ident {
                    name: ident.name,
                    span: ident.span,
                    ty: field_ty,
                },
            },
            expr.span().to(ident.span),
            field_ty,
        );
        Ok(())
    }

    fn visit_if_expr(
        &mut self,
        cond: &'ast Expr<'ast>,
        then_expr: &'ast Expr<'ast>,
        else_expr: &'ast Expr<'ast>,
    ) -> Result<(), Error> {
        self.visit_expr(cond)?;
        let ty_cond = self.alloc_expr();
        self.unify(ty_cond.ty, Types::BOOL, cond.span())?;

        self.visit_expr(then_expr)?;
        let ty_then = self.alloc_expr();
        self.visit_expr(else_expr)?;
        let ty_else = self.alloc_expr();
        self.unify(ty_then.ty, ty_else.ty, then_expr.span())?;

        self.set_expr(
            typed::ExprKind::If {
                cond: ty_cond,
                then_expr: ty_then,
                else_expr: ty_else,
            },
            cond.span().to(else_expr.span()),
            ty_then.ty,
        );
        Ok(())
    }

    fn visit_while(&mut self, cond: &'ast Expr<'ast>, body: &'ast Expr<'ast>) -> Result<(), Error> {
        self.visit_expr(cond)?;
        let ty_cond = self.alloc_expr();
        self.unify(ty_cond.ty, Types::BOOL, cond.span())?;

        self.visit_expr(body)?;
        let ty_body = self.alloc_expr();
        self.unify(ty_body.ty, Types::UNIT, body.span())?;

        self.set_expr(
            typed::ExprKind::While {
                cond: ty_cond,
                body: ty_body,
            },
            cond.span().to(body.span()),
            Types::UNIT,
        );

        Ok(())
    }

    fn visit_effect(&mut self, ident: &'ast Ident<'ast>) -> Result<(), Error> {
        let effect = self.effect(ident)?;
        let (params, ret) = self.effect_signature(effect, false);
        let ty = self.lambda_type(&params, ret);

        self.set_expr(
            typed::ExprKind::Effect {
                ident: typed::Ident {
                    name: ident.name,
                    span: ident.span,
                    ty,
                },
                arity: params.len(),
            },
            ident.span,
            ty,
        );

        Ok(())
    }

    fn visit_ref(&mut self, expr: &'ast Expr<'ast>, span: Span) -> Result<(), Error> {
        if let Expr::Ident(ident) = expr {
            let Some(binding) = self.scope.get(ident.name) else {
                return Err(Error::UndefinedIdent {
                    name: ident.name.to_string(),
                    span: ident.span.into(),
                });
            };

            if binding.mutable.is_none() {
                return Err(Error::NotMutable {
                    name: ident.name.to_string(),
                    span: ident.span.into(),
                });
            }

            self.check_capture(ident, binding)?;

            let inner = binding.scheme.ty;
            let ty = self.types.intern(TypeKind::Ref(inner));

            self.set_expr(
                typed::ExprKind::RefVar(typed::Ident {
                    name: ident.name,
                    span: ident.span,
                    ty,
                }),
                span,
                ty,
            );

            return Ok(());
        };

        self.visit_expr(expr)?;
        let inner = self.alloc_expr();

        let ty = self.types.intern(TypeKind::Ref(inner.ty));
        self.set_expr(typed::ExprKind::RefNew(inner), span, ty);
        Ok(())
    }

    fn visit_deref(&mut self, expr: &'ast Expr<'ast>, span: Span) -> Result<(), Error> {
        self.visit_expr(expr)?;
        let inner = self.alloc_expr();

        let ty = self.new_var();
        let ref_ty = self.types.intern(TypeKind::Ref(ty));

        self.unify(inner.ty, ref_ty, span)?;

        self.set_expr(typed::ExprKind::Deref(inner), span, ty);

        Ok(())
    }

    fn visit_store(
        &mut self,
        target: &'ast Expr<'ast>,
        value: &'ast Expr<'ast>,
        span: Span,
    ) -> Result<(), Error> {
        self.visit_expr(target)?;
        let target = self.alloc_expr();

        self.visit_expr(value)?;
        let value = self.alloc_expr();

        let ref_ty = self.types.intern(TypeKind::Ref(value.ty));
        self.unify(target.ty, ref_ty, span)?;

        #[rustfmt::skip]
        self.set_expr(
            typed::ExprKind::Store {
                target,
                value
            },
            span,
            Types::UNIT
        );

        Ok(())
    }
}
