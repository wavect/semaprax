//! Both ways to run a function of scalars, on written and on generated programs.

use super::*;
use std::cell::Cell;
use std::fmt::Write as _;

mod loops;

thread_local! {
    /// Keep every function on its source.
    pub(super) static SOURCE_ONLY: Cell<bool> = const { Cell::new(false) };
    /// Calls that a form answered.
    pub(super) static ANSWERED: Cell<usize> = const { Cell::new(0) };
    /// Iterations of a loop before it gets its form.
    pub(super) static ITERATIONS: Cell<u8> = const { Cell::new(super::loops::ITERATIONS_BEFORE_FORM) };
    /// Loops that ended as a form, in functions without one.
    pub(super) static LOOPS: Cell<usize> = const { Cell::new(0) };
}

#[derive(Debug, PartialEq)]
struct Outcome {
    /// The value, whose bits a `NaN` has too, or the kind of failure.
    result: String,
    steps: usize,
    stage_work: u64,
    /// Function, position and operands of a failure.
    failure: Option<FailureDetail>,
}

struct Program {
    text: String,
    resolved: hir::ResolvedProgram,
}

impl Program {
    fn new(text: String) -> Self {
        let parsed =
            parse(&text, Path::new("scalar.spx")).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
        let refused = verify::verify(&parsed);
        assert!(refused.is_empty(), "{refused:?}\n{text}");
        let resolved = hir::resolve(&parsed).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
        Self { text, resolved }
    }

    fn run(&self, budget: usize, source_only: bool) -> Outcome {
        let functions = &self.resolved.functions;
        let admitted = functions
            .iter()
            .map(|function| (function.id.as_str(), function))
            .chain(crate::interpreter::admitted_instances(&self.resolved))
            .collect();
        let main = functions
            .iter()
            .find(|function| function.id.as_str() == "main");
        SOURCE_ONLY.with(|only| only.set(source_only));
        let ran = function_values::evaluate_with_detail(
            main.unwrap(),
            &[],
            &admitted,
            &self.resolved,
            budget,
            false,
            Utf8MaterializationBudget::UnlimitedLegacy,
        );
        SOURCE_ONLY.with(|only| only.set(false));
        Outcome {
            result: match ran.outcome {
                Ok(value) => format!("{value:?} {:?}", word(&value)),
                Err(Flow::Failure(status)) => format!("{status:?}"),
                Err(Flow::Exhausted) => "exhausted".to_owned(),
                Err(Flow::DepthExceeded) => "depth".to_owned(),
                Err(_) => "guard".to_owned(),
            },
            steps: ran.steps,
            stage_work: ran.stage_work,
            failure: ran.failure,
        }
    }

    /// Runs both ways and gives the outcome and how many calls forms answered.
    fn agree(&self, budget: usize) -> (Outcome, usize) {
        let source = self.run(budget, true);
        ANSWERED.with(|answered| answered.set(0));
        LOOPS.with(|loops| loops.set(0));
        let form = self.run(budget, false);
        assert_eq!(form, source, "budget {budget}\n{}", self.text);
        (form, ANSWERED.with(Cell::get))
    }
}

/// The source walks deep trees, so it needs the stack of an evaluation.
fn on_evaluation_stack(test: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new()
        .stack_size(evaluation_stack::evaluation_stack_bytes())
        .spawn(test)
        .unwrap();
    if let Err(panic) = thread.join() {
        std::panic::resume_unwind(panic);
    }
}

fn main_of(body: &str) -> String {
    format!("module test.scalar;\n\n@id(\"main\")\nfn main() -> i64\n{{\n{body}\n}}\n")
}

/// Smaller sizes of the loops whose speed the form is for. Their steps are those
/// that the compiler counted before there were forms.
#[test]
fn the_five_workloads_run_as_forms_with_the_steps_of_their_source() {
    on_evaluation_stack(|| {
        let fibonacci = format!(
            "{}\n@id(\"fib\")\nfn fib(n: i64) -> i64 {{ if n < 2 {{ n }} else {{ fib(n - 1) + fib(n - 2) }} }}\n",
            main_of("    fib(12)")
        );
        let programs = [
            (main_of("    let mut t = 0;\n    for i in 0..1000 { t = (t + i * 7) % 1000003; }\n    t"), "Int(496491)", 17_009),
            (main_of("    let mut t = 0;\n    for i in 0..30 { for j in 0..30 { t += i ^ j; } }\n    t"), "Int(13890)", 14_889),
            (fibonacci, "Int(144)", 5_114),
            (main_of("    let mut best = 0;\n    for start in 1..60 {\n        let mut n = start;\n        let mut steps = 0;\n        while n != 1 { if n % 2 == 0 { n = n / 2; } else { n = 3 * n + 1; } steps = steps + 1; }\n        if steps > best { best = steps; }\n    }\n    best"), "Int(112)", 30_974),
            (main_of("    let mut s = 0.0;\n    for i in 1..1000 { let x = f64_from_i64(i); s = s + 1.0 / (x * x); }\n    if s > 1.6 { 1 } else { 0 }"), "Int(1)", 19_994),
        ];
        for (text, value, steps) in programs {
            let program = Program::new(text);
            let (outcome, answered) = program.agree(10_000_000);
            assert!(
                outcome.result.starts_with(value),
                "{outcome:?}\n{}",
                program.text
            );
            assert_eq!(outcome.steps, steps, "{}", program.text);
            assert_eq!(answered, 1, "{}", program.text);
            assert_eq!(program.agree(outcome.steps).1, 1);
            for budget in [outcome.steps - 1, outcome.steps / 2, 7] {
                assert_eq!(program.agree(budget).1, 0);
            }
        }
    });
}

#[test]
fn faults_false_clauses_and_deep_calls_come_from_the_source() {
    on_evaluation_stack(|| {
        let with =
            |function: &str, call: &str| format!("{}\n@id(\"f\")\n{function}\n", main_of(call));
        for (text, answered) in [
            (main_of("    let mut n = 3;\n    while true { n = n - 1; if 6 / n == 9 { return 1; } }\n    n"), 0),
            (main_of("    let mut n = 1;\n    for i in 0..70 { n = n * 2; }\n    n"), 0),
            (with("fn f(n: i64) -> i64\n    requires n > 0\n{ n }", "    f(1) + f(0)"), 0),
            (with("fn f(n: i64) -> i64\n    ensures result > 0\n{ if n == 4 { return 0; } n }", "    f(1) + f(4)"), 0),
            // Self tail calls take no depth; other recursion ends at 256 frames.
            (with("fn f(n: i64, t: i64) -> i64 { if n == 0 { t } else { f(n - 1, t + n) } }", "    f(5000, 0)"), 1),
            (with("fn f(n: i64) -> i64 { if n == 0 { 0 } else { 1 + f(n - 1) } }", "    f(254)"), 1),
            (with("fn f(n: i64) -> i64 { if n == 0 { 0 } else { 1 + f(n - 1) } }", "    f(255)"), 0),
        ] {
            let program = Program::new(text);
            let (outcome, forms) = program.agree(1_000_000);
            assert_eq!(forms, answered, "{outcome:?}\n{}", program.text);
        }
    });
}

/// A function of scalars runs as a form below one that is none, and one that
/// repeats nothing only after a number of calls. The text keeps the loop itself
/// from being a form.
#[test]
fn a_form_answers_calls_from_a_function_without_one() {
    on_evaluation_stack(|| {
        let text = format!(
            "{}\n@id(\"f\")\nfn f(n: i64) -> i64 {{ n * 2 }}\n",
            main_of("    let mut v: Vec<i64> = [1];\n    let mut t = 0;\n    for i in 0..20 { let text = \"a\"; t = t + f(i); }\n    t + v[0]")
                .replace("let mut v", "let v")
        );
        let (outcome, answered) = Program::new(text).agree(100_000);
        assert!(outcome.result.starts_with("Int(381)"), "{outcome:?}");
        assert_eq!(answered, 20 - usize::from(CALLS_BEFORE_FORM));
    });
}

/// Two closures of one loop take turns. Each keeps its own form, although a
/// closure value lives no longer than its turn.
#[test]
fn closures_that_take_turns_keep_their_own_form() {
    on_evaluation_stack(|| {
        let text = format!(
            "{}\n@id(\"apply\")\nfn apply(f: fn(i64) -> i64, n: i64) -> i64 {{ f(n) }}\n",
            main_of("    let mut t = 0;\n    for s in 0..100 { t = t + s * if s % 2 == 0 { apply(|x| x * 3 + s, 1) } else { apply(|x| x + 1, s) }; }\n    t")
        );
        let (outcome, answered) = Program::new(text).agree(1_000_000);
        assert!(outcome.result.starts_with("Int(338200)"), "{outcome:?}");
        assert!(answered > 0);
    });
}

/// SplitMix64, so that every run has the same programs.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut word = self.0;
        word = (word ^ (word >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        word = (word ^ (word >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((word ^ (word >> 31)) % limit as u64) as usize
    }

    fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
}

type Name = (String, &'static str, bool);
const TYPES: [&str; 7] = ["i64", "usize", "bool", "f64", "i32", "u8", "char"];

struct Generator {
    random: Random,
    names: usize,
    functions: Vec<(String, Vec<&'static str>, &'static str)>,
    /// The code reads the vectors of [`loops::VECTORS`].
    vectors: bool,
}

impl Generator {
    /// A read of a vector, sometimes outside its bounds.
    fn element(&mut self, ty: &str, scope: &[Name]) -> Option<String> {
        let index = match self.random.below(8) {
            0 => self.expression("usize", scope, 0),
            1 => format!("({} % 3usize)", self.expression("usize", scope, 1)),
            _ => self.random.one(&["0usize", "1usize", "2usize"]).to_owned(),
        };
        Some(match (ty, self.random.below(3)) {
            ("i64", 0) => format!("xs[{index}]"),
            ("i64", 1) => format!("rows[{index}].count"),
            ("i64", _) => format!("grid[{index}][{}]", self.random.one(&["0usize", "1usize"])),
            ("f64", _) => format!("rows[{index}].price"),
            ("usize", 0) => format!("vec_row_len(grid, {index})"),
            ("usize", 1) => "vec_len(rows)".to_owned(),
            ("usize", _) => "vec_len(xs)".to_owned(),
            _ => return None,
        })
    }

    fn name(&mut self) -> String {
        self.names += 1;
        format!("v{}", self.names)
    }

    fn literal(&mut self, ty: &str) -> &'static str {
        self.random.one(match ty {
            "i64" => &[
                "0",
                "1",
                "2",
                "3",
                "7",
                "10",
                "1000003",
                "4611686018427387904",
            ],
            "usize" => &["0usize", "1usize", "2usize", "5usize"],
            "bool" => &["true", "false"],
            "f64" => &["0.0", "0.5", "1.5", "3.0"],
            "i32" => &["0i32", "1i32", "7i32", "2147483647i32"],
            "u8" => &["0u8", "1u8", "5u8", "200u8"],
            _ => &["'a'", "'b'"],
        })
    }

    fn expression(&mut self, ty: &'static str, scope: &[Name], depth: usize) -> String {
        let known: Vec<_> = scope.iter().filter(|name| name.1 == ty).collect();
        if depth == 0 || self.random.below(5) == 0 {
            return if known.is_empty() || self.random.below(4) == 0 {
                self.literal(ty).to_owned()
            } else {
                known[self.random.below(known.len())].0.clone()
            };
        }
        let depth = depth - 1;
        if self.vectors && self.random.below(4) == 0 {
            if let Some(read) = self.element(ty, scope) {
                return read;
            }
        }
        match self.random.below(12) {
            0 => {
                let condition = self.expression("bool", scope, depth);
                let (a, b) = (
                    self.expression(ty, scope, depth),
                    self.expression(ty, scope, depth),
                );
                return format!("(if {condition} {{ {a} }} else {{ {b} }})");
            }
            1 | 2 => {
                let fitting: Vec<_> = self
                    .functions
                    .iter()
                    .filter(|f| f.2 == ty)
                    .cloned()
                    .collect();
                if !fitting.is_empty() {
                    let (name, params, _) = &fitting[self.random.below(fitting.len())];
                    let arguments: Vec<_> = params
                        .iter()
                        .map(|ty| self.expression(ty, scope, depth))
                        .collect();
                    return format!("{name}({})", arguments.join(", "));
                }
            }
            _ => {}
        }
        let a = self.expression(ty, scope, depth);
        let choice = self.random.below(8);
        match (ty, choice) {
            ("i64", 0) => format!("i64_from_usize({})", self.expression("usize", scope, depth)),
            ("i64", 1) => format!("i64_from_u8({})", self.expression("u8", scope, depth)),
            ("i64", 2) => format!("i64_from_i32({})", self.expression("i32", scope, depth)),
            ("i64", 3) => format!(
                "({a} {} {})",
                self.random.one(&["^", "&", "|"]),
                self.expression(ty, scope, depth)
            ),
            ("i64" | "i32" | "f64", 4) => format!("-({a})"),
            ("usize", 0) => format!("usize_from_i64({})", self.expression("i64", scope, depth)),
            ("usize", 1) => format!("usize_from_u8({})", self.expression("u8", scope, depth)),
            ("u8", 0..=3) => format!(
                "u8_from_i64(({} & 127))",
                self.expression("i64", scope, depth)
            ),
            ("f64", 0) => format!("f64_from_i64({})", self.expression("i64", scope, depth)),
            ("f64", _) => format!(
                "({a} {} {})",
                self.random.one(&["+", "-", "*", "/"]),
                self.expression(ty, scope, depth)
            ),
            ("char", _) => a,
            ("bool", 0) => format!("!({a})"),
            ("bool", 1..=3) => format!(
                "({a} {} {})",
                self.random.one(&["&&", "||"]),
                self.expression(ty, scope, depth)
            ),
            ("bool", _) => {
                let of = TYPES[self.random.below(TYPES.len())];
                let op = if matches!(of, "bool" | "char") {
                    self.random.one(&["==", "!="])
                } else {
                    self.random.one(&["==", "!=", "<", "<=", ">", ">="])
                };
                let (a, b) = (
                    self.expression(of, scope, depth),
                    self.expression(of, scope, depth),
                );
                format!("({a} {op} {b})")
            }
            (_, 5) => format!(
                "({a} {} {})",
                self.random.one(&["/", "%", "-"]),
                self.expression(ty, scope, depth)
            ),
            _ => format!(
                "({a} {} {})",
                self.random.one(&["+", "+", "*"]),
                self.literal(ty)
            ),
        }
    }

    fn block(
        &mut self,
        scope: &[Name],
        depth: usize,
        repeated: bool,
        returns: &'static str,
    ) -> (String, Vec<Name>) {
        let mut scope = scope.to_vec();
        let mut text = String::new();
        for _ in 0..=self.random.below(4) {
            self.statement(&mut text, &mut scope, depth, repeated, returns);
        }
        (text, scope)
    }

    fn statement(
        &mut self,
        text: &mut String,
        scope: &mut Vec<Name>,
        depth: usize,
        repeated: bool,
        returns: &'static str,
    ) {
        let variables: Vec<_> = scope.iter().filter(|name| name.2).cloned().collect();
        match self.random.below(12) {
            choice @ 0..=3 => {
                let ty = TYPES[self.random.below(TYPES.len())];
                let (name, value) = (self.name(), self.expression(ty, scope, 2));
                let mutable = if choice > 0 { "mut " } else { "" };
                writeln!(text, "let {mutable}{name}: {ty} = {value};").unwrap();
                scope.push((name, ty, choice > 0));
            }
            4..=6 if !variables.is_empty() => {
                let (name, ty, _) = &variables[self.random.below(variables.len())];
                writeln!(text, "{name} = {};", self.expression(ty, scope, 3)).unwrap();
            }
            7 if depth > 0 => {
                let condition = self.expression("bool", scope, 2);
                let then = self.block(scope, depth - 1, repeated, returns).0;
                writeln!(text, "if {condition} {{\n{then}}}").unwrap();
                if self.random.below(2) == 0 {
                    text.truncate(text.len() - 1);
                    let other = self.block(scope, depth - 1, repeated, returns).0;
                    writeln!(text, " else {{\n{other}}}").unwrap();
                }
            }
            8 if depth > 0 => {
                let name = self.name();
                let mut inner = scope.clone();
                inner.push((name.clone(), "i64", false));
                let vector = self.vectors && self.random.below(2) == 0;
                let values = if vector {
                    "xs"
                } else {
                    self.random.one(&["0..0", "0..3", "0..6"])
                };
                let body = self.block(&inner, depth - 1, true, returns).0;
                writeln!(text, "for {name} in {values} {{\n{body}}}").unwrap();
            }
            9 if depth > 0 => {
                let name = self.name();
                let also = self.expression("bool", scope, 2);
                scope.push((name.clone(), "i64", false));
                let body = self.block(scope, depth - 1, true, returns).0;
                writeln!(text, "let mut {name} = 0;\nwhile {name} < 4 && {also} {{\n{name} = {name} + 1;\n{body}}}").unwrap();
            }
            10 if repeated => {
                let condition = self.expression("bool", scope, 1);
                let exit = self.random.one(&["break", "continue"]);
                writeln!(text, "if {condition} {{ {exit}; }}").unwrap();
            }
            _ => {
                let (condition, value) = (
                    self.expression("bool", scope, 1),
                    self.expression(returns, scope, 2),
                );
                writeln!(text, "if {condition} {{ return {value}; }}").unwrap();
            }
        }
    }

    fn program(&mut self) -> String {
        let vectors = std::mem::take(&mut self.vectors);
        let mut text = "module test.generated;\n".to_owned();
        for index in 0..self.random.below(4) {
            let params: Vec<_> = (0..self.random.below(4))
                .map(|_| TYPES[self.random.below(TYPES.len())])
                .collect();
            let returns = TYPES[self.random.below(TYPES.len())];
            let scope: Vec<Name> = params
                .iter()
                .enumerate()
                .map(|(at, ty)| (format!("p{index}_{at}"), *ty, false))
                .collect();
            let declared: Vec<_> = scope
                .iter()
                .map(|(name, ty, _)| format!("{name}: {ty}"))
                .collect();
            let (body, inner) = self.block(&scope, 2, false, returns);
            let value = self.expression(returns, &inner, 3);
            // Clauses call nothing, so that they need no contract of their own.
            let functions = std::mem::take(&mut self.functions);
            let mut clauses = String::new();
            if self.random.below(3) == 0 {
                writeln!(
                    clauses,
                    "    requires {} || true",
                    self.expression("bool", &scope, 1)
                )
                .unwrap();
            }
            if self.random.below(3) == 0 {
                let mut scope = scope.clone();
                scope.push(("result".to_owned(), returns, false));
                writeln!(
                    clauses,
                    "    ensures {}",
                    self.expression("bool", &scope, 1)
                )
                .unwrap();
            }
            self.functions = functions;
            writeln!(
                text,
                "\n@id(\"f{index}\")\nfn f{index}({}) -> {returns}\n{clauses}{{\n{body}{value}\n}}",
                declared.join(", ")
            )
            .unwrap();
            self.functions.push((format!("f{index}"), params, returns));
        }
        self.vectors = vectors;
        let (records, setup) = if vectors { loops::VECTORS } else { ("", "") };
        text.push_str(records);
        let (body, inner) = self.block(&[], 3, false, "i64");
        let value = self.expression("i64", &inner, 3);
        writeln!(
            text,
            "\n@id(\"main\")\nfn main() -> i64\n{{\n{setup}{body}{value}\n}}"
        )
        .unwrap();
        text
    }
}

#[test]
fn generated_programs_run_alike_as_forms_and_from_their_source() {
    on_evaluation_stack(|| {
        let mut generator = Generator {
            random: Random(3032),
            names: 0,
            functions: Vec::new(),
            vectors: false,
        };
        let (mut returned, mut failed) = (0, 0);
        for _ in 0..300 {
            generator.functions.clear();
            let program = Program::new(generator.program());
            // Drawn for every program, so that a failure does not change the next.
            let drawn = generator.random.below(1 << 30);
            let (outcome, answered) = program.agree(200_000);
            if !outcome.result.contains(" Some(") {
                assert_eq!(answered, 0, "{outcome:?}\n{}", program.text);
                failed += 1;
                continue;
            }
            // The outermost function has a form, whether or not it repeats.
            returned += 1;
            assert!(answered <= 1, "{}", program.text);
            assert_eq!(program.agree(outcome.steps).1, answered);
            let less = 1 + drawn % outcome.steps;
            for budget in [outcome.steps - 1, outcome.steps - less] {
                assert_eq!(program.agree(budget).0.result, "exhausted");
            }
        }
        assert!(
            returned > 100 && failed > 20,
            "{returned} returned, {failed} failed"
        );
    });
}
