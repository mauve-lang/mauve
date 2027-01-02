use crate::ast::{EffectKind, typed};
use crate::types::Type;
use bumpalo::Bump;
use dumpster::unsync::Gc;
use dumpster::{TraceWith, Visitor};
use rpds::HashTrieMap;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub struct NativeFn {
    pub name: String,
    pub params: Vec<Type>,
    pub ret: Type,
    pub fun: Box<dyn Fn(&[Value]) -> Value + 'static>,
}

impl NativeFn {
    pub fn ty(&self) -> Type {
        let unit = [Type::Unit];
        let params = if self.params.is_empty() {
            &unit[..]
        } else {
            &self.params[..]
        };

        params.iter().rev().fold(self.ret.clone(), |ret, param| {
            Type::Lambda(Box::new(param.clone()), Box::new(ret))
        })
    }
}

impl std::fmt::Debug for NativeFn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeFn")
            .field("name", &self.name)
            .field("params", &self.params)
            .field("ret", &self.ret)
            .finish()
    }
}

impl PartialEq for NativeFn {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.params == other.params && self.ret == other.ret
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    String(Rc<String>),
    Bool(bool),
    Struct(Rc<String>, Rc<HashMap<String, Value>>),
    List(Rc<Vec<Value>>),
    Lambda,
    Unit,
    NativeFn(Rc<NativeFn>),
}

#[derive(Debug, Clone)]
pub enum Object {
    Number(f64),
    String(Rc<String>),
    Bool(bool),
    Struct(&'static str, Gc<HashMap<&'static str, Object>>),
    List(Gc<Vec<Object>>),
    Lambda {
        params: &'static [typed::Param<'static>],
        body: &'static typed::Expr<'static>,
        scope: Scope,
    },
    Unit,
    NativeFn {
        native: Rc<NativeFn>,
        args: Vec<Object>,
    },
    Effect {
        name: &'static str,
        arity: usize,
        args: Vec<Object>,
    },
    Continuation(Rc<[Frame]>),
    Ref(Gc<RefCell<Object>>),
    Cell(Gc<RefCell<Object>>),
}

unsafe impl<V: Visitor> TraceWith<V> for Object {
    fn accept(&self, visitor: &mut V) -> Result<(), ()> {
        match self {
            Object::Struct(_, fields) => fields.accept(visitor),
            Object::List(items) => items.accept(visitor),
            Object::Cell(cell) | Object::Ref(cell) => cell.accept(visitor),
            Object::NativeFn { args, .. } | Object::Effect { args, .. } => args.accept(visitor),
            _ => Ok(()),
        }
    }
}

#[derive(Debug)]
pub struct Handler {
    kind: EffectKind,
    value: Object,
    context: Context,
    delimiter: Rc<()>,
}

type Context = HashTrieMap<&'static str, Rc<Handler>>;

#[derive(Debug, Clone, Default)]
pub struct Scope {
    vars: HashTrieMap<&'static str, Object>,
    context: Context,
}

impl Scope {
    #[inline]
    pub fn get(&self, name: &str) -> &Object {
        self.vars.get(name).unwrap()
    }

    #[inline]
    pub fn try_get(&self, name: &str) -> Option<&Object> {
        self.vars.get(name)
    }

    #[inline]
    pub fn insert(&self, key: &'static str, value: Object) -> Self {
        Self {
            vars: self.vars.insert(key, value),
            context: self.context.clone(),
        }
    }

    fn handle(&self, name: &'static str, handler: Rc<Handler>) -> Self {
        self.with_context(self.context.insert(name, handler))
    }

    fn with_context(&self, context: Context) -> Self {
        Self {
            vars: self.vars.clone(),
            context,
        }
    }
}

enum Control {
    Eval(&'static typed::Expr<'static>, Scope),
    Return(Object),
}

#[derive(Debug, Clone)]
pub enum Frame {
    Unary(typed::UnaryOp),
    BinaryRhs(typed::BinaryOp, &'static typed::Expr<'static>, Scope),
    Binary(typed::BinaryOp, Object),
    Access(&'static str),
    App(&'static typed::Expr<'static>, Scope),
    AppEvalArgs(Object, Context),
    AppEvalFn(Object, Context),
    If(
        &'static typed::Expr<'static>,
        &'static typed::Expr<'static>,
        Scope,
    ),
    WhileCond {
        cond: &'static typed::Expr<'static>,
        body: &'static typed::Expr<'static>,
        scope: Scope,
    },
    WhileBody {
        cond: &'static typed::Expr<'static>,
        body: &'static typed::Expr<'static>,
        scope: Scope,
    },
    Seq {
        stmt: &'static typed::Stmt<'static>,
        rest: &'static [typed::Stmt<'static>],
        expr: &'static typed::Expr<'static>,
        scope: Scope,
    },
    List {
        rest: &'static [typed::Expr<'static>],
        items: Vec<Object>,
        scope: Scope,
    },
    Struct {
        name: &'static str,
        field: &'static str,
        rest: &'static [typed::Bind<'static>],
        values: HashMap<&'static str, Object>,
        scope: Scope,
    },
    RefNew,
    Deref,
    Store(Object),
    StoreTarget(&'static typed::Expr<'static>, Scope),
    Delimiter(Rc<()>),
}

pub struct Eval {
    frames: Vec<Frame>,
    fns: HashMap<&'static str, typed::FnDef<'static>>,
    structs: HashMap<&'static str, typed::StructDef<'static>>,
    globals: Scope,
}

impl Eval {
    pub fn new(
        bump: &'static Bump,
        program: &typed::Program<'static>,
        natives: HashMap<String, NativeFn>,
    ) -> Self {
        let mut globals = Scope::default();
        for (name, native) in natives {
            let object = Object::NativeFn {
                native: Rc::new(native),
                args: Vec::new(),
            };
            globals = globals.insert(bump.alloc_str(&name), object);
        }

        Self {
            frames: Vec::new(),
            fns: program.fns.iter().map(|f| (f.name.name, *f)).collect(),
            structs: program.structs.iter().map(|s| (s.name.name, *s)).collect(),
            globals,
        }
    }

    pub fn fn_def(&self, name: &str) -> Option<typed::FnDef<'static>> {
        self.fns.get(name).copied()
    }

    pub fn run_main(&mut self, expr: &'static typed::Expr<'static>) -> Object {
        self.run(Control::Eval(expr, self.globals.clone()))
    }

    pub fn call(&mut self, f: typed::FnDef<'static>, args: Vec<Object>) -> Object {
        for arg in args.into_iter().rev() {
            self.frames
                .push(Frame::AppEvalFn(arg, self.globals.context.clone()));
        }

        let lambda = Object::Lambda {
            params: f.params,
            body: f.body,
            scope: self.globals.clone(),
        };

        self.run(Control::Return(lambda))
    }

    fn run(&mut self, mut control: Control) -> Object {
        loop {
            control = match control {
                Control::Eval(expr, scope) => self.eval(expr, scope),
                Control::Return(value) => match self.frames.pop() {
                    Some(frame) => self.resume(frame, value),
                    None => return value,
                },
            };
        }
    }

    fn eval(&mut self, expr: &'static typed::Expr<'static>, scope: Scope) -> Control {
        use typed::ExprKind;

        match expr.kind {
            ExprKind::Number(num) => Control::Return(Object::Number(num.0)),
            ExprKind::String(s) => Control::Return(Object::String(Rc::new(s.0.to_string()))),
            ExprKind::Bool(b) => Control::Return(Object::Bool(b)),
            ExprKind::Unit => Control::Return(Object::Unit),
            ExprKind::List(list) => {
                self.list(list.exprs, Vec::with_capacity(list.exprs.len()), scope)
            }
            ExprKind::Ident(ident) => {
                let object = match scope.try_get(ident.name) {
                    Some(Object::Cell(cell)) => cell.borrow().clone(),
                    Some(object) => object.clone(),
                    None => {
                        let f = self.fns[ident.name];
                        Object::Lambda {
                            params: f.params,
                            body: f.body,
                            scope: self.globals.clone(),
                        }
                    }
                };

                Control::Return(object)
            }
            ExprKind::Unary { op, expr } => {
                self.frames.push(Frame::Unary(op));
                Control::Eval(expr, scope)
            }
            ExprKind::Binary { op, lhs, rhs, .. } => {
                self.frames.push(Frame::BinaryRhs(op, rhs, scope.clone()));
                Control::Eval(lhs, scope)
            }
            ExprKind::StructAccess { expr, ident } => {
                self.frames.push(Frame::Access(ident.name));
                Control::Eval(expr, scope)
            }
            ExprKind::Lambda { params, body } => Control::Return(Object::Lambda {
                params,
                body,
                scope,
            }),
            ExprKind::Seq { stmts, expr } => self.seq(stmts, expr, scope),
            ExprKind::Struct { name, fields } => self.fields(
                name.name,
                fields,
                HashMap::with_capacity(fields.len()),
                scope,
            ),
            ExprKind::App { lhs, rhs } => {
                self.frames.push(Frame::App(rhs, scope.clone()));
                Control::Eval(lhs, scope)
            }
            ExprKind::If {
                cond,
                then_expr,
                else_expr,
            } => {
                self.frames
                    .push(Frame::If(then_expr, else_expr, scope.clone()));
                Control::Eval(cond, scope)
            }
            ExprKind::Effect { ident, arity } => Control::Return(Object::Effect {
                name: ident.name,
                arity,
                args: Vec::new(),
            }),
            ExprKind::While { cond, body } => self.while_cond(cond, body, scope),
            ExprKind::RefVar(ident) => match scope.get(ident.name) {
                Object::Cell(cell) => Control::Return(Object::Ref(cell.clone())),
                _ => unreachable!(),
            },
            ExprKind::RefNew(expr) => {
                self.frames.push(Frame::RefNew);
                Control::Eval(expr, scope)
            }
            ExprKind::Deref(expr) => {
                self.frames.push(Frame::Deref);
                Control::Eval(expr, scope)
            }
            ExprKind::Store { target, value } => {
                self.frames.push(Frame::StoreTarget(value, scope.clone()));
                Control::Eval(target, scope)
            }
        }
    }

    fn while_cond(
        &mut self,
        cond: &'static typed::Expr<'static>,
        body: &'static typed::Expr<'static>,
        scope: Scope,
    ) -> Control {
        self.frames.push(Frame::WhileCond {
            cond,
            body,
            scope: scope.clone(),
        });

        Control::Eval(cond, scope)
    }

    fn resume(&mut self, frame: Frame, value: Object) -> Control {
        match frame {
            Frame::Unary(op) => Control::Return(unary(op, value)),
            Frame::BinaryRhs(op, rhs, scope) => {
                self.frames.push(Frame::Binary(op, value));
                Control::Eval(rhs, scope)
            }
            Frame::Binary(op, lhs) => Control::Return(binary(op, lhs, value)),
            Frame::Access(name) => match value {
                Object::Struct(_, fields) => Control::Return(fields[name].clone()),
                _ => unreachable!(),
            },
            Frame::App(rhs, scope) => {
                self.frames
                    .push(Frame::AppEvalArgs(value, scope.context.clone()));
                Control::Eval(rhs, scope)
            }
            Frame::AppEvalArgs(f, context) => self.apply(f, value, context),
            Frame::AppEvalFn(arg, context) => self.apply(value, arg, context),
            Frame::If(then_expr, else_expr, scope) => match value {
                Object::Bool(true) => Control::Eval(then_expr, scope),
                Object::Bool(false) => Control::Eval(else_expr, scope),
                _ => unreachable!(),
            },
            Frame::Seq {
                stmt,
                rest,
                expr,
                scope,
            } => {
                let scope = match stmt {
                    typed::Stmt::Bind(bind) if bind.mutable => {
                        scope.insert(bind.ident.name, Object::Cell(Gc::new(RefCell::new(value))))
                    }
                    typed::Stmt::Bind(bind) => scope.insert(bind.ident.name, value),
                    typed::Stmt::Handle(handle) => {
                        let handler = Rc::new(Handler {
                            kind: handle.kind,
                            value,
                            context: scope.context.clone(),
                            delimiter: self.delimiter(handle.kind),
                        });

                        scope.handle(handle.ident.name, handler)
                    }
                    typed::Stmt::Expr(_) => scope,
                    typed::Stmt::Assign(assign) => {
                        let Object::Cell(cell) = scope.get(assign.ident.name) else {
                            unreachable!()
                        };

                        cell.replace(value);
                        scope
                    }
                };

                self.seq(rest, expr, scope)
            }
            Frame::List {
                rest,
                mut items,
                scope,
            } => {
                items.push(value);
                self.list(rest, items, scope)
            }
            Frame::Struct {
                name,
                field,
                rest,
                mut values,
                scope,
            } => {
                values.insert(field, value);
                self.fields(name, rest, values, scope)
            }
            Frame::Delimiter(_) => Control::Return(value),
            Frame::WhileCond { cond, body, scope } => match value {
                Object::Bool(true) => {
                    self.frames.push(Frame::WhileBody {
                        cond,
                        body,
                        scope: scope.clone(),
                    });
                    Control::Eval(body, scope)
                }
                Object::Bool(false) => Control::Return(Object::Unit),
                _ => unreachable!(),
            },
            Frame::WhileBody { cond, body, scope } => self.while_cond(cond, body, scope),
            Frame::RefNew => Control::Return(Object::Ref(Gc::new(RefCell::new(value)))),
            Frame::Deref => match value {
                Object::Ref(cell) => Control::Return(cell.borrow().clone()),
                _ => unreachable!(),
            },
            Frame::Store(target) => match target {
                Object::Ref(cell) => {
                    cell.replace(value);
                    Control::Return(Object::Unit)
                }
                _ => unreachable!(),
            },
            Frame::StoreTarget(expr, scope) => {
                self.frames.push(Frame::Store(value));
                Control::Eval(expr, scope)
            }
        }
    }

    fn delimiter(&mut self, kind: EffectKind) -> Rc<()> {
        if let Some(Frame::Delimiter(delimiter)) = self.frames.last() {
            return delimiter.clone();
        }

        let delimiter = Rc::new(());
        if kind == EffectKind::Ctl {
            self.frames.push(Frame::Delimiter(delimiter.clone()));
        }
        delimiter
    }

    fn capture(&mut self, handler: &Rc<Handler>) -> Object {
        let mut frames = Vec::new();

        while let Some(frame) = self.frames.pop() {
            let found = matches!(&frame, Frame::Delimiter(delimiter) if Rc::ptr_eq(delimiter, &handler.delimiter));
            frames.push(frame);

            if found {
                break;
            }
        }

        frames.reverse();
        Object::Continuation(frames.into())
    }

    fn seq(
        &mut self,
        stmts: &'static [typed::Stmt<'static>],
        expr: &'static typed::Expr<'static>,
        scope: Scope,
    ) -> Control {
        let Some((stmt, rest)) = stmts.split_first() else {
            return Control::Eval(expr, scope);
        };

        let value = match stmt {
            typed::Stmt::Bind(bind) => bind.expr,
            typed::Stmt::Handle(handle) => handle.expr,
            typed::Stmt::Expr(expr) => expr,
            typed::Stmt::Assign(assign) => assign.expr,
        };

        self.frames.push(Frame::Seq {
            stmt,
            rest,
            expr,
            scope: scope.clone(),
        });
        Control::Eval(value, scope)
    }

    fn list(
        &mut self,
        exprs: &'static [typed::Expr<'static>],
        items: Vec<Object>,
        scope: Scope,
    ) -> Control {
        let Some((first, rest)) = exprs.split_first() else {
            return Control::Return(Object::List(Gc::new(items)));
        };

        self.frames.push(Frame::List {
            rest,
            items,
            scope: scope.clone(),
        });
        Control::Eval(first, scope)
    }

    fn fields(
        &mut self,
        name: &'static str,
        fields: &'static [typed::Bind<'static>],
        values: HashMap<&'static str, Object>,
        scope: Scope,
    ) -> Control {
        let Some((field, rest)) = fields.split_first() else {
            return Control::Return(Object::Struct(name, Gc::new(values)));
        };

        self.frames.push(Frame::Struct {
            name,
            field: field.ident.name,
            rest,
            values,
            scope: scope.clone(),
        });

        Control::Eval(field.expr, scope)
    }

    fn apply(&mut self, f: Object, arg: Object, context: Context) -> Control {
        match f {
            Object::Lambda {
                params,
                body,
                scope,
            } => {
                let (param, rest) = params.split_first().unwrap();
                let scope = scope.insert(param.ident.name, arg);

                if rest.is_empty() {
                    Control::Eval(body, scope.with_context(context))
                } else {
                    Control::Return(Object::Lambda {
                        params: rest,
                        body,
                        scope,
                    })
                }
            }
            Object::NativeFn { native, mut args } => {
                args.push(arg);
                if args.len() < native.params.len().max(1) {
                    return Control::Return(Object::NativeFn { native, args });
                }

                let values: Vec<Value> = args[..native.params.len()]
                    .iter()
                    .map(|arg| self.value(arg))
                    .collect();
                let result = (native.fun)(&values);
                Control::Return(self.object(&result))
            }
            Object::Effect {
                name,
                arity,
                mut args,
            } => {
                args.push(arg);
                if args.len() < arity {
                    Control::Return(Object::Effect { name, arity, args })
                } else {
                    self.perform(name, args, context)
                }
            }
            Object::Continuation(frames) => {
                self.frames.extend(frames.iter().cloned());
                Control::Return(arg)
            }
            Object::List(items) => {
                let Object::Number(index) = arg else {
                    unreachable!()
                };
                match items.get(index as usize) {
                    Some(item) if index.fract() == 0.0 && index >= 0.0 => {
                        Control::Return(item.clone())
                    }
                    _ => panic!(
                        "index {index} out of bounds for list of length {}",
                        items.len()
                    ),
                }
            }
            _ => unreachable!(),
        }
    }

    fn perform(&mut self, name: &str, args: Vec<Object>, context: Context) -> Control {
        let handler = context
            .get(name)
            .unwrap_or_else(|| panic!("unhandled effect ~{name}"))
            .clone();

        if handler.kind == EffectKind::Ctl {
            let k = self.capture(&handler);
            self.frames
                .push(Frame::AppEvalFn(k, handler.context.clone()));
        }

        for arg in args.into_iter().rev() {
            self.frames
                .push(Frame::AppEvalFn(arg, handler.context.clone()));
        }

        Control::Return(handler.value.clone())
    }

    pub fn value(&self, object: &Object) -> Value {
        match object {
            Object::Number(n) => Value::Number(*n),
            Object::String(s) => Value::String(s.clone()),
            Object::Bool(b) => Value::Bool(*b),
            Object::Struct(name, fields) => {
                let map = fields
                    .iter()
                    .map(|(key, field)| (key.to_string(), self.value(field)))
                    .collect();
                Value::Struct(Rc::new(name.to_string()), Rc::new(map))
            }
            Object::List(objects) => {
                Value::List(Rc::new(objects.iter().map(|o| self.value(o)).collect()))
            }
            Object::Lambda { .. } | Object::Effect { .. } | Object::Continuation(_) => {
                Value::Lambda
            }
            Object::Unit => Value::Unit,
            Object::NativeFn { native, args } if args.is_empty() => Value::NativeFn(native.clone()),
            Object::NativeFn { .. } => Value::Lambda,
            Object::Cell(_) => unreachable!(),
            Object::Ref(cell) => self.value(&cell.borrow()),
        }
    }

    pub fn object(&self, value: &Value) -> Object {
        match value {
            Value::Number(n) => Object::Number(*n),
            Value::String(s) => Object::String(s.clone()),
            Value::Bool(b) => Object::Bool(*b),
            Value::Struct(name, fields) => {
                let def = self
                    .structs
                    .get(name.as_str())
                    .unwrap_or_else(|| panic!("unknown struct {name}"));

                let map = def
                    .fields
                    .iter()
                    .map(|field| (field.ident.name, self.object(&fields[field.ident.name])))
                    .collect();

                Object::Struct(def.name.name, Gc::new(map))
            }
            Value::List(values) => {
                Object::List(Gc::new(values.iter().map(|v| self.object(v)).collect()))
            }
            Value::Lambda => unreachable!(),
            Value::Unit => Object::Unit,
            Value::NativeFn(native) => Object::NativeFn {
                native: native.clone(),
                args: Vec::new(),
            },
        }
    }
}

fn unary(op: typed::UnaryOp, value: Object) -> Object {
    match (op, value) {
        (typed::UnaryOp::Neg, Object::Number(n)) => Object::Number(-n),
        (typed::UnaryOp::Not, Object::Number(n)) => Object::Bool(n == 0.0),
        (typed::UnaryOp::Not, Object::Bool(b)) => Object::Bool(!b),
        _ => unreachable!(),
    }
}

fn binary(op: typed::BinaryOp, lhs: Object, rhs: Object) -> Object {
    use typed::BinaryOp::*;

    match (lhs, rhs) {
        (Object::Number(l), Object::Number(r)) => match op {
            Add => Object::Number(l + r),
            Sub => Object::Number(l - r),
            Mul => Object::Number(l * r),
            Div => Object::Number(l / r),
            Eq => Object::Bool(l == r),
            NotEq => Object::Bool(l != r),
            Lt => Object::Bool(l < r),
            Gt => Object::Bool(l > r),
            LtEq => Object::Bool(l <= r),
            GtEq => Object::Bool(l >= r),
        },
        (Object::String(l), Object::String(r)) => match op {
            Add => Object::String(Rc::new(l.to_string() + &r)),
            Eq => Object::Bool(l == r),
            NotEq => Object::Bool(l != r),
            _ => unreachable!(),
        },
        (Object::Bool(l), Object::Bool(r)) => match op {
            Eq => Object::Bool(l == r),
            NotEq => Object::Bool(l != r),
            _ => unreachable!(),
        },
        _ => unreachable!(),
    }
}
