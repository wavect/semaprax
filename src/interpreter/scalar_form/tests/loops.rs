//! Loops that run as forms in functions that have none.

use super::*;

/// The record and the variables that generated programs read vectors from.
pub(super) const VECTORS: (&str, &str) = (
    r#"
@id("row")
record Row {
    @id("row.name")
    name: string,
    @id("row.count")
    count: i64,
    @id("row.price")
    price: f64,
}
"#,
    r#"let xs: Vec<i64> = [4, -1, 7, 2];
let grid: Vec<Vec<i64>> = [[1, 2], [3, 5], [8, 13]];
let mut rows: Vec<Row> = [];
for row in 0..3 { rows.push(Row { name: "r", count: row * 5, price: 1.5 }); }
"#,
);

impl Program {
    /// Runs both ways and gives the outcome and how many loops were forms.
    fn agree_on_loops(&self, budget: usize) -> (Outcome, usize) {
        let (outcome, _) = self.agree(budget);
        (outcome, LOOPS.with(Cell::get))
    }

    /// The outcome under every budget up to the steps that are needed.
    fn agree_on_every_budget(&self) {
        let needed = self.agree(1_000_000).0.steps;
        for budget in 0..needed {
            assert_eq!(self.agree(budget).0.result, "exhausted", "{budget}");
        }
        assert_ne!(self.agree(needed).0.result, "exhausted");
    }
}

#[test]
fn a_loop_reads_vectors_and_stores_what_it_assigns() {
    on_evaluation_stack(|| {
        let with = |body: &str| {
            let (records, setup) = VECTORS;
            format!("{}{records}", main_of(&format!("{setup}{body}")))
        };
        for (text, value) in [
            // Every variable has its last value, read in the loop or not.
            (with("    let mut t = 0;\n    let mut last = 0;\n    for r in 0..20 { last = r; for x in xs { t = t + x; } }\n    t * 100 + last"), "Int(24019)"),
            (with("    let mut t = 0;\n    for r in 0..20 { for i in 0..3 { t = t + grid[i][1usize] + i64_from_usize(vec_row_len(grid, 0usize)); } }\n    t"), "Int(520)"),
            (with("    let mut t = 0;\n    for r in 0..20 { for borrow row in rows { let n: i64 = row.count; if row.price > 1.0 { t = t + n; } } }\n    t"), "Int(300)"),
            (with("    let mut t = 0;\n    for r in 0..20 { for x in xs { if x < 0 { continue; } if x == 7 { break; } t = t + x; } }\n    t"), "Int(80)"),
        ] {
            let program = Program::new(text);
            let (outcome, loops) = program.agree_on_loops(1_000_000);
            assert!(outcome.result.starts_with(value), "{outcome:?}\n{}", program.text);
            assert!(loops > 0, "{}", program.text);
            program.agree_on_every_budget();
        }
    });
}

/// The two-argument builtin also uses the operand registers directly.
#[test]
fn a_field_index_can_write_the_first_argument_of_a_builtin() {
    on_evaluation_stack(|| {
        let (records, setup) = VECTORS;
        let body = r#"
    let mut x = 2;
    let mut t = 0;
    for i in 0..20 {
        x = 2;
        t += i64_bit_xor(x, rows[{ x = 4; 1usize }].count);
    }
    t * 10 + x"#;
        let program = Program::new(format!("{}{records}", main_of(&format!("{setup}{body}"))));
        let (outcome, loops) = program.agree_on_loops(1_000_000);
        // Twenty times (2 xor 5), followed by the last write of 4.
        assert!(outcome.result.starts_with("Int(1404)"), "{outcome:?}");
        assert!(loops > 0);
    });
}

/// The loop holds the vector while it runs and lets go of it, because a vector
/// with a second owner cannot be changed.
#[test]
fn a_vector_changes_after_a_loop_that_read_it() {
    on_evaluation_stack(|| {
        let program = Program::new(main_of(
            "    let mut xs: Vec<i64> = [1];\n    let mut t = 0;\n    for r in 0..12 {\n        for x in xs { t = t + x; }\n        xs.push(r);\n    }\n    t",
        ));
        let (outcome, loops) = program.agree_on_loops(1_000_000);
        assert!(outcome.result.starts_with("Int(232)"), "{outcome:?}");
        assert!(loops > 0);
        program.agree_on_every_budget();
    });
}

/// A `return` runs from its source, with what the loop has assigned and bound.
#[test]
fn a_return_leaves_the_loop_with_its_variables() {
    on_evaluation_stack(|| {
        let program = Program::new(format!(
            "{}\n@id(\"find\")\nfn find(xs: borrow Vec<i64>, from: i64) -> string\n{{\n    let mut seen = 0;\n    for r in 0..9 {{\n        for x in xs {{\n            let next = x + from;\n            seen = seen + 1;\n            if next == 30 && r == 2 {{ return string_from_i64(next * 100 + seen); }}\n        }}\n    }}\n    \"none\"\n}}\n",
            main_of("    let xs: Vec<i64> = [5, 10, 20, 40];\n    let found = find(xs, 10);\n    let none = find(xs, 1);\n    if found == \"3011\" && none == \"none\" { 1 } else { 0 }")
        ));
        let (outcome, loops) = program.agree_on_loops(1_000_000);
        assert!(outcome.result.starts_with("Int(1)"), "{outcome:?}");
        assert!(loops > 0);
        program.agree_on_every_budget();
    });
}

/// Where the source fails, it runs that part of the loop itself, so that the
/// status, its place and the counted steps are its own.
#[test]
fn a_loop_that_fails_is_left_to_the_source() {
    on_evaluation_stack(|| {
        let with = |function: &str, body: &str| {
            format!(
                "{}\n@id(\"f\")\n{function}\n",
                main_of(&format!(
                    "    let xs: Vec<i64> = [1, 2, 3];\n    let mut t = 1;\n{body}\n    t"
                ))
            )
        };
        let plain = "fn f(n: i64) -> i64 { n }";
        for text in [
            with(plain, "    for i in 0..80 { t = t * 2; }"),
            with(plain, "    for i in 0..80 { t = t + xs[i % 4]; }"),
            with(plain, "    for i in 0..80 { t = t + 100 / (40 - i); }"),
            with(
                "fn f(n: i64) -> i64\n    requires n < 40\n{ n }",
                "    for i in 0..80 { t = t + f(i); }",
            ),
            with(
                "fn f(n: i64) -> i64 { if n == 0 { 0 } else { 1 + f(n - 1) } }",
                "    for i in 245..400 { t = f(i); }",
            ),
        ] {
            let program = Program::new(text);
            let (outcome, loops) = program.agree_on_loops(1_000_000);
            assert!(
                !outcome.result.contains(" Some("),
                "{outcome:?}\n{}",
                program.text
            );
            assert_eq!(loops, 0, "{}", program.text);
        }
        // The deepest calls that are admitted run in a loop as they do without.
        let deepest = with(
            "fn f(n: i64) -> i64 { if n == 0 { 0 } else { 1 + f(n - 1) } }",
            "    for i in 0..20 { t = f(254) + xs[0usize]; }",
        );
        let (outcome, loops) = Program::new(deepest).agree_on_loops(1_000_000);
        assert!(outcome.result.starts_with("Int(255)"), "{outcome:?}");
        assert_eq!(loops, 1);
    });
}

/// Two instances of one generic function have the same source, but each loop
/// has its own form.
#[test]
fn loops_of_two_instances_keep_their_own_form() {
    on_evaluation_stack(|| {
        let program = Program::new(format!(
            "{}\n@id(\"larger\")\nfn larger<T>(xs: borrow Vec<T>, than: T) -> i64\n{{\n    let mut n = 0;\n    let mut i = 0usize;\n    while i < vec_len<T>(xs) {{\n        if vec_get<T>(xs, i) > than {{ n = n + 1; }}\n        i = i + 1usize;\n    }}\n    n\n}}\n",
            main_of("    let a: Vec<i64> = [1, 5, -9, 3, 3, 3, 3, 3, 3, 3, 3, 3];\n    let b: Vec<f64> = [1.0, 5.0, -9.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0];\n    larger<i64>(a, -1) * 10000 + larger<f64>(b, 2.0) * 100 + larger<i64>(a, 4)")
        ));
        let (outcome, loops) = program.agree_on_loops(1_000_000);
        assert!(outcome.result.starts_with("Int(111001)"), "{outcome:?}");
        assert_eq!(loops, 3);
        program.agree_on_every_budget();
    });
}

#[test]
fn generated_loops_over_vectors_run_alike_as_forms_and_from_their_source() {
    on_evaluation_stack(|| {
        // Most generated loops are short.
        ITERATIONS.with(|iterations| iterations.set(1));
        let mut generator = Generator {
            random: Random(3033),
            names: 0,
            functions: Vec::new(),
            vectors: true,
        };
        let (mut returned, mut failed, mut forms) = (0, 0, 0);
        for _ in 0..300 {
            generator.functions.clear();
            let program = Program::new(generator.program());
            let drawn = generator.random.below(1 << 30);
            let (outcome, loops) = program.agree_on_loops(200_000);
            forms += usize::from(loops > 0);
            for part in 1..8 {
                program.agree(outcome.steps * part / 8 + drawn % 7);
            }
            if outcome.result.contains(" Some(") {
                returned += 1;
                assert_eq!(program.agree(outcome.steps - 1).0.result, "exhausted");
            } else {
                failed += 1;
            }
        }
        assert!(
            returned > 60 && failed > 20 && forms > 30,
            "{returned} returned, {failed} failed, {forms} with a form"
        );
        ITERATIONS.with(|iterations| iterations.set(super::super::loops::ITERATIONS_BEFORE_FORM));
    });
}
