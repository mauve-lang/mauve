use crate::ast::typed;
use crate::lexer::TokenIter;
use crate::parser::Parser;
use crate::target::eval::{Eval, NativeFn, Object, Value};
use crate::types::{Type, TypeChecker};
use bumpalo::Bump;
use logos::Lexer;
use std::collections::HashMap;

pub struct Handle(u32);

pub enum Arg<'a> {
    Value(Value),
    Handle(Handle),
    Ref(&'a Handle),
}

impl From<Value> for Arg<'_> {
    fn from(value: Value) -> Self {
        Arg::Value(value)
    }
}

impl From<Handle> for Arg<'_> {
    fn from(handle: Handle) -> Self {
        Arg::Handle(handle)
    }
}

impl<'a> From<&'a Handle> for Arg<'a> {
    fn from(handle: &'a Handle) -> Self {
        Arg::Ref(handle)
    }
}

#[derive(thiserror::Error, miette::Diagnostic, Debug)]
pub enum Error {
    #[error("undefined function {0}")]
    UndefinedFn(String),
    #[error("{name} takes {expected} arguments, found {found}")]
    Arity {
        name: String,
        expected: usize,
        found: usize,
    },
    #[error("argument {index} of {name} should be {expected}")]
    ArgType {
        name: String,
        index: usize,
        expected: String,
    },
}

pub struct Program {
    state: State,
    arena: Arena,
}

impl Program {
    pub fn load(
        source: impl Into<Box<str>>,
        natives: HashMap<String, NativeFn>,
    ) -> Result<Self, crate::Error> {
        dumpster::unsync::set_collect_condition(|info| {
            info.n_gcs_dropped_since_last_collect() > 10_000
        });

        let arena = Arena::new(source.into());
        let state = State::new(arena.source(), arena.bump(), natives)?;
        Ok(Self { state, arena })
    }

    pub fn source(&self) -> &str {
        self.arena.source()
    }

    pub fn run_main(&mut self) -> Value {
        let object = self.state.eval.run_main(self.state.program.expr);
        self.state.eval.value(&object)
    }

    pub fn signature(&self, name: &str) -> Option<Type> {
        let f = self.state.eval.fn_def(name)?;
        Some(self.state.program.types.to_type(f.name.ty))
    }

    pub fn call(&mut self, name: &str, args: Vec<Arg<'_>>) -> Result<Handle, crate::Error> {
        let object = self.state.call(name, args)?;
        Ok(self.state.hold(object))
    }

    pub fn run(&mut self, name: &str, args: Vec<Arg<'_>>) -> Result<(), crate::Error> {
        self.state.call(name, args)?;
        Ok(())
    }

    pub fn value(&self, handle: &Handle) -> Value {
        self.state.eval.value(self.state.get(handle))
    }

    pub fn dup(&mut self, handle: &Handle) -> Handle {
        let object = self.state.get(handle).clone();
        self.state.hold(object)
    }

    pub fn free(&mut self, handle: Handle) {
        self.state.take(handle);
    }
}

struct Arena {
    source: *mut str,
    bump: *mut Bump,
}

impl Arena {
    fn new(source: Box<str>) -> Self {
        Self {
            source: Box::into_raw(source),
            bump: Box::into_raw(Box::new(Bump::new())),
        }
    }

    fn source(&self) -> &'static str {
        unsafe { &*self.source }
    }

    fn bump(&self) -> &'static Bump {
        unsafe { &*self.bump }
    }
}

impl Drop for Arena {
    fn drop(&mut self) {
        dumpster::unsync::collect();
        unsafe {
            drop(Box::from_raw(self.bump));
            drop(Box::from_raw(self.source));
        }
    }
}

struct State {
    eval: Eval,
    program: typed::Program<'static>,
    handles: Vec<Option<Object>>,
    free: Vec<u32>,
}

impl State {
    fn new(
        source: &'static str,
        bump: &'static Bump,
        natives: HashMap<String, NativeFn>,
    ) -> Result<Self, crate::Error> {
        let ast = Parser::new(TokenIter::from(Lexer::new(source)), source, bump).parse()?;
        let ast = bump.alloc(ast);

        let native_types = natives
            .iter()
            .map(|(name, native)| (name.clone(), native.ty()))
            .collect();

        let mut checker = TypeChecker::new_with_native(bump, native_types);
        checker.visit_program(ast)?;
        let program = checker.consume()?;

        Ok(Self {
            eval: Eval::new(bump, &program, natives),
            program,
            handles: Vec::new(),
            free: Vec::new(),
        })
    }

    fn call(&mut self, name: &str, args: Vec<Arg<'_>>) -> Result<Object, Error> {
        let f = self
            .eval
            .fn_def(name)
            .ok_or_else(|| Error::UndefinedFn(name.to_string()))?;

        let args = if args.is_empty() {
            vec![Arg::Value(Value::Unit)]
        } else {
            args
        };

        if args.len() != f.params.len() {
            return Err(Error::Arity {
                name: name.to_string(),
                expected: f.params.len(),
                found: args.len(),
            });
        }

        for (index, (arg, param)) in args.iter().zip(f.params).enumerate() {
            let Arg::Value(value) = arg else {
                continue;
            };

            let expected = self.program.types.to_type(param.ty);
            if !self.check(value, &expected) {
                return Err(Error::ArgType {
                    name: name.to_string(),
                    index,
                    expected: expected.to_string(),
                });
            }
        }

        let args = args
            .into_iter()
            .map(|arg| match arg {
                Arg::Value(value) => self.eval.object(&value),
                Arg::Handle(handle) => self.take(handle),
                Arg::Ref(handle) => self.get(handle).clone(),
            })
            .collect();

        Ok(self.eval.call(f, args))
    }

    fn check(&self, value: &Value, ty: &Type) -> bool {
        match (value, ty) {
            (_, Type::Var(_)) => true,
            (Value::Number(_), Type::Number)
            | (Value::String(_), Type::String)
            | (Value::Bool(_), Type::Bool)
            | (Value::Unit, Type::Unit)
            | (Value::NativeFn(_), Type::Lambda(..)) => true,
            (Value::List(items), Type::List(ty)) => items.iter().all(|item| self.check(item, ty)),
            (Value::Struct(name, fields), Type::Struct(expected)) if **name == *expected => {
                self.check_fields(name, fields)
            }
            _ => false,
        }
    }

    fn check_fields(&self, name: &str, fields: &HashMap<String, Value>) -> bool {
        let Some(def) = self.program.structs.iter().find(|s| s.name.name == name) else {
            return false;
        };

        fields.len() == def.fields.len()
            && def.fields.iter().all(|field| {
                fields
                    .get(field.ident.name)
                    .is_some_and(|value| self.check(value, &self.program.types.to_type(field.ty)))
            })
    }

    fn hold(&mut self, object: Object) -> Handle {
        match self.free.pop() {
            Some(slot) => {
                self.handles[slot as usize] = Some(object);
                Handle(slot)
            }
            None => {
                self.handles.push(Some(object));
                Handle(self.handles.len() as u32 - 1)
            }
        }
    }

    fn get(&self, handle: &Handle) -> &Object {
        self.handles[handle.0 as usize].as_ref().unwrap()
    }

    fn take(&mut self, handle: Handle) -> Object {
        self.free.push(handle.0);
        self.handles[handle.0 as usize].take().unwrap()
    }
}
