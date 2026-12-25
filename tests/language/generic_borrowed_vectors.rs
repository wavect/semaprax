//! `borrow Vec<T>` in a generic function: the caller keeps its vector, and each
//! instance has the rules of the function written for one element type (#3000).
use super::owned_text_loop_exits::{
    assert_interpreter, assert_native_settlement, assert_roundtrip, program,
};
use semaprax::hir::{self, OwnershipMode, ResolvedExprKind, ResolvedStatement, ResolvedType};

const SOURCE: &str = r#"module test.generic_borrow;

@id("bv.at_or") fn at_or<T>(items: borrow Vec<T>, index: usize, other: T) -> T
{ if index < vec_len<T>(items) { items[index] } else { other } }
@id("bv.count") fn count<T>(items: borrow Vec<T>, wanted: T) -> i64
{
    let mut found = 0;
    let mut at = 0usize;
    while at < vec_len<T>(items) {
        if items[at] == wanted { found = found + 1; }
        at = at + 1usize;
        at < vec_len<T>(items)
    }
    found
}
@id("bv.sum") fn sum_of<T>(items: borrow Vec<T>, zero: T) -> T
{
    let mut sum = zero;
    let mut at = 0usize;
    while at < vec_len<T>(items) {
        sum = sum + items[at];
        at = at + 1usize;
        at < vec_len<T>(items)
    }
    sum
}
@id("bv.copy") fn copy_of<T>(items: borrow Vec<T>) -> Vec<T>
{
    let mut copied = vec_with_capacity<T>(vec_len<T>(items));
    let mut at = 0usize;
    while at < vec_len<T>(items) {
        copied = vec_push<T>(copied, items[at]);
        at = at + 1usize;
        at < vec_len<T>(items)
    }
    copied
}
@id("bv.twice") fn twice<T>(items: borrow Vec<T>, wanted: T) -> i64
{ count<T>(items, wanted) + count<T>(items, wanted) }
@id("bv.both") fn both<T, U>(left: borrow Vec<T>, right: borrow Vec<U>) -> usize
{ vec_len<T>(left) + vec_len<U>(right) }
@id("bv.filled") fn filled<T>(items: own Vec<T>, more: borrow Vec<T>, value: T) -> Vec<T>
{ if vec_len<T>(more) > 1usize { vec_push<T>(vec_reserve_exact<T>(items, 1usize), value) } else { items } }

@id("bv.named") fn named<T>(items: borrow Vec<T>, other: T) -> T
{ let mine = items; let again = mine; at_or<T>(again, 1usize, at_or<T>(mine, 0usize, other)) }

@id("run.keeps") fn run_keeps() -> i64
{
    let items: Vec<i64> = [4, 5, 4];
    let first = at_or<i64>(items, 0usize, 9);
    let past = at_or<i64>(items, 7usize, 9);
    let total = sum_of<i64>(items, 0);
    first * 1000 + past * 100 + total + vec_get<i64>(items, 1usize)
}
@id("run.relays") fn run_relays() -> i64
{
    let items: Vec<char> = ['a', 'b', 'a'];
    let flags: Vec<bool> = [true, false];
    let lengths = both<char, bool>(items, flags);
    let same = both<char, char>(items, items);
    let mut good = 0;
    if lengths == 5usize { good = good + 1; }
    if same == 6usize { good = good + 1; }
    if at_or<bool>(flags, 0usize, false) { good = good + 1; }
    twice<char>(items, 'a') * 10 + good
}
@id("run.copies") fn run_copies() -> i64
{
    let items: Vec<f64> = [0.5, 1.5];
    let copied = copy_of<f64>(items);
    let longer = filled<f64>(copied, items, 4.0);
    let mut good = 0;
    if sum_of<f64>(longer, 0.0) == 6.0 { good = good + 1; }
    if sum_of<f64>(items, 0.0) == 2.0 { good = good + 1; }
    if vec_len<f64>(longer) == 3usize { good = good + 1; }
    good
}
@id("run.lent") fn lent(items: borrow Vec<i32>) -> i64 { count<i32>(items, 7i32) }
@id("run.through") fn run_through() -> i64
{
    let items: Vec<i32> = [7i32, 1i32, 7i32];
    let found = lent(items) + count<i32>(items, 1i32);
    found
}
@id("run.names") fn run_names() -> i64
{ let items: Vec<i64> = [3, 4]; named<i64>(items, 9) * 10 + vec_get<i64>(items, 0usize) }
@id("run.traps") fn run_traps() -> i64
{
    let items: Vec<i64> = [9223372036854775807, 1];
    let kept = copy_of<i64>(items);
    sum_of<i64>(items, 0) + at_or<i64>(kept, 0usize, 0)
}

@id("run.loops") fn run_loops() -> i64
{
    let items: Vec<i64> = [4, 5, 4, 1];
    let mut seen: Vec<i64> = [0];
    let mut total = 0;
    let mut at = 0usize;
    while at < 6usize && count<i64>(items, 1) == 1 {
        total = total + at_or<i64>(items, at, 100) * count<i64>(items, 4);
        let next = at_or<i64>(seen, 0usize, 0) + at_or<i64>(items, at, 0);
        seen = vec_set<i64>(seen, 0usize, next);
        at = at + 1usize;
        at < 6usize && count<i64>(items, 1) == 1
    }
    for step in 0..2 { total = total + sum_of<i64>(items, step); }
    total * 100 + seen[0]
}

@id("bv.team") record Team
{ @id("bv.team.scores") scores: Vec<i64>, @id("bv.team.id") id: i64, }
@id("bv.size") fn size<T>(items: borrow Vec<T>) -> i64 { i64_from_usize(vec_len<T>(items)) }
@id("run.omits") fn run_omits() -> i64
{
    let items = [1, 2, 3];
    let team = Team { scores: [7, 8], id: 5 };
    let mut n = size(team.scores);
    for i in 0..3 { n += size(items); }
    let mut at = 0;
    while at < size(items) {
        n += size(items) * size(team.scores) + at_or(team.scores, 0usize, team.id);
        for j in 0..2 { n += size(items) + at_or(items, 9usize, j); }
        at += 1;
        at < size(items)
    }
    n
}

@id("bv.without") fn without<T>(items: borrow Vec<T>, dropped: T) -> Vec<T>
{
    let mut kept = vec_with_capacity<T>(vec_len<T>(items));
    for item in items { if item != dropped { kept = vec_push<T>(kept, item); } }
    kept
}
@id("bv.pairs") fn pairs<T>(items: borrow Vec<T>) -> i64
{
    let mut n = 0;
    for left in items { for right in items { if left == right { n += 1; } } }
    n
}
@id("bv.last") fn last_at<T>(items: borrow Vec<T>, wanted: T) -> usize
{
    let mut last = 9usize;
    for (at, item) in items.enumerate() { if item == wanted { last = at; } }
    last
}
@id("bv.first") fn first_at<T>(items: borrow Vec<T>, wanted: T) -> T
{
    let mut first = wanted;
    for item in items.rev() { if item != wanted { first = item; } }
    first
}
@id("bv.spent") fn spent<T>(items: own Vec<T>, zero: T) -> T
{ let mut sum = zero; for item in items { let next = sum + item; sum = next; } sum }
@id("bv.passing") fn passing<T>(items: borrow Vec<T>, keep: fn(T) -> bool) -> i64
{ let mut n = 0; for item in items { if keep(item) { n += i64_from_usize(vec_len<T>(items)); } } n }
@id("bv.large") fn large(value: i64) -> bool { value > 3 }
@id("run.visits") fn run_visits() -> i64
{
    let items: Vec<i64> = [4, 1, 4, 7];
    let flags: Vec<bool> = [true, false, true];
    let rest = without<i64>(items, 4);
    let one: Vec<char> = ['x'];
    let none: Vec<char> = without<char>(one, 'x');
    let mut n = pairs<i64>(items) * 10 + pairs<bool>(flags) + pairs<char>(none);
    if last_at<bool>(flags, true) == 2usize { n += 100; }
    if last_at<i64>(items, 5) == 9usize { n += 1000; }
    if first_at<i64>(items, 4) == 1 { n += 10000; }
    n * 100 + passing<i64>(items, large) + spent<i64>(rest, 0)
}

@id("run.passes") fn run_passes() -> i64
{
    let mut n = size<i64>([4, 5]) + size([1.5, 2.5, 3.5]);
    for i in 0..2 { n += size<i64>([i]) + at_or([7, 8], 1usize, i); }
    n * 10 + count<char>("abca".chars(), 'a') + pairs<i64>(without<i64>([1, 2, 1], 2))
}

@id("bv.larger") fn larger<T>(left: T, right: T) -> T { if left > right { left } else { right } }
@id("bv.peak") fn peak<T>(items: borrow Vec<T>, start: T) -> T
{ let mut best = start; for item in items { best = larger(best, item); } best }
@id("bv.hits") fn hits<T>(items: borrow Vec<T>, wanted: T) -> i64
{ let mut n = 0; for i in 0..2 { n += count<T>(items, wanted) + count(items, wanted); } n }
@id("run.nested") fn run_nested() -> i64
{
    let items: Vec<i64> = [4, 9, 2];
    let marks: Vec<char> = ['a', 'b'];
    let mut n = peak(items, 0) * 100 + hits(items, items[1]) * 10 + larger(items[0], items[2]);
    if peak(marks, 'a') == 'b' { n += 1000; }
    n
}
"#;

const MAIN: &str = r#"
@id("app.main") fn main() -> i64
{ (run_keeps() * 100 + run_relays()) * 10 + run_copies() + run_through() + run_names() + run_loops() + run_omits() + run_visits() + run_passes() + run_nested() }
"#;

const CASES: &[(&str, &str, bool)] = &[
    ("run.keeps", "ok|4918", false),
    ("run.relays", "ok|43", false),
    ("run.copies", "ok|3", false),
    ("run.through", "ok|3", false),
    ("run.names", "ok|43", false),
    ("run.loops", "ok|45714", false),
    ("run.omits", "ok|71", false),
    ("run.visits", "ok|1116520", false),
    ("run.passes", "ok|236", false),
    ("run.nested", "ok|1944", false),
    ("run.traps", "semaprax.arithmetic.v1|1", false),
];

#[test]
fn generic_borrowed_vectors_interpreter() {
    let source = [SOURCE, MAIN].concat();
    assert_roundtrip(&source);
    assert_interpreter(&source, CASES);
}

#[test]
fn generic_borrowed_vectors_native_settlement() {
    assert_native_settlement(&[SOURCE, MAIN].concat(), CASES);
}

#[test]
fn generic_borrowed_vectors_core_wasm() {
    // `chars()` reads a text, so the module runs with the host of its package.
    if crate::backend_tools::command_available("node") {
        super::owned_match_handoffs::web_repeats(&[SOURCE, MAIN].concat(), 6_082_964);
    }
}

/// Every refusal of the function written for `i64` is one of the generic
/// function too, and no other carrier may be borrowed.
#[test]
fn a_borrowed_generic_vector_is_never_moved_or_changed() {
    let helpers = "module test.refused;\n\
        @id(\"take\") fn take(items: own Vec<i64>) -> i64 { 1 }\n\
        @id(\"take_all\") fn take_all<T>(items: own Vec<T>) -> i64 { 1 }\n\
        @id(\"read\") fn read<T>(items: borrow Vec<T>, n: i64) -> i64 { n }\n";
    let idle = "@id(\"main\") fn main() -> i64 { 1 }";
    let main = |body: &str| format!("@id(\"main\") fn main() -> i64 {{ {body} }}");
    let body = |text: &str| format!("@id(\"f\") fn {text}\n{idle}");
    semaprax::check(&format!("{helpers}{idle}"), "ok.spx").unwrap();
    for (rest, code) in [
        (
            body("f<T>(items: borrow Vec<T>) -> Vec<T> { items }"),
            "SPX-O104",
        ),
        (
            body("f<T>(items: borrow Vec<T>, x: T) -> i64 { let more = vec_push<T>(items, x); 1 }"),
            "SPX-O102",
        ),
        (
            body("f<T>(items: borrow Vec<T>, x: T) -> i64 { items[0usize] = x; 1 }"),
            "SPX-O102",
        ),
        (
            body("f<T>(items: borrow Vec<T>) -> i64 { take_all<T>(items) }"),
            "SPX-O102",
        ),
        (
            body("f<T>(items: own Vec<T>) -> i64 { for item in items { let more = vec_push<T>(items, item); } 1 }"),
            "SPX-T284",
        ),
        (body("f<T>(item: borrow Box<T>) -> i64 { 1 }"), "SPX-T224"),
        (body("f<T>(items: borrow Iter<T>) -> i64 { 1 }"), "SPX-T224"),
        (
            main("let items: Vec<i64> = [1]; read<i64>(items, take(items))"),
            "SPX-T265",
        ),
        (
            main("let items: Vec<i64> = [1]; let mut n = 0; while n < 1 { n = n + read<i64>(items, take(items)); n < 1 } n"),
            "SPX-T265",
        ),
        (
            main("let items: Vec<i64> = [1]; let mut n = 0; while n < 1 { n = n + take_all<i64>(items); n < 1 } n"),
            "SPX-T252",
        ),
        (
            main("let items = [1]; let mut n = 0; while n < 1 { n = n + take_all(items); n < 1 } n"),
            "SPX-T252",
        ),
        (
            "@id(\"same\") fn same<T>(value: T) -> T { value }\n".to_owned()
                + &main("for n in 0..2 { let text = same(\"a\"); } 1"),
            "SPX-T252",
        ),
        (
            main("let items: Vec<i64> = [1]; let n = take(items); read<i64>(items, n)"),
            "SPX-O101",
        ),
        (
            main("let items: Vec<string> = [\"a\"]; read<string>(items, 1)"),
            "SPX-T225",
        ),
    ] {
        let rows = semaprax::check(&format!("{helpers}{rest}\n"), "refused.spx").unwrap_err();
        assert!(
            rows.iter().any(|row| row.code == code),
            "{rest}: {code} is missing in {rows:?}"
        );
    }
}

/// One row with the form to write, whether or not the file calls a box operation.
/// An unknown `Box` elsewhere says when the type is known.
#[test]
fn a_borrowed_generic_box_names_the_admitted_forms() {
    let row = |text: &str| {
        let source =
            format!("module test.boxes;\n{text}\n@id(\"main\") fn main() -> i64 {{ 1 }}\n");
        let mut rows = semaprax::check(&source, "boxes.spx").unwrap_err();
        assert_eq!(rows.len(), 1, "{text}: {rows:?}");
        rows.remove(0)
    };
    let boxed = "@id(\"g\") fn g(x: i64) -> i64 { let item = box_new<i64>(x); box_get<i64>(item) }";
    for more in ["", boxed] {
        let refused = row(&format!(
            "@id(\"f\") fn f<T>(item: borrow Box<T>) -> i64 {{ 1 }}\n{more}"
        ));
        assert_eq!(refused.code, "SPX-T224");
        assert_eq!(
            refused.help.as_deref(),
            Some(
                "a generic function borrows only a `Vec<T>`: write `item: own Box<T>` to take the \
                 value, or write the function for one type, as in `item: borrow Box<i64>`"
            )
        );
    }
    for (text, code) in [
        ("f<T>(item: own Box<T>)", "SPX-T220"),
        ("f(item: borrow Box<i64>)", "SPX-T001"),
    ] {
        let refused = row(&format!("@id(\"f\") fn {text} -> i64 {{ 1 }}"));
        assert_eq!(refused.code, code);
        assert!(refused.message.contains("calls `box_new`"), "{refused:?}");
    }
}

/// The mode is part of the validated template and of each instance: neither may
/// differ from the other, from a read of the parameter, or from the loan of the call.
#[test]
fn forged_modes_of_a_borrowed_generic_vector_are_refused() {
    let source = "module test.forged;\n\
        @id(\"f\") fn f<T>(items: borrow Vec<T>, other: T) -> T {\n\
            let mine = items;\n\
            if vec_len<T>(items) > 0usize { mine[0usize] } else { other }\n\
        }\n\
        @id(\"main\") fn main() -> i64 { let items: Vec<i64> = [1]; f<i64>(items, 2) }\n";
    let resolved = hir::resolve(&program(source)).unwrap();
    hir::validate(&resolved).unwrap();
    let refuse = |forge: &dyn Fn(&mut hir::ResolvedProgram), what: &str| {
        let mut hostile = resolved.clone();
        forge(&mut hostile);
        assert!(hir::validate(&hostile).is_err(), "{what}");
    };
    let binding = |statement: &mut ResolvedStatement, mode| {
        let ResolvedStatement::Let { binding, .. } = statement else {
            panic!("the body starts with a let")
        };
        binding.ownership = mode;
    };
    assert_eq!(
        resolved.function_templates[0].params[0].ownership,
        OwnershipMode::Borrow
    );
    assert_eq!(
        resolved.function_instances[0].function.params[0].ownership,
        OwnershipMode::Borrow
    );
    for mode in [
        OwnershipMode::Own,
        OwnershipMode::Value,
        OwnershipMode::Shared,
    ] {
        refuse(
            &|hostile| hostile.function_templates[0].params[0].ownership = mode,
            "the template parameter",
        );
        refuse(
            &|hostile| hostile.function_instances[0].function.params[0].ownership = mode,
            "the instance parameter",
        );
        refuse(
            &|hostile| {
                hostile.function_templates[0].params[0].ownership = mode;
                hostile.function_instances[0].function.params[0].ownership = mode;
            },
            "both parameters",
        );
        refuse(
            &|hostile| {
                let ResolvedExprKind::Block { statements, .. } =
                    &mut hostile.function_templates[0].body.kind
                else {
                    panic!("the body is a block")
                };
                binding(&mut statements[0], mode);
            },
            "a second name of the borrowed vector",
        );
        refuse(
            &|hostile| {
                let ResolvedExprKind::Block { statements, .. } =
                    &mut hostile.function_templates[0].body.kind
                else {
                    panic!("the body is a block")
                };
                let ResolvedStatement::Let { value, .. } = &mut statements[0] else {
                    panic!("the body starts with a let")
                };
                value.ownership = mode;
                binding(&mut statements[0], mode);
            },
            "a read of the borrowed vector",
        );
    }
    refuse(
        &|hostile| hostile.function_templates[0].params[1].ownership = OwnershipMode::Borrow,
        "a borrowed scalar",
    );
    refuse(
        &|hostile| {
            let main = hostile
                .functions
                .iter_mut()
                .find(|function| function.id.as_str() == "main")
                .unwrap();
            assert!(!main.loan_plan.loans.is_empty());
            main.loan_plan.loans.clear();
        },
        "the loan of the call",
    );
    refuse(
        &|hostile| {
            hostile.function_instances[0].type_arguments = vec![ResolvedType::String];
        },
        "an instance for text",
    );
}

/// Each concrete instance must target its own loop and return contour (#3050).
#[test]
fn a_generic_vector_loop_can_skip_stop_and_return() {
    let source = r#"module test.generic_exits;

@id("loop.search")
fn search<T>(items: borrow Vec<T>, skip: T, stop: T, wanted: T) -> i64
    ensures result >= 0
{
    let mut seen = 0;
    for item in items {
        if item == skip { continue; }
        if item == stop { break; }
        seen += 1;
        if item == wanted { return seen; }
    }
    seen + 10
}

@id("app.main")
fn main() -> i64 {
    let numbers: Vec<i64> = [0, 1, 2, 3];
    let letters: Vec<char> = ['a', 'b', 'c'];
    let a = search<i64>(numbers, 0, 3, 2);
    let b = search<char>(letters, 'a', 'c', 'd');
    a * 100 + b
}
"#;
    assert_roundtrip(source);
    let cases = &[("app.main", "ok|211", false)];
    assert_interpreter(source, cases);
    assert_native_settlement(source, cases);
    if crate::backend_tools::command_available("node") {
        super::owned_match_handoffs::web_repeats(source, 211);
    }
    let outside = source.replace("seen + 10", "if seen > 1 { return 7; } else { seen }");
    let rows = semaprax::check(&outside, "outside.spx").unwrap_err();
    assert!(rows.iter().any(|row| row.code == "SPX-T226"), "{rows:?}");
}

/// The caller keeps each borrowed carrier. The relay moves the carrier once,
/// without copying or changing ownership of an individual row (#3050).
#[test]
fn vector_helpers_accept_text_and_plain_rows() {
    let source = r#"module test.vector_rows;

@id("row.point")
record Point { @id("row.point.x") x: i64, }

@id("row.step")
variant Step {
    @id("row.step.go")
    Go { @id("row.step.go.n") n: i64 },
    @id("row.step.stop")
    Stop,
}

@id("row.size")
fn size<T>(items: borrow Vec<T>) -> i64 {
    i64_from_usize(vec_len<T>(items))
}

@id("row.relay")
fn relay<T>(items: own Vec<T>) -> Vec<T> { items }

@id("app.main")
fn main() -> i64 {
    let words: Vec<string> = ["one", "two"];
    let points: Vec<Point> = [Point { x: 7 }];
    let steps: Vec<Step> = [Step::Go { n: 1 }, Step::Stop {}, Step::Go { n: 2 }];
    let a = size<string>(words);
    let b = size<Point>(points);
    let c = size<Step>(steps);
    let kept = relay<string>(words);
    let more = relay<Point>(points);
    let last = relay<Step>(steps);
    a * 100 + b * 10 + c + size<string>(kept) + size<Point>(more) + size<Step>(last)
}
"#;
    assert_roundtrip(source);
    let cases = &[("app.main", "ok|219", false)];
    assert_interpreter(source, cases);
    assert_native_settlement(source, cases);
    if crate::backend_tools::command_available("node") {
        super::owned_match_handoffs::web_repeats(source, 219);
    }
    let mut forged = hir::resolve(&program(source)).unwrap();
    let instance = forged
        .function_instances
        .iter_mut()
        .find(|instance| instance.type_arguments == [ResolvedType::String])
        .unwrap();
    instance.type_arguments[0] = ResolvedType::Bytes;
    assert_eq!(hir::validate(&forged).unwrap_err().code, "SPX-H006");
}

#[test]
fn a_vector_helper_can_delegate_output_under_its_contract() {
    let source = r#"module test.vector_output;

permit { process.stdout.write }

@id("vector.report")
fn report(n: i64) -> i64
    uses { process.stdout.write }
{
    println(n);
    n
}

@id("vector.size")
fn size<T>(items: borrow Vec<T>) -> i64
    uses { process.stdout.write }
    requires vec_len<T>(items) > 0usize
    ensures result > 0
{
    report(i64_from_usize(vec_len<T>(items)))
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let values: Vec<i64> = [4, 5];
    size<i64>(values)
}
"#;
    assert_roundtrip(source);
    super::printing_web::default_prints(source, 2, "2\n");

    let mut missing = program(source);
    missing
        .functions
        .iter_mut()
        .find(|f| f.name == "main")
        .unwrap()
        .effects
        .clear();
    let errors = semaprax::verify::verify(&missing);
    assert!(
        errors.iter().any(|error| error.code == "SPX-E102"),
        "{errors:?}"
    );
    let mut forged = hir::resolve(&program(source)).unwrap();
    forged.function_instances[0].function.effects.clear();
    assert_eq!(hir::validate(&forged).unwrap_err().code, "SPX-H006");
}

#[test]
fn one_record_template_owns_vectors_of_two_distinct_types() {
    let source = r#"module test.vector_record;

record Box2<T> { items: Vec<T>, n: i64, }

@id("app.main")
fn main() -> i64 {
    let xs: Vec<i64> = [4, 5];
    let flags: Vec<bool> = [true];
    let numbers = Box2<i64> { items: xs, n: 40 };
    let bits = Box2<bool> { items: flags, n: 1 };
    let n = vec_get<i64>(numbers.items, 1usize);
    if vec_get<bool>(bits.items, 0usize) { numbers.n + n + bits.n } else { 0 }
}
"#;
    assert_roundtrip(source);
    let canonical = semaprax::format::canonical(&program(source));
    assert_eq!(canonical.matches("record Box2<T>").count(), 1);
    let identities = |text: &str| {
        let resolved = hir::resolve(&program(text)).unwrap();
        let ResolvedExprKind::Block { statements, .. } = &resolved.functions[0].body.kind else {
            panic!("main has a block body")
        };
        [2, 3].map(|i| {
            let ResolvedStatement::Let { value, .. } = &statements[i] else {
                panic!("expected a record construction")
            };
            let ResolvedType::Nominal { declaration, .. } = &value.ty else {
                panic!("expected a concrete instance")
            };
            assert_eq!(declaration.as_str(), "test.vector_record.Box2");
            value.ty.identity_key()
        })
    };
    let keys = identities(source);
    assert_ne!(keys[0], keys[1]);
    assert_eq!(keys, identities(&canonical));

    let cases = &[("app.main", "ok|46", false)];
    assert_interpreter(source, cases);
    assert_native_settlement(source, cases);
    if crate::backend_tools::command_available("node") {
        super::owned_match_handoffs::web_repeats(source, 46);
    }

    let nested = source.replace("items: Vec<T>", "items: Vec<Vec<T>>");
    let rows = semaprax::check(&nested, "nested.spx").unwrap_err();
    assert!(rows.iter().any(|row| row.code == "SPX-T223"), "{rows:?}");
}
