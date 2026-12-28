//! Loop headers and map methods of other languages, on the interpreter, native
//! C11 and the default web package. The text toolkit package has no vectors.

use super::{command_available, engines, main_calls, printing, run};
use semaprax::{format, formatted, parse, verify};
use std::path::Path;

fn everywhere(body: &str, stdout: &str) {
    let source = printing(body);
    // The canonical text is a program with the same meaning.
    let program = parse(&source, Path::new("loops.spx")).unwrap_or_else(|error| panic!("{error}"));
    let canonical = format::canonical(&program);
    let again = parse(&canonical, Path::new("loops.spx")).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(format::canonical(&again), canonical);
    for source in [source.as_str(), canonical.as_str()] {
        for native in engines() {
            assert_eq!(
                run(source, native),
                // A file that prints is a command: its value, 0, is the status.
                (Some(0), stdout.to_owned(), String::new()),
                "native={native}\n{source}"
            );
        }
    }
    if command_available("node") {
        for outcome in main_calls(&source) {
            assert_eq!(outcome["value"], "0", "{outcome}\n{source}");
            assert_eq!(outcome["stdout"], stdout, "{source}");
        }
    }
}

const SHOW: &str = "println(string_from_i64(i));";

#[test]
fn ranges_count_down_and_by_a_step() {
    for (header, values) in [
        ("0..3", "0 1 2"),
        ("0..=3", "0 1 2 3"),
        ("(0..3)", "0 1 2"),
        ("(0..n).rev()", "3 2 1 0"),
        ("(0..=n).rev()", "4 3 2 1 0"),
        ("(n..0).rev()", ""),
        ("(0..10).step_by(3)", "0 3 6 9"),
        ("(0..=n).step_by(2)", "0 2 4"),
        ("range(3)", "0 1 2"),
        ("range(1, n)", "1 2 3"),
        ("range(0, n, 3)", "0 3"),
        ("range(n, 0, -1)", "4 3 2 1"),
        ("range(5, n - 6, -3)", "5 2 -1"),
        ("reversed(range(3))", "2 1 0"),
        // The step past the last value would leave `i64`.
        (
            "range(9223372036854775800, big, 5)",
            "9223372036854775800 9223372036854775805",
        ),
        (
            "range(-9223372036854775800, -big, -5)",
            "-9223372036854775800 -9223372036854775805",
        ),
    ] {
        let stdout: String = values
            .split_whitespace()
            .map(|one| format!("{one}\n"))
            .collect();
        everywhere(
            &format!(
                "    let n = 4;\n    let big = 9223372036854775807;\n    for i in {header} {{ {SHOW} }}\n    0"
            ),
            &stdout,
        );
    }
}

/// The counter moves before the body, so `continue` never repeats a value.
#[test]
fn continue_and_break_keep_the_step() {
    everywhere(
        "    for i in (0..9).rev() { if i % 2 == 0 { continue; } if i < 3 { break; } println(string_from_i64(i)); }\n    for i in (0..9).step_by(2) { if i == 4 { continue; } println(string_from_i64(i)); }\n    0",
        "7\n5\n3\n0\n2\n6\n8\n",
    );
}

#[test]
fn vectors_are_visited_with_positions_and_backwards() {
    let lists =
        "    let mut v: Vec<i64> = [30, 10, 20];\n    let names: Vec<string> = [\"b\", \"a\"];\n";
    let pair = "println(string_format(\"{} {}\", i, x));";
    for (loops, stdout) in [
        (
            format!("for (i, x) in v.enumerate() {{ if i == 1usize {{ continue; }} {pair} }}"),
            "0 30\n2 20\n",
        ),
        (
            format!("for (i, x) in v.iter().enumerate() {{ {pair} }}"),
            "0 30\n1 10\n2 20\n",
        ),
        (
            format!("for i, x in enumerate(v) {{ {pair} }}"),
            "0 30\n1 10\n2 20\n",
        ),
        (
            "for (i, s) in names.enumerate() { println(s); }".to_owned(),
            "b\na\n",
        ),
        (
            "for (_, x) in v.enumerate() { println(string_from_i64(x)); }".to_owned(),
            "30\n10\n20\n",
        ),
        (
            "for x in v.iter() { println(string_from_i64(x)); }".to_owned(),
            "30\n10\n20\n",
        ),
        (
            "for x in v.rev() { println(string_from_i64(x)); }".to_owned(),
            "20\n10\n30\n",
        ),
        (
            "for x in v.iter().rev() { println(string_from_i64(x)); }".to_owned(),
            "20\n10\n30\n",
        ),
        (
            "for s in reversed(names) { println(s); }".to_owned(),
            "a\nb\n",
        ),
    ] {
        everywhere(&format!("{lists}    {loops}\n    0"), stdout);
    }
}

/// A map is visited in ascending key order, whatever the insertion order:
/// texts by their UTF-8 bytes, numbers by value, `false` before `true`.
#[test]
fn maps_are_visited_in_key_order() {
    let texts = "    let mut m: Map<string, i64> = map_new(8usize);\n    m[\"zoo\"] = 1;\n    m[\"é\"] = 2;\n    m[\"10\"] = 3;\n    m[\"9\"] = 4;\n    m[\"Zed\"] = 5;\n";
    let pair = "{ println(string_format(\"{}={}\", k, x)); }";
    let all = "10=3\n9=4\nZed=5\nzoo=1\né=2\n";
    for source in ["m", "m.items()", "m.iter()", "m.entries()"] {
        everywhere(
            &format!("{texts}    for (k, x) in {source} {pair}\n    0"),
            all,
        );
    }
    everywhere(
        &format!("{texts}    for k in m.keys() {{ println(k); }}\n    for x in m.values() {{ println(string_from_i64(x)); }}\n    0"),
        "10\n9\nZed\nzoo\né\n3\n4\n5\n1\n2\n",
    );
    everywhere(
        &format!("    let mut a: Map<i64, i64> = map_new(8usize);\n    a[10] = 1;\n    a[-3] = 2;\n    a[9] = 3;\n    for (k, x) in a.items() {pair}\n    let mut b: Map<bool, i64> = map_new(8usize);\n    b[true] = 1;\n    b[false] = 2;\n    for (k, x) in b.items() {pair}\n    0"),
        "-3=2\n9=3\n10=1\nfalse=2\ntrue=1\n",
    );
}

#[test]
fn map_methods_are_the_map_functions() {
    everywhere(
        "    let mut m: Map<string, i64> = map_new(8usize);\n    let key = \"b\";\n    println(string_format(\"{}\", m.is_empty()));\n    m.insert(key, 2);\n    m.insert(\"a\", 1);\n    println(string_format(\"{} {}\", m.contains_key(key), m.contains_key(\"z\")));\n    println(string_from_i64(m.get_or(\"z\", 9)));\n    let got: Option<i64> = m.get(key);\n    if let Some(x) = got { println(string_from_i64(x)); }\n    if let Some(x) = m.get(\"z\") { println(string_from_i64(x)); } else { println(\"none\"); }\n    m.remove(key);\n    println(string_format(\"{} {}\", m.contains_key(key), m.is_empty()));\n    let mut t: Map<string, string> = map_new(8usize);\n    t[\"x\"] = \"ex\";\n    let hit: Option<string> = t.get(\"x\");\n    let text: string = match own hit { None => \"none\", Some(s) => s, };\n    println(text);\n    0",
        "true\ntrue false\n9\n2\nnone\nfalse false\nex\n",
    );
}

#[test]
fn while_let_runs_until_the_pattern_fails() {
    let next = "q = if x > 1 { Option<i64>::Some { value: x - 1 } } else { Option<i64>::None {} };";
    everywhere(
        &format!("    let mut q: Option<i64> = Some(4);\n    while let Some(x) = q {{ {next} if x == 3 {{ continue; }} if x == 1 {{ break; }} println(string_from_i64(x)); }}\n    0"),
        "4\n2\n",
    );
    // One inside another.
    everywhere(
        &format!("    let mut p: Option<i64> = Some(2);\n    while let Some(y) = p {{\n        let mut q: Option<i64> = Some(y);\n        while let Some(x) = q {{ println(string_from_i64(y * 10 + x)); {next} }}\n        p = if y > 1 {{ Option<i64>::Some {{ value: y - 1 }} }} else {{ Option<i64>::None {{}} }};\n    }}\n    0"),
        "22\n21\n11\n",
    );
}

/// The two forms the label help names, and the counting form of the `+=` help.
#[test]
fn the_printed_forms_run() {
    everywhere(
        "    let mut done = false;\n    for i in 0..3 {\n        for j in 0..3 { if i == 1 { done = true; break; } println(string_from_i64(i * 10 + j)); }\n        if done { break; }\n    }\n    let words: Vec<string> = [\"b\", \"a\", \"b\"];\n    let mut counts: Map<string, i64> = map_new(8usize);\n    for word in words { counts = map_add(counts, word, 1); }\n    println(string_from_i64(counts[\"b\"]));\n    0",
        "0\n1\n2\n2\n",
    );
}

fn refused(line: &str) -> (&'static str, String) {
    let source = printing(&format!(
        "    let v: Vec<i64> = [3, 1];\n    let words: Vec<string> = [\"a\"];\n    let mut counts: Map<string, i64> = map_new(8usize);\n    let n = 2;\n    {line}\n    0"
    ));
    let found = match parse(&source, Path::new("loops.spx")) {
        Err(error) => error,
        Ok(program) => verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("{line}")),
    };
    (found.code, found.help.unwrap_or_default())
}

#[test]
fn refused_headers_print_the_form_to_write() {
    for (line, code, form) in [
        (
            "for word in words { counts[word] += 1; }",
            "SPX-P106",
            "`counts = map_add(counts, word, 1);`",
        ),
        (
            "for (let i = 0; i < n; i++) { }",
            "SPX-P106",
            "`for i in 0..n { … }`",
        ),
        ("for x of v { }", "SPX-P104", "`for x in items { … }`"),
        (
            "for (i, x) in v { }",
            "SPX-T284",
            "`for (i, x) in items.enumerate() { … }`",
        ),
        (
            "for i in (0..n).step_by(n) { }",
            "SPX-P106",
            "with a literal step",
        ),
        (
            "for i in range(0, n, 0) { }",
            "SPX-P106",
            "with a literal step",
        ),
        (
            "for i in (0..n).step_by(2).rev() { }",
            "SPX-P106",
            "with a literal step",
        ),
        (
            "outer: for i in 0..n { break; }",
            "SPX-P106",
            "`if done { break; }`",
        ),
        (
            "'outer: for i in 0..n { break 'outer; }",
            "SPX-P008",
            "`if done { break; }`",
        ),
        (
            "for i in 0..n { break 'outer; }",
            "SPX-P008",
            "`if done { break; }`",
        ),
        (
            "let old = counts.remove(\"a\");",
            "SPX-T203",
            "`m.remove(key);`",
        ),
        (
            "counts.clear();",
            "SPX-T203",
            "`let mut fresh: Map<K, V> = map_new(8usize);`",
        ),
        (
            "for k in counts.keys() { counts.remove(k); }",
            "SPX-T284",
            "a second map",
        ),
    ] {
        let (found, help) = refused(line);
        assert_eq!(found, code, "{line}: {help}");
        assert!(help.contains(form), "{line}: {help}");
    }
}

/// A function of the file keeps its name.
#[test]
fn a_declared_range_is_not_a_header() {
    let source = "module app.own;\n@id(\"app.range\")\nfn range(n: i64) -> i64\n{\n    n\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let mut sum = 0;\n    for i in 0..range(3) { sum += i; }\n    sum\n}\n";
    let program = parse(source, Path::new("loops.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
}

/// A loop over positions refuses what `for x in v` refuses, with its words.
#[test]
fn a_rewritten_loop_keeps_the_rule_of_the_plain_one() {
    let refusal = |header: &str, change: &str| {
        let source = printing(&format!(
            "    let mut v: Vec<i64> = [3, 1];\n    for {header} {{ {change} }}\n    0"
        ));
        match parse(&source, Path::new("loops.spx")) {
            Err(error) => vec![error],
            Ok(program) => verify::verify(&program),
        }
        .into_iter()
        .filter(|item| item.severity.is_error())
        .map(|item| (item.code, item.message, item.help))
        .collect::<Vec<_>>()
    };
    let rewritten = [
        "x in v.iter()",
        "(i, x) in v.enumerate()",
        "(i, x) in v.iter().enumerate()",
        "i, x in enumerate(v)",
        "x in v.rev()",
        "x in reversed(v)",
    ];
    for change in [
        "v.push(1);",
        "v = vec_push<i64>(v, 1);",
        "if x == 1 { v.push(1); }",
        "for j in 0..2 { v = vec_clear<i64>(v); }",
        "v.sort();",
        "v[0] = 5;",
    ] {
        let plain = refusal("x in v", change);
        assert_eq!(plain[0].0, "SPX-T284", "{change}: {plain:?}");
        assert!(plain[0]
            .2
            .as_deref()
            .is_some_and(|help| help.contains("second vector")));
        for header in rewritten {
            assert_eq!(refusal(header, change)[0], plain[0], "{header}: {change}");
        }
    }
    // Giving the vector away stays refused by the rule of every loop.
    for header in ["(i, x) in v.enumerate()", "x in v.rev()"] {
        assert!(!refusal(header, "let w = v;").is_empty(), "{header}");
    }
}

/// So does a loop over texts, which is a rewritten loop itself.
#[test]
fn a_loop_over_texts_refuses_a_change_of_its_vector() {
    for header in [
        "s in names",
        "s in names.iter()",
        "(i, s) in names.enumerate()",
        "s in names.rev()",
    ] {
        for change in [
            "names.push(\"c\");",
            "names.sort();",
            "if string_len(s) == 1 { names.sort(); }",
        ] {
            let source = printing(&format!(
                "    let mut names: Vec<string> = [\"b\", \"a\"];\n    for {header} {{ {change} }}\n    0"
            ));
            let error = parse(&source, Path::new("loops.spx")).unwrap_err();
            assert_eq!(error.code, "SPX-T284", "{header}: {change}");
            assert_eq!(
                error.message,
                "for traversal source `names` is assigned in the loop body"
            );
            assert!(error
                .help
                .is_some_and(|help| help.contains("second vector")));
        }
    }
    // Another vector may grow, and the first one may change after the loop.
    let body = "    let mut names: Vec<string> = [\"b\", \"a\"];\n    let mut more: Vec<string> = [];\n    for s in names { more.push(s + \"!\"); }\n    names.sort();\n    for s in names { println(s); }\n    for s in more { println(s); }\n    0";
    let expected = "a\nb\nb!\na!\n";
    // Sorting reacquires names after more, reversing the terminal order.
    // Plain loops have no iteration certificate (LEXICAL-STRUCTURED-EXITS-V1).
    let plain = printing(body);
    let canonical = format::canonical(&parse(&plain, Path::new("loops.spx")).unwrap());
    for source in [&plain, &canonical] {
        assert_eq!(
            run(source, false),
            (Some(0), expected.to_owned(), String::new())
        );
        let parsed = parse(source, Path::new("loops.spx")).unwrap();
        assert_eq!(format::canonical(&parsed), canonical);
        let refusal = semaprax::codegen::emit_c(&parsed).unwrap_err();
        assert_eq!(refusal.code, "SPX-B103", "{refusal}");
        assert!(refusal.message.contains("stdout_append"), "{refusal}");
        let refusal = semaprax::codegen::emit_c_with_source_command(&parsed).unwrap_err();
        assert_eq!(refusal.code, "SPX-B104", "{refusal}");
        assert!(
            refusal
                .message
                .contains("metered loop iteration without an iteration certificate"),
            "{refusal}"
        );
    }
    if command_available("node") {
        for outcome in main_calls(&plain) {
            assert_eq!(outcome["value"], "0");
            assert_eq!(outcome["stdout"], expected);
        }
    }
    // A real lexical exit supplies the iteration certificate. Exercise the
    // same mutation sequence and its exact output on all three engines.
    everywhere(
        &body.replace(
            "more.push",
            "if str_len_bytes(s) == 0 { continue; } more.push",
        ),
        expected,
    );
}

/// `fmt` keeps the headers and the map reads, and what it prints is the same
/// program.
#[test]
fn fmt_keeps_loop_headers_and_map_reads() {
    let path = Path::new("loops.spx");
    let source = printing(
        "    let v: Vec<i64> = [3, 1];\n    let names: Vec<string> = [\"b\", \"a\"];\n    \
         let n = 5;\n    let mut m: Map<string, i64> = map_new(8usize);\n    m[\"b\"] = 2;\n    \
         for (i, x) in v.enumerate() { println(string_format(\"{} {}\", i, x)); }\n    \
         for (_, x) in v.enumerate() { println(string_from_i64(x)); }\n    \
         for (i, s) in names.enumerate() { println(s); }\n    \
         for x in v.rev() { println(string_from_i64(x)); }\n    \
         for s in names.rev() { println(s); }\n    \
         for i in (0..n).rev() { println(string_from_i64(i)); }\n    \
         for i in (0..n).step_by(2) { println(string_from_i64(i)); }\n    \
         for i in (0usize..vec_len<i64>(v)).step_by(2) { println(string_format(\"{}\", i)); }\n    \
         for i in range(n, 0, -2) { println(string_from_i64(i)); }\n    \
         for (k, x) in m { println(string_format(\"{}={}\", k, x)); }\n    \
         for k in m { println(k); }\n    \
         for x in m.values() { println(string_from_i64(x)); }\n    \
         for s in names { println(string_from_i64(m.get_or(s, 0))); }\n    \
         let got: Option<i64> = m.get(\"b\");\n    \
         let other: Option<i64> = m.get(\"b\" + \"c\");\n    \
         println(string_from_i64(m[\"b\"] * 2));\n    0",
    );
    let full = format::canonical(&parse(&source, path).unwrap());
    let short = formatted(&source, path).unwrap();
    for form in [
        "for (i, x) in v.enumerate() {",
        "for (_, x) in v.enumerate() {",
        "for (i, s) in names.enumerate() {",
        "for x in v.rev() {",
        "for s in names.rev() {",
        "for i in (0..n).rev() {",
        "for i in (0..n).step_by(2) {",
        "for i in (0..v.len()).step_by(2) {",
        "for i in range(n, 0, -2) {",
        "for (k, x) in m {",
        "for k in m {",
        "for x in m.values() {",
        "= m.get(\"b\");",
        "= m.get(\"b\" + \"c\");",
        "m[\"b\"] * 2",
    ] {
        assert!(short.contains(form), "{form}\n{short}");
    }
    assert!(!short.contains("while "), "{short}");
    assert!(!short.contains("map_has"), "{short}");
    assert_eq!(formatted(&short, path).unwrap(), short);
    assert_eq!(formatted(&full, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), full);
}

#[test]
fn fmt_keeps_growing_pushes_and_loop_bodies_without_a_value() {
    let path = Path::new("grown.spx");
    let source = "module app.main;\n\npermit { process.stdout.write }\n\n\
        @id(\"app.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    \
        let mut v: Vec<i64> = [];\n    let mut names: Vec<string> = [];\n    \
        names.push(\"a\");\n    let mut n = 0;\n    \
        while n < 3 {\n        v.push(n * 2);\n        n += 1;\n    }\n    \
        for x in v {\n        if x > 0 { names.push(string_from_i64(x)); }\n    }\n    \
        println(string_from_i64(i64_from_usize(names.len())));\n    0\n}\n";
    let full = format::canonical(&parse(source, path).unwrap());
    let short = formatted(source, path).unwrap();
    for form in [
        "    names.push(\"a\");\n",
        "        v.push(n * 2);\n",
        "{ names.push(string_from_i64(x)); }",
    ] {
        assert!(short.contains(form), "{form}\n{short}");
    }
    // The text with everything has the reserve and a value in each loop body.
    assert!(full.contains("vec_reserve_exact<i64>(v, "), "{full}");
    assert!(full.contains("\n        0\n    }\n"), "{full}");
    assert!(!short.contains("vec_reserve"), "{short}");
    assert!(!short.contains("\n        0\n    }\n"), "{short}");
    assert_eq!(formatted(&short, path).unwrap(), short);
    assert_eq!(formatted(&full, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), full);
}

/// A call or a list literal is a source where the file declares what it is: a
/// name for it stands before the loop (#3036).
#[test]
fn a_loop_reads_the_result_of_a_call() {
    everywhere(
        "    let text = \"a b\\nc\";\n    for line in string_lines(text) {\n        \
         for word in line.split(\" \") { println(word); }\n    }\n    \
         for i in [4, 5] { println(string_from_i64(i)); }\n    \
         for word in [\"x\"] { println(word); }\n    0",
        "a\nb\nc\n4\n5\nx\n",
    );

    let head = "module app.main;\n\n@id(\"app.row\")\nrecord Row {\n    @id(\"app.row.n\")\n    n: i64,\n}\n\n\
        @id(\"app.rows\")\nfn rows() -> Vec<Row>\n{\n    [Row { n: 1 }, Row { n: 2 }]\n}\n\n\
        @id(\"app.counts\")\nfn counts() -> Map<string, i64>\n{\n    map_set(map_new(4), \"k\", 40)\n}\n\n";
    let program = |body: &str| {
        let source = format!(
            "{head}@id(\"app.main\")\nfn main() -> i64\n{{\n    let mut t = 0;\n    {body}\n    t\n}}\n"
        );
        let program = parse(&source, Path::new("loops.spx")).unwrap();
        let errors: Vec<_> = verify::verify(&program)
            .into_iter()
            .filter(|item| item.severity.is_error())
            .collect();
        assert!(errors.is_empty(), "{errors:?}\n{source}");
        (format::canonical(&program), source)
    };
    let (short, source) = program(
        "for row in rows() { t += row.n; }\n    for (_k, v) in counts() { t += v; }\n    \
         for k in counts() { t += string_len(k) * 100; }",
    );
    assert_eq!(
        format::canonical(&parse(&short, Path::new("loops.spx")).unwrap()),
        short
    );
    assert!(short.contains(": Vec<Row> = rows();"), "{short}");
    assert!(short.contains(": Map<string, i64> = counts();"), "{short}");
    let (long, _) = program(
        "let a: Vec<Row> = rows();\n    for row in a { t += row.n; }\n    \
         let b: Map<string, i64> = counts();\n    for (_k, v) in b { t += v; }\n    \
         let c: Map<string, i64> = counts();\n    for k in c { t += string_len(k) * 100; }",
    );
    assert_eq!(
        short.matches("while ").count(),
        long.matches("while ").count()
    );
    for native in engines() {
        let (code, stdout, stderr) = run(&source, native);
        assert_eq!((code, stdout.as_str()), (Some(0), "143\n"), "{stderr}");
    }
}

/// A call takes the methods of a named vector, and a block or an `if` that ends
/// in calls is a source (#3036).
#[test]
fn a_loop_reads_a_call_with_a_method_a_block_and_an_if() {
    everywhere(
        "    let text = \"a,b\";\n    \
         for (i, w) in text.split(\",\").enumerate() { println(string_format(\"{} {}\", i, w)); }\n    \
         for w in text.split(\",\").rev() { println(w); }\n    \
         for w in text.split(\",\").iter() { println(w); }\n    \
         for (i, x) in [4, 5].enumerate() { println(string_format(\"{} {}\", i, x)); }\n    \
         for (i, w) in enumerate(string_lines(text)) { println(string_format(\"{} {}\", i, w)); }\n    \
         for k in 0..2 {\n        \
         for w in if k == 0 { \"x y\".split(\" \") } else { text.split(\",\") } { println(w); }\n    }\n    \
         for w in { let sep = \",\"; text.split(sep) } { println(w); }\n    0",
        "0 a\n1 b\nb\na\na\nb\n0 4\n1 5\n0 a,b\nx\ny\na\nb\na\nb\n",
    );
    // Alone, without another loop that shows the type first.
    everywhere(
        "    let text = \"a,b\";\n    for w in if text == \"a\" { text.split(\" \") } else { text.split(\",\") } { println(w); }\n    0",
        "a\nb\n",
    );
    // A block that ends in a name would take the vector from its owner.
    for line in [
        "for x in { v } { println(string_from_i64(x)); }",
        "for x in if n > 0 { v } else { [1] } { println(string_from_i64(x)); }",
    ] {
        assert_eq!(refused(line).0, "SPX-T284", "{line}");
    }
}

/// A function that calls itself prints, directly, through another function, from
/// two calls of one path and beside `eprintln`. One write per call is enough to
/// repeat, and the canonical text means the same.
#[test]
fn a_recursive_function_prints() {
    let down = "@id(\"p.down\")\nfn down(n: i64) -> i64\n    uses { process.stdout.write }\n{\n    println(string_from_i64(n));\n    if n == 0 { 0 } else { down(n - 1) }\n}\n";
    let hanoi = "@id(\"p.hanoi\")\nfn hanoi(n: i64, a: i64, b: i64, c: i64) -> i64\n    uses { process.stdout.write }\n{\n    if n == 0 { 0 } else {\n        let before = hanoi(n - 1, a, c, b);\n        println(string_from_i64(a * 10 + b));\n        before + 1 + hanoi(n - 1, c, b, a)\n    }\n}\n";
    let mutual = "@id(\"p.even\")\nfn even(n: i64) -> i64\n    uses { process.stdout.write }\n{\n    println(\"even\");\n    if n == 0 { 0 } else { odd(n - 1) }\n}\n@id(\"p.odd\")\nfn odd(n: i64) -> i64\n    uses { process.stdout.write }\n{\n    if n == 0 { 1 } else { even(n - 1) }\n}\n";
    for (declarations, body, stdout, value) in [
        (down, "    down(2)", "2\n1\n0\n", 0),
        (
            down,
            "    let mut n = 0;\n    for i in 0..2 { n += down(i); }\n    println(\"end\");\n    n",
            "0\n1\n0\nend\n",
            0,
        ),
        (hanoi, "    hanoi(2, 1, 2, 3)", "13\n12\n32\n", 3),
        (mutual, "    even(3)", "even\neven\n", 1),
        (down, "    let _n = down(200);\n    0", "", 0),
    ] {
        let source = super::main_with("process.stdout.write", declarations, body);
        let program = parse(&source, Path::new("recursion.spx")).unwrap();
        let canonical = format::canonical(&program);
        let stdout = if stdout.is_empty() {
            (0..=200).rev().map(|n| format!("{n}\n")).collect()
        } else {
            stdout.to_owned()
        };
        for source in [source.as_str(), canonical.as_str()] {
            for native in engines() {
                assert_eq!(
                    run(source, native),
                    (Some(value), stdout.to_owned(), String::new()),
                    "native={native}\n{source}"
                );
            }
        }
        if command_available("node") {
            for outcome in main_calls(&source) {
                assert_eq!(outcome["value"], value.to_string(), "{outcome}\n{source}");
                assert_eq!(outcome["stdout"], stdout, "{source}");
            }
        }
    }
}

/// Two classes with a method of the same name. The receiver tells them apart: a
/// method that calls itself repeats its write, and one that calls the method of
/// another class or of its parent does not.
#[test]
fn a_recursive_method_prints_beside_one_of_the_same_name() {
    let classes = |tail: &str| {
        format!("@id(\"p.pen\")\nclass Pen {{\n    @id(\"p.pen.mark\")\n    mark: i64,\n\n    @id(\"p.pen.put\")\n    fn put(self: Pen, n: i64) -> i64\n        uses {{ process.stdout.write }}\n    {{\n        println(string_from_i64(self.mark + n));\n        {tail}\n    }}\n}}\n\n@id(\"p.loud\")\nclass Loud : Pen {{\n    @id(\"p.loud.put\")\n    fn put(self: Loud, n: i64) -> i64\n        uses {{ process.stdout.write }}\n    {{\n        super.put(n) + 2\n    }}\n}}\n\n@id(\"p.cap\")\nclass Cap {{\n    @id(\"p.cap.pen\")\n    pen: Pen,\n\n    @id(\"p.cap.put\")\n    fn put(self: Cap, n: i64) -> i64\n        uses {{ process.stdout.write }}\n    {{\n        self.pen.put(n) + 1\n    }}\n}}\n\n")
    };
    let again = classes("if n == 0 { self.mark } else { self.put(n - 1) }");
    let once = classes("self.mark");
    let cap = "    let cap = Cap { pen: Pen { mark: 10 } };\n    cap.put(2)";
    let loud = "    let loud = Loud { mark: 10 };\n    loud.put(2)";
    for (classes, body, stdout, value, write) in [
        (&again, cap, "12\n11\n10\n", 11, "stdout_append("),
        (&again, loud, "12\n11\n10\n", 12, "stdout_append("),
        (&once, cap, "12\n", 11, "stdout_write("),
        (&once, loud, "12\n", 12, "stdout_write("),
    ] {
        let source = super::main_with("process.stdout.write", classes, body);
        let program = parse(&source, Path::new("methods.spx")).unwrap();
        let canonical = format::canonical(&program);
        assert!(canonical.contains(write), "{canonical}");
        for source in [source.as_str(), canonical.as_str()] {
            for native in engines() {
                assert_eq!(
                    run(source, native),
                    (Some(value), stdout.to_owned(), String::new()),
                    "native={native}\n{source}"
                );
            }
        }
        if command_available("node") {
            for outcome in main_calls(&source) {
                assert_eq!(outcome["value"], value.to_string(), "{outcome}\n{source}");
                assert_eq!(outcome["stdout"], stdout, "{source}");
            }
        }
    }
}
