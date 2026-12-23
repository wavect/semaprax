//! A function too large for the independent cleanup check is a capacity
//! refusal of the source, not an internal error (#2954).
use std::fmt::Write as _;

const INSTANCE_BRANCHES: usize = 400;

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

/// The limit of a whole program grows with its written bodies only, so a small
/// file cannot buy unbounded work: many functions just below the limit of one
/// function, and one generic function used with every pair of scalar types.
#[test]
fn many_costly_functions_or_instances_reach_the_limit_of_the_program() {
    let mut functions = "module test.many_functions;\n".to_owned();
    for function in 0..8 {
        writeln!(
            functions,
            "@id(\"part.{function}\") fn part_{function}(s: i64) -> i64 {{ let mut c = s;"
        )
        .unwrap();
        functions += &"loop{c+=1;if c>9{break;}}\n".repeat(300);
        functions += "c }\n";
    }
    functions += "@id(\"app.main\") fn main() -> i64 { part_0(1) }\n";

    let scalars = [
        ("i64", "1"),
        ("bool", "true"),
        ("u8", "1u8"),
        ("usize", "1usize"),
        ("i32", "1i32"),
        ("char", "'a'"),
        ("f64", "1.0"),
        ("f32", "1.0f32"),
    ];
    let mut instances = "module test.many_instances;\n@id(\"big\") fn big<T, U>(xs: own Vec<T>, ys: own Vec<U>, start: i64) -> i64 {\nlet mut count = start;\n".to_owned();
    for i in 0..INSTANCE_BRANCHES {
        writeln!(instances, "if start == {i} {{ count += {i}; }}").unwrap();
    }
    instances += "count }\n@id(\"app.main\") fn main() -> i64 {\nlet mut t = 0;\n";
    for (left, a) in scalars {
        for (right, b) in scalars {
            writeln!(
                instances,
                "t += big<{left}, {right}>(vec_push<{left}>(vec_with_capacity<{left}>(1usize), {a}), vec_push<{right}>(vec_with_capacity<{right}>(1usize), {b}), 1);"
            )
            .unwrap();
        }
    }
    instances += "t }\n";

    // Each comparison leaves a temporary that every later exit lists.
    let mut temporaries =
        "module test.temporaries;\n@id(\"table\") fn table(name: string) -> i64 { let mut t = 0;\n"
            .to_owned();
    for i in 0..3_000 {
        writeln!(temporaries, "if name == \"k{i}\" {{ t += {i}; }}").unwrap();
    }
    temporaries += "t }\n@id(\"app.main\") fn main() -> i64 { table(\"a\") }\n";

    for (source, largest) in [
        (functions, "part."),
        (instances, "big"),
        (temporaries, "table"),
    ] {
        let refusal = resolve(&source).unwrap_err();
        assert_eq!(refusal.code, "SPX-P207", "{refusal:?}");
        assert!(refusal.span.is_some(), "{refusal:?}");
        assert!(refusal.help.is_some(), "{refusal:?}");
        assert!(
            refusal.message.starts_with(&format!(
                "the program exceeds the admitted cleanup work; function `{largest}"
            )),
            "{refusal:?}"
        );
    }
}

/// A generated table of text comparisons in many functions (#2981).
#[test]
fn thousands_of_text_comparisons_are_checked() {
    let mut text = "module test.comparisons;\n".to_owned();
    for function in 0..1_100 {
        writeln!(
            text,
            "@id(\"f{function}\") fn f{function}(name: string) -> i64 {{ let mut c = 0;"
        )
        .unwrap();
        for i in 0..7 {
            writeln!(text, "if name == \"key{i}\" {{ c += {i}; }}").unwrap();
        }
        text += "c }\n";
    }
    text += "@id(\"app.main\") fn main() -> i64 { f0(\"a\") }\n";
    resolve(&text).unwrap();
}

const SMALL_LOOPS: &str = r#"module test.small_loops;
permit { process.stdout.write }
@id("main")
fn main() -> i64
    uses { process.stdout.write }
{
    let acc = 1;
    for i1 in 0..1 {
    }
    if acc % 2 == 0 {
        for i4 in 0..1 {
        }
        if acc % 2 == 0 {
            println("a");
        }
    }
    for i5 in 0..1 {
        for i6 in 0..1 {
        }
    }
    for i7 in 0..1 {
        for i8 in 0..1 {
        }
    }
    for i9 in 0..1 {
    }
    for i10 in 0..1 {
    }
    for i11 in 0..1 {
    }
    for i13 in 0..1 {
        continue;
    }
    if acc % 2 == 0 {
        for i14 in 0..1 {
        }
    }
    if acc % 2 == 0 {
        for i15 in 0..1 {
        }
    }
    if acc % 2 == 0 {
        if acc % 2 == 0 {
            if acc % 2 == 0 {
            }
            for i16 in 0..1 {
            }
        }
        if acc % 2 == 0 {
        }
        println(string_from_i64(acc));
        for i17 in 0..1 {
        }
    }
    acc
}

"#;

/// Generated program 11010, which once used up the replay work of its function.
#[test]
fn small_loops_and_branches_with_conditional_prints_are_checked() {
    resolve(SMALL_LOOPS).unwrap();
}

/// Three generated programs with maps, texts and branches inside loops. Each was
/// refused with an exhausted cleanup budget until its loops added up instead of
/// multiplying (#2978); the plans are still replayed in full.
#[test]
fn branch_heavy_programs_that_exhausted_the_budget_run_on_both_lanes() {
    let native = std::process::Command::new("clang")
        .arg("--version")
        .output()
        .is_ok();
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/language/cleanup_capacity");
    for (file, codes, output, status) in [
        ("k15015.spx", [1, 73], "", "semaprax.map.v2"),
        ("k15025.spx", [0, 0], "658786\n", ""),
        ("k15066.spx", [1, 71], "", "subtraction overflow"),
    ] {
        for (lane, code) in [&[][..], &["--native"][..]].into_iter().zip(codes) {
            if !lane.is_empty() && !native {
                continue;
            }
            let run = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
                .arg("run")
                .arg(root.join(file))
                .args(lane)
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&run.stderr);
            assert_eq!(run.status.code(), Some(code), "{file} {lane:?}: {stderr}");
            assert_eq!(String::from_utf8_lossy(&run.stdout), output, "{file}");
            assert_eq!(stderr.is_empty(), status.is_empty(), "{file}: {stderr}");
            assert!(stderr.contains(status), "{file} {lane:?}: {stderr}");
        }
    }
}
