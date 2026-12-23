use bumpalo::Bump;
use logos::Lexer;

pub mod ast;
pub mod lexer;
pub mod parser;
#[cfg(feature = "serde")]
pub mod serialize;
pub mod span;
pub mod target;
pub mod types;

#[cfg(feature = "serde")]
pub use serialize::de::from_str;

pub use crate::target::eval::NativeFn;

pub use crate::target::eval::Value;
pub use crate::types::Type;

use crate::target::eval::Eval;

use std::collections::HashMap;
use std::rc::Rc;

/// run mauve program with pretty printed errors
pub fn run(source: &str) -> Result<Value, miette::Error> {
    let source = String::from(source);
    eval(&source).map_err(|error| miette::Error::new(error).with_source_code(source))
}

/// run mauve program with pretty printed errors and custom native functions
pub fn run_with_native_functions(
    source: &str,
    native_functions: HashMap<String, NativeFn>,
) -> Result<Value, miette::Error> {
    let source = String::from(source);
    eval_with_native_functions(&source, native_functions)
        .map_err(|error| miette::Error::new(error).with_source_code(source))
}

/// run mauve program with internal error type
pub fn eval(source: &str) -> Result<Value, Error> {
    let bump = Bump::new();

    let ast = {
        use crate::{lexer::TokenIter, parser::Parser};
        let lexer = Lexer::new(source);
        let mut parser = Parser::new(TokenIter::from(lexer), source, &bump);
        parser.parse()?
    };

    let typed_ast = {
        use crate::ast::untyped::Visitor;
        use crate::types::TypeChecker;
        let mut checker = TypeChecker::new(&bump);
        checker.visit_program(&ast)?;
        checker.consume()?
    };

    let result = Eval::new(&bump, HashMap::new()).eval_program(&typed_ast);

    Ok(result)
}

/// run mauve program with internal error type and custom native functions
pub fn eval_with_native_functions(
    source: &str,
    native_functions: HashMap<String, NativeFn>,
) -> Result<Value, Error> {
    let bump = Bump::new();

    let ast = {
        use crate::{lexer::TokenIter, parser::Parser};
        let lexer = Lexer::new(source);
        let mut parser = Parser::new(TokenIter::from(lexer), source, &bump);
        parser.parse()?
    };

    let native_types: HashMap<String, Type> = native_functions
        .iter()
        .map(|(name, native_fn)| {
            (
                name.clone(),
                Type::Lambda(
                    Box::new(native_fn.arg_ty.clone()),
                    Box::new(native_fn.ret_ty.clone()),
                ),
            )
        })
        .collect();

    let typed_ast = {
        use crate::ast::untyped::Visitor;
        use crate::types::TypeChecker;
        let mut checker = TypeChecker::new_with_native(&bump, native_types);
        checker.visit_program(&ast)?;
        checker.consume()?
    };

    let native_fns: HashMap<String, Value> = native_functions
        .into_iter()
        .map(|(name, native_fn)| (name, Value::NativeFn(Rc::new(native_fn))))
        .collect();

    let result = Eval::new(&bump, native_fns).eval_program(&typed_ast);

    Ok(result)
}

#[derive(thiserror::Error, miette::Diagnostic, Debug)]
pub enum Error {
    #[error(transparent)]
    #[diagnostic(transparent)]
    Parser(#[from] parser::Error),
    #[cfg(feature = "serde")]
    #[error(transparent)]
    #[diagnostic(transparent)]
    Deserialize(#[from] serialize::de::Error),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Type(#[from] types::Error),
}
