use crate::ast::typed;
use crate::types::Type;
use bumpalo::Bump;
use rpds::HashTrieMap;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

pub struct NativeFn {
    pub name: String,
    pub fun: Box<dyn Fn(Value) -> Value + 'static>,
    pub arg_ty: Type,
    pub ret_ty: Type,
}

impl std::fmt::Debug for NativeFn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeFn")
            .field("name", &self.name)
            .field("arg_ty", &self.arg_ty)
            .field("ret_ty", &self.ret_ty)
            .finish()
    }
}

impl PartialEq for NativeFn {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.arg_ty == other.arg_ty && self.ret_ty == other.ret_ty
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
pub struct Thunk<'ast> {
    expr: &'ast typed::Expr<'ast>,
    scope: RefCell<Option<Scope<'ast>>>,
    value: OnceCell<Object<'ast>>,
}

impl<'ast> Thunk<'ast> {
    pub fn new(expr: &'ast typed::Expr<'ast>, scope: Scope<'ast>) -> Self {
        Self {
            expr,
            scope: RefCell::new(Some(scope)),
            value: OnceCell::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Object<'ast> {
    Number(f64),
    String(Rc<String>),
    Bool(bool),
    Struct(&'ast str, Rc<HashMap<&'ast str, Object<'ast>>>),
    List(Rc<Vec<Object<'ast>>>),
    Lambda {
        params: &'ast [typed::Param<'ast>],
        body: &'ast typed::Expr<'ast>,
        scope: Scope<'ast>,
    },
    Thunk(Rc<Thunk<'ast>>),
    Unit,
    NativeFn(Rc<NativeFn>),
    Effect {
        name: &'ast str,
        arity: usize,
        args: Vec<Object<'ast>>,
    },
}

#[derive(Debug)]
pub struct Handler<'ast> {
    value: Object<'ast>,
    context: Context<'ast>,
}

type Context<'ast> = HashTrieMap<&'ast str, Rc<Handler<'ast>>>;

#[derive(Debug, Clone, Default)]
pub struct Scope<'ast> {
    vars: HashTrieMap<&'ast str, Object<'ast>>,
    context: Context<'ast>,
}

impl<'ast> Scope<'ast> {
    #[inline]
    pub fn get(&self, name: &str) -> &Object<'ast> {
        self.vars.get(name).unwrap()
    }

    #[inline]
    pub fn try_get(&self, name: &str) -> Option<&Object<'ast>> {
        self.vars.get(name)
    }

    #[inline]
    pub fn insert(&self, key: &'ast str, value: Object<'ast>) -> Self {
        Self {
            vars: self.vars.insert(key, value),
            context: self.context.clone(),
        }
    }

    fn handle(&self, name: &'ast str, handler: Handler<'ast>) -> Self {
        self.with_context(self.context.insert(name, Rc::new(handler)))
    }

    fn with_context(&self, context: Context<'ast>) -> Self {
        Self {
            vars: self.vars.clone(),
            context,
        }
    }

    fn bind_all(&self, bindings: &'ast [typed::Bind<'ast>]) -> Self {
        bindings.iter().fold(self.clone(), |scope, bind| {
            let thunk = Thunk::new(bind.expr, scope.clone());
            scope.insert(bind.ident.name, Object::Thunk(Rc::new(thunk)))
        })
    }
}

enum Control<'ast> {
    Eval(&'ast typed::Expr<'ast>, Scope<'ast>),
    Return(Object<'ast>),
}

enum Frame<'ast> {
    Update(Rc<Thunk<'ast>>),
    Unary(typed::UnaryOp),
    BinaryRhs(typed::BinaryOp, &'ast typed::Expr<'ast>, Scope<'ast>),
    Binary(typed::BinaryOp, Object<'ast>),
    Access(&'ast str),
    App(&'ast typed::Expr<'ast>, Scope<'ast>),
    Arg(Object<'ast>, Context<'ast>),
    If(
        &'ast typed::Expr<'ast>,
        &'ast typed::Expr<'ast>,
        Scope<'ast>,
    ),
}

pub struct Eval<'ast> {
    bump: &'ast Bump,
    frames: Vec<Frame<'ast>>,
    fns: HashMap<&'ast str, typed::FnDef<'ast>>,
    globals: Scope<'ast>,
}

impl<'ast> Eval<'ast> {
    pub fn new(bump: &'ast Bump, globals: HashMap<String, Value>) -> Self {
        let mut eval = Self {
            bump,
            frames: Vec::new(),
            fns: HashMap::new(),
            globals: Scope::default(),
        };

        for (name, value) in globals {
            let object = eval.object(&value);
            eval.globals = eval.globals.insert(bump.alloc_str(&name), object);
        }

        eval
    }

    pub fn eval_program(&mut self, program: &typed::Program<'ast>) -> Value {
        for f in program.fns.iter() {
            self.fns.insert(f.name.name, *f);
        }

        let object = self.run(Control::Eval(program.expr, self.globals.clone()));
        self.value(object)
    }

    fn run(&mut self, mut control: Control<'ast>) -> Object<'ast> {
        let base = self.frames.len();

        // Control tells us to process something before the next frame
        // else we keep popping the next one until callstack is empty
        // .resume() tells what to do with a returned value
        loop {
            control = match control {
                Control::Eval(expr, scope) => self.eval(expr, scope),
                Control::Return(Object::Thunk(thunk)) => self.force(thunk),
                Control::Return(value) => {
                    if self.frames.len() == base {
                        return value;
                    }

                    let frame = self.frames.pop().unwrap();
                    self.resume(frame, value)
                }
            };
        }
    }

    fn eval(&mut self, expr: &'ast typed::Expr<'ast>, scope: Scope<'ast>) -> Control<'ast> {
        use typed::ExprKind;

        match expr.kind {
            ExprKind::Number(num) => Control::Return(Object::Number(num.0)),
            ExprKind::String(s) => Control::Return(Object::String(Rc::new(s.0.to_string()))),
            ExprKind::Bool(b) => Control::Return(Object::Bool(b)),
            ExprKind::Unit => Control::Return(Object::Unit),
            ExprKind::List(list) => {
                let items = list
                    .exprs
                    .iter()
                    .map(|expr| Object::Thunk(Rc::new(Thunk::new(expr, scope.clone()))))
                    .collect();

                Control::Return(Object::List(Rc::new(items)))
            }
            ExprKind::Ident(ident) => {
                let object = match scope.try_get(ident.name) {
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
            ExprKind::Seq { stmts, expr } => {
                let scope = stmts.iter().fold(scope, |scope, stmt| match stmt {
                    typed::Stmt::Bind(bind) => {
                        let thunk = Thunk::new(bind.expr, scope.clone());
                        scope.insert(bind.ident.name, Object::Thunk(Rc::new(thunk)))
                    }
                    typed::Stmt::Handle(handle) => {
                        let handler = Handler {
                            value: Object::Thunk(Rc::new(Thunk::new(handle.expr, scope.clone()))),
                            context: scope.context.clone(),
                        };

                        scope.handle(handle.ident.name, handler)
                    }
                });

                Control::Eval(expr, scope)
            }
            ExprKind::Struct { name, fields } => {
                let scope = scope.bind_all(fields);
                let fields = fields
                    .iter()
                    .map(|bind| (bind.ident.name, scope.get(bind.ident.name).clone()))
                    .collect();

                Control::Return(Object::Struct(name.name, Rc::new(fields)))
            }
            ExprKind::App { lhs, rhs } => {
                self.frames.push(Frame::App(rhs, scope.clone()));

                Control::Eval(lhs, scope)
            }
            ExprKind::IfExpr {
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
        }
    }

    fn resume(&mut self, frame: Frame<'ast>, value: Object<'ast>) -> Control<'ast> {
        match frame {
            Frame::Update(thunk) => {
                let _ = thunk.value.set(value.clone());
                thunk.scope.take();

                Control::Return(value)
            }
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
                let context = scope.context.clone();
                let arg = Object::Thunk(Rc::new(Thunk::new(rhs, scope)));

                self.apply(value, arg, context)
            }
            Frame::Arg(arg, context) => self.apply(value, arg, context),
            Frame::If(then_expr, else_expr, scope) => match value {
                Object::Bool(true) => Control::Eval(then_expr, scope),
                Object::Bool(false) => Control::Eval(else_expr, scope),
                _ => unreachable!(),
            },
        }
    }

    fn apply(
        &mut self,
        f: Object<'ast>,
        arg: Object<'ast>,
        context: Context<'ast>,
    ) -> Control<'ast> {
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
            Object::NativeFn(native_fn) => {
                let arg = self.value(arg);
                let result = (native_fn.fun)(arg);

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
            _ => unreachable!(),
        }
    }

    fn perform(
        &mut self,
        name: &str,
        args: Vec<Object<'ast>>,
        context: Context<'ast>,
    ) -> Control<'ast> {
        let handler = context
            .get(name)
            .unwrap_or_else(|| panic!("unhandled effect ~{name}"))
            .clone();

        for arg in args.into_iter().rev() {
            self.frames.push(Frame::Arg(arg, handler.context.clone()));
        }

        Control::Return(handler.value.clone())
    }

    fn force(&mut self, thunk: Rc<Thunk<'ast>>) -> Control<'ast> {
        if let Some(value) = thunk.value.get() {
            return Control::Return(value.clone());
        }

        let scope = thunk.scope.borrow().clone().unwrap();
        let control = Control::Eval(thunk.expr, scope);
        self.frames.push(Frame::Update(thunk));

        control
    }

    fn value(&mut self, object: Object<'ast>) -> Value {
        match self.run(Control::Return(object)) {
            Object::Number(n) => Value::Number(n),
            Object::String(s) => Value::String(s),
            Object::Bool(b) => Value::Bool(b),
            Object::Struct(name, fields) => {
                let mut map = HashMap::with_capacity(fields.len());
                for (key, field) in fields.iter() {
                    map.insert(key.to_string(), self.value(field.clone()));
                }

                Value::Struct(Rc::new(name.to_string()), Rc::new(map))
            }
            Object::List(objects) => {
                let list = objects.iter().map(|o| self.value(o.clone())).collect();
                Value::List(Rc::new(list))
            }
            Object::Lambda { .. } | Object::Effect { .. } => Value::Lambda,
            Object::Unit => Value::Unit,
            Object::NativeFn(native_fn) => Value::NativeFn(native_fn),
            Object::Thunk(_) => unreachable!(),
        }
    }

    fn object(&self, value: &Value) -> Object<'ast> {
        match value {
            Value::Number(n) => Object::Number(*n),
            Value::String(s) => Object::String(s.clone()),
            Value::Bool(b) => Object::Bool(*b),
            Value::Struct(name, fields) => {
                let mut map = HashMap::with_capacity(fields.len());
                for (key, field) in fields.iter() {
                    map.insert(&*self.bump.alloc_str(key), self.object(field));
                }

                Object::Struct(self.bump.alloc_str(name), Rc::new(map))
            }
            Value::List(values) => {
                Object::List(Rc::new(values.iter().map(|v| self.object(v)).collect()))
            }
            Value::Lambda => unreachable!(),
            Value::Unit => Object::Unit,
            Value::NativeFn(native_fn) => Object::NativeFn(native_fn.clone()),
        }
    }
}

fn unary<'ast>(op: typed::UnaryOp, value: Object<'ast>) -> Object<'ast> {
    match (op, value) {
        (typed::UnaryOp::Neg, Object::Number(n)) => Object::Number(-n),
        (typed::UnaryOp::Not, Object::Number(n)) => Object::Bool(n == 0.0),
        (typed::UnaryOp::Not, Object::Bool(b)) => Object::Bool(!b),
        _ => unreachable!(),
    }
}

fn binary<'ast>(op: typed::BinaryOp, lhs: Object<'ast>, rhs: Object<'ast>) -> Object<'ast> {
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
