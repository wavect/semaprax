//! A function too large for the independent cleanup check is a capacity
//! refusal of the source, not an internal error (#2954).
use std::fmt::Write as _;

/// `functions` functions share `loops` loops that each leave early.
fn source(functions: usize, loops: usize) -> String {
    let mut text = "module test.cleanup_capacity;\n".to_owned();
    let each = loops / functions;
    for function in 0..functions {
        writeln!(
            text,
            "\n@id(\"part.{function}\")\nfn part_{function}(names: string, start: i64) -> i64\n{{\n    let mut count = start;"
        )
        .unwrap();
        for i in function * each..(function + 1) * each {
            writeln!(
                text,
                "    loop {{ count += 1; if count > {i} {{ break; }} if names == \"k{i}\" {{ count += 2; }} }}"
            )
            .unwrap();
        }
        text += "    count\n}\n";
    }
    text += "\n@id(\"app.main\")\nfn main() -> i64\n{\n    let mut count = 0;\n";
    for function in 0..functions {
        writeln!(text, "    count = part_{function}(\"ab\", count);").unwrap();
    }
    text + "    count\n}\n"
}

fn resolve(
    source: &str,
) -> Result<semaprax::hir::ResolvedProgram, semaprax::diagnostic::Diagnostic> {
    let program = semaprax::check(source, "capacity.spx").unwrap();
    semaprax::hir::resolve(&program).map_err(|mut refusals| refusals.remove(0))
}

#[test]
fn an_oversized_function_is_a_located_capacity_refusal_and_splits() {
    let whole = source(1, 400);
    let refusal = resolve(&whole).unwrap_err();
    assert_eq!(refusal.code, "SPX-P207", "{refusal:?}");
    assert_eq!(
        refusal.message,
        "function `part.0` exceeds the admitted cleanup work: too many branches and owned values to check at once"
    );
    assert_eq!(
        refusal.help.as_deref(),
        Some("move part of its body into a helper function")
    );
    let body = whole.find("fn part_0").unwrap();
    assert!(refusal.span.unwrap().start > body, "{refusal:?}");

    semaprax::hir::validate(&resolve(&source(4, 400)).unwrap()).unwrap();
}
