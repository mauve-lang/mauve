use mauve::{Type, Value, target::eval::NativeFn};
use miette::Result;
use std::{collections::HashMap, path::PathBuf, rc::Rc};

use argh::FromArgs;

#[derive(FromArgs)]
/// Mauve cli
struct Args {
    #[argh(positional)]
    path: Option<PathBuf>,

    #[argh(option, description = "mauve code", short = 'c')]
    code: Option<String>,
}

fn builtins() -> HashMap<String, NativeFn> {
    let mut builtins = HashMap::new();
    builtins.insert(
        "print".into(),
        NativeFn {
            name: "print".into(),
            fun: Box::new(|val| {
                if let Value::String(s) = &val {
                    println!("{s}");
                }
                Value::Unit
            }),
            arg_ty: Type::String,
            ret_ty: Type::Unit,
        },
    );
    builtins.insert(
        "str".into(),
        NativeFn {
            name: "str".into(),
            fun: Box::new(|val| {
                if let Value::Number(n) = &val {
                    Value::String(Rc::new(n.to_string()))
                } else {
                    Value::String(Rc::new("".to_string()))
                }
            }),
            arg_ty: Type::Number,
            ret_ty: Type::String,
        },
    );
    builtins
}

fn main() -> Result<()> {
    let args: Args = argh::from_env();

    if let Some(path) = args.path {
        let source = std::fs::read_to_string(path).map_err(|e| miette::miette!(e.to_string()))?;
        run(&source);
    }

    if let Some(source) = args.code {
        run(&source);
    }

    Ok(())
}

fn run(source: &str) {
    let result = mauve::run_with_native_functions(source, builtins());
    println!("{result:?}");
}
