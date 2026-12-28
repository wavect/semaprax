//! `invariant` after a `while` condition and after `loop` (#3073).

use super::{default_fails, default_prints};
use semaprax::ast::loop_invariants::{clauses, is_check};
use semaprax::{doc, format, graph, lexer, parse, properties, verify};
use std::path::Path;

const HOLDS: &str = r#"class Counter { n: i64,
    fn up(self, k: i64) -> i64 {
        let mut i = 0;
        let mut at = self.n;
        while i < k invariant at >= self.n && i >= 0 { at += 2; i += 1; }
        at
    }
}

fn sum(n: i64) -> i64
    requires n >= 0 && n <= 1000
    ensures result == n * (n - 1) / 2
{
    let mut i = 0;
    let mut s = 0;
    while i < n
        invariant s == i * (i - 1) / 2
        decreases n - i
        invariant i <= n
    {
        s += i;
        i += 1;
    }
    s
}

fn grid(n: i64) -> i64 {
    let mut cells = 0;
    let mut row = 0;
    while row < n invariant cells == row * n {
        let mut column = 0;
        while column < n invariant cells == row * n + column {
            cells += 1;
            column += 1;
            if column == 1 { continue; }
        }
        row += 1;
    }
    cells
}

fn grow() -> usize {
    let mut v = [1];
    let mut text = "a";
    loop
        invariant v[0] == 1
        invariant text != ""
    {
        v.push(2);
        text += "b";
        if v.len() == 4 { break; }
    }
    // The word is an ordinary name elsewhere.
    let invariant = v.len();
    let loops = if invariant > 0 { let mut k = 0; while k < 2 invariant k >= 0 { k += 1; } k } else { 0 };
    println("{loops} {text}");
    invariant
}

fn main() {
    println(sum(5));
    println(grid(3));
    println(grow());
    println(Counter { n: 1 }.up(3));
}
"#;

#[test]
fn invariants_hold_on_every_engine() {
    default_prints(HOLDS, 0, "10\n9\n2 abbb\n4\n7\n");
}

#[test]
fn a_false_invariant_names_the_clause_and_the_step() {
    let program = |head: &str| {
        format!(
            "fn f(n: i64) -> i64 {{ let mut i = 0; {head} {{ i += 1; if i == n {{ break; }} if i == 2 {{ continue; }} }} i }}\nfn main() {{ println(f(4)); }}\n"
        )
    };
    let failure = "semaprax.contract.v1 1";
    let pass = "  contract: invariant i < 2 after a pass in auto:main.f\n";
    for head in [
        "while i < 9 invariant i >= 0 invariant i < 2",
        "while i < 9 decreases 9 - i invariant i < 2",
        "loop invariant i < 2",
        "while true invariant i < 2",
    ] {
        default_fails(&program(head), [pass; 2], failure);
    }
    let entry = "  contract: invariant i == 1 at entry in auto:main.f\n";
    for head in [
        "while i < 9 invariant i == 1",
        "loop invariant i >= 0 invariant i == 1",
        "while i > 9 invariant i == 1",
    ] {
        default_fails(&program(head), [entry; 2], failure);
    }
}

#[test]
fn canonical_text_keeps_the_clauses() {
    let path = Path::new("printing.spx");
    let program = parse(HOLDS, path).unwrap();
    let text = format::canonical(&program);
    for line in [
        "    while i < n invariant s == i * (i - 1) / 2 invariant i <= n decreases n - i {\n",
        "        while column < n invariant cells == row * n + column {\n",
        "    while true invariant vec_get<i64>(v, 0usize) == 1 invariant text != \"\" {\n",
        " while k < 2 invariant k >= 0 { ",
        "invariant at >= self.n && i >= 0 {\n",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    assert!(!text.contains("loop_invariant"), "{text}");
    let again = parse(&text, path).unwrap();
    assert_eq!(format::canonical(&again), text);
    assert_eq!(
        graph::to_json(&again).unwrap(),
        graph::to_json(&program).unwrap()
    );
    // One check at entry and one after a pass for each of 8 clauses.
    let checks = program.functions.iter().filter(|f| is_check(f)).count();
    assert_eq!((checks, clauses(&program).len()), (16, 16));
    let errors = verify::verify(&program);
    assert!(
        errors
            .iter()
            .all(|error| !error.severity.is_error() && !error.message.contains("loop_invariant")),
        "{errors:?}"
    );
    let comments = lexer::Comments::default();
    let entries = doc::document(&program, &comments).entries;
    assert!(entries.iter().all(|entry| !entry.id.starts_with("loop:")));
}

#[test]
fn comments_stay_with_their_statements() {
    let source = "module app.notes;\n\npermit { process.stdout.write }\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    let mut i = 0;\n    // Up to three.\n    while i < 3 invariant i >= 0 {\n        // One more.\n        i += 1;\n    }\n    println(\"{i}\");\n    0\n}\n";
    // As `semaprax fmt` prints it, in the short forms of the source.
    assert_eq!(semaprax::formatted(source, "notes.spx").unwrap(), source);
}

#[test]
fn a_clause_that_does_not_fit_is_refused() {
    let head = |clause: &str| {
        format!("fn seen(n: i64) -> bool {{ println(n); true }}\nfn main() {{ let mut i = 0; while i < 3 {clause} {{ i += 1; }} println(i); }}\n")
    };
    for (clause, code, text) in [
        (
            "invariant i",
            "SPX-T205",
            "a loop `invariant` expects bool, received i64",
        ),
        (
            "invariant seen(i)",
            "SPX-C102",
            "a loop invariant of `main` calls effectful function `seen`",
        ),
        ("invariant { i = 2; true }", "SPX-P106", "changes nothing"),
        (
            "decreases 3 - i decreases i",
            "SPX-P106",
            "one `decreases` clause",
        ),
    ] {
        let source = head(clause);
        let errors = match parse(&source, Path::new("refused.spx")) {
            Ok(program) => verify::verify(&program),
            Err(error) => vec![error],
        };
        assert!(
            errors
                .iter()
                .any(|error| error.code == code && error.message.contains(text)),
            "{clause}: {errors:?}"
        );
    }
    let error = parse(
        "@id(\"loop:app.f#1.pass\")\nfn main() { println(1); }",
        Path::new("refused.spx"),
    );
    assert_eq!(error.unwrap_err().code, "SPX-P103");
    let source = "fn main() { for i in 0..3 invariant i >= 0 { println(i); } }";
    let error = parse(source, Path::new("refused.spx")).unwrap_err();
    assert!(
        error.message.contains("a `for` takes no `invariant`"),
        "{error:?}"
    );
    for clause in ["invariant n >= 0", "decreases n"] {
        let source = format!("fn main() {{ let mut n = 3; let invariant = Some(1); while let Some(x) = invariant {clause} {{ n -= x; }} }}");
        let error = parse(&source, Path::new("refused.spx")).unwrap_err();
        assert!(
            error.code == "SPX-P106" && error.message.contains("a `while let` takes no"),
            "{error:?}"
        );
        assert!(error.help.unwrap().contains("on a `loop`"));
    }
}

#[test]
fn a_property_report_lists_the_functions_of_the_author() {
    let directory =
        std::env::temp_dir().join(format!("semaprax-invariants-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("sum.spx");
    std::fs::write(&path, "module app.sum;\n\n@id(\"app.sum\")\nfn sum(n: i64) -> i64\n    requires n >= 0 && n <= 9\n{\n    let mut i = 0;\n    while i < n invariant i < 5 { i += 1; }\n    i\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    sum(3)\n}\n").unwrap();
    let report = properties::generate(&path, &properties::PropertyTestOptions::default()).unwrap();
    std::fs::remove_dir_all(&directory).unwrap();
    // Neither the name nor the identity of a check; the reason names the rule.
    for generated in ["loop_invariant_1", "\"loop:"] {
        assert!(!report.contains(generated), "{report}");
    }
    let report: serde_json::Value = serde_json::from_str(&report).unwrap();
    assert_eq!(report["summary"]["functions_total"], 2);
    assert_eq!(report["functions"][0]["stable_id"], "app.sum");
    assert_eq!(
        report["functions"][0]["runtime_reasons"][0],
        "loop_invariant_violated"
    );
}

const QUANTIFIED: &str = "fn pick(items: Vec<i64>, k: i64) -> i64\n    \
     requires items.len() > 0 && (exists x in items: x == k) && forall x in items: x >= 0\n\
     { items[0] }\n\
     fn sum(n: i64) -> i64 {\n    \
     let mut total: i64 = 0;\n    \
     let mut i = 0;\n    \
     while i < n invariant forall j in 0..i: j <= total + 1 { total += i; i += 1; }\n    \
     total\n}\n\
     fn empty(n: i64) -> i64 {\n    \
     let all = forall i in 0..n: i > 5;\n    \
     let any = exists i in 0..n: i > 5;\n    \
     if all && !any { 1 } else { 0 }\n}\n\
     fn main() {\n    \
     let v: Vec<i64> = [4, 7];\n    \
     println(pick(v, 7));\n    \
     println(sum(4));\n    \
     println(empty(0));\n    \
     println(empty(9));\n}\n";

/// #3076: `forall` and `exists` over a range and over a list, in `requires`,
/// in an `invariant` and as a value; an empty range is true for `forall` and
/// false for `exists`.
#[test]
fn quantifiers_run_on_every_engine() {
    default_prints(QUANTIFIED, 0, "4\n6\n1\n0\n");
}

/// #3076: a false `forall` is the false clause of the function for one index,
/// whose arguments name the index; behind a false `n > 0 &&` it does not run.
#[test]
fn a_false_forall_names_the_index() {
    let source = "fn small(n: i64, k: i64) -> i64 requires forall i in 0..n: i * k < 10 { n }\n\
                  fn main() { println(small(3, 2)); println(small(9, 2)); }\n";
    let named = "  contract: requires forall i in 0..n: i * k < 10 in auto:main.small\n  \
                 arguments: i = 5, k = 2\n";
    default_fails(source, [named; 2], "semaprax.contract.v1 1");
    // The division by zero at `i == 3` is not reached.
    let guarded = "fn small(n: i64, k: i64) -> i64\n    \
                   requires !(n > 0 && forall i in 0..5: 10 / (i - 3) < k)\n{ n }\n\
                   fn main() { println(small(-1, 2)); }\n";
    default_prints(guarded, 0, "-1\n");
}

/// #3076: `fmt` writes the clause, not the two functions that check it, and
/// the text that it writes is the same program.
#[test]
fn canonical_text_keeps_a_quantifier() {
    let printed = semaprax::formatted(QUANTIFIED, "main.spx").unwrap();
    for clause in [
        "(exists x in items: x == k)",
        "forall x in items: x >= 0",
        "invariant forall j in 0..i: j <= total + 1",
        "let all = forall i in 0..n: i > 5;",
    ] {
        assert!(printed.contains(clause), "{clause}\n{printed}");
    }
    assert!(!printed.contains("fn forall_"), "{printed}");
    assert!(!printed.contains("fn exists_"), "{printed}");
    assert_eq!(semaprax::formatted(&printed, "main.spx").unwrap(), printed);
    default_prints(&printed, 0, "4\n6\n1\n0\n");
    // The report of the sampled functions lists those of the author.
    let program = parse(QUANTIFIED, Path::new("main.spx")).unwrap();
    assert_eq!(
        program
            .functions
            .iter()
            .filter(|f| semaprax::ast::quantifiers::is_check(f))
            .count(),
        10
    );
}

/// #3076: a local without a type, and a list that is the result, are refused
/// with what to write.
#[test]
fn a_quantifier_that_cannot_be_checked_is_refused() {
    let path = Path::new("main.spx");
    let untyped = "fn f(n: i64) -> i64 {\n    let limit = n * 2;\n    \
                   let mut i = 0;\n    while i < n invariant forall j in 0..i: j < limit { i += 1; }\n    i\n}\n\
                   fn main() { println(f(2)); }\n";
    let refusal = parse(untyped, path).unwrap_err();
    assert_eq!(refusal.code, "SPX-P106", "{refusal:?}");
    assert!(refusal.message.contains("reads `limit`"), "{refusal:?}");
    let help = refusal.help.clone().unwrap_or_default();
    assert!(help.contains("let mut limit: i64 = 0;"), "{help}");

    let listed = "fn two(a: string, b: string) -> Vec<string>\n    \
                  ensures forall i in 0..result.len(): result[i] != \"\"\n\
                  { [a, b] }\n\
                  fn main() { println(two(\"a\", \"b\")); }\n";
    let refusal = parse(listed, path).unwrap_err();
    assert_eq!(refusal.code, "SPX-P106", "{refusal:?}");
    assert!(refusal.message.contains("reads `result`"), "{refusal:?}");
}

/// #3076: a postcondition lends a list that is the result to the check of
/// its quantifier, by its indexes and by its elements, and a false one names
/// the clause, the function and the index.
#[test]
fn a_quantifier_reads_a_list_that_is_the_result() {
    let program = |first: &str| {
        format!(
            "fn two(a: i64, b: i64) -> Vec<i64>\n    \
             ensures forall i in 1..result.len(): result[i - 1] <= result[i]\n    \
             ensures forall x in result: x >= 0\n\
             {{ if a <= b {{ [a, b] }} else {{ [{first}, a] }} }}\n\
             fn main() {{ println(two(1, 2)); println(two(4, 3)); }}\n"
        )
    };
    default_prints(&program("b"), 0, "[1, 2]\n[3, 4]\n");
    let printed = semaprax::formatted(&program("b"), "main.spx").unwrap();
    for clause in [
        "ensures forall i in 1..result.len(): result[i - 1] <= result[i]",
        "ensures forall x in result: x >= 0",
    ] {
        assert!(printed.contains(clause), "{clause}\n{printed}");
    }
    assert!(!printed.contains("quantifi"), "{printed}");
    let unsorted = "  contract: ensures forall i in 1..result.len(): result[i - 1] <= result[i] \
                    in auto:main.two\n  arguments: i = 1usize, ";
    // Native argument values use decimal digits without the source type suffix.
    let native = " in auto:main.two\n  arguments: i = 1, ";
    default_fails(&program("5"), [unsorted, native], "semaprax.contract.v1 2");
}

/// #3076: the functions of a quantifier are no functions of the author: they
/// have identities of their own, so no report asks for one, and neither
/// `doc` nor a report of the sampled functions lists them. A `forall` in the
/// own `requires` that is false makes an input none of the function.
#[test]
fn the_functions_of_a_quantifier_are_not_reported() {
    let source = "module demo.small;\n\n@id(\"demo.small\")\nfn small(n: i64, k: i64) -> i64\n    \
                  requires n >= 0 && n < 8 && forall i in 0..n: i * k < 10\n    \
                  ensures result == n\n{\n    n\n}\n";
    let directory =
        std::env::temp_dir().join(format!("semaprax-quantifiers-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("small.spx");
    let executable = format!("{source}\n@id(\"demo.main\")\nfn main() -> i64 {{ 0 }}\n");
    std::fs::write(&path, &executable).unwrap();
    let report = properties::generate(&path, &properties::PropertyTestOptions::default());
    let broken = executable.replace("ensures result == n", "ensures forall j in 0..2: j == 0");
    std::fs::write(&path, broken).unwrap();
    let failed = properties::generate(&path, &properties::PropertyTestOptions::default()).unwrap();
    assert!(failed.contains("quantified_ensures_violated"), "{failed}");
    assert!(failed.contains("forall j in 0..2: j == 0"), "{failed}");
    assert!(!failed.contains("forall_"), "{failed}");
    std::fs::remove_dir_all(&directory).unwrap();
    let report = report.unwrap();
    assert!(!report.contains("forall_1"), "{report}");
    assert!(!report.contains("callee_requires_violated"), "{report}");

    let program = parse(source, &path).unwrap();
    let ids: Vec<&str> = (program.functions.iter())
        .map(|function| function.stable_id.as_str())
        .collect();
    let made = [
        "demo.small",
        "quantifier:requires:demo.small#forall_1_at",
        "quantifier:requires:demo.small#forall_1",
    ];
    assert_eq!(ids, made);
    assert!(program
        .functions
        .iter()
        .all(|function| function.explicit_id));
    let comments = lexer::Comments::default();
    let entries = doc::document(&program, &comments).entries;
    assert!(entries
        .iter()
        .all(|entry| !entry.id.starts_with("quantifier:")));
}

/// `fmt` keeps the quantifiers of `source` as its author wrote them, has none
/// of the functions that check them, and is done in one pass.
fn formats(source: &str, clauses: &[&str]) {
    let printed = semaprax::formatted(source, "main.spx").unwrap();
    for clause in clauses {
        assert!(printed.contains(clause), "{clause}\n{printed}");
    }
    assert!(!printed.contains("quantifi"), "{printed}");
    assert!(!printed.contains("forall_"), "{printed}");
    assert!(!printed.contains("exists_"), "{printed}");
    assert_eq!(semaprax::formatted(&printed, "main.spx").unwrap(), printed);
    // The text of a Project has the clause as well.
    let project = semaprax::formatted_in_project(source, "main.spx").unwrap();
    assert!(!project.contains("quantifi"), "{project}");
}

/// #3076: a sorted result, with an empty list, whose range is empty.
#[test]
fn a_sorted_result_is_stated_and_kept_by_fmt() {
    let sorted = |body: &str, lists: &str| {
        format!(
            "fn sorted(v: Vec<i64>) -> Vec<i64>\n    \
             ensures forall i in 1..result.len(): result[i - 1] <= result[i]\n\
             {{ {body} }}\n\
             fn main() {{ {lists} }}\n"
        )
    };
    let clause = "ensures forall i in 1..result.len(): result[i - 1] <= result[i]";
    let holds = sorted(
        "let mut w = v.clone(); w.sort(); w",
        "println(sorted([3, 1, 2])); println(sorted([]));",
    );
    default_prints(&holds, 0, "[1, 2, 3]\n[]\n");
    formats(&holds, &[clause]);
    let printed = semaprax::formatted(&holds, "main.spx").unwrap();
    assert!(!printed.contains("fn vec_"), "{printed}");
    let mut before = parse(&holds, "main.spx").unwrap();
    semaprax::write_main_identity(&mut before);
    let after = parse(&printed, "main.spx").unwrap();
    assert_eq!(
        semaprax::graph::to_json(&before).unwrap(),
        semaprax::graph::to_json(&after).unwrap()
    );
    let fails = sorted(
        "v.clone()",
        "println(sorted([1, 2])); println(sorted([3, 5, 2]));",
    );
    let named = "  contract: ensures forall i in 1..result.len(): result[i - 1] <= result[i] \
                 in auto:main.sorted\n  arguments: i = 2";
    default_fails(&fails, [named; 2], "semaprax.contract.v1 2");
    formats(&fails, &[clause]);
}

/// #3076: a list by its elements in `requires`, one clause for each
/// quantifier, and `exists` under `!`.
#[test]
fn a_list_and_a_negated_exists_are_kept_by_fmt() {
    let listed = "fn f(v: Vec<i64>, k: i64) -> i64\n    \
                  requires forall x in v: x < k\n    \
                  requires exists x in v: x == 0\n\
                  { v.len() as i64 }\n\
                  fn main() { println(f([0, 2], 3)); println(f([0, 7], 3)); }\n";
    let interpreted = "  contract: requires forall x in v: x < k in auto:main.f\n  \
                       arguments: x_index = 1";
    let native = " in auto:main.f\n  arguments: x_index = 1";
    default_fails(listed, [interpreted, native], "semaprax.contract.v1 1");
    formats(
        listed,
        &[
            "    requires forall x in v: x < k\n",
            "    requires exists x in v: x == 0\n",
        ],
    );

    let prime = "fn f(n: i64) -> i64\n    \
                 requires !(exists d in 2..n: n % d == 0)\n\
                 { n }\n\
                 fn main() { println(f(7)); println(f(2)); println(f(9)); }\n";
    let named = "  contract: requires !(exists d in 2..n: n % d == 0) in auto:main.f\n  \
                 arguments: n = 9\n";
    default_fails(prime, [named; 2], "semaprax.contract.v1 1");
    formats(prime, &["    requires !(exists d in 2..n: n % d == 0)\n"]);
    // The words are ordinary names elsewhere.
    let names =
        "fn main() { let forall = 3; let exists = forall + 1; println(\"{forall} {exists}\"); }\n";
    default_prints(names, 0, "3 4\n");
}

/// #3076: a quantifier in a quantifier reads the index of the outer one, and
/// the bounds decide the type of an index: an `i64` reads a list as well.
#[test]
fn a_nested_quantifier_and_an_index_of_the_type_of_its_bounds() {
    let nested = "fn f(v: Vec<i64>) -> i64\n    \
                  requires forall i in 0..v.len(): forall j in 0..v.len(): i == j || v[i] != v[j]\n\
                  { v.len() as i64 }\n\
                  fn main() { println(f([1, 2, 3])); println(f([4, 5, 4])); }\n";
    let named = " in auto:main.f\n  arguments: j = 2";
    default_fails(nested, [named; 2], "semaprax.contract.v1 1");
    formats(
        nested,
        &["requires forall i in 0..v.len(): forall j in 0..v.len(): i == j || v[i] != v[j]\n"],
    );

    let counted = "fn f(v: Vec<i64>, n: i64) -> i64\n    \
                   requires n > 0 && n <= v.len() as i64 && forall i in 0..n: v[i] > 0\n\
                   { n }\n\
                   fn main() { println(f([1, 2], 2)); println(f([1], 5)); }\n";
    let named = " in auto:main.f\n  arguments: ";
    default_fails(counted, [named; 2], "semaprax.contract.v1 1");
    formats(counted, &["&& forall i in 0..n: v[i] > 0\n"]);
    let program = parse(counted, Path::new("main.spx")).unwrap();
    let each = (program.functions.iter())
        .find(|function| function.name == "forall_1_at")
        .unwrap();
    assert_eq!(each.params[0].ty, semaprax::ast::Type::I64);
}

/// The full Project spelling supplies type arguments on both operations.
/// A reparse must capture `v` only, never the two generic callees.
#[test]
fn canonical_vector_calls_in_a_quantifier_are_not_locals() {
    let source = "fn first(v: Vec<i64>) -> i64\n    \
        requires forall i in 0usize..vec_len<i64>(v): vec_get<i64>(v, i) >= 0\n\
        { 0 }\nfn main() -> i64 { 0 }\n";
    let program = parse(source, "main.spx").unwrap();
    let each = program
        .functions
        .iter()
        .find(|f| f.name == "forall_1_at")
        .unwrap();
    assert_eq!(
        each.params
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["i", "v"]
    );
    formats(source, &["requires forall i in 0..v.len(): v[i] >= 0"]);
}

#[path = "loop_invariants/comparisons.rs"]
mod comparisons;

fn round_trip(source: &str, clause: &str) -> String {
    let path = "main.spx";
    let printed = semaprax::formatted(source, path).unwrap();
    assert!(printed.contains(clause), "{printed}");
    assert_eq!(semaprax::formatted(&printed, path).unwrap(), printed);
    let mut original = semaprax::check(source, path).unwrap();
    semaprax::write_main_identity(&mut original);
    let reparsed = semaprax::check(&printed, path).unwrap();
    assert_eq!(
        graph::to_json(&original).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
    printed
}

/// #3240: a borrowed text slot checks the path at run time, including
/// the first failure after one admissible element. Empty lists pass.
#[test]
fn borrowed_text_quantifiers_keep_the_element_and_the_first_rejected_index() {
    let source = r#"fn allowed(path: borrow str) -> bool
{
    !path.starts_with("/") && !path.contains("..")
}

fn files(paths: borrow Vec<string>) -> i64
    requires forall p in paths: allowed(p)
{
    1
}

fn main() -> i64
{
    let empty: Vec<string> = [];
    let paths: Vec<string> = ["src/a", "docs/é", "tests/b"];
    files(empty) + files(paths)
}
"#;
    let clause = "requires forall p in paths: allowed(p)";
    let printed = round_trip(source, clause);
    default_prints(&printed, 2, "");
    let rejected = source.replace("docs/é", "../b").replace("tests/b", "/c");
    let printed = round_trip(&rejected, clause);
    let first = " in auto:main.files\n  arguments: p_index = 1";
    default_fails(&printed, [first; 2], "semaprax.contract.v1 1");
}

/// #3214: a list index used for diagnostics is never an implicit source binding.
#[test]
fn list_quantifier_indices_do_not_capture_authored_names() {
    for (binder, index) in [("x", "x_index_1"), ("y", "y_index")] {
        let clause = format!("requires forall {binder} in v: {binder} == 7 && x_index == 0usize");
        let source = format!(
            "fn f(v: Vec<i64>, x_index: usize) -> i64\n    {clause}\n{{ v.len() as i64 }}\n\
             fn main() -> i64 {{ f([7], 1usize) }}\n"
        );
        let printed = round_trip(&source, clause.trim_end_matches("usize"));
        let named = format!(" in auto:main.f\n  arguments: {index} = 0");
        default_fails(&printed, [named.as_str(); 2], "semaprax.contract.v1 1");
    }

    // The list and a local occupy both the default and first alternate.
    // The inner range binder must not become the index of the outer element.
    let controls = r#"fn witness(x_index: Vec<i64>) -> i64
{
    let x_index_1: usize = 1usize;
    let found = exists x in x_index: x == 7 && x_index_1 == 1usize;
    if found { 8 } else { 0 }
}

fn nested(v: Vec<i64>) -> i64
    requires forall x in v: forall x_index in 0..2: x == 7
{
    v.len() as i64
}

fn main() -> i64
{
    witness([7]) + nested([7])
}
"#;
    let printed = round_trip(controls, "exists x in x_index: x == 7 && x_index_1 == 1");
    assert!(printed.contains("forall x in v: forall x_index in 0..2: x == 7"));
    default_prints(&printed, 9, "");
}

/// #3225: the inner name hides a value only in its own predicate.
#[test]
fn nested_quantifier_binders_keep_free_reads_and_the_outer_list_element() {
    let source = r#"fn pick(v: Vec<i64>, y: i64) -> i64
    requires forall i in 0..1: y == 7 && (exists y in 0..1: y == 0) && y == 7
    requires forall n in 1..3: (exists n: i64 in 0..n: n == 0) && n > 0
    requires forall x in v: (exists x in 0..1: x == 0) && x == 7
{
    y
}

fn main() -> i64 { pick([7], 7) }
"#;
    let printed = semaprax::formatted(source, "main.spx").unwrap();
    assert!(printed.contains("forall x in v:"), "{printed}");
    assert!(printed.contains("x == 0) && x == 7"), "{printed}");
    assert_eq!(semaprax::formatted(&printed, "main.spx").unwrap(), printed);
    let graph_of = |text: &str| {
        let mut program = semaprax::check(text, "main.spx").unwrap();
        semaprax::write_main_identity(&mut program);
        let wire = graph::to_json(&program).unwrap();
        serde_json::from_str::<serde_json::Value>(&wire).unwrap()
    };
    assert_eq!(graph_of(source), graph_of(&printed));
    default_prints(&printed, 7, "");

    for (call, index, value) in [("pick([7], 8)", "i", 0), ("pick([7, 8], 7)", "x_index", 1)] {
        let failed = source.replace("pick([7], 7)", call);
        let named = format!(" in auto:main.pick\n  arguments: {index} = {value}");
        default_fails(&failed, [named.as_str(); 2], "semaprax.contract.v1 1");
    }

    let quoted = source.replace("&& x == 7", r#"&& x == 7 && "v[x_index]" == "v[x_index]""#);
    let text = semaprax::formatted(&quoted, "main.spx").unwrap();
    assert!(text.contains("forall x in v:"), "{text}");
    assert_eq!(text.matches(r#""v[x_index]""#).count(), 2, "{text}");
    assert_eq!(graph_of(&quoted), graph_of(&text));
}

#[test]
fn nested_quantifier_binders_do_not_declare_free_names_or_their_own_bounds() {
    for condition in [
        "y == 7 && (exists y in 0..1: y == 0)",
        "(exists y: i64 in 0..1: y == 0) && y == 7",
        "(exists y in 0..y: y == 0)",
        "(exists y: i64 in 0..y: y == 0)",
        "(exists z in 0..y: z == 0)",
    ] {
        let source = format!(
            "fn f() -> i64 requires forall i in 0..1: {condition} {{ 7 }}\n\
             fn main() -> i64 {{ f() }}\n"
        );
        let error = parse(&source, "main.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P106", "{condition}");
        assert!(error.message.contains("reads `y`"), "{error:?}");
    }
}

#[test]
fn quantified_result_spelling_preserves_literals_and_longer_identifiers() {
    use semaprax::ast::quantifiers::{respelled, Spelling, Written};

    let clause = Written {
        name: "forall_1".into(),
        variable: "i".into(),
        ty: "i64".into(),
        hard: true,
        condition: r#"quantified_result == my_quantified_result && row.quantified_result == quantified_result_count && "é \"quantified_result\"" != "quantified_result" // quantified_result"#.into(),
    };
    assert_eq!(
        respelled(
            "ensures forall_1(0, 1, result)",
            &[clause],
            Spelling::default(),
            0
        )
        .as_deref(),
        Some(
            r#"ensures forall i in 0..1: result == my_quantified_result && row.quantified_result == quantified_result_count && "é \"quantified_result\"" != "quantified_result" // quantified_result"#
        )
    );

    let source = r#"fn f(my_quantified_result: i64) -> i64
    ensures forall i in 0..1: result == my_quantified_result && i == 0
{
    my_quantified_result
}

fn main() -> i64 { f(7) }
"#;
    let path = Path::new("main.spx");
    let printed = semaprax::formatted(source, path).unwrap();
    assert!(
        printed.contains("result == my_quantified_result"),
        "{printed}"
    );
    assert_eq!(semaprax::formatted(&printed, path).unwrap(), printed);
    let mut original = semaprax::check(source, path).unwrap();
    semaprax::write_main_identity(&mut original);
    let reparsed = semaprax::check(&printed, path).unwrap();
    assert_eq!(
        graph::to_json(&original).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
}

/// #3228: captures and the private loop share a scope, even when the
/// author's argument has exactly the spelling of a generated local.
#[test]
fn quantifier_loop_names_keep_the_values_of_captured_parameters() {
    use semaprax::ast::{ExprKind, Statement};

    let collision = r#"fn pick(quantified_at: i64, quantified_at_1: i64, quantified_held: bool, quantified_low: i64, quantified_high: i64) -> i64
    requires forall i in 0..1: quantified_at == 0
    requires exists j in 0..1: quantified_held && quantified_low == 2 && quantified_high == 3 && quantified_at_1 == 4 && quantified_at == 0
{
    7
}

fn main() -> i64 { pick(0, 4, true, 2, 3) }
"#;
    let ordinary = collision.replace("quantified_", "given_");
    for (source, prefix, names) in [
        (
            collision,
            "quantified",
            [
                "quantified_low_1",
                "quantified_high_1",
                "quantified_at_2",
                "quantified_held_1",
            ],
        ),
        (
            ordinary.as_str(),
            "given",
            [
                "quantified_low",
                "quantified_high",
                "quantified_at",
                "quantified_held",
            ],
        ),
    ] {
        let path = "main.spx";
        let printed = semaprax::formatted(source, path).unwrap();
        assert!(printed.contains(&format!("forall i in 0..1: {prefix}_at == 0")));
        assert!(printed.contains(&format!("exists j in 0..1: {prefix}_held")));
        assert_eq!(semaprax::formatted(&printed, path).unwrap(), printed);
        let mut original = semaprax::check(source, path).unwrap();
        semaprax::write_main_identity(&mut original);
        let reparsed = semaprax::check(&printed, path).unwrap();
        assert_eq!(
            graph::to_json(&original).unwrap(),
            graph::to_json(&reparsed).unwrap()
        );
        let helper = original
            .functions
            .iter()
            .find(|f| f.name == "exists_2")
            .unwrap();
        let params: Vec<_> = helper.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(&params[..2], &names[..2]);
        let captures = ["held", "low", "high", "at_1", "at"].map(|s| format!("{prefix}_{s}"));
        assert_eq!(&params[2..], captures.as_slice());
        let ExprKind::Block { statements, .. } = &helper.body.kind else {
            panic!("expected the quantifier loop");
        };
        for (statement, expected) in statements[..2].iter().zip(&names[2..]) {
            let Statement::Let { name, .. } = statement else {
                panic!("expected loop state");
            };
            assert_eq!(name.as_str(), *expected);
        }
        default_prints(&printed, 7, "");
        let failed = source.replace("pick(0,", "pick(1,");
        let text = format!(" in auto:main.pick\n  arguments: i = 0, {prefix}_at = 1");
        default_fails(&failed, [text.as_str(); 2], "semaprax.contract.v1 1");
    }
}

#[test]
fn quantified_text_literals_are_not_captured_as_free_inputs() {
    let source = r#"fn guard(paths: borrow Vec<string>) -> bool {
    exists p in paths: str_contains(p, str"日本") || str_contains(p, str"a\u{0}b")
}
fn main() -> i64 {
    let paths: Vec<string> = ["日本"];
    if guard(paths) { 1 } else { 0 }
}
"#;
    let printed = round_trip(source, "exists p in paths:");
    assert!(printed.contains(r#"str"日本""#), "{printed}");
    assert!(printed.contains(r#"str"a\u{0}b""#), "{printed}");
    for other in ["str", r#"str "日本""#, "str // gap\n \"日本\""] {
        let invalid = source.replace(r#"str"日本""#, other);
        let error = parse(&invalid, "main.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P106", "{other}: {error:?}");
        assert!(error.message.contains("reads `str`"), "{error:?}");
    }
}
