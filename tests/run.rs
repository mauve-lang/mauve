use mauve::{run, target::eval::Value};
use std::collections::HashMap;
use std::rc::Rc;

macro_rules! assert_eval {
    ($src:literal, $eq:expr) => {{
        let src = indoc::indoc! {$src};
        match run(src) {
            Err(e) => panic!("{:?}", e),
            Ok(v) => assert_eq!(v, $eq),
        }
    }};
}

#[test]
fn add() {
    assert_eval!("1 + 2", Value::F64(3.0));
}

#[test]
fn sub() {
    assert_eval!("5 - 2", Value::F64(3.0));
}

#[test]
fn mul() {
    assert_eval!("3 * 4", Value::F64(12.0));
}

#[test]
fn div() {
    assert_eval!("10 / 2", Value::F64(5.0));
}

#[test]
fn precedence() {
    assert_eval!("1 + 2 * 3", Value::F64(7.0));
}

#[test]
fn unary() {
    assert_eval!("-10", Value::F64(-10.0));
}

#[test]
fn complex() {
    assert_eval!("-1 + 2 * 3", Value::F64(5.0));
}

#[test]
fn group() {
    assert_eval!("(1 + 2) * 3", Value::F64(9.0));
}

#[test]
fn string() {
    assert_eval!(r#""hello""#, Value::String(Rc::new("hello".to_string())));
}

#[test]
fn group_with_binding() {
    assert_eval!(
        "
        (
            let a = 10;
            a * 2
        )",
        Value::F64(20.0)
    );
}

#[test]
fn group_top_level() {
    assert_eval!(
        "
            let a = 5;
            a * 2
        ",
        Value::F64(10.0)
    );
}

#[test]
fn structs() {
    let mut expected = HashMap::new();
    expected.insert("a".to_string(), Value::F64(10.0));
    expected.insert("b".to_string(), Value::F64(20.0));

    assert_eval!(
        "
        struct Test { a: F64, b: F64, }
        Test {
            a = 10,
            b = 20,
        }",
        Value::Struct(Rc::new("Test".to_string()), Rc::new(expected))
    );
}

#[test]
fn struct_access() {
    assert_eval!(
        "
        struct Test { a: F64, }
        (
            let map = Test { a = 5 };
            map.a
        )",
        Value::F64(5.0)
    );
}

#[test]
fn inherit() {
    let mut map = HashMap::new();
    map.insert("x".to_string(), Value::String(Rc::new("hello".to_string())));
    map.insert("y".to_string(), Value::F64(10.0));

    assert_eval!(
        r#"
        struct Test { x: String, y: F64, }
        let y = 10;
        Test {
            x = "hello",
            y
        }"#,
        Value::Struct(Rc::new("Test".to_string()), Rc::new(map))
    );
}

#[test]
fn lambda() {
    assert_eval!(
        "
        (
            let add = |l,r|: l + r;
            add(2, 3)
        )",
        Value::F64(5.0)
    );
}

#[test]
fn lambda_unit() {
    assert_eval!(
        "
        (
            let unit = ||: ();
            unit()
        )",
        Value::Unit
    );
}

#[test]
fn lambda_currying() {
    assert_eval!(
        "
        (
            let add = |l|: |r|: l + r;
            add(2)(3)
        )",
        Value::F64(5.0)
    );
}

#[test]
fn string_concat() {
    assert_eval!(
        r#""Hello" + " world!""#,
        Value::String(Rc::new("Hello world!".to_string()))
    );
}

#[test]
fn list() {
    let expected = vec![Value::F64(1.0), Value::F64(2.0), Value::F64(3.0)];
    assert_eval!(r#"[1, 2, 3]"#, Value::List(Rc::new(expected)));
}
#[test]
fn list_empty() {
    assert_eval!(r#"[]"#, Value::List(Rc::new(vec![])));
}

#[test]
fn if_expr() {
    assert_eval!("if true: (1) else (0)", Value::F64(1.0));
}

#[test]
fn if_expr_nested() {
    assert_eval!(
        "if true: (if false: (10) else (2)) else (3)",
        Value::F64(2.0)
    );
}

#[test]
fn type_constraint() {
    assert_eval!(
        "
            let x: F64 = 10.0;
            x
        ",
        Value::F64(10.0)
    );
}

#[test]
fn type_constraint_lambda() {
    assert_eval!(
        "
            let f: fn(F64, F64) -> F64 = |x, y|: x + y + 1;
            f(1, 2)
        ",
        Value::F64(4.0)
    );
}

#[test]
fn type_constraint_paren() {
    assert_eval!(
        "
            let f: fn(F64) -> fn(F64) -> F64 = |x, y|: x + y + 1;
            f(1, 2)
        ",
        Value::F64(4.0)
    );
}

#[test]
fn type_constraint_param_order() {
    assert_eval!(
        r#"
            let f: fn(F64, String, Bool,) -> F64 = |n, s, b|: n;
            f(1, "a", true)
        "#,
        Value::F64(1.0)
    );
}

#[test]
fn type_constraint_unit() {
    assert_eval!(
        "
            let f: fn() -> F64 = ||: 1;
            f()
        ",
        Value::F64(1.0)
    );
}

#[test]
fn named_fn_def() {
    assert_eval!(
        "
            fn add(x: F64, y: F64) -> F64: x + y;
            ()
        ",
        Value::Unit
    );
}

#[test]
fn named_fn_eval() {
    assert_eval!(
        "
            fn add(x: F64, y: F64) -> F64: x + y;
            add(1, 2)
        ",
        Value::F64(3.0)
    );
}

#[test]
fn unit_type_expr() {
    assert_eval!(
        "
            fn unit(x: ()) -> (): x;
            unit()
        ",
        Value::Unit
    );
}

#[test]
fn named_fn_generics() {
    assert_eval!(
        "
            fn add(x: a, y: a) -> a: x + y;
            add(1, 2)
        ",
        Value::F64(3.0)
    );
}

#[test]
fn effect_def() {
    assert_eval!(
        "
            effect fn get_env(x: String) -> a;
            3
        ",
        Value::F64(3.0)
    );
}

#[test]
fn ctl_effect() {
    assert_eval!(
        "
            effect ctl double(x: F64) -> F64;
            (
                let ~double = |x, k|: k(x * 2);
                ~double(10) + 1
            )
        ",
        Value::F64(21.0)
    );
}

#[test]
fn comments() {
    assert_eval!(
        "
            // line
            let x = 3.0;
            /* block */
            x
        ",
        Value::F64(3.0)
    );
}

#[test]
fn assign() {
    assert_eval!(
        "
            let mut x = 5;
            x = x + 1;
            x * 2
        ",
        Value::F64(12.0)
    )
}
