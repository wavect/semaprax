//! `Counter::new()` and `Self`, functions of a class without `self` (#3054).

use std::path::Path;

use super::owned_match_handoffs::web_repeats;
use super::owned_record_outcomes::agrees;
use semaprax::{format, graph, hir, parse};

const SOURCE: &str = r#"module test.class_functions;

@id("c.counter")
class Counter {
    @id("c.counter.n")
    n: i64,
    @id("c.counter.step")
    step: i64,

    @id("c.new")
    fn new() -> Counter { Counter { n: 0, step: 1 } }

    @id("c.from")
    pub fn from(n: i64) -> Self { let fresh = Self::new(); Self { n: n, step: fresh.step + 1 } }

    @id("c.bump")
    fn bump(self) -> Self { Self { n: self.n + self.step, step: self.step } }

    @id("c.get")
    fn get(self) -> i64 { self.n / self.step }

    @id("c.apart")
    fn apart(left: Self, right: Self) -> i64 { left.n - right.n }

    @id("c.unused")
    fn unused() -> i64 { 3 }
}

@id("c.failure")
fn failure() -> i64 { 1 / Counter::new().get() }

@id("app.main")
fn main() -> i64
{
    let mut total = 0;
    for i in 0..4 {
        let c = Counter::from(i * 10);
        total += c.bump().get() + Counter::apart(c, Counter::new());
    }
    total * 10 + Counter::new().bump().bump().get()
}
"#;

#[test]
fn class_functions_run_on_every_engine() {
    // 1 + 6 + 11 + 16 from `get`, 0 + 10 + 20 + 30 from `apart`.
    agrees(SOURCE, "c", 942);
    web_repeats(SOURCE, 942);
}

#[test]
fn the_canonical_text_is_the_same_program() {
    let path = Path::new("class-functions.spx");
    let program = parse(SOURCE, path).unwrap();
    let text = format::canonical(&program);
    assert!(
        text.contains("fn Counter_from(n: i64) -> Counter"),
        "{text}"
    );
    assert!(text.contains("fn unused() -> i64"), "{text}");
    let again = parse(&text, path).unwrap();
    assert_eq!(text, format::canonical(&again));
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
}

#[test]
fn other_paths_say_what_to_write() {
    for (call, help) in [
        ("Counter::get()", "`value.get(…)`"),
        ("Counter::lost(3)", "without `self`"),
    ] {
        let source = SOURCE.replace("total * 10 +", &format!("{call} +"));
        let errors = semaprax::check(&source, "refused.spx").unwrap_err();
        assert_eq!(errors[0].code, "SPX-P202", "{errors:?}");
        assert!(
            errors[0].help.as_deref().unwrap_or_default().contains(help),
            "{errors:?}"
        );
    }
}
