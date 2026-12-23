//! Class method calls in loop bodies: a method is a function whose receiver is
//! its first parameter. The receiver is a Copy value, so an iteration owns
//! nothing extra; the interpreter, native C11 and Core Wasm must agree.

use super::copy_try_engines::{engines_fail, engines_return};
use crate::backend_tools::command_available;
use crate::probes::{checked_scalar_wasm, native_cli, run_cli};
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

/// `super` and inherited methods pass the receiver through an upcast. The
/// interpreter refuses every upcast (`SPX-F102`), also outside loops.
#[test]
fn inherited_methods_agree_on_native_and_wasm() {
    for (body, expected) in [
        // An override whose own body loops over `super`.
        (
            "let mut sum = 0; for i in 1..3 { sum = sum + bird.speak(dog.speak(i)); } sum",
            "36",
        ),
        // Inherited methods in a condition and below a nested loop.
        (
            "let mut sum = 0; let mut n = 0; while dog.many() && n < 3 { for i in 0..2 { sum = sum + dog.steps(1); } n = n + 1; } sum",
            "96",
        ),
    ] {
        let source = program("", body);
        if command_available("clang") {
            let (success, stdout, stderr) = native_cli(&source, body);
            assert!(success, "{body}: {stderr}");
            assert_eq!(stdout, expected, "{body}");
        }
        if let Some(stdout) = checked_scalar_wasm(&source, body, "loop-methods.spx") {
            assert_eq!(stdout, expected, "{body}");
        }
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
        // The result or a parameter is outside what functions may use.
        (MAKER, "let maker = Maker { n: 1 }; for i in 0..2 { let next = maker.next(); } 0", "next"),
        (MAKER, "let maker = Maker { n: 1 }; let mut n = 0; for i in 0..2 { n = n + maker.keep(bytes_zeroed(1usize)); } n", "keep"),
    ] {
        let found = refusals(declarations, body);
        assert!(
            found.iter().any(|(code, message)| *code == "SPX-T252"
                && message.contains(&format!("method `{method}`"))),
            "{body}: {found:?}"
        );
    }
    // An unknown name gets the diagnostic it has outside a loop, once.
    let found = refusals("", "let mut n = 0; for i in 0..2 { n = n + dog.fly(); } n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "SPX-T203", "{found:?}");
}
