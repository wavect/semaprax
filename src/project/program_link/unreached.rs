//! A program without what no build lowers and nothing reaches: functions with
//! `yields`, imports of Rust code and uses of a `StdinReader`.

use std::collections::BTreeSet;

use super::names;
use crate::ast::Program;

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
/// where the rest is not a program by itself. A build that refused `program`
/// then keeps its refusal. `program` is verified as a whole before this.
pub fn without_unreached(program: &Program, exports: &[String]) -> Option<Program> {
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
    if program.functions.iter().any(|function| {
        gone.contains(&function.name)
            && (function.name == "main" || exports.contains(&function.stable_id))
    }) {
        return None;
    }

    let mut rest = program.clone();
    rest.functions
        .retain(|function| !gone.contains(&function.name));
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
    use super::without_unreached;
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
        let calls = SOURCE.replace("{ twice(21) }", "{ if flips(true) { 1 } else { 2 } }");
        assert!(without_unreached(&program(&calls), &[]).is_none());
    }
}
