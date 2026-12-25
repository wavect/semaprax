//! A file that prints may leave `permit` and `uses` out (#3029): the parser
//! writes the two output effects, through every caller, and canonical text
//! shows them. The file runs like its explicit form on the interpreter,
//! native C11 and the web package.

use super::{default_prints, prints};
use semaprax::{format, parse, verify};
use std::path::Path;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("implied.spx")).unwrap()
}

fn errors(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    verify::verify(&program(source))
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect()
}

/// The effects of the function `name` of `source`.
fn uses(source: &str, name: &str) -> Vec<String> {
    let program = program(source);
    let function = program.functions.iter().find(|item| item.name == name);
    function.unwrap().effects.clone()
}

const SHORT: &str = "module test.short;\n\n@id(\"t.show\")\nfn show(n: i64) -> i64\n{\n    \
     println(string_from_i64(n));\n    n\n}\n\n@id(\"t.sum\")\nfn sum(limit: i64) -> i64\n{\n    \
     let mut total = 0;\n    for i in 0..limit {\n        total += show(i);\n    }\n    total\n}\n\n\
     @id(\"t.pure\")\nfn pure(n: i64) -> i64\n{\n    n + 1\n}\n\n@id(\"main\")\nfn main() -> \
     i64\n{\n    let total = sum(3);\n    println(\"done\");\n    pure(total)\n}\n";

#[test]
fn a_file_that_prints_needs_no_declaration() {
    assert_eq!(errors(SHORT).len(), 0, "{:?}", errors(SHORT));
    assert_eq!(program(SHORT).permits, ["process.stdout.write"]);
    for name in ["show", "sum", "main"] {
        assert_eq!(uses(SHORT, name), ["process.stdout.write"], "{name}");
    }
    assert!(uses(SHORT, "pure").is_empty());
    prints(SHORT, 4, "0\n1\n2\ndone\n");
    // `fmt` prints the authority, and that text is the same program.
    let written = semaprax::formatted(SHORT, Path::new("implied.spx")).unwrap();
    assert!(
        written.contains("permit { process.stdout.write }"),
        "{written}"
    );
    assert_eq!(
        written
            .matches("    uses { process.stdout.write }\n")
            .count(),
        3,
        "{written}"
    );
    assert_eq!(
        semaprax::formatted(&written, Path::new("implied.spx")).unwrap(),
        written
    );
    assert_eq!(
        format::canonical(&program(SHORT)),
        format::canonical(&program(&written))
    );
    prints(&written, 4, "0\n1\n2\ndone\n");
}

/// `eprintln` implies `process.stderr.write`, and a set that exists keeps its
/// order and gains the missing entry.
#[test]
fn both_channels_and_declared_sets_gain_the_missing_entry() {
    let source = "module test.both;\n\npermit { process.args.read }\n\n@id(\"t.warn\")\nfn \
                  warn() -> i64\n{\n    eprintln(\"careful\");\n    0\n}\n\n@id(\"main\")\nfn \
                  main() -> i64\n    uses { process.args.read }\n{\n    let count = args_len();\n    \
                  println(\"out\");\n    warn()\n}\n";
    assert_eq!(errors(source).len(), 0, "{:?}", errors(source));
    assert_eq!(
        program(source).permits,
        [
            "process.args.read",
            "process.stderr.write",
            "process.stdout.write"
        ]
    );
    assert_eq!(uses(source, "warn"), ["process.stderr.write"]);
    assert_eq!(
        uses(source, "main"),
        [
            "process.args.read",
            "process.stderr.write",
            "process.stdout.write"
        ]
    );
}

/// Only the two output effects need no `permit`, a `permit` follows a `uses` that
/// was written here, and a file in the explicit form parses as it did.
#[test]
fn nothing_else_is_implied() {
    let explicit = "module test.e;\n\npermit { process.stdout.write }\n\n@id(\"main\")\nfn main() \
                    -> i64\n    uses { process.stdout.write }\n{\n    println(\"x\");\n    0\n}\n";
    assert_eq!(program(explicit).permits, ["process.stdout.write"]);
    assert_eq!(uses(explicit, "main"), ["process.stdout.write"]);
    // The declared effect without its permit gains the permit, as the file
    // with neither line does.
    let unpermitted = explicit.replace("permit { process.stdout.write }\n\n", "");
    assert_ne!(unpermitted, explicit);
    assert!(errors(&unpermitted).is_empty());
    assert_eq!(program(&unpermitted).permits, ["process.stdout.write"]);
    assert_eq!(
        format::canonical(&program(&unpermitted)),
        format::canonical(&program(explicit))
    );
    // Another declared effect without its permit is still `SPX-E101`.
    let args = explicit.replace(
        "process.stdout.write }\n{",
        "process.args.read, process.stdout.write }\n{",
    );
    assert_ne!(args, explicit);
    let found = errors(&args);
    assert_eq!(found[0].code, "SPX-E101", "{found:?}");
    // A file without a write gains nothing.
    let pure = "module test.e;\n\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n";
    assert!(program(pure).permits.is_empty() && uses(pure, "main").is_empty());
    // The clock is declared by hand.
    let clock = "module test.e;\n\n@id(\"main\")\nfn main() -> i64\n{\n    println(\"x\");\n    \
                 clock_read()\n}\n";
    assert_eq!(program(clock).permits, ["process.stdout.write"]);
    assert!(errors(clock).iter().any(|item| item.code == "SPX-E102"));
}

/// The file states an effect once, in its `permit`: a function without a
/// `uses` of its own gains the permitted effects its calls need (#3036).
#[test]
fn a_permit_gives_each_function_the_uses_it_needs() {
    let source = "module test.once;\n\npermit { clock.read, process.args.read }\n\n@id(\"t.count\")\nfn \
                  count() -> i64\n{\n    i64_from_usize(args_len())\n}\n\n@id(\"t.twice\")\nfn twice() -> \
                  i64\n{\n    count() * 2\n}\n\n@id(\"t.pure\")\nfn pure() -> i64\n{\n    1\n}\n\n\
                  @id(\"main\")\nfn main() -> i64\n{\n    println(\"x\");\n    twice() + pure()\n}\n";
    assert!(errors(source).is_empty(), "{:?}", errors(source));
    assert_eq!(uses(source, "count"), ["process.args.read"]);
    assert_eq!(uses(source, "twice"), ["process.args.read"]);
    assert!(uses(source, "pure").is_empty());
    assert_eq!(
        uses(source, "main"),
        ["process.args.read", "process.stdout.write"]
    );
    let written = format::canonical(&program(source));
    assert_eq!(
        format::canonical(&program(&written)),
        written,
        "a fixed point"
    );
    assert!(
        written.contains("permit { clock.read, process.args.read, process.stdout.write }"),
        "{written}"
    );

    // A `uses` written by hand is not widened, and the call beyond it is
    // refused; the caller of that function gains what it declares.
    let narrow = source.replace(
        "fn count() -> i64\n",
        "fn count() -> i64\n    uses { clock.read }\n",
    );
    assert_ne!(narrow, source);
    assert_eq!(uses(&narrow, "count"), ["clock.read"]);
    assert_eq!(uses(&narrow, "twice"), ["clock.read"]);
    let found = errors(&narrow);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "SPX-E102");
    assert!(found[0].message.contains("add it to `count`"), "{found:?}");

    // The `permit` is never widened by an input effect.
    let other = source.replace(
        "permit { clock.read, process.args.read }",
        "permit { clock.read }",
    );
    assert_eq!(
        program(&other).permits,
        ["clock.read", "process.stdout.write"]
    );
    assert!(uses(&other, "count").is_empty());
    assert!(errors(&other).iter().any(|item| item.code == "SPX-E102"));
}

/// The transcript of a function is not refused beside its missing effect.
#[test]
fn a_missing_effect_is_reported_without_the_transcript_refusal() {
    let source = "module test.t;\n\npermit { process.args.read, process.stdout.write }\n\n\
                  @id(\"t.two\")\nfn two() -> i64\n    uses { process.stdout.write }\n{\n    let \
                  count = args_len();\n    println(\"a\");\n    println(\"b\");\n    0\n}\n\n\
                  @id(\"main\")\nfn main() -> i64\n{\n    0\n}\n";
    let found = errors(source);
    assert!(
        found.iter().any(|item| item.code == "SPX-E102"),
        "{found:?}"
    );
    assert!(
        !found.iter().any(|item| item.code == "SPX-T269"),
        "{found:?}"
    );
    // With the effect declared, the transcript refusal is the one left.
    let declared = source.replace(
        "uses { process.stdout.write }",
        "uses { process.args.read, process.stdout.write }",
    );
    let found = errors(&declared);
    assert!(
        found.iter().any(|item| item.code == "SPX-T269"),
        "{found:?}"
    );
}

/// `print(text)` is the write of `println` without the newline, with the same
/// authority, on every engine; `eprint` is its line to standard error.
#[test]
fn print_writes_the_text_without_a_newline() {
    let source = "module test.print;\n\n@id(\"main\")\nfn main() -> i64\n{\n    let name: string = \
                  \"Ada\";\n    print(\"a\");\n    print(name);\n    for i in 0..3 {\n        \
                  print(string_from_i64(i));\n        print(\" \");\n    }\n    println(name);\n    \
                  7\n}\n";
    assert!(errors(source).is_empty(), "{:?}", errors(source));
    assert_eq!(uses(source, "main"), ["process.stdout.write"]);
    default_prints(source, 7, "aAda0 1 2 Ada\n");
    // `fmt` keeps the call, and its text is the same program.
    let short = "module test.print;\n\n@id(\"main\")\nfn main() -> i64\n{\n    let name: string = \
                 \"Ada\";\n    print(\"a\");\n    eprint(name);\n    0\n}\n";
    assert_eq!(
        program(short).permits,
        ["process.stderr.write", "process.stdout.write"]
    );
    let written = semaprax::formatted(short, Path::new("print.spx")).unwrap();
    assert!(written.contains("    print(\"a\");\n"), "{written}");
    assert!(written.contains("    eprint(name);\n"), "{written}");
    assert_eq!(
        format::canonical(&program(&written)),
        format::canonical(&program(short))
    );
    // A file that declares `print` keeps its own function.
    let own = "module test.print;\n\n@id(\"t.print\")\nfn print(text: string) -> i64\n{\n    \
               string_len_chars(text)\n}\n\n@id(\"main\")\nfn main() -> i64\n{\n    print(\"abc\")\n}\n";
    assert!(errors(own).is_empty(), "{:?}", errors(own));
    assert!(program(own).permits.is_empty());
}
