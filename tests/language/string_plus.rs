//! String `+` and `+=`: parse-level spelling of `string_concat`.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

const PLUS: &str = r#"module test.string_plus;

@id("plus.label")
fn label(count: i64) -> string
{
    "n=" + string_from_i64(count)
}

@id("plus.join")
fn join(left: string, right: string) -> string
{
    left + right
}

@id("main")
fn main() -> i64
{
    let mut line = "";
    for i in 0..3 {
        line += string_from_i64(i) + ",";
    }
    let add = fn(line: i64) -> i64 { line + 1 };
    let copy: string = label(7) + ";" + line;
    let text = join(copy, "!" + "?");
    if text == "n=7;0,1,2,!?" { add(41) } else { 0 }
}
"#;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("plus.spx")).unwrap()
}

fn body(statements: &str) -> String {
    format!("module test.s;\n@id(\"main\")\nfn main() -> i64\n{{\n{statements}\n}}\n")
}

fn codes(source: &str) -> Vec<String> {
    verify::verify(&program(source))
        .into_iter()
        .filter(|item| item.severity.is_error())
        .map(|item| item.code.to_string())
        .collect()
}

#[test]
fn string_plus_is_the_explicit_call() {
    let plus = program(PLUS);
    let errors = verify::verify(&plus);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&plus);
    for explicit in [
        "string_concat(\"n=\", string_from_i64(count))",
        "string_concat(left, right)",
        "line = string_concat(line, string_concat(string_from_i64(i), \",\"));",
        "string_concat(string_concat(label(7), \";\"), line)",
        "line + 1",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&plus).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
}

#[test]
fn string_plus_runs_on_the_interpreter_and_native_c() {
    let run = |native| {
        let output = crate::probes::run_cli(PLUS, "string-plus", native);
        assert!(
            output.status.success(),
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    assert_eq!(run(false), "42");
    if command_available("clang") {
        assert_eq!(run(true), "42");
    }
}

/// A name is a string only where that declaration is in scope.
#[test]
fn numeric_names_beside_string_names_keep_their_addition() {
    let source = body(
        "    let a = if 1 == 1 { let s = \"a\"; string_len(s) } else { 0 };\n    let s = 4;\n    a + s + 1",
    );
    assert!(codes(&source).is_empty());
    assert!(format::canonical(&program(&source)).contains("a + s + 1"));
    let effects = "module test.s;\npermit { process.stdout.write }\n@id(\"f\")\nfn f(s: string) -> i64\n    uses { process.stdout.write }\n{\n    string_len(s + \"b\")\n}\n@id(\"main\")\nfn main() -> i64\n{\n    let s = 1;\n    s + 1\n}\n";
    let canonical = format::canonical(&program(effects));
    assert!(canonical.contains("string_concat(s, \"b\")"), "{canonical}");
    assert!(canonical.contains("s + 1"), "{canonical}");
}

#[test]
fn string_plus_stays_closed_for_numbers_other_operators_and_contracts() {
    for expression in ["\"a\" + 1", "1 + \"a\"", "\"a\" - \"b\"", "\"a\" * 3"] {
        let source = body(&format!("    let x = {expression};\n    0"));
        assert!(
            codes(&source).iter().any(|code| code == "SPX-T250"),
            "{expression}: {:?}",
            codes(&source)
        );
    }
    let contract = "module test.s;\n@id(\"f\")\nfn f(a: string) -> i64\n    requires a + a == \"xx\"\n{\n    1\n}\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n";
    assert!(codes(contract).iter().any(|code| code == "SPX-T250"));
}

/// Concatenation consumes named operands exactly as the call does, so an
/// operand that is read again is the copy canonical text prints (it was
/// `SPX-O101` before texts given away and read again were copied).
#[test]
fn string_plus_consumes_its_operands() {
    let source = body(
        "    let a = \"x\";\n    let b = \"y\";\n    let c = a + b;\n    string_len(c) + string_len(a)",
    );
    assert!(codes(&source).is_empty(), "{:?}", codes(&source));
    assert!(format::canonical(&program(&source))
        .contains("let c = string_concat(string_from_str(string_as_str(a)), b);"));
}

/// Joining consumes the left text, so operands that read it are bound first.
const OWN_READS: &str = r#"module test.own_reads;

@id("own.loud")
fn loud(text: borrow str) -> string
{
    text + "!"
}

@id("main")
fn main() -> i64
{
    let mut s = "ab";
    s += s.to_string();
    s = s + "-" + string_slice(s, 0, 1) + string_from_i64(string_len(s));
    for i in 0..2 {
        if i == 1 {
            continue;
        }
        s += loud(string_as_str(s));
    }
    let loop = [5, 6, 7];
    let last = { loop[2] };
    if s == "abab-a4abab-a4!" { loop[0] * 6 + loop[1] + last - 1 } else { 0 }
}
"#;

#[test]
fn text_joined_with_a_reading_of_itself_agrees_on_every_engine() {
    let written = program(OWN_READS);
    let errors = verify::verify(&written);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&written);
    for line in [
        "let _if1 = string_from_str(string_as_str(s));",
        "s = string_concat(s, _if1);",
        "s = string_concat(string_concat(string_concat(s, \"-\"), _if2), _if3);",
        "s = string_concat(s, _if7);",
    ] {
        assert!(canonical.contains(line), "{line}\n{canonical}");
    }
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(OWN_READS, "own-reads", native);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "42",
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    super::wasm_map_collections_v2::run_with(
        OWN_READS,
        "if(instance.exports.semaprax_main()!==42n)throw Error('value changed');",
        3,
        16,
    );
}

/// A bare second use is the copy that canonical text prints (it was
/// `SPX-O101` before texts given away and read again were copied), and an
/// operand that assigns the text keeps its place after the join.
#[test]
fn text_joined_with_itself_still_needs_a_written_copy() {
    for join in ["s = s + s;", "s += s;", "s += s + s.to_string();"] {
        let source = body(&format!(
            "    let mut s = \"ab\";\n    {join}\n    string_len(s)"
        ));
        assert!(codes(&source).is_empty(), "{join}: {:?}", codes(&source));
    }
    let copy = "string_from_str(string_as_str(s))";
    for join in ["s += s;", "s = s + s;"] {
        // A text of a built-in call is not copied by the parser, so the
        // refusal and its help are still reached.
        let source = |join: &str| {
            body(&format!(
                "    let mut s = string_from_i64(12);\n    {join}\n    string_len(s)"
            ))
        };
        let errors = verify::verify(&program(&source(join)));
        let help = errors[0].help.as_deref().unwrap();
        assert!(help.contains(&format!("`{copy}` is a copy")), "{help}");
        // The copy in place of the second use compiles and joins the text.
        let repaired = source(&join.replace("s;", &format!("{copy};")));
        assert_eq!(codes(&repaired), [""; 0], "{repaired}");
        let output = crate::probes::run_cli(&repaired, "joined-copy", false);
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "4");
    }
    let source =
        body("    let mut s = \"ab\";\n    s += { s = \"x\"; s.to_string() };\n    string_len(s)");
    let canonical = format::canonical(&program(&source));
    assert!(!canonical.contains("_if"), "{canonical}");
}

/// Without a declaration `loop[2]` stays a refused loop, and `loop {` is a
/// loop whatever is declared.
#[test]
fn a_value_named_loop_is_indexed_only_when_declared() {
    let error = semaprax::parse(&body("    loop[2]"), Path::new("plus.spx")).unwrap_err();
    assert_eq!(error.code, "SPX-P106");
    let source = body("    let loop = [1, 2];\n    loop {\n        break;\n    }\n    loop[1]");
    assert!(codes(&source).is_empty());
    assert!(format::canonical(&program(&source)).contains("while true"));
}

const JOINS: &str = r#"module test.joins;

@id("main")
fn main() -> i64
{
    let mut line = "";
    for i in 0..ROUNDS {
        line = line + "ab" + string_from_i64(i % 10) + "cd";
    }
    string_len(line)
}
"#;

#[test]
fn several_joins_in_one_assignment_extend_the_text_on_every_engine() {
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let source = JOINS.replace("ROUNDS", "300");
        let output = crate::probes::run_cli(&source, "joins", native);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "1500",
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// A text that is given away and read again is copied at the earlier use, and
/// canonical text prints the copy. Each source here was refused before.
#[test]
fn a_text_given_away_and_read_again_is_copied() {
    const COPY: &str = "string_from_str(string_as_str(";
    let file = |main: &str| {
        format!(
            "module test.reused;\n\n@id(\"t.rec\")\nrecord Named {{ @id(\"t.rec.name\") name: string, @id(\"t.rec.n\") n: i64, }}\n\n@id(\"t.take\")\nfn take(text: string) -> i64\n{{\n    string_len(text)\n}}\n\n@id(\"t.pair\")\nfn pair(text: string) -> Named\n{{\n    Named {{ name: text, n: string_len(text) }}\n}}\n\n@id(\"t.join\")\nfn join(sep: string, n: i64) -> string\n{{\n    let mut out = \"\";\n    let mut i = 0;\n    while i < n {{ out = out + sep; i += 1; }}\n    out\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n{main}\n}}\n"
        )
    };
    // (body of main, copies in the whole file)
    for (main, copies) in [
        // Two calls: the first passes a copy, the last the text.
        ("    let name = \"bob\";\n    take(name) + take(name)", 3),
        // Swap: each move is followed by the replacement of the name.
        ("    let mut a = \"left\";\n    let mut b = \"right\";\n    let tmp = a;\n    a = b;\n    b = tmp;\n    take(a) + take(b)", 4),
        // A `let` that moves, then the append of the original.
        ("    let mut msg = \"a\";\n    let view = msg;\n    msg = msg + \"b\";\n    take(view) + take(msg)", 3),
        // A vector push followed by the replacement, in a loop over a text.
        ("    let text = \"a,b\";\n    let mut current = \"\";\n    let mut parts: Vec<string> = vec_with_capacity<string>(4usize);\n    for c in text {\n        if c == ',' { parts = vec_push<string>(parts, current); current = \"\"; } else { current = current + string_from_char(c); }\n    }\n    parts = vec_push<string>(parts, current);\n    i64_from_usize(vec_len<string>(parts))", 3),
        // Every `for` form is a loop: a use in its body is followed by itself.
        ("    let name = \"bob\";\n    let xs: Vec<i64> = [1, 2];\n    let mut n = 0;\n    for x in xs { n += take(name) + x; }\n    n", 3),
        ("    let name = \"bob\";\n    let rows: Vec<Named> = [pair(\"a\"), pair(\"b\")];\n    let mut n = 0;\n    for borrow row in rows { n += take(name) + row.n; }\n    n", 3),
    ] {
        let source = file(main);
        let parsed = program(&source);
        assert!(verify::verify(&parsed).is_empty(), "{source}");
        let canonical = format::canonical(&parsed);
        assert_eq!(canonical.matches(COPY).count(), copies, "{canonical}");
        // The explicit form parses to itself.
        let again = parse(&canonical, Path::new("reused.spx")).unwrap();
        assert_eq!(format::canonical(&again), canonical);
    }
}

/// A template takes the names in it, a name bound to a template or to a sum
/// is a text, and a variant payload takes a text as a record field does.
#[test]
fn a_copy_stands_before_a_template_a_sum_and_a_payload() {
    const COPY: &str = "string_from_str(string_as_str(";
    // (body of main, the copy, copies in the whole file)
    for (main, copied, copies) in [
        // The template takes `name`, which the call reads later.
        (
            "    let name = \"bob\";\n    let label = string_format(\"<{name}>\");\n    string_len(label) + take(name)",
            "string_format(\"<{}>\", string_from_str(string_as_str(name)))",
            1,
        ),
        // The call comes first: it takes the copy, the template the text.
        (
            "    let name = \"bob\";\n    let first = take(name);\n    let label = string_format(\"<{name}>\");\n    first + string_len(label)",
            "take(string_from_str(string_as_str(name)))",
            1,
        ),
        // `label` is bound to a template, `both` to a sum.
        (
            "    let name = \"bob\";\n    let label = string_format(\"<{name}>\");\n    take(label) + take(label)",
            "take(string_from_str(string_as_str(label)))",
            1,
        ),
        (
            "    let name = \"bob\";\n    let both = name + \"!\";\n    take(both) + take(both)",
            "take(string_from_str(string_as_str(both)))",
            1,
        ),
        // The payload takes the copy; the later call takes the text.
        (
            "    let name = \"bob\";\n    let held: Option<string> = Some(name);\n    let size = match held { Some(text) => string_len(text), None => 0, };\n    size + take(name)",
            "string_from_str(string_as_str(name))",
            1,
        ),
        // The last use takes the text itself.
        (
            "    let name = \"bob\";\n    let label = string_format(\"<{name}>\");\n    take(label)",
            "take(label)",
            0,
        ),
    ] {
        let source = format!(
            "module test.forms;\n\n@id(\"t.take\")\nfn take(text: string) -> i64\n{{\n    string_len(text)\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n{main}\n}}\n"
        );
        let parsed = program(&source);
        assert!(verify::verify(&parsed).is_empty(), "{source}");
        let canonical = format::canonical(&parsed);
        assert!(canonical.contains(copied), "{canonical}");
        assert_eq!(canonical.matches(COPY).count(), copies, "{canonical}");
        let again = parse(&canonical, Path::new("forms.spx")).unwrap();
        assert_eq!(format::canonical(&again), canonical);
    }
}

/// The text field of a record that a name owns is copied like a name: where
/// the field, or the whole record, is read again later, and in a loop. Each
/// source was `SPX-O109` or, in a loop, `SPX-T252` before.
#[test]
fn a_text_field_given_away_and_read_again_is_copied() {
    let file = |main: &str| {
        format!(
            "module test.fields;\n\n@id(\"c.p\")\nrecord P {{ @id(\"c.p.name\") name: string, @id(\"c.p.n\") n: i64, }}\n\n@id(\"c.cfg\")\nrecord Config {{ @id(\"c.cfg.name\") name: string, @id(\"c.cfg.tags\") tags: Vec<string>, }}\n\n@id(\"c.take\")\nfn take(text: string) -> i64\n{{\n    string_len(text)\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n    uses {{ process.stdout.write }}\n{{\n{main}\n}}\n"
        )
    };
    // (body of main, the copy that canonical text holds)
    for (main, copied) in [
        (
            "    let p = P { name: \"ab\", n: 1 };\n    take(p.name) + take(p.name) + p.n",
            "take(string_from_str(string_as_str(p.name))) + take(p.name)",
        ),
        // A loop over a field of the same record, and over a range.
        (
            "    let c = Config { name: \"x\", tags: [\"a\", \"b\"] };\n    for t in c.tags { println(c.name + \":\" + t); }\n    0",
            "string_from_str(string_as_str(c.name))",
        ),
        (
            "    let c = P { name: \"x\", n: 1 };\n    let mut t = 0;\n    for i in 0..2 { t += take(c.name); }\n    t + c.n",
            "take(string_from_str(string_as_str(c.name)))",
        ),
        // A `let` and a record field take the text as a call does.
        (
            "    let p = P { name: \"ab\", n: 1 };\n    let m = p.name;\n    string_len(m) + string_len(p.name)",
            "let m = string_from_str(string_as_str(p.name));",
        ),
        (
            "    let p = P { name: \"ab\", n: 1 };\n    let q = P { name: p.name, n: 2 };\n    string_len(q.name) + string_len(p.name)",
            "name: string_from_str(string_as_str(p.name))",
        ),
        // The whole record is read later.
        (
            "    let p = P { name: \"ab\", n: 1 };\n    let size = take(p.name);\n    let q = p with { n: 2 };\n    size + q.n",
            "take(string_from_str(string_as_str(p.name)))",
        ),
    ] {
        let source = file(main);
        let parsed = program(&source);
        assert!(verify::verify(&parsed).is_empty(), "{source}: {:?}", verify::verify(&parsed));
        let canonical = format::canonical(&parsed);
        assert!(canonical.contains(copied), "{canonical}");
        let again = parse(&canonical, Path::new("fields.spx")).unwrap();
        assert_eq!(format::canonical(&again), canonical);
    }
    // Accepted before, and unchanged: the last use, a sibling field read
    // later, and one use before the list of the same record is read.
    for main in [
        "    let p = P { name: \"ab\", n: 1 };\n    take(p.name) + p.n",
        "    let p = P { name: \"ab\", n: 1 };\n    let a = take(p.name);\n    a + p.n",
        "    let c = Config { name: \"x\", tags: [\"a\", \"b\"] };\n    let s = c.name + \":\";\n    println(s);\n    vec_len<string>(c.tags) as i64",
    ] {
        let source = file(main);
        let parsed = program(&source);
        assert!(verify::verify(&parsed).is_empty(), "{source}");
        let canonical = format::canonical(&parsed);
        assert!(!canonical.contains("string_as_str(p.name)"), "{canonical}");
        assert!(!canonical.contains("string_as_str(c.name)"), "{canonical}");
    }
}

/// `fmt` writes the copy in its short spelling, and that text is a fixpoint.
#[test]
fn fmt_writes_the_copy_and_keeps_it() {
    let source = "module test.written;\n\n@id(\"t.take\")\nfn take(text: string) -> i64\n{\n    string_len(text)\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    let name = \"bob\";\n    take(name) + take(name)\n}\n";
    let written = semaprax::formatted(source, "written.spx").unwrap();
    assert!(
        written.contains("take(string_from_str(name)) + take(name)"),
        "{written}"
    );
    assert_eq!(
        semaprax::formatted(&written, "written.spx").unwrap(),
        written
    );
    // Written out, the program is the one the short source is read as.
    assert_eq!(
        format::canonical(&program(&written)),
        format::canonical(&program(source))
    );
}

/// Forms that were accepted keep their text: no copy is added.
#[test]
fn an_accepted_use_of_a_text_gains_no_copy() {
    for main in [
        // The last use gives the text itself.
        "    let name = \"bob\";\n    take(name)",
        // One use on each path.
        "    let name = \"bob\";\n    if string_len(name) > 2 { take(name) } else { take(name) + 1 }",
        // An append replaces the text in one statement, also in a loop.
        "    let mut out = \"\";\n    let mut i = 0;\n    while i < 3 { out = out + \"x\"; i += 1; }\n    take(out)",
        // A use before a `return` is the last one on its path.
        "    let name = \"bob\";\n    if string_len(name) > 5 { return take(name); }\n    take(name)",
        // A traversal that gives nothing away is left as written.
        "    let name = \"bob\";\n    let xs: Vec<i64> = [1, 2];\n    let mut n = 0;\n    for x in xs { n += x; }\n    n + take(name)",
    ] {
        let source = format!(
            "module test.kept;\n\n@id(\"t.take\")\nfn take(text: string) -> i64\n{{\n    string_len(text)\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n{main}\n}}\n"
        );
        let parsed = program(&source);
        assert!(verify::verify(&parsed).is_empty(), "{source}");
        let canonical = format::canonical(&parsed);
        assert!(!canonical.contains("string_from_str(string_as_str("), "{canonical}");
    }
}
