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
         fn main() -> i64 {\n    let cells = cells();\n    for cell in cells {\n        match cell {\n            Cell::Flag { on } => println(\"flag {}\", on),\n            Cell::Count { n, small } => println(\"count {} {}\", n, small as i64),\n            Cell::Ratio { x } => println(\"ratio {}\", x),\n            Cell::Empty { pad } => println(\"empty {}\", pad),\n        }\n    }\n    0\n}\n",
        0,
        "flag true\ncount -7 3\nratio 0.25\nempty 200\n",
    );
}

/// A record holds a vector of cases in a field and a function reads it.
#[test]
fn a_record_holds_a_list_of_cases_on_every_engine() {
    default_prints(
        "variant Step { Add { n: i64 }, Scale { by: i64, then: i64 }, Stop }\n\n\
         record Plan { name: string, steps: Vec<Step> }\n\n\
         fn run(plan: Plan) -> i64 {\n    let mut value = 1;\n    for i in 0usize..plan.steps.len() {\n        value = match plan.steps[i] {\n            Step::Add { n } => value + n,\n            Step::Scale { by, then } => value * by + then,\n            Step::Stop => value,\n        };\n    }\n    value\n}\n\n\
         fn main() -> i64 {\n    let mut steps = [Step::Add { n: 4 }, Step::Scale { by: 3, then: 1 }];\n    steps.push(Step::Stop);\n    let plan = Plan { name: \"first\", steps: steps };\n    println(\"{} {}\", plan.name, run(plan));\n    0\n}\n",
        0,
        "first 16\n",
    );
}

/// `Result` carries no list. The outcome that holds a vector of cases is a
/// variant with an identity, read with `match own`.
#[test]
fn an_outcome_holds_a_list_of_cases_on_every_engine() {
    default_prints(
        "variant Step { Add { n: i64 }, Scale { by: i64, then: i64 }, Stop }\n\n\
         @id(\"made\")\nvariant Made { Built { value: Vec<Step> }, Refused { code: i64 } }\n\n\
         fn build(count: i64) -> Made {\n    if count < 0 {\n        return Made::Refused { code: 7 };\n    }\n    let mut steps = [Step::Stop];\n    for i in 0..count {\n        steps.push(Step::Add { n: i });\n    }\n    Made::Built { value: steps }\n}\n\n\
         fn show(count: i64) -> i64 {\n    match own build(count) {\n        Made::Built { value: steps } => {\n            let mut total = 0;\n            for i in 0usize..vec_len<Step>(steps) {\n                total += match vec_get<Step>(steps, i) {\n                    Step::Add { n } => n,\n                    Step::Scale { by, then } => by + then,\n                    Step::Stop => 100,\n                };\n            }\n            total\n        }\n        Made::Refused { code: code } => code,\n    }\n}\n\n\
         fn main() -> i64 {\n    println(\"{} {}\", show(3), show(0 - 1));\n    0\n}\n",
        0,
        "103 7\n",
    );
}

/// A memo table: `[None; n]` of a declared `Vec<Option<i64>>`, written and
/// matched by index.
#[test]
fn a_memo_table_of_options_is_filled_and_read_on_every_engine() {
    default_prints(
        "fn main() -> i64 {\n    let mut memo: Vec<Option<i64>> = [None; 50];\n    memo[0] = Some(0);\n    memo[1] = Some(1);\n    for i in 2usize..45usize {\n        let a = match memo[i - 1usize] {\n            Some(v) => v,\n            None => 0,\n        };\n        let b = match memo[i - 2usize] {\n            Some(v) => v,\n            None => 0,\n        };\n        memo[i] = Some(a + b);\n    }\n    let mut known = 0;\n    for i in 0usize..memo.len() {\n        known += match memo[i] {\n            Some(v) => v - v + 1,\n            None => 0,\n        };\n    }\n    match memo[40] {\n        Some(v) => println(\"{} {} {}\", memo.len(), known, v),\n        None => println(\"none\"),\n    }\n    0\n}\n",
        0,
        "50 45 102334155\n",
    );
}

/// A vector of `Option<f64>` grows by `push` past its first room and is a
/// parameter; `Option<bool>` and `Option<char>` keep their values.
#[test]
fn a_list_of_options_grows_and_keeps_every_scalar_on_every_engine() {
    default_prints(
        "fn total(seen: Vec<Option<f64>>) -> f64 {\n    let mut sum = 0.0;\n    for i in 0usize..seen.len() {\n        sum += match seen[i] {\n            Some(x) => x,\n            None => 0.0,\n        };\n    }\n    sum\n}\n\n\
         fn main() -> i64 {\n    let mut seen: Vec<Option<f64>> = [];\n    for i in 0..3000 {\n        if i % 3 == 0 {\n            seen.push(None);\n        } else if i % 3 == 1 {\n            seen.push(Some(1.5));\n        } else {\n            seen.push(Some(0.25));\n        }\n    }\n    seen.push(Some(0.5));\n    let count = seen.len();\n    println(\"{} {}\", count, total(seen));\n    let mut flags: Vec<Option<bool>> = [None; 3];\n    flags[1] = Some(true);\n    let mut letters: Vec<Option<char>> = [None; 2];\n    letters[0] = Some('x');\n    for i in 0usize..flags.len() {\n        match flags[i] {\n            Some(on) => println(\"flag {}\", on),\n            None => println(\"no flag\"),\n        }\n    }\n    for i in 0usize..letters.len() {\n        match letters[i] {\n            Some(letter) => println(\"letter {}\", letter),\n            None => println(\"no letter\"),\n        }\n    }\n    0\n}\n",
        0,
        "3001 1750.5\nno flag\nflag true\nno flag\nletter x\nno letter\n",
    );
}

/// A vector of a recursive variant: a row holds the address of each node of
/// the variant itself. The trees are pushed past the first room, read, put in
/// a new node and written back.
#[test]
fn a_list_of_trees_is_grown_read_and_written_on_every_engine() {
    default_prints(
        "variant Tree { Leaf { value: i64 }, Node { left: Tree, right: Tree } }\n\n\
         fn sum(t: Tree) -> i64 {\n    match t {\n        Tree::Leaf { value } => value,\n        Tree::Node { left, right } => sum(left) + sum(right),\n    }\n}\n\n\
         fn main() -> i64 {\n    let pair = Tree::Node { left: Tree::Leaf { value: 1 }, right: Tree::Leaf { value: 2 } };\n    let mut trees: Vec<Tree> = [];\n    trees.push(pair);\n    trees.push(Tree::Leaf { value: 5 });\n    trees.push(Tree::Node { left: pair, right: Tree::Leaf { value: 4 } });\n    for i in 0..3000 {\n        trees.push(Tree::Leaf { value: i });\n    }\n    let first = trees[0];\n    let third = trees[2];\n    trees[1] = Tree::Node { left: first, right: third };\n    let mut total = 0;\n    for i in 0usize..trees.len() {\n        let tree = trees[i];\n        total += sum(tree);\n    }\n    println(\"{} {}\", trees.len(), total);\n    0\n}\n",
        0,
        "3003 4498520\n",
    );
}

/// A vector of chains, each a list of its own: a function takes the vector
/// and a chain grows by a node that refers to the one in the row.
#[test]
fn a_list_of_chains_is_a_parameter_on_every_engine() {
    default_prints(
        "variant Chain { End, Link { head: i64, rest: Chain } }\n\n\
         fn length(chain: Chain) -> i64 {\n    match chain {\n        Chain::End => 0,\n        Chain::Link { head, rest } => head - head + 1 + length(rest),\n    }\n}\n\n\
         fn longest(buckets: Vec<Chain>) -> i64 {\n    let mut best = 0;\n    for i in 0usize..buckets.len() {\n        let chain = buckets[i];\n        let found = length(chain);\n        if found > best {\n            best = found;\n        }\n    }\n    best\n}\n\n\
         fn main() -> i64 {\n    let mut buckets: Vec<Chain> = [];\n    for _ in 0..4 {\n        buckets.push(Chain::End);\n    }\n    for key in 0..10 {\n        let at = if key % 3 == 0 { 0usize } else { 2usize };\n        let rest = buckets[at];\n        buckets[at] = Chain::Link { head: key, rest: rest };\n    }\n    println(\"{} {}\", buckets.len(), longest(buckets));\n    0\n}\n",
        0,
        "4 6\n",
    );
}

/// A stack of trees: `while let Some(x) = stack.pop()` takes a row whose words
/// are the addresses of nodes, and the arm pushes the children (#3055).
#[test]
fn a_stack_of_trees_is_popped_in_a_loop_on_every_engine() {
    default_prints(
        "variant Tree { Leaf, Node { left: Tree, value: i64, right: Tree } }\n\n\
         fn insert(t: Tree, v: i64) -> Tree {\n    match t {\n        Tree::Leaf => Tree::Node { left: Tree::Leaf, value: v, right: Tree::Leaf },\n        Tree::Node { left, value, right } => if v < value {\n            Tree::Node { left: insert(left, v), value: value, right: right }\n        } else {\n            Tree::Node { left: left, value: value, right: insert(right, v) }\n        },\n    }\n}\n\n\
         fn main() -> i64 {\n    let mut t = Tree::Leaf;\n    for v in [5, 2, 8, 1, 9, 3] {\n        t = insert(t, v);\n    }\n    let mut stack: Vec<Tree> = [t];\n    let mut sum = 0;\n    let mut n = 0;\n    while let Some(x) = stack.pop() {\n        match x {\n            Tree::Leaf => {}\n            Tree::Node { left, value, right } => {\n                sum += value;\n                n += 1;\n                stack.push(left);\n                stack.push(right);\n            }\n        }\n    }\n    println(\"{} {}\", sum, n);\n    0\n}\n",
        0,
        "28 6\n",
    );
}

/// `first`, `last`, `let t = v.pop();`, `v.pop().unwrap_or(d)`, `if let` and
/// `while let` on a list of cases and on a list of `Option<i64>`.
#[test]
fn a_list_of_cases_is_read_at_its_ends_and_popped_on_every_engine() {
    default_prints(
        "variant Dir { Up, Down { by: i64 } }\n\n\
         fn score(d: Dir) -> i64 {\n    match d {\n        Dir::Up => 1,\n        Dir::Down { by } => by,\n    }\n}\n\n\
         fn main() -> i64 {\n    let mut ds = [Dir::Down { by: 3 }, Dir::Down { by: 5 }, Dir::Down { by: 7 }, Dir::Up];\n    println(\"{} {}\", score(ds.first()), score(ds.last()));\n    let t = ds.pop();\n    println(\"{}\", score(t));\n    println(\"{}\", score(ds.pop().unwrap_or(Dir::Up)));\n    if let Some(d) = ds.pop() {\n        println(\"{}\", score(d));\n    }\n    let mut memo: Vec<Option<i64>> = [None; 2];\n    memo[1] = Some(9);\n    while let Some(m) = memo.pop() {\n        match m {\n            Some(v) => println(\"some {}\", v),\n            None => println(\"none\"),\n        }\n    }\n    println(\"{} {}\", ds.len(), memo.len());\n    0\n}\n",
        0,
        "3 1\n1\n7\n5\nsome 9\nnone\n1 0\n",
    );
}

/// An arm that binds a list knows its element from the declaration of the
/// case: `steps.len()` and `steps[i]` read it (#3055).
#[test]
fn an_arm_reads_the_list_that_it_binds_on_every_engine() {
    default_prints(
        "variant Step { Add { n: i64 }, Scale { by: i64, then: i64 }, Stop }\n\n\
         @id(\"made\")\nvariant Made { Built { value: Vec<Step> }, Refused { code: i64 } }\n\n\
         fn build(count: i64) -> Made {\n    if count < 0 {\n        return Made::Refused { code: 7 };\n    }\n    let mut steps = [Step::Stop];\n    for i in 0..count {\n        steps.push(Step::Add { n: i });\n    }\n    Made::Built { value: steps }\n}\n\n\
         fn show(count: i64) -> i64 {\n    match own build(count) {\n        Made::Built { value: steps } => {\n            let mut total = 0;\n            for i in 0usize..steps.len() {\n                total += match steps[i] {\n                    Step::Add { n } => n,\n                    Step::Scale { by, then } => by + then,\n                    Step::Stop => 100,\n                };\n            }\n            total\n        }\n        Made::Refused { code: code } => code,\n    }\n}\n\n\
         fn main() -> i64 {\n    println(\"{} {}\", show(3), show(0 - 1));\n    0\n}\n",
        0,
        "103 7\n",
    );
}

/// `[Dir::Up; n]`: a list of one case, with a literal count and a computed one.
#[test]
fn a_case_is_repeated_on_every_engine() {
    default_prints(
        "variant Dir { Up, Down { by: i64 } }\n\n\
         fn main() -> i64 {\n    let n = 3;\n    let mut ds = [Dir::Up; 4];\n    ds[2] = Dir::Down { by: 6 };\n    let more = [Dir::Down { by: 2 }; n];\n    let mut total = 0;\n    for i in 0usize..ds.len() {\n        total += match ds[i] {\n            Dir::Up => 1,\n            Dir::Down { by } => by,\n        };\n    }\n    for i in 0usize..more.len() {\n        total += match more[i] {\n            Dir::Up => 1,\n            Dir::Down { by } => by,\n        };\n    }\n    println(\"{} {} {}\", ds.len(), more.len(), total);\n    0\n}\n",
        0,
        "4 3 15\n",
    );
}
