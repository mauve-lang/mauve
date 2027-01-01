pub mod ast;
pub mod lexer;
pub mod parser;
pub mod program;
#[cfg(feature = "serde")]
pub mod serialize;
pub mod span;
pub mod target;
pub mod types;

#[cfg(feature = "serde")]
pub use serialize::de::from_str;

pub use crate::program::{Arg, Handle, Program};
pub use crate::target::eval::NativeFn;
pub use crate::target::eval::Value;
pub use crate::types::Type;

use std::collections::HashMap;

/// run mauve program with pretty printed errors
pub fn run(source: &str) -> Result<Value, miette::Error> {
    run_with_native_functions(source, HashMap::new())
}

/// run mauve program with pretty printed errors and custom native functions
pub fn run_with_native_functions(
    source: &str,
    native_functions: HashMap<String, NativeFn>,
) -> Result<Value, miette::Error> {
    eval_with_native_functions(source, native_functions)
        .map_err(|error| miette::Error::new(error).with_source_code(source.to_string()))
}

/// run mauve program with internal error type
pub fn eval(source: &str) -> Result<Value, Error> {
    eval_with_native_functions(source, HashMap::new())
}

/// run mauve program with internal error type and custom native functions
pub fn eval_with_native_functions(
    source: &str,
    native_functions: HashMap<String, NativeFn>,
) -> Result<Value, Error> {
    Ok(Program::load(source, native_functions)?.run_main())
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
    #[error(transparent)]
    #[diagnostic(transparent)]
    Program(#[from] program::Error),
}
