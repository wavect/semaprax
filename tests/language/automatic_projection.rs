//! `f(p).x` reads a field of a temporary whose record or class has no `@id` on
//! the interpreter as native C11 and Core Wasm do (#2909).

use crate::copy_try_engines::engines_return;

#[test]
fn a_field_of_a_temporary_without_identity_agrees_on_every_engine() {
    let items = "record P { x: i64, y: i64, }\nclass C { n: i64, }\n\
                 fn f(n: i64) -> P { P { x: n, y: n + 1 } }\n\
                 fn c(n: i64) -> C { C { n: n } }";
    for (expression, expected) in [
        ("f(3).x", 3),
        ("f(3).y + P { x: 5, y: 6 }.x", 9),
        ("c(7).n", 7),
    ] {
        let source = format!(
            "module test.projection;\n{items}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {expression}\n}}\n"
        );
        engines_return(&source, expression, expected);
    }
}
