//! Class method calls in loop bodies: a method is a function whose receiver is
//! its first parameter. The receiver is a Copy value, so an iteration owns
//! nothing extra; the interpreter, native C11 and Core Wasm must agree.

use super::copy_try_engines::{engines_fail, engines_return};
use crate::backend_tools::command_available;
use crate::probes::run_cli;
use semaprax::{format, hir, parse, verify};
use std::path::Path;

const CORPUS: &str = r#"module test.loop_methods;

@id("m.animal")
class Animal {
    @id("m.animal.legs")
    legs: i64,

    @id("m.animal.speak")
    fn speak(self: Animal, times: i64) -> i64
    {
        self.legs * times
    }

    @id("m.animal.steps")
    fn steps(self: Animal, limit: i64) -> i64
        requires limit < 5
    {
        let mut total = 0;
        let mut at = 0;
        while at < self.speak(limit) {
            total = total + self.legs;
            at = at + 1;
        }
        total
    }

    @id("m.animal.many")
    fn many(self: Animal) -> bool
    {
        self.legs > 3
    }
}

@id("m.dog")
class Dog : Animal {
    @id("m.dog.bark")
    bark: i64,

    @id("m.dog.speak")
    fn speak(self: Dog, times: i64) -> i64
    {
        let mut total = 0;
        for i in 0..times {
            total = total + super.speak(1) + self.bark;
        }
        total
    }
}
"#;

fn program(declarations: &str, body: &str) -> String {
    format!("{CORPUS}{declarations}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    let dog = Dog {{ legs: 4, bark: 2 }};\n    let bird = Animal {{ legs: 2 }};\n    {body}\n}}\n")
}

/// Every engine returns `expected`, and the canonical text means the same.
fn agree(body: &str, expected: i64) {
    let source = program("", body);
    engines_return(&source, body, expected);
    let parsed = parse(&source, Path::new("loop-methods.spx")).unwrap();
    let canonical = format::canonical(&parsed);
    let again = parse(&canonical, Path::new("loop-methods.spx")).unwrap();
    assert_eq!(format::canonical(&again), canonical, "{body}");
    hir::validate(&hir::resolve(&again).unwrap()).unwrap();
}

#[test]
fn methods_in_loop_bodies_agree() {
    // The receiver stays usable in every pass and after the loop.
    agree(
        "let mut sum = 0; for i in 0..4 { sum = sum + bird.speak(i); } sum + bird.speak(1)",
        14,
    );
    // Nested as an argument and in a condition; `steps` loops over `speak`.
    agree(
        "let mut sum = 0; let mut n = 0; while !bird.many() && n < 3 { for i in 0..2 { sum = sum + bird.steps(bird.speak(i)); } n = n + 1; } sum",
        24,
    );
    engines_fail(
        &program(
            "",
            "let mut sum = 0; for i in 3..9 { sum = sum + bird.steps(i); } sum",
        ),
        "a failed `requires` of a method in a loop",
        "semaprax.contract.v1",
        1,
        "in m.animal.steps",
    );
}

/// `super` and inherited methods pass the receiver through an upcast.
#[test]
fn inherited_methods_agree_on_every_engine() {
    for (body, expected) in [
        // An override whose own body loops over `super`.
        (
            "let mut sum = 0; for i in 1..3 { sum = sum + bird.speak(dog.speak(i)); } sum",
            36,
        ),
        // Inherited methods in a condition and below a nested loop.
        (
            "let mut sum = 0; let mut n = 0; while dog.many() && n < 3 { for i in 0..2 { sum = sum + dog.steps(1); } n = n + 1; } sum",
            96,
        ),
        // The same outside loops; the receiver stays usable.
        (
            "dog.steps(1) * 100 + dog.speak(2) + (if dog.many() { 1000 } else { 0 }) + dog.bark",
            2614,
        ),
        // The upcast as a value: the parent's method runs.
        (
            "let plain: Animal = dog; plain.speak(3) + plain.legs + dog.speak(3)",
            34,
        ),
    ] {
        agree(body, expected);
    }
    for body in [
        "dog.steps(5)",
        "let mut sum = 0; for i in 3..9 { sum = sum + dog.steps(i); } sum",
    ] {
        engines_fail(
            &program("", body),
            body,
            "semaprax.contract.v1",
            1,
            "in m.animal.steps",
        );
    }
    engines_fail(
        &program(
            "",
            "let big = Dog { legs: 9223372036854775807, bark: 1 }; big.speak(1)",
        ),
        "an overflow behind `super`",
        "semaprax.arithmetic.v1",
        1,
        "m.dog.speak",
    );
}

/// Ancestors two levels up, nested record members and a class without members.
#[test]
fn every_class_shape_upcasts_on_every_engine() {
    const SHAPES: &str = r#"
@id("m.point")
record Point {
    @id("m.point.x")
    x: i64,
    @id("m.point.on")
    on: bool,
}

@id("m.mark")
class Mark {
    @id("m.mark.at")
    at: Point,

    @id("m.mark.where")
    fn place(self: Mark) -> i64
    {
        if self.at.on { self.at.x } else { 0 }
    }
}

@id("m.sized")
class Sized : Mark {
    @id("m.sized.size")
    size: f64,
}

@id("m.named")
class Coded : Sized {
    @id("m.named.code")
    code: char,

    @id("m.named.where")
    fn place(self: Coded) -> i64
    {
        super.place() + 1
    }
}

@id("m.none")
class Nothing {
    @id("m.none.one")
    fn one(self: Nothing) -> i64
    {
        1
    }
}

@id("m.some")
class Something : Nothing {
    @id("m.some.n")
    n: i64,
}
"#;
    let coded = "Coded { at: Point { x: 40, on: true }, size: 1.5, code: 'c' }";
    for (body, expected) in [
        (format!("let c = {coded}; c.place()"), 41),
        (format!("let m: Mark = {coded}; m.place()"), 40),
        (
            format!("let s: Sized = {coded}; let m: Mark = s; m.at.x + 2"),
            42,
        ),
        ("let s = Something { n: 5 }; s.one() + 1".to_owned(), 2),
    ] {
        engines_return(&program(SHAPES, &body), &body, expected);
    }
}

/// A failed clause of a method has the same text and position on both engines,
/// called once and called in a loop.
#[test]
fn a_failed_method_contract_names_its_clause_on_both_engines() {
    let gauge = r#"
@id("m.gauge")
class Gauge {
    @id("m.gauge.top")
    top: i64,

    @id("m.gauge.set")
    fn set(self: Gauge, to: i64) -> i64
        requires to < 5
        ensures result <= self.top
    {
        to + 1
    }
}

@id("m.dial")
class Dial : Gauge {
    @id("m.dial.step")
    step: i64,

    @id("m.dial.set")
    fn set(self: Dial, to: i64) -> i64
    {
        super.set(to * self.step)
    }
}

@id("m.plain")
class Plain : Gauge {
    @id("m.plain.n")
    n: i64,
}
"#;
    if !command_available("clang") {
        return;
    }
    for (body, clause) in [
        ("let g = Gauge { top: 9 }; g.set(7)", "requires to < 5"),
        (
            "let g = Gauge { top: 3 }; g.set(4)",
            "ensures result <= self.top",
        ),
        (
            "let g = Gauge { top: 9 }; let mut n = 0; for i in 0..9 { n = n + g.set(i); } n",
            "requires to < 5",
        ),
        (
            "let g = Gauge { top: 3 }; let mut n = 0; for i in 0..9 { n = n + g.set(i); } n",
            "ensures result <= self.top",
        ),
        // Inherited, and through `super`.
        (
            "let p = Plain { top: 9, n: 1 }; p.set(7)",
            "requires to < 5",
        ),
        (
            "let d = Dial { top: 3, step: 2 }; d.set(2)",
            "ensures result <= self.top",
        ),
        (
            "let d = Dial { top: 9, step: 2 }; let mut n = 0; for i in 0..9 { n = n + d.set(i); } n",
            "requires to < 5",
        ),
        (
            "let p = Plain { top: 3, n: 1 }; let mut n = 0; for i in 0..9 { n = n + p.set(i); } n",
            "ensures result <= self.top",
        ),
    ] {
        let source = program(gauge, body);
        let line = 1 + source
            .lines()
            .position(|line| line.trim() == clause)
            .unwrap();
        let [interpreted, native] = [false, true].map(|native| {
            let output = run_cli(&source, "method-contract", native);
            assert!(!output.status.success(), "{body}");
            let report = String::from_utf8(output.stderr).unwrap();
            let shown = |start: &str| {
                let found = report.lines().find(|line| line.trim().starts_with(start));
                found
                    .unwrap_or_else(|| panic!("{start} native={native}: {report}"))
                    .to_owned()
            };
            let place = shown("source: ");
            (
                shown("contract: "),
                place.rsplit(['/', '\\']).next().unwrap().to_owned(),
            )
        });
        assert_eq!(interpreted, native, "{body}");
        assert_eq!(native.0, format!("  contract: {clause} in m.gauge.set"));
        assert!(native.1.contains(&format!(":{line}:")), "{native:?}");
    }
}

/// A method may read, consume and return text like a function.
#[test]
fn methods_take_and_return_text_in_loops() {
    let label = r#"
@id("m.label")
class Label {
    @id("m.label.width")
    width: i64,

    @id("m.label.wrap")
    fn wrap(self: Label, text: string) -> string
    {
        string_concat("<", string_concat(text, ">"))
    }

    @id("m.label.fits")
    fn fits(self: Label, text: borrow str) -> bool
    {
        string_len(string_from_str(text)) < self.width
    }
}
"#;
    let source = program(
        label,
        "let label = Label { width: 6 }; let mut text = \"a\"; let mut n = 0; while label.fits(string_as_str(text)) { text = label.wrap(text); n = n + 1; } n * 100 + string_len(text)",
    );
    for native in [false, true] {
        if !native || command_available("clang") {
            let output = run_cli(&source, "loop-methods", native);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.stdout, b"307\n", "native={native}: {stderr}");
        }
    }
}

fn refusals(declarations: &str, body: &str) -> Vec<(&'static str, String)> {
    let parsed = parse(&program(declarations, body), Path::new("loop-methods.spx")).unwrap();
    assert!(hir::resolve(&parsed).is_err(), "{body}");
    verify::verify(&parsed)
        .into_iter()
        .map(|item| (item.code, item.message.into_owned()))
        .collect()
}

#[test]
fn other_receivers_and_signatures_stay_refused() {
    const NEST: &str = "\n@id(\"m.pair\")\nrecord Pair {\n    @id(\"m.pair.a\")\n    a: i64,\n}\n\n@id(\"m.nest\")\nclass Nest {\n    @id(\"m.nest.pair\")\n    pair: Pair,\n    @id(\"m.nest.size\")\n    fn size(self: Nest) -> i64\n    {\n        1\n    }\n}\n";
    const MAKER: &str = "\n@id(\"m.maker\")\nclass Maker {\n    @id(\"m.maker.n\")\n    n: i64,\n    @id(\"m.maker.next\")\n    fn next(self: Maker) -> Maker\n    {\n        Maker { n: self.n + 1 }\n    }\n    @id(\"m.maker.keep\")\n    fn keep(self: Maker, data: own Bytes) -> i64\n    {\n        self.n\n    }\n}\n";
    for (declarations, body, method) in [
        // The receiver holds more than Copy scalars.
        (NEST, "let nest = Nest { pair: Pair { a: 1 } }; let mut n = 0; for i in 0..2 { n = n + nest.size(); } n", "size"),
        // A parameter is outside what functions may use.
        (MAKER, "let maker = Maker { n: 1 }; let mut n = 0; for i in 0..2 { n = n + maker.keep(bytes_zeroed(1usize)); } n", "keep"),
    ] {
        let found = refusals(declarations, body);
        assert!(
            found.iter().any(|(code, message)| *code == "SPX-T252"
                && message.contains(&format!("method `{method}`"))),
            "{body}: {found:?}"
        );
    }
    // Issue #3018: a result that is a class of Copy scalars is a Copy value.
    engines_return(
        &program(
            MAKER,
            "let mut maker = Maker { n: 1 }; for i in 0..2 { maker = maker.next(); } maker.n",
        ),
        "a method that returns its Copy class",
        3,
    );
    // Another class with the name decides nothing: the receiver's class does,
    // also in a condition, in a method body and through an upcast.
    const OTHERS: &str = "\n@id(\"m.box\")\nclass Crate {\n    @id(\"m.box.n\")\n    n: i64,\n    @id(\"m.box.size\")\n    fn size(self: Crate) -> i64\n    {\n        self.n\n    }\n}\n\n@id(\"m.big\")\nclass Big : Crate {\n    @id(\"m.big.pair\")\n    pair: Pair,\n    @id(\"m.big.sum\")\n    fn sum(self: Big) -> i64\n    {\n        let mut n = 0;\n        LOOP\n        n\n    }\n}\n";
    let with = |inner: &str| format!("{NEST}{}", OTHERS.replace("LOOP", inner));
    engines_return(
        &program(
            &with("n = 1;"),
            "let one = Crate { n: 3 }; let mut n = 0; while n < one.size() * 2 { n = n + one.size(); } n",
        ),
        "a method whose name another class has",
        6,
    );
    for (inner, body, class) in [
        ("n = 1;", "let nest = Nest { pair: Pair { a: 1 } }; let mut n = 0; for i in 0..2 { n = n + nest.size(); } n", "Nest"),
        ("n = 1;", "let nest = Nest { pair: Pair { a: 1 } }; let mut n = 0; while n < nest.size() { n = n + 1; } n", "Nest"),
        ("n = 1;", "let big = Big { n: 1, pair: Pair { a: 1 } }; let mut n = 0; for i in 0..2 { n = n + big.size(); } n", "Big"),
        ("for i in 0..2 { n = n + self.size(); }", "let big = Big { n: 1, pair: Pair { a: 1 } }; big.sum()", "Big"),
    ] {
        let source = program(&with(inner), body);
        let parsed = parse(&source, Path::new("loop-methods.spx")).unwrap();
        let mut verified = verify::verify(&parsed);
        assert_eq!(verified.len(), 1, "{body}: {verified:?}");
        let refused = verified.remove(0);
        let resolved = hir::resolve(&parsed).unwrap_err().remove(0);
        assert_eq!(refused.message, resolved.message, "{body}");
        assert_eq!(refused.span, resolved.span, "{body}");
        assert_eq!(refused.code, "SPX-T252", "{body}: {refused:?}");
        assert!(refused.span.is_some(), "{refused:?}");
        assert_eq!(refused.path.as_deref(), Some("loop-methods.spx"));
        for part in ["method `size`", &format!("receiver class `{class}`")] {
            assert!(refused.message.contains(part), "{refused:?}");
        }
    }
    // An unknown name gets the diagnostic it has outside a loop, once.
    let found = refusals("", "let mut n = 0; for i in 0..2 { n = n + dog.fly(); } n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "SPX-T203", "{found:?}");
}
