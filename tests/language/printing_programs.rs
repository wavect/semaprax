//! Programs that only print: one profile on the interpreter and native C11,
//! repeated writes in program order, and one output budget per run.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

fn engines() -> Vec<bool> {
    if command_available("clang") {
        vec![false, true]
    } else {
        vec![false]
    }
}

fn run(source: &str, native: bool) -> (Option<i32>, String, String) {
    let output = crate::probes::run_cli(source, "printing", native);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The same result and output on every engine, with nothing on stderr.
fn prints(source: &str, code: i32, stdout: &str) {
    for native in engines() {
        let (actual, out, stderr) = run(source, native);
        assert_eq!(
            (actual, out.as_str(), stderr.as_str()),
            (Some(code), stdout, ""),
            "native={native}\n{source}"
        );
    }
}

/// The same checked failure on every engine, after `printed`.
fn fails(source: &str, printed: &str, interpreter: &str, native_text: &str) {
    for native in engines() {
        let (code, stdout, stderr) = run(source, native);
        assert_eq!(code, Some(1), "{native}: {stderr}");
        assert!(stdout == printed, "{native}: {} bytes", stdout.len());
        crate::probes::keeps_output(&stdout, &stderr);
        let text = if native { native_text } else { interpreter };
        assert!(stderr.contains(text), "native={native}: {stderr}");
    }
}

pub(super) fn main_with(permits: &str, declarations: &str, body: &str) -> String {
    format!("module test.p;\npermit {{ {permits} }}\n{declarations}@id(\"main\")\nfn main() -> i64\n    uses {{ {permits} }}\n{{\n{body}\n}}\n")
}

pub(super) fn printing(body: &str) -> String {
    main_with("process.stdout.write", "", body)
}

fn errors(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    verify::verify(&parse(source, Path::new("printing.spx")).unwrap())
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect()
}

/// `fmt` prints the writes a program means, with an equal graph.
fn round_trips(source: &str) -> String {
    let short = parse(source, Path::new("printing.spx")).unwrap();
    let canonical = format::canonical(&short);
    let explicit = parse(&canonical, Path::new("printing.spx")).unwrap();
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&short).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    canonical
}

pub(super) const RECORDS: &str = r#"@id("p.point")
record Point {
    @id("p.point.x")
    x: i64,
    @id("p.point.y")
    y: i64,
}

@id("p.line")
fn line(name: string, view: borrow str, point: Point) -> string
{
    name + string_from_str(view) + string_from_i64(point.x + point.y)
}

"#;

/// A file that permits only stdout is a command like every file with a
/// permit: the output, and the value of `main` as the exit status, which is
/// not printed. A value outside `0..=255` is refused with the way out.
#[test]
fn a_program_that_only_prints_runs_on_both_engines() {
    prints(&printing("    println(\"hi\");\n    0"), 0, "hi\n");
    prints(&printing("    println(\"hi\");\n    3"), 3, "hi\n");
    prints(&printing("    7"), 7, "");
    for native in engines() {
        let (code, stdout, stderr) = run(&printing("    println(\"hi\");\n    -300"), native);
        assert_eq!(
            (code, stdout.as_str()),
            (Some(1), "hi\n"),
            "{native}: {stderr}"
        );
        assert!(
            stderr.contains("returned -300, outside the exit status range 0..=255"),
            "{native}: {stderr}"
        );
        assert!(stderr.contains("end `main` with `0`"), "{native}: {stderr}");
    }
    prints(
        &main_with(
            "process.stdout.write",
            RECORDS,
            "    let view = \"=\";\n    println(line(\"sum\", string_as_str(view), Point { x: 1, y: 2 }));\n    0",
        ),
        0,
        "sum=3\n",
    );
    fails(
        &printing("    println(\"hi\");\n    let zero = 0;\n    1 / zero"),
        "hi\n",
        "semaprax.arithmetic.v1",
        "checked arithmetic failure",
    );
}

/// The shared profile adds no authority to a program that only prints.
#[test]
fn a_program_that_only_prints_gains_no_authority() {
    let arguments = printing("    let count = args_len();\n    println(\"hi\");\n    0");
    assert_eq!(errors(&arguments)[0].code, "SPX-E102");
    let stdin = main_with(
        "process.stdin.read, process.stdout.write",
        "",
        "    println(\"hi\");\n    0",
    );
    // With `process.stdin.read` the file is a command-line program (#3001):
    // it runs, and the value of `main` is the status, not a printed line.
    for native in engines() {
        let (code, stdout, stderr) = run(&stdin, native);
        assert_eq!(
            (code, stdout.as_str()),
            (Some(0), "hi\n"),
            "{native}: {stderr}"
        );
    }
}

pub(super) const REPEATED: &str = r#"module test.p;
permit { process.stdout.write }

@id("p.show")
fn show(label: string, value: i64) -> i64
    uses { process.stdout.write }
{
    println(label + "=" + string_from_i64(value));
    if value > 1 {
        println("large");
    }
    value
}

@id("main")
fn main() -> i64
    uses { process.stdout.write }
{
    println("start");
    let mut total = 0;
    for i in 0..3 {
        println(string_from_i64(i));
        if i == 1 {
            let mark = "one";
            let bytes = string_as_str(mark);
            let written = stdout_write(str_as_bytes(bytes));
        }
        total += i;
    }
    let shown = show("a", 1) + show("b", 2);
    println("total " + string_from_i64(total + shown));
    0
}
"#;

#[test]
fn repeated_writes_print_in_program_order() {
    let expected = "start\n0\n1\none2\na=1\nb=2\nlarge\ntotal 6\n";
    prints(REPEATED, 0, expected);
    let command = REPEATED.replace(
        "permit { process.stdout.write }",
        "permit { process.args.read, process.stdout.write }",
    );
    prints(&command, 0, expected);

    let canonical = round_trips(REPEATED);
    assert!(!canonical.contains("stdout_write("), "{canonical}");
    assert_eq!(canonical.matches("stdout_append(").count(), 6);
    // A new `println` in formatted text joins the appends beside it.
    let end = canonical.rfind("    0\n}").unwrap();
    let extended = format!("{}    println(\"end\");\n    0\n}}\n", &canonical[..end]);
    prints(&extended, 0, &format!("{expected}end\n"));
}

/// `fmt` keeps `println`: its text is read as the program whose text spells
/// every write.
#[test]
fn fmt_keeps_the_lines_a_program_prints() {
    let path = Path::new("printing.spx");
    let source = printing(
        "    let t = \"y;}\";\n    println(t);\n    println(\"z \\\"q\\\" {\");\n    println(\"\");\n    \
         let v = string_as_str(t);\n    println(v);\n    println(string_as_str(t));\n    \
         println(\"n=\" + string_from_char(';'));\n    \
         for i in 0..2 {\n        println(string_from_i64(i));\n    }\n    0",
    );
    let explicit = round_trips(&source);
    assert_eq!(explicit.matches("stdout_append(").count(), 7, "{explicit}");
    let short = semaprax::formatted(&source, path).unwrap();
    assert!(!short.contains("stdout_"), "{short}");
    assert_eq!(short.matches("println(").count(), 7, "{short}");
    assert!(short.contains("    println(t);\n"), "{short}");
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
}

/// `fmt` keeps the small forms and breaks a line of more than 100
/// characters at its blocks (`small_forms`, `laid_out`), whatever the file
/// wrote.
#[test]
fn fmt_keeps_the_small_forms() {
    let path = Path::new("printing.spx");
    let source = printing(
        "    let mut total = 0;\n    let found: Option<i64> = Some(4);\n    \
         if let Some(x) = found { total += x; }\n    let v: Vec<i64> = [1, 2];\n    \
         total += v[0usize] * i64_from_usize(v.len());\n    \
         let name = if total > 5 { \"big\" } else { \"small\" };\n    \
         if total > 100 { println(\"huge\"); }\n    println(name + \"!\");\n    total",
    );
    let explicit = round_trips(&source);
    for spelled in [
        "Option<i64>::Some { value: 4 }",
        "let _if1 = match found { Option::Some { value: x } => { total = total + x; 0 }, _ => { 0 }, };",
        "total = total + vec_get<i64>(v, 0usize) * i64_from_usize(vec_len<i64>(v));",
    ] {
        assert!(explicit.contains(spelled), "{spelled}\n{explicit}");
    }
    let short = semaprax::formatted(&source, path).unwrap();
    let body = "{\n    let mut total = 0;\n    let found: Option<i64> = Some(4);\n    \
        if let Some(x) = found { total += x; }\n    \
        let v: Vec<i64> = [1, 2];\n    total += v[0] * v.len();\n    \
        let name = if total > 5 { \"big\" } else { \"small\" };\n    \
        if total > 100 { println(\"huge\"); }\n    \
        println(name + \"!\");\n    total\n}\n";
    assert!(short.ends_with(body), "{short}");
    // One text for the program: the same from the text with everything.
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
    // A `+` of numbers is no `string_concat`, and a sum behind the name is
    // not `+=`: `fmt` leaves both.
    // A value under a generated name goes back into the write it belongs to.
    let map = printing(
        "    let mut m: Map<string, i64> = map_new(8usize);\n    m[\"a\"] = 5;\n    \
         m[\"a\"] = m[\"a\"] - 3;\n    m[\"a\"]",
    );
    let written = semaprax::formatted(&map, path).unwrap();
    assert!(round_trips(&map).contains(" - 3;\n    m = map_set<string, i64>(m, \"a\", _if1);\n"));
    assert!(
        written.contains("    m.insert(\"a\", 5);\n    m[\"a\"] = m[\"a\"] - 3;\n"),
        "{written}"
    );
    assert!(!written.contains("_if"), "{written}");
    // A long line takes a line for each statement and arm; what fits stays.
    let long = printing(
        "    let r: Result<i64, string> = Ok(3);\n    \
         match own r { Ok(a) => { if a == 0 { println(\"zero\"); return 1; } \
         println(string_format(\"{}\", 10 / a)); 0 }, \
         Err(e) => { println(string_format(\"failed: {}\", e)); 2 }, }",
    );
    let laid = semaprax::formatted(&long, path).unwrap();
    assert!(laid.lines().all(|line| line.len() <= 100), "{laid}");
    assert!(
        laid.contains(
            "\n    match r {\n        Ok(a) => { if a == 0 { println(\"zero\"); return 1; }"
        ),
        "{laid}"
    );
    assert_eq!(semaprax::formatted(&laid, path).unwrap(), laid);
    let plain = printing("    let mut n = 1;\n    n = n + 2 + 3;\n    n = 4 + n;\n    n");
    let kept = semaprax::formatted(&plain, path).unwrap();
    assert!(
        kept.contains("    n = n + 2 + 3;\n    n = 4 + n;\n"),
        "{kept}"
    );
}

/// `fmt` keeps a method, `a..=b`, a `match` arm without a value and an early
/// `return`.
#[test]
fn fmt_keeps_methods_ranges_and_returns() {
    let path = Path::new("printing.spx");
    let source = printing(
        "    let text = \"a,b,c\";\n    let parts: Vec<string> = text.split(\",\");\n    \
         let root = f64_sqrt(16.0);\n    let wide = 2.0;\n    let mut total = 0;\n    \
         let last = i64_from_usize(parts.len());\n    for n in 1..=last { total += n; }\n    \
         for n in 0..3 { total += n; }\n    let found: Option<i64> = Some(4);\n    \
         match found { Some(n) => { total += n; }, None => { total -= 1; }, }\n    \
         if text.starts_with(\"a\") && wide.sqrt() < root { println(parts.join(\"-\")); }\n    \
         total",
    );
    let explicit = round_trips(&source);
    for spelled in [
        "string_split(string_as_str(text), str\",\")",
        "for n in 1..last + 1 {",
        "Option::Some { value: n } => { total = total + n; 0 },",
        "string_starts_with(text, \"a\") && f64_sqrt(wide) < root",
    ] {
        assert!(explicit.contains(spelled), "{spelled}\n{explicit}");
    }
    let short = semaprax::formatted(&source, path).unwrap();
    // A method stands behind a name alone, and `0..3` has no other spelling.
    let body =
        "{\n    let text = \"a,b,c\";\n    let parts: Vec<string> = text.split(\",\");\n    \
        let root = f64_sqrt(16.0);\n    let wide = 2.0;\n    let mut total = 0;\n    \
        let last = parts.len() as i64;\n    for n in 1..=last {\n        total += n;\n    }\n    \
        for n in 0..3 {\n        total += n;\n    }\n    let found: Option<i64> = Some(4);\n    \
        match found { Some(n) => total += n, None => total -= 1, }\n    \
        if text.starts_with(\"a\") && wide.sqrt() < root { println(parts.join(\"-\")); }\n    \
        total\n}\n";
    assert!(short.ends_with(body), "{short}");
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
    // The `if` that holds the rest of a function goes back to `return`; the
    // `if` with two values stays.
    let early = printing(
        "    let n = 3;\n    if n == 0 { println(\"none\"); return 2; }\n    \
         let mut total = 0;\n    for k in 0..n { total += k; }\n    \
         if total > 9 { return 1; }\n    println(string_format(\"{}\", total));\n    \
         if total == 3 { 0 } else { 5 }",
    );
    let nested = round_trips(&early);
    assert!(nested.contains("if n == 0 { "), "{nested}");
    assert!(
        nested.contains("; 2 } else { let mut total = 0; for k in 0..n {"),
        "{nested}"
    );
    let written = semaprax::formatted(&early, path).unwrap();
    let body = "{\n    let n = 3;\n    if n == 0 { println(\"none\"); return 2; }\n    \
        let mut total = 0;\n    for k in 0..n {\n        total += k;\n    }\n    \
        if total > 9 { return 1; }\n    println(\"{total}\");\n    \
        if total == 3 { 0 } else { 5 }\n}\n";
    assert!(written.ends_with(body), "{written}");
    assert_eq!(semaprax::formatted(&written, path).unwrap(), written);
    assert_eq!(semaprax::formatted(&nested, path).unwrap(), written);
}

/// `fmt` keeps a text that is read, `parts[0]`, `n as f64`, `v.sort()`, and
/// the `let` of a `match` whose other arm returns.
#[test]
fn fmt_keeps_read_texts_and_bound_matches() {
    let path = Path::new("printing.spx");
    let body = "{\n    let text = \"3,4\\n5,x\";\n    let lines: Vec<string> = text.lines();\n    \
        let mut total = 0;\n    let mut longest = 0;\n    for line in lines {\n        \
        let parts: Vec<string> = line.split(\",\");\n        \
        if string_len(line) > longest { longest = string_len(line); }\n        \
        if line.contains(\"x\") { println(line); }\n        let mark = \",\";\n        \
        if line.contains(mark) { total += 1; }\n        \
        if let Some(n) = string_to_i64(parts[0]) { total += n; }\n    }\n    \
        let mut names: Vec<string> = [\"b\", \"a\"];\n    names.sort();\n    \
        println(names[0]);\n    \
        println(\"{:.1}\", total as f64 / names.len() as f64);\n    \
        total + longest\n}\n";
    let source = printing(
        body.strip_prefix("{\n")
            .unwrap()
            .strip_suffix("\n}\n")
            .unwrap(),
    );
    let explicit = round_trips(&source);
    for spelled in [
        "if str_len_bytes(line) > longest { longest = str_len_bytes(line); }",
        "if { let _if4 = \"x\"; str_contains(line, string_as_str(_if4)) } {",
        "string_to_i64(string_from_str(vec_str_at(parts, 0usize)))",
        "names = vec_sort_owned<string>(names);",
        "f64_from_i64(total) / f64_from_i64(i64_from_usize(vec_len<string>(names)))",
    ] {
        assert!(explicit.contains(spelled), "{spelled}\n{explicit}");
    }
    let short = semaprax::formatted(&source, path).unwrap();
    assert!(short.ends_with(body), "{short}");
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
    // The `match` that holds the rest of a function goes back to the `let`
    // of the name its arm binds.
    let bound = printing(
        "    let n = match string_to_i64(\"21\") { Some(n) => n, \
         None => { println(\"bad\"); return 2; }, };\n    \
         let m = match string_to_i64(\"2\") { Some(v) => v, None => { return 3; }, };\n    \
         println(string_format(\"{}\", n * m));\n    0",
    );
    let nested = round_trips(&bound);
    assert!(
        nested.contains(
            "match string_to_i64(\"21\") { Option::Some { value: n } => { \
             match string_to_i64(\"2\") { Option::Some { value: m } => { "
        ),
        "{nested}"
    );
    let written = semaprax::formatted(&bound, path).unwrap();
    let body = "{\n    let n = match string_to_i64(\"21\") { Some(n) => n, \
        None => { println(\"bad\"); return 2; }, };\n    \
        let m = match string_to_i64(\"2\") { Some(m) => m, None => { return 3; }, };\n    \
        println(\"{}\", n * m);\n    0\n}\n";
    assert!(written.ends_with(body), "{written}");
    assert_eq!(semaprax::formatted(&written, path).unwrap(), written);
    assert_eq!(semaprax::formatted(&nested, path).unwrap(), written);
}

/// `fmt` keeps the `match` that gives a variant, the `match` that assigns,
/// an arm that is one write, and breaks a long list at its elements.
#[test]
fn fmt_keeps_matches_and_breaks_lists() {
    let path = Path::new("printing.spx");
    let parse_text = "fn parse(text: string) -> Result<i64, string>\n{\n    \
        match string_to_i64(text) { Some(n) => Ok(n), None => Err(\"not a number: \" + text), }\n}\n";
    let declarations = format!(
        "@id(\"p.item\")\nrecord Item {{ @id(\"p.item.name\") name: string, \
         @id(\"p.item.price\") price: i64 }}\n@id(\"p.parse\")\n{parse_text}"
    );
    let body = "{\n    let items: Vec<Item> = [\n        Item { name: \"pen\", price: 3 },\n        \
        Item { name: \"book\", price: 12 },\n        Item { name: \"cup\", price: 7 },\n    ];\n    \
        let mut total = 0;\n    let mut bad = 0;\n    for borrow item in items {\n        \
        match string_to_i64(item.name) { Some(k) => total += k, None => bad += 1, }\n        \
        total += item.price;\n    }\n    let mut limit = 10;\n    \
        limit = match string_to_i64(\"7\") { Some(n) => n, None => { println(\"bad\"); return 2; }, };\n    \
        let shown: string = match own parse(\"x\") { Ok(m) => string_from_i64(m), Err(e) => e, };\n    \
        println(shown);\n    total + bad + limit\n}\n";
    let source = main_with(
        "process.stdout.write",
        &declarations,
        body.strip_prefix("{\n")
            .unwrap()
            .strip_suffix("\n}\n")
            .unwrap(),
    );
    let explicit = round_trips(&source);
    for spelled in [
        "let _if1 = string_to_i64(text);\n    let _if2 = match _if1 { \
         Option::Some { value: n } => 0, Option::None {} => 1, };\n    \
         if _if2 == 0 { Result<i64, string>::Ok { value: match _if1 {",
        "{ Option::Some { value: k } => { total = total + k; 0 }, \
         Option::None {} => { bad = bad + 1; 0 }, };",
        "match string_to_i64(\"7\") { Option::Some { value: n } => { limit = n; let shown: string",
        "vec_of<Item>(Item { name: \"pen\", price: 3 }, ",
    ] {
        assert!(explicit.contains(spelled), "{spelled}\n{explicit}");
    }
    let short = semaprax::formatted(&source, path).unwrap();
    assert!(short.contains(parse_text), "{short}");
    let inferred = body
        .replace("for borrow item", "for item")
        .replace("match own parse", "match parse");
    assert!(short.ends_with(&inferred), "{short}");
    assert!(!short.contains("_if"), "{short}");
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
}

/// A `match` over texts with an arm that leaves is the statement `if` that
/// its text with everything is read as, so `fmt` settles in one run. The `;`
/// after it, the end of a loop body and a later arm that leaves are the same.
#[test]
fn fmt_settles_a_text_match_that_leaves() {
    let path = Path::new("printing.spx");
    for (arms, end) in [
        (
            "\"stop\" => { break; }\n            \"go\" => { count += 1; }",
            "",
        ),
        (
            "\"go\" => { count += 1; }\n            \"stop\" => { continue; }",
            ";",
        ),
        (
            "\"stop\" => { return 3; }\n            \"go\" => { count += 1; }",
            "\n        count += 2;",
        ),
    ] {
        let source = printing(&format!(
            "    let words: Vec<string> = [\"go\", \"stay\", \"stop\", \"after\"];\n    \
             let mut count = 0;\n    for word in words {{\n        match word {{\n            \
             {arms}\n            _ => {{ count += 10; }}\n        }}{end}\n    }}\n    \
             println(\"{{count}}\");\n    count"
        ));
        assert!(errors(&source).is_empty(), "{source}");
        let explicit = round_trips(&source);
        assert!(explicit.contains("        if word == str\""), "{explicit}");
        assert!(!explicit.contains("} };"), "{explicit}");
        let short = semaprax::formatted(&source, path).unwrap();
        assert!(short.contains("        if word == \""), "{short}");
        assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
        assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
        assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
    }
}

/// Such a `match` as the last item of an `if` branch is the value that ends
/// the branch, and on a value that is not a name it stands in `if true { … }`
/// behind the binding of that value. Neither is `SPX-T312`.
#[test]
fn fmt_settles_a_text_match_in_a_branch_and_on_a_value() {
    let path = Path::new("printing.spx");
    let branch = "    let words: Vec<string> = [\"go\", \"stop\", \"after\"];\n    \
        let mut count = 0;\n    for word in words {\n        if count < 5 {\n            \
        match word { \"stop\" => { break; } _ => { count += 1; } }\n        }\n    }\n    \
        println(\"{count}\");\n    count";
    let value = "    let mut count = 0;\n    while count < 5 {\n        \
        match string_from_i64(count) { \"3\" => { break; } _ => { count += 1; } }\n    }\n    \
        println(\"{count}\");\n    count";
    for (body, spelled) in [
        (branch, "if count < 5 { if word == str\"stop\" { break; }"),
        (value, "if true { let _if"),
    ] {
        let source = printing(body);
        assert!(errors(&source).is_empty(), "{source}");
        let explicit = round_trips(&source);
        assert!(explicit.contains(spelled), "{explicit}");
        let short = semaprax::formatted(&source, path).unwrap();
        assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
        assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
        assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
    }
}

/// A `match` over texts that leaves, as an arm of another `match`: the
/// source is the program that its text with everything is read as.
#[test]
fn fmt_settles_a_text_match_that_is_an_arm() {
    let path = Path::new("printing.spx");
    let source = printing(
        "    let words: Vec<string> = [\"go\", \"stop\", \"after\"];\n    \
         let mut count = 0;\n    for word in words {\n        match count {\n            \
         0 => match word { \"stop\" => { break; } \"go\" => { count += 1; } \
         _ => { count += 10; } },\n            _ => { count += 100; }\n        }\n    }\n    \
         println(\"{count}\");\n    count",
    );
    assert!(errors(&source).is_empty(), "{source}");
    let explicit = round_trips(&source);
    assert!(
        explicit.contains("{ if word == str\"stop\" { break; } else {"),
        "{explicit}"
    );
    assert!(!explicit.contains("} };"), "{explicit}");
    let short = semaprax::formatted(&source, path).unwrap();
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
}

/// A pop with an early return in a branch can be written back as an
/// `if let`. A malformed branch must still leave the file untouched.
#[test]
fn fmt_round_trips_a_branch_pop_and_preserves_a_rejected_file() {
    let source = "fn evaluate(n: i64) -> Result<i64, string>\n{\n    \
        let mut stack: Vec<i64> = [4];\n    for token in 0..n {\n        \
        if token == 1 { let Some(b) = stack.pop() else { return Err(\"m\"); }; stack.push(b); }\n    \
        }\n    Ok(stack.len())\n}\n\nfn main()\n{\n    \
        match evaluate(3) { Ok(v) => println(\"{v}\"), Err(e) => println(\"{e}\"), }\n}\n";
    let path = Path::new("left.spx");
    let printed = semaprax::formatted(source, path).unwrap();
    assert!(
        printed.contains("if let Some(b) = stack.pop()"),
        "{printed}"
    );
    assert_eq!(semaprax::formatted(&printed, path).unwrap(), printed);
    // Formatting publishes the derived main identity on the first pass.
    let identified = source.replace("fn main()", "@id(\"left.main\")\nfn main()");
    assert_eq!(
        format::canonical(&parse(&printed, path).unwrap()),
        format::canonical(&parse(&identified, path).unwrap())
    );

    let malformed = source.replace("stack.push(b);", "stack.push(b;");
    let source = malformed.as_str();
    let refused = semaprax::formatted(source, path).unwrap_err();
    assert!(refused.code.starts_with("SPX-P"), "{refused}");
    let directory = crate::temp_dir::TempDir::new("fmt-not-read-back");
    let file = directory.join("left.spx");
    std::fs::write(&file, source).unwrap();
    for arguments in [&["fmt"][..], &["fmt", "--check"][..]] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(arguments)
            .arg(&file)
            .output()
            .unwrap();
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(!output.status.success(), "{arguments:?}");
        assert!(error.contains(refused.code), "{arguments:?}: {error}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), source);
    }
}

/// `fmt` keeps the loop over a value that is not a name.
#[test]
fn fmt_keeps_a_loop_over_a_value() {
    let path = Path::new("printing.spx");
    let body = "    let text = \"a b\";\n    let mut count = 0;\n    \
        for word in text.words() {\n        count += 1;\n    }\n    \
        for n in [4, 49, 1994] {\n        count += n;\n    }\n    println(\"{count}\");\n    count";
    let source = printing(body);
    let explicit = round_trips(&source);
    assert!(explicit.contains("    for word in _if"), "{explicit}");
    let short = semaprax::formatted(&source, path).unwrap();
    assert!(
        short.contains("    for word in string_words(text) {\n"),
        "{short}"
    );
    assert!(short.contains("    for n in [4, 49, 1994] {\n"), "{short}");
    assert!(!short.contains("_if"), "{short}");
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
}

/// `fmt` of a single file leaves out a `uses` that the parser derives, and
/// keeps the `permit` and a `uses` written in another order.
#[test]
fn fmt_leaves_out_a_derived_uses() {
    let path = Path::new("printing.spx");
    let file = |main: &str| {
        format!(
            "module test.p;\npermit {{ process.args.read }}\n@id(\"p.count\")\n\
             fn count() -> i64\n    uses {{ process.args.read }}\n{{\n    \
             i64_from_usize(args_len())\n}}\n@id(\"main\")\nfn main() -> i64\n    \
             uses {{ {main} }}\n{{\n    println(string_format(\"{{}}\", count()));\n    0\n}}\n"
        )
    };
    let source = file("process.args.read, process.stdout.write");
    let explicit = round_trips(&source);
    assert!(
        explicit.contains("    uses { process.args.read }\n{"),
        "{explicit}"
    );
    assert!(
        explicit.contains("    uses { process.args.read, process.stdout.write }\n{"),
        "{explicit}"
    );
    let short = semaprax::formatted(&source, path).unwrap();
    assert!(
        short.contains("\npermit { process.args.read, process.stdout.write }\n"),
        "{short}"
    );
    assert!(!short.contains("uses {"), "{short}");
    assert!(short.contains("fn count() -> i64\n{\n"), "{short}");
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
    // A `uses` in another order than the derived one is another text, and stays.
    let other = file("process.stdout.write, process.args.read");
    let kept = semaprax::formatted(&other, path).unwrap();
    assert!(
        kept.contains("fn main() -> i64\n    uses { process.stdout.write, process.args.read }\n{"),
        "{kept}"
    );
    assert!(kept.contains("fn count() -> i64\n{\n"), "{kept}");
}

/// `fmt` keeps the fields of `string_format` and `string_from_f64`.
#[test]
fn fmt_keeps_format_fields() {
    let path = Path::new("printing.spx");
    let source = printing(
        "    let pi = 3.14159;\n    let n = 42;\n    \
         let line: string = string_format(\"{:.2}|{:>6}|{:05}|{}\", 19.987, n, 7, n);\n    \
         println(line);\n    \
         println(string_format(\"{:<8}|{:.3}\", \"left\", pi) + string_from_f64(pi));\n    0",
    );
    let explicit = round_trips(&source);
    assert!(
        explicit.contains("f64_fixed_text(pi, 1000.0)"),
        "{explicit}"
    );
    let short = semaprax::formatted(&source, path).unwrap();
    for kept in [
        "string_format(\"{:.2}|{:>6}|{:05}|{}\", 19.987, n, 7, n)",
        "string_format(\"{:<8}|{:.3}\", \"left\", pi)",
        "string_from_f64(pi)",
    ] {
        assert!(short.contains(kept), "{kept}\n{short}");
    }
    assert!(!short.contains("f64_fixed_text"), "{short}");
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
}

/// A width with a precision, and a field without either, are kept as written.
/// Six decimals are written as such: a field without them prints the shortest text.
#[test]
fn fmt_keeps_a_width_with_a_precision() {
    let path = Path::new("printing.spx");
    for (written, kept, other) in [
        (
            "string_format(\"{:>8.2}|{:<8.0}|{:08.3}\", pi, pi, pi)",
            "println(\"{pi:>8.2}|{pi:<8.0}|{pi:08.3}\")",
            "",
        ),
        (
            "string_format(\"{}|{:>12}|{:.2}\", pi, pi, pi)",
            "println(\"{pi}|{pi:>12}|{pi:.2}\")",
            "",
        ),
        (
            "string_format(\"{:.6}|{:>12.6}\", item.price, item.price)",
            "println(\"{item.price:.6}|{item.price:>12.6}\")",
            "item",
        ),
    ] {
        let bind = if other.is_empty() {
            "    let pi = 3.14159;\n"
        } else {
            "    let item = Item { price: 2.0 };\n"
        };
        let source = printing(&format!("{bind}    println({written});\n    0")).replacen(
            "@id(",
            "@id(\"p.item\")\nrecord Item {\n    @id(\"p.item.price\")\n    price: f64,\n}\n\n@id(",
            1,
        );
        let explicit = round_trips(&source);
        let short = semaprax::formatted(&source, path).unwrap();
        assert!(short.contains(kept), "{kept}\n{short}");
        assert!(!short.contains("f64_fixed_text"), "{short}");
        assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
        assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
    }
}

/// One write per path keeps the write that cannot fail.
#[test]
fn single_writes_are_unchanged() {
    let source = printing(
        "    let n = 1;\n    if n == 1 { println(\"a\"); } else { println(\"b\"); }\n    0",
    );
    assert!(errors(&source).is_empty(), "{:?}", errors(&source));
    let canonical = round_trips(&source);
    assert_eq!(canonical.matches("stdout_write(").count(), 2);
    assert!(!canonical.contains("stdout_append("), "{canonical}");
    prints(&source, 0, "a\n");
}

/// Stdout and stderr share the budget, and stderr repeats as stdout does.
#[test]
fn repeated_error_output_is_admitted() {
    let source = main_with(
        "process.stderr.write, process.stdout.write",
        "",
        "    let note = \"e\";\n    let bytes = str_as_bytes(string_as_str(note));\n    for i in 0..2 {\n        let count = stderr_write(bytes);\n        println(string_from_i64(i));\n    }\n    0",
    );
    round_trips(&source);
    for native in engines() {
        let (code, stdout, stderr) = run(&source, native);
        assert_eq!(
            (code, stdout.as_str(), stderr.as_str()),
            (Some(0), "0\n1\n", "ee"),
            "native={native}"
        );
    }
}

/// One line on each channel is a path that writes twice, as two lines on one
/// channel are (#3018; it was `SPX-T269` while each line alone worked).
#[test]
fn a_line_on_each_channel_is_admitted() {
    let source = main_with(
        "process.stderr.write, process.stdout.write",
        "",
        "    eprintln(\"warn\");\n    println(\"out\");\n    0",
    );
    assert!(
        errors(&source).is_empty(),
        "{:?}",
        errors(&source).first().map(|item| item.code)
    );
    for native in engines() {
        let (code, stdout, stderr) = run(&source, native);
        assert_eq!(
            (code, stdout.as_str(), stderr.as_str()),
            (Some(0), "out\n", "warn\n"),
            "native={native}"
        );
    }
}

const OVER_BUDGET: &str = "semaprax.command-output.v1";

/// Each line is published when it is written: a later failure keeps the earlier
/// ones, and so does the write that exceeds the budget (#3039).
#[test]
fn a_failed_run_keeps_the_lines_before_the_failure() {
    fails(
        &printing("    println(\"first\");\n    let zero = 0;\n    let bad = 1 / zero;\n    println(\"second\");\n    0"),
        "first\n",
        "semaprax.arithmetic.v1",
        "checked arithmetic failure",
    );
    let lines = |count: usize| {
        printing(&format!(
            "    let line = \"{}\";\n    for i in 0..{count} {{\n        println(line);\n    }}\n    0",
            "x".repeat(1023)
        ))
    };
    let full = format!("{}\n", "x".repeat(1023)).repeat(64);
    assert_eq!(full.len(), 65_536);
    prints(&lines(64), 0, &full);
    // The budget of a single file is its own 16 MiB (#3036): one line more
    // than fits. NOT RUN where it was written.
    assert_eq!(semaprax::source_command::OUTPUT_BYTES, 16_384 * 1024);
    let most = full.repeat(256);
    fails(&lines(16_385), &most, OVER_BUDGET, OVER_BUDGET);
    let (_, _, stderr) = run(&lines(16_385), false);
    assert!(stderr.contains("at most 16777216 bytes"), "{stderr}");
}

pub(super) const HELPERS: &str = r#"@id("p.each")
fn each(item: borrow str)
    uses { process.stdout.write }
{
    show(string_from_str(item));
}

@id("p.show")
fn show(text: string)
    uses { process.stdout.write }
{
    println("<" + text + ">");
}

@id("p.pair")
fn pair(value: i64) -> i64
    uses { process.stdout.write }
{
    show(string_from_i64(value));
    show("-");
    value * 2
}

"#;

/// A loop body may call functions that print, directly and through another
/// function. Every write shares the run's budget and keeps program order.
#[test]
fn a_loop_may_call_functions_that_print() {
    let body = r#"    let mut items = vec_with_capacity<string>(2usize);
    items = vec_push<string>(items, "a");
    items = vec_push<string>(items, "b");
    for item in items {
        each(item);
    }
    let mut total = 0;
    for i in 0..2 {
        total += pair(i);
        show("next");
    }
    let mut left = 2;
    while left > 0 {
        if left == 1 { show("last"); }
        left -= 1;
    }
    total"#;
    let source = main_with("process.stdout.write", HELPERS, body);
    assert!(errors(&source).is_empty(), "{:?}", errors(&source));
    let lines = "<a>\n<b>\n<0>\n<->\n<next>\n<1>\n<->\n<next>\n<last>\n";
    prints(&source, 2, lines);
    let canonical = round_trips(&source);
    assert!(!canonical.contains("stdout_write("), "{canonical}");
    prints(&canonical, 2, lines);

    // Both channels, in a program whose status is `main`'s value.
    let note = "@id(\"p.note\")\nfn note(n: i64) -> i64\n    uses { process.stderr.write, process.stdout.write }\n{\n    let text = string_from_i64(n);\n    let count = stderr_write(str_as_bytes(string_as_str(text)));\n    println(\"out\");\n    n\n}\n";
    let source = main_with(
        "process.stderr.write, process.stdout.write",
        note,
        "    let mut sum = 0;\n    for i in 1..3 { sum += note(i); }\n    sum",
    );
    for native in engines() {
        let (code, stdout, stderr) = run(&source, native);
        assert_eq!(
            (code, stdout.as_str(), stderr.as_str()),
            (Some(3), "out\nout\n", "12"),
            "native={native}"
        );
    }
}

/// `show(text: string)` takes its own text and a loop item is a view: the call
/// copies it (#3032), as the written copy does. `borrow str` copies nothing. In
/// a contract the refusal names both ways to write it.
#[test]
fn a_view_passed_as_a_string_is_copied() {
    let source = |parameter: &str, argument: &str| {
        let helper = format!("@id(\"p.show\")\nfn show(text: {parameter})\n    uses {{ process.stdout.write }}\n{{\n    println(text);\n}}\n\n");
        let body = format!("    let items: Vec<string> = vec_of<string>(\"a\", \"b\");\n    for x in items {{ show({argument}); }}\n    0");
        main_with("process.stdout.write", &helper, &body)
    };
    prints(&source("string", "x"), 0, "a\nb\n");
    let found = errors("module test.p;\n@id(\"p.size\")\nfn size(text: string) -> i64\n{\n    string_len(text)\n}\n@id(\"p.f\")\nfn f(x: borrow str) -> i64\n    requires size(x) > 0\n{\n    1\n}\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "SPX-T205");
    let help = found[0].help.as_deref().unwrap();
    for repair in ["`borrow str`", "`string_from_str(x)`"] {
        assert!(help.contains(repair), "{help}");
    }
    prints(&source("borrow str", "x"), 0, "a\nb\n");
    prints(&source("string", "string_from_str(x)"), 0, "a\nb\n");
}

/// A method that prints shares the budget and the order like a function.
#[test]
fn a_loop_may_call_a_method_that_prints() {
    let class = "@id(\"p.pen\")\nclass Pen {\n    @id(\"p.pen.mark\")\n    mark: i64,\n\n    @id(\"p.pen.put\")\n    fn put(self: Pen, n: i64) -> i64\n        uses { process.stdout.write }\n    {\n        println(string_from_i64(self.mark + n));\n        n\n    }\n}\n\n";
    let source = main_with(
        "process.stdout.write",
        class,
        "    let pen = Pen { mark: 10 };\n    let mut sum = 0;\n    for i in 1..4 { sum += pen.put(i); }\n    sum",
    );
    assert!(errors(&source).is_empty(), "{:?}", errors(&source));
    prints(&source, 6, "11\n12\n13\n");
    assert!(round_trips(&source).contains("stdout_append("));
}

/// The budget counts what functions called from a loop write, and a failure
/// inside or after them keeps what they wrote.
#[test]
fn functions_called_from_a_loop_share_the_budget() {
    let line = "x".repeat(1021);
    let lines = |count: usize| {
        let body = format!("    for i in 0..{count} {{\n        show(\"{line}\");\n    }}\n    0");
        main_with("process.stdout.write", HELPERS, &body)
    };
    let full = format!("<{line}>\n").repeat(64);
    assert_eq!(full.len(), 65_536);
    prints(&lines(64), 0, &full);
    fails(&lines(16_385), &full.repeat(256), OVER_BUDGET, OVER_BUDGET);
    fails(
        &main_with(
            "process.stdout.write",
            HELPERS,
            "    let mut total = 0;\n    for i in 0..3 {\n        total += pair(i);\n        total += 1 / (1 - i);\n    }\n    total",
        ),
        "<0>\n<->\n<1>\n<->\n",
        "semaprax.arithmetic.v1",
        "checked arithmetic failure",
    );
}

/// One text over the budget fails like repeated ones, on every engine.
#[test]
fn one_text_over_the_budget_is_the_same_failure() {
    let text = |count: usize| {
        format!(
            "    let mut text = \"\";\n    for i in 0..{count} {{ text += \"{}\"; }}\n",
            "x".repeat(1024)
        )
    };
    let write = "    let written = stdout_write(str_as_bytes(string_as_str(text)));\n    0";
    let exact = printing(&format!("{}{write}", text(64)));
    assert!(round_trips(&exact).contains("stdout_write("));
    prints(&exact, 0, &"x".repeat(65_536));
    // A text holds at most the 16 MiB that one run may write, so one text is
    // over the budget only after another byte (#3036).
    fails(
        &printing(&format!(
            "{}    print(\"y\");\n    print(text);\n    0",
            text(16_384)
        )),
        "y",
        OVER_BUDGET,
        OVER_BUDGET,
    );
    let command = main_with(
        "process.args.read, process.stderr.write",
        "",
        &format!(
            "{}    eprint(\"y\");\n    eprint(text);\n    0",
            text(16_384)
        ),
    );
    for native in engines() {
        let (code, stdout, stderr) = run(&command, native);
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "{native}");
        assert!(stderr.contains(OVER_BUDGET) && !stderr.contains("xx"));
    }
}

/// Conditions, repeated writes of a program that does not print and mixed explicit
/// operations stay refused, and the help names a form that compiles.
#[test]
fn unsupported_repetition_stays_refused_with_a_way_out() {
    // `main` does not print, so the write stays the one that cannot repeat.
    let single = "module test.p;\npermit { process.stdout.write }\n@id(\"p.say\")\nfn say(n: i64) -> i64\n    uses { process.stdout.write }\n{\n    println(\"x\");\n    n\n}\n@id(\"p.all\")\nfn all() -> i64\n    uses { process.stdout.write }\n{\n    let mut n = 0;\n    for i in 0..3 { n += say(i); }\n    n\n}\n@id(\"main\")\nfn main() -> i64 { 0 }\n";
    let found = errors(single);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "SPX-T269");
    assert!(found[0]
        .help
        .as_deref()
        .unwrap()
        .contains("whose `main` prints"));

    let condition = main_with(
        "process.stdout.write",
        "@id(\"p.more\")\nfn more(n: i64) -> bool\n    uses { process.stdout.write }\n{\n    println(\"more\");\n    n < 2\n}\n",
        "    let mut n = 0;\n    while more(n) { n += 1; }\n    n",
    );
    let found = errors(&condition);
    assert!(
        found.iter().any(|item| item.code == "SPX-T269"),
        "{found:?}"
    );

    // `main` does not print, so the recursive write is one that cannot repeat.
    let cycle = "module test.p;\npermit { process.stdout.write }\n@id(\"p.down\")\nfn down(n: i64) -> i64\n    uses { process.stdout.write }\n{\n    println(string_from_i64(n));\n    if n == 0 { 0 } else { down(n - 1) }\n}\n@id(\"main\")\nfn main() -> i64 { 0 }\n";
    let found = errors(cycle);
    assert_eq!(found[0].code, "SPX-T269");
    let help = found[0].help.as_deref().unwrap();
    assert!(help.contains("whose `main` prints"), "{help}");

    let mixed = printing("    let text = \"x\";\n    let bytes = str_as_bytes(string_as_str(text));\n    let a = stdout_write(bytes);\n    let b = stdout_append(bytes);\n    0");
    let found = errors(&mixed);
    assert_eq!(found[0].code, "SPX-T269");
    let help = found[0].help.as_deref().unwrap();
    assert!(help.contains("`stdout_append`"), "{help}");
}
