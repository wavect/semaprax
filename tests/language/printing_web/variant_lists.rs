//! A vector of a variant whose cases carry Copy scalars (#3055), on the
//! interpreter, native C11 and the default web package.

use super::default_prints;

const STEP: &str =
    "variant Step { Add { n: i64 }, Scale { by: i64, then: i64 }, Stop { code: i64 } }\n\n";

/// The program of the issue: a literal of cases and a `for` over it.
#[test]
fn a_list_of_cases_is_traversed_on_every_engine() {
    default_prints(
        "variant Shape { Circle { r: f64 }, Rect { w: f64, h: f64 } }\n\n\
         fn area(s: Shape) -> f64 {\n    match s {\n        Shape::Circle { r } => 3.0 * r * r,\n        Shape::Rect { w, h } => w * h,\n    }\n}\n\n\
         fn main() -> i64 {\n    let shapes = [Shape::Circle { r: 1.5 }, Shape::Rect { w: 2.0, h: 3.5 }];\n    let mut total = 0.0;\n    for s in shapes {\n        total += area(s);\n    }\n    println(\"{}\", total);\n    0\n}\n",
        0,
        "13.75\n",
    );
}

/// `push`, `v[i] = …`, `match v[i]` and a vector of cases as a parameter.
#[test]
fn a_list_of_cases_is_written_and_matched_by_index_on_every_engine() {
    default_prints(
        &format!(
            "{STEP}fn apply(steps: Vec<Step>, start: i64) -> i64 {{\n    let mut value = start;\n    for i in 0usize..steps.len() {{\n        value = match steps[i] {{\n            Step::Add {{ n }} => value + n,\n            Step::Scale {{ by, then }} => value * by + then,\n            Step::Stop {{ code }} => value + code - code,\n        }};\n    }}\n    value\n}}\n\n\
             fn main() -> i64 {{\n    let mut steps = [Step::Add {{ n: 2 }}, Step::Scale {{ by: 3, then: 1 }}];\n    steps.push(Step::Stop {{ code: 9 }});\n    steps.push(Step::Add {{ n: 5 }});\n    steps[0] = Step::Add {{ n: 4 }};\n    let count = steps.len();\n    let value = apply(steps, 1);\n    println(\"{{}} {{}}\", count, value);\n    0\n}}\n"
        ),
        0,
        "4 21\n",
    );
}

/// A vector of cases grows past its first room, and every case keeps its
/// payloads.
#[test]
fn a_list_of_cases_grows_on_every_engine() {
    default_prints(
        &format!(
            "{STEP}fn main() -> i64 {{\n    let mut steps = [Step::Add {{ n: 0 }}];\n    for i in 1..3000 {{\n        if i % 2 == 0 {{\n            steps.push(Step::Add {{ n: i }});\n        }} else {{\n            steps.push(Step::Scale {{ by: 1, then: i }});\n        }}\n    }}\n    let mut total = 0;\n    for s in steps {{\n        total += match s {{\n            Step::Add {{ n }} => n,\n            Step::Scale {{ by, then }} => by + then,\n            Step::Stop {{ code }} => code,\n        }};\n    }}\n    println(\"{{}} {{}}\", steps.len(), total);\n    0\n}}\n"
        ),
        0,
        "3000 4500000\n",
    );
}

/// A function returns a vector of cases, and a payload of every scalar kind
/// comes back as it went in.
#[test]
fn a_list_of_cases_is_a_result_and_keeps_every_scalar_on_every_engine() {
    default_prints(
        "variant Cell { Flag { on: bool }, Count { n: i64, small: i32 }, Ratio { x: f64 }, Empty { pad: u8 } }\n\n\
         fn cells() -> Vec<Cell> {\n    let mut cells = [Cell::Flag { on: true }];\n    cells.push(Cell::Count { n: 0 - 7, small: 3i32 });\n    cells.push(Cell::Ratio { x: 0.25 });\n    cells.push(Cell::Empty { pad: 200u8 });\n    cells\n}\n\n\
         fn main() -> i64 {\n    let cells = cells();\n    for cell in cells {\n        match cell {\n            Cell::Flag { on } => println(\"flag {}\", on),\n            Cell::Count { n, small } => println(\"count {} {}\", n, small),\n            Cell::Ratio { x } => println(\"ratio {}\", x),\n            Cell::Empty { pad } => println(\"empty {}\", pad),\n        }\n    }\n    0\n}\n",
        0,
        "flag true\ncount -7 3\nratio 0.25\nempty 200\n",
    );
}
