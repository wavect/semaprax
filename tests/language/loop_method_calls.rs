//! Class method calls in loop bodies: a method is a function whose receiver is
//! its first parameter. The receiver is a Copy value, so an iteration owns
//! nothing extra; the interpreter, native C11 and Core Wasm must agree.

use super::copy_try_engines::{engines_fail, engines_return};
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
    // An override, whose own body loops over `super`, as argument and operand.
    agree(
        "let mut sum = 0; for i in 1..3 { sum = sum + bird.speak(dog.speak(i)); } sum",
        36,
    );
    // An inherited method takes the receiver through an upcast, here also in
    // a condition and below a nested loop.
    agree(
        "let mut sum = 0; let mut n = 0; while dog.many() && n < 3 { for i in 0..2 { sum = sum + dog.steps(1); } n = n + 1; } sum",
        96,
    );
    engines_fail(
        &program(
            "",
            "let mut sum = 0; for i in 3..9 { sum = sum + dog.steps(i); } sum",
        ),
        "a failed `requires` of a method in a loop",
        "semaprax.contract.v1",
        1,
        "requires limit < 5",
    );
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
    engines_return(
        &program(
            label,
            "let label = Label { width: 6 }; let mut text = \"a\"; let mut n = 0; while label.fits(string_as_str(text)) { text = label.wrap(text); n = n + 1; } n * 100 + string_len(text)",
        ),
        "text methods in a loop",
        307,
    );
}

fn refusals(declarations: &str, body: &str) -> Vec<(&'static str, String)> {
    let parsed = parse(&program(declarations, body), Path::new("loop-methods.spx")).unwrap();
    assert!(hir::resolve(&parsed).is_err(), "{body}");
    verify::verify(&parsed)
        .into_iter()
        .map(|item| (item.code, item.message))
        .collect()
}

#[test]
fn other_receivers_and_signatures_stay_refused() {
    const OWNER: &str = "\n@id(\"m.owner\")\nclass Owner {\n    @id(\"m.owner.data\")\n    data: Bytes,\n    @id(\"m.owner.size\")\n    fn size(self: Owner) -> i64\n    {\n        1\n    }\n}\n";
    const MAKER: &str = "\n@id(\"m.maker\")\nclass Maker {\n    @id(\"m.maker.n\")\n    n: i64,\n    @id(\"m.maker.next\")\n    fn next(self: Maker) -> Maker\n    {\n        Maker { n: self.n + 1 }\n    }\n    @id(\"m.maker.keep\")\n    fn keep(self: Maker, data: own Bytes) -> i64\n    {\n        self.n\n    }\n}\n";
    for (declarations, body, method) in [
        // The receiver owns storage, which the first pass would consume.
        (OWNER, "let owner = Owner { data: bytes_zeroed(1usize) }; let mut n = 0; for i in 0..2 { n = n + owner.size(); } n", "size"),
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
