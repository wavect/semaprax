//! A program without what no engine runs and nothing reaches: functions with
//! `yields`, imports of Rust code and uses of a `StdinReader`.

use std::collections::BTreeSet;

use super::names;
use crate::ast::{Expr, ExprKind, Function, Program};

/// What a source spells to use a reader of standard input.
const READER: [&str; 5] = [
    "StdinReader",
    "stdin_stream_open",
    "stdin_stream_next",
    "stdin_stream_chunk",
    "stdin_stream_eof",
];

/// `program` without its functions with `yields`, its Rust imports, its uses of
/// a `StdinReader` and what mentions one of these. Everything else stays.
///
/// `None` where `main` or one of `exports` would go, where nothing goes, and
/// where the rest is not a program by itself. A build or a run that refused
/// `program` then keeps its refusal. `program` is verified as a whole before
/// this.
pub fn without_unreached(program: &Program, exports: &[String]) -> Option<Program> {
    part(program, |function| {
        function.name == "main" || exports.contains(&function.stable_id)
    })
}

/// [`without_unreached`] for the tests with the identities `tests`, which run
/// in place of `main`. A `main` that would go returns 0 instead: no test calls
/// it, and a program needs one.
pub fn without_untested(program: &Program, tests: &[&str]) -> Option<Program> {
    part(program, |function| {
        tests.contains(&function.stable_id.as_str())
    })
}

/// The first function with `yields` that `main` calls, also through others.
pub fn reached_yield(program: &Program) -> Option<&Function> {
    if program.functions.iter().all(|item| item.yields.is_none()) {
        return None;
    }
    let mut reached = BTreeSet::new();
    let mut pending = vec!["main".to_owned()];
    while let Some(name) = pending.pop() {
        let Some(function) = program.functions.iter().find(|item| item.name == name) else {
            continue;
        };
        if function.yields.is_some() {
            return Some(function);
        }
        if reached.insert(name) {
            pending.extend(names::mentioned_by(function));
        }
    }
    None
}

fn part(program: &Program, needed: impl Fn(&Function) -> bool) -> Option<Program> {
    // An agent names its functions by their position.
    if !program.agents.is_empty() {
        return None;
    }
    let mut gone: BTreeSet<String> = program
        .functions
        .iter()
        .filter(|function| function.yields.is_some())
        .map(|function| function.name.clone())
        .collect();
    let imports = program
        .interfaces
        .iter()
        .flat_map(|interface| &interface.imports)
        .filter(|import| import.native_rust);
    gone.extend(imports.map(|import| import.name.clone()));
    if crate::stdin_stream_ops::program_uses(program) {
        gone.extend(READER.map(str::to_owned));
    }
    if gone.is_empty() {
        return None;
    }

    let mut single = program.clone();
    single.functions.clear();
    single.protocols.clear();
    let types = program.types.iter().map(|declaration| {
        single.types = vec![declaration.clone()];
        (&declaration.name, names::mentioned_by_types(&single))
    });
    let functions = program
        .functions
        .iter()
        .map(|function| (&function.name, names::mentioned_by(function)));
    let mentions: Vec<(&String, BTreeSet<String>)> = types.chain(functions).collect();
    loop {
        let before = gone.len();
        for (name, mentioned) in &mentions {
            if !mentioned.is_disjoint(&gone) {
                gone.insert((*name).clone());
            }
        }
        if gone.len() == before {
            break;
        }
    }
    if program
        .functions
        .iter()
        .any(|function| gone.contains(&function.name) && needed(function))
    {
        return None;
    }

    let mut rest = program.clone();
    rest.functions
        .retain(|function| function.name == "main" || !gone.contains(&function.name));
    if gone.contains("main") {
        for main in rest.functions.iter_mut().filter(|item| item.name == "main") {
            let span = main.body.span;
            main.effects.clear();
            main.requires.clear();
            main.ensures.clear();
            main.body = Expr {
                kind: ExprKind::Block {
                    statements: Vec::new(),
                    tail: Box::new(Expr {
                        kind: ExprKind::Int(0),
                        span,
                    }),
                },
                span,
            };
        }
    }
    rest.types
        .retain(|declaration| !gone.contains(&declaration.name));
    for interface in &mut rest.interfaces {
        interface.imports.retain(|import| !import.native_rust);
    }
    let mut declared = program.interfaces.iter();
    rest.interfaces.retain(|interface| {
        let had = declared.next().is_some_and(|item| !item.imports.is_empty());
        !had || !interface.imports.is_empty()
    });
    crate::verify::verify(&rest)
        .iter()
        .all(|item| !item.severity.is_error())
        .then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::{reached_yield, without_unreached, without_untested};
    use crate::ast::Program;

    const SOURCE: &str = r#"module app.unused;
permit { process.stdin.read }
@id("app.host") interface Host permits {} {
    @id("app.host.invert")
    import rust fn invert(value: bool) -> bool effects {} failure infallible;
}
@id("app.ask") fn ask(value: i64) -> i64 yields i64 -> i64 {
    yield value
}
@id("app.flip") fn flip(value: bool) -> bool { invert(value) }
@id("app.flips") fn flips(value: bool) -> bool { flip(flip(value)) }
@id("app.count") fn count(reader: borrow StdinReader) -> usize { byte_len(stdin_stream_chunk(reader)) }
@id("app.twice") fn twice(value: i64) -> i64 { value * 2 }
@id("app.main") fn main() -> i64 { twice(21) }
"#;

    fn program(source: &str) -> Program {
        crate::check(source, "unused.spx").unwrap()
    }

    fn names(program: &Program) -> Vec<&str> {
        let functions = program.functions.iter();
        functions.map(|item| item.name.as_str()).collect()
    }

    #[test]
    fn only_what_reaches_a_refused_form_goes() {
        let whole = program(SOURCE);
        let rest = without_unreached(&whole, &[]).unwrap();
        assert_eq!(names(&rest), ["twice", "main"]);
        assert!(rest.interfaces.is_empty());
        assert_eq!(rest.permits, whole.permits);
        assert!(without_unreached(&rest, &[]).is_none());
        assert!(without_unreached(&whole, &["app.twice".to_owned()]).is_some());
    }

    #[test]
    fn nothing_goes_that_main_or_an_export_needs() {
        let whole = program(SOURCE);
        for export in ["app.ask", "app.flips", "app.count"] {
            assert!(
                without_unreached(&whole, &[export.to_owned()]).is_none(),
                "{export}"
            );
        }
        assert!(reached_yield(&whole).is_none());
        let asks = SOURCE.replace("{ twice(21) }", "{ if true { 1 } else { ask(2) } }");
        assert_eq!(reached_yield(&program(&asks)).unwrap().name, "ask");
        let calls = SOURCE.replace("{ twice(21) }", "{ if flips(true) { 1 } else { 2 } }");
        assert!(without_unreached(&program(&calls), &[]).is_none());
        // A test of `twice` runs also then, one of `flips` does not.
        let rest = without_untested(&program(&calls), &["app.twice"]).unwrap();
        assert_eq!(names(&rest), ["twice", "main"]);
        assert!(without_untested(&program(&calls), &["app.flips"]).is_none());
    }
}
