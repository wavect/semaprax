//! Help lines whose forms verify as printed, and helps shown once.

use super::{diagnostics, help, only};

/// Every form the method table prints, written as the help prints it, in three
/// files that verify and run on the interpreter and natively (checked on the
/// merged binary, 2026-12-23). A form that stops verifying fails here before
/// a help line can recommend it.
#[test]
fn every_form_of_the_method_table_verifies_as_printed() {
    const VECTORS: &str = "module audit.vec;\n@id(\"audit.item\")\nrecord Item {\n    @id(\"audit.item.price\")\n    price: i64,\n    @id(\"audit.item.qty\")\n    qty: i64,\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let mut items: Vec<Item> = [Item { price: 2, qty: 1 }, Item { price: 9, qty: 2 }];\n    items = vec_sort_by<Item>(items, \"price:desc,qty:asc\");\n    let mut first = 0;\n    for item in items {\n        if first == 0 { first = item.price; }\n    }\n    let mut v: Vec<i64> = vec_with_capacity<i64>(8usize);\n    v = vec_push<i64>(v, 3);\n    v = vec_push<i64>(v, 1);\n    v = vec_sort<i64>(v);\n    let wanted = 3;\n    let mut found = false;\n    for x in v { if x == wanted { found = true; } }\n    let mut total = 0;\n    for i in 0usize..vec_len<i64>(v) { total += v[i]; }\n    if found { first + total } else { 0 }\n}\n";
    const MAPS: &str = "module audit.map;\n@id(\"audit.total\")\nfn total(m: borrow Map<string, i64>) -> i64\n{\n    let mut sum = 0;\n    for (k, v) in m { sum += v; }\n    sum\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let mut m: Map<string, i64> = map_new(8usize);\n    let mut sum = 0;\n    for (k, v) in m { sum += v; }\n    let key = \"a\";\n    let value = 4;\n    let fallback = 0;\n    let n = 2;\n    m[key] = value;\n    m = map_set(m, key, value);\n    m = map_add(m, key, n);\n    let has = map_has(m, key);\n    let got = m[key];\n    let other = map_get_or(m, \"zz\", fallback);\n    let mut i = 0usize;\n    let mut again = 0;\n    while i < map_len(m) {\n        let name = map_key_at(m, i);\n        again += map_value_at(m, i);\n        i += 1usize;\n    }\n    if has { got + other + again + sum + total(m) + i64_from_usize(map_len(m)) } else { 0 }\n}\n";
    const TEXT: &str = "module audit.text;\n@id(\"audit.same\")\nfn same(name: string, view: borrow str) -> bool\n{\n    string_as_str(name) == view\n}\n@id(\"audit.same_owned\")\nfn same_owned(name: string, view: borrow str) -> bool\n{\n    name == string_from_str(view)\n}\n@id(\"audit.early\")\nfn early(n: i64) -> i64\n{\n    if n > 0 {\n        return 42;\n    }\n    1\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let flags: Vec<bool> = [true, false];\n    let letters: Vec<char> = ['a', 'b'];\n    let items: Vec<string> = [\"a\", \"b\"];\n    let text = \"x,yy\\nzzz\";\n    let sep = \",\";\n    let mut parts = 0;\n    let split = string_split(text, sep);\n    for part in split { parts += string_len(part); }\n    let fields = string_split(text, \" \");\n    for field in fields { if string_len(field) > 0 { parts += string_len(field); } }\n    let rows = string_lines(text);\n    for row in rows { parts += string_len(row); }\n    let count = 2;\n    let width = 6;\n    let fill = \" \";\n    let fallback = 0;\n    parts += string_len(string_repeat(text, count));\n    parts += string_len(string_pad_left(text, width, fill)) + string_len(string_pad_right(text, width, fill));\n    parts += match string_to_i64(text) { Some(n) => n, None => fallback, };\n    parts += string_len(string_join(items, sep));\n    if same(\"k\", \"k\") && !same_owned(\"k\", \"q\") && flags[0] && letters[1] == 'b' {\n        parts + early(1) + i64_from_usize(vec_len<string>(items))\n    } else {\n        0\n    }\n}\n";
    // The forms this file adds need a program of their own.
    const LOOPS: &str = "module audit.loops;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let v: Vec<i64> = [3, 1];\n    let mut m: Map<string, i64> = map_new(8usize);\n    let key = \"a\";\n    m[key] = 2;\n    let mut n = 0;\n    for (i, x) in v.enumerate() { n += x * i64_from_usize(i); }\n    for x in v.rev() { n = n * 10 + x; }\n    for k in m.keys() { n += string_len(k); }\n    for x in m.values() { n += x; }\n    if m.contains_key(key) { n += 1; }\n    let got: Option<i64> = m.get(key);\n    if let Some(x) = got { n += x; }\n    m.remove(key);\n    let mut fresh: Map<string, i64> = map_new(8usize);\n    fresh[key] = n;\n    fresh[key]\n}\n";
    for source in [VECTORS, MAPS, TEXT, LOOPS] {
        let found = diagnostics(source);
        assert!(found.is_empty(), "{found:?}\n{source}");
    }
}

/// `return;` where a value is due reads as a value named `return`.
#[test]
fn a_return_without_its_value_names_the_form() {
    let refusal = only(
        "module habit.bare;\n@id(\"habit.f\")\nfn f(n: i64) -> i64\n{\n    if n > 0 {\n        return;\n    }\n    1\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    f(1)\n}\n",
        "SPX-T202",
    );
    assert!(help(&refusal).contains("`return 42;`"), "{refusal}");
}

/// A refused argument of `println` is the one row; the call is not also
/// reported as an unknown function.
#[test]
fn a_refused_println_argument_is_reported_once() {
    let found = diagnostics(
        "module habit.once;\npermit { process.stdout.write }\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    println(\"n=\" + 5);\n    0\n}\n",
    );
    let codes: Vec<&str> = found.iter().map(|row| row.code).collect();
    assert_eq!(codes, ["SPX-T250"], "{found:?}");
}

/// An arity refusal shows the signature it was measured against.
#[test]
fn an_arity_refusal_shows_the_signature() {
    let builtin = only(
        "module habit.arity;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let x = f64_from_i64(1, 2);\n    0\n}\n",
        "SPX-T204",
    );
    assert!(
        help(&builtin).contains("built-in f64_from_i64(value: i64) -> f64"),
        "{builtin}"
    );
    let declared = only(
        "module habit.arity;\n@id(\"habit.twice\")\nfn twice(n: i64) -> i64\n{\n    n * 2\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    twice(1, 2)\n}\n",
        "SPX-T204",
    );
    assert!(
        help(&declared).contains("function twice(n: i64) -> i64"),
        "{declared}"
    );
}

/// The record form the `struct` help prints carries its own `@id`, so the
/// form verifies without a warning.
#[test]
fn the_struct_help_form_is_clean() {
    let found = diagnostics(
        "module habit.clean;\n@id(\"a.point\") record Point { @id(\"a.point.x\") x: i64, }\n@id(\"app.main\")\nfn main() -> i64\n{\n    let p = Point { x: 3 };\n    p.x\n}\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

/// The example of the `SPX-T258` help, as printed.
#[test]
fn the_aggregate_arm_help_example_verifies_as_printed() {
    let found = diagnostics(
        "module habit.arms;\n@id(\"a.make\")\nfn make(o: Option<i64>) -> Result<i64, string>\n{\n    let ok = match o { Some(_) => true, None => false, };\n    let n = match o { Some(n) => n, None => 0, };\n    if ok { Ok(n) } else { Err(\"bad\") }\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let o: Option<i64> = Some(4);\n    match make(o) { Ok(v) => v, Err(e) => 1, }\n}\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

/// A vector parameter written without a mode has the one its body needs.
#[test]
fn a_data_parameter_without_a_mode_is_borrowed_when_only_read() {
    let written = diagnostics(
        r#"module habit.modes;
@id("a.total")
fn total(xs: Vec<i64>) -> i64
{
    let mut t = 0;
    for x in xs { t += x; }
    t
}
@id("app.main")
fn main() -> i64
{
    let xs: Vec<i64> = [1, 2, 3];
    total(xs) + total(xs)
}
"#,
    );
    assert!(written.is_empty(), "{written:?}");
}

/// A list of a variant of Copy scalars verifies (#3055). A variant that owns
/// a text is refused with the form that a list does store, which verifies as
/// written, and a sort of a list of cases is refused with what it has.
#[test]
fn a_list_of_variants_names_what_a_list_stores() {
    let declarations = "module habit.shapes;\n@id(\"s.shape\")\nvariant Shape {\n    @id(\"s.circle\")\n    Circle { @id(\"s.r\") r: i64, },\n    @id(\"s.square\")\n    Square { @id(\"s.side\") side: i64, },\n}\n@id(\"s.named\")\nvariant Named {\n    @id(\"s.plain\")\n    Plain { @id(\"s.n\") n: i64, },\n    @id(\"s.called\")\n    Called { @id(\"s.label\") label: string, },\n}\n@id(\"s.row\")\nrecord ShapeRow { @id(\"s.kind\") kind: i64, @id(\"s.size\") size: i64, }\n";
    let stored = diagnostics(&format!(
        "{declarations}@id(\"app.main\")\nfn main() -> i64\n{{\n    let shapes: Vec<Shape> = [Shape::Circle {{ r: 1 }}, Shape::Square {{ side: 2 }}];\n    0\n}}\n"
    ));
    assert!(stored.is_empty(), "{stored:?}");
    let refused = diagnostics(&format!(
        "{declarations}@id(\"app.main\")\nfn main() -> i64\n{{\n    let names: Vec<Named> = [Named::Plain {{ n: 1 }}];\n    0\n}}\n"
    ));
    let first = refused
        .iter()
        .find(|diagnostic| diagnostic.code == "SPX-T281")
        .unwrap_or_else(|| panic!("{refused:?}"));
    assert_eq!(
        help(first),
        "a vector stores a variant whose cases carry only Copy scalars, at most 7 values over all cases; `Named` is outside that shape: store a record with a number for the case and the values of the cases, `record NamedRow { kind: i64, size: i64 }`, and choose with `match row.kind { 0 => …, _ => … }`"
    );
    let sorted = diagnostics(&format!(
        "{declarations}@id(\"app.main\")\nfn main() -> i64\n{{\n    let mut shapes: Vec<Shape> = [Shape::Circle {{ r: 1 }}];\n    shapes = vec_sort<Shape>(shapes);\n    0\n}}\n"
    ));
    let first = sorted
        .iter()
        .find(|diagnostic| diagnostic.code == "SPX-T281")
        .unwrap_or_else(|| panic!("{sorted:?}"));
    assert!(
        help(first).starts_with("a vector of the variant `Shape` is made, grown, read and written"),
        "{}",
        help(first)
    );
    let written = diagnostics(&format!(
        "{declarations}@id(\"app.main\")\nfn main() -> i64\n{{\n    let shapes: Vec<ShapeRow> = [ShapeRow {{ kind: 0, size: 1 }}, ShapeRow {{ kind: 1, size: 2 }}];\n    let mut total = 0;\n    for row in shapes {{ total += match row.kind {{ 0 => row.size, _ => row.size * row.size, }}; }}\n    total\n}}\n"
    ));
    assert!(written.is_empty(), "{written:?}");
}

/// A plain text with `{name}` for a name of its function prints the braces.
/// `check` says so with a warning and the template to write; a template, a
/// text that is no field and a name that is not there stay silent.
#[test]
fn a_plain_text_with_a_braced_name_warns_with_the_template() {
    let file = |helper: &str, body: &str| {
        format!(
            "module habit.braces;\n@id(\"b.parity\")\nfn parity(n: i64) -> Result<i64, string>\n{{\n    {helper}\n}}\n@id(\"app.main\")\nfn main() -> i64\n    uses {{ process.stdout.write }}\n{{\n    let n = 3;\n    let p = match parity(n) {{ Ok(v) => v, Err(e) => string_len(e), }};\n{body}\n    p\n}}\n"
        )
    };
    let even = "if n % 2 == 0 { Ok(n) } else { Err(\"odd {n}\") }";
    let found = diagnostics(&file(even, "    let s = \"v={n}\";\n    println(s);"));
    let lines: Vec<_> = found
        .iter()
        .map(|item| (item.code, item.severity.is_error(), item.span.unwrap().line))
        .collect();
    assert_eq!(
        lines,
        [("SPX-S115", false, 5), ("SPX-S115", false, 13)],
        "{found:?}"
    );
    assert_eq!(
        found[0].message,
        "this text prints `{n}` as written, not the value of `n`"
    );
    assert!(
        help(&found[0]).contains("write `f\"… {n} …\"` for the value of `n`"),
        "{}",
        help(&found[0])
    );
    // The form of the help, and every text that is no mistake.
    let written = "if n % 2 == 0 { Ok(n) } else { Err(string_format(\"odd {n}\")) }";
    for body in [
        "    let s = string_format(\"v={n}\");\n    println(s);",
        "    println(\"v={n}\");",
        "    let s = string_format(\"v={{n}}\");\n    println(s);",
        "    let s = \"{\\\"n\\\": 1}\";\n    println(s);",
        "    let s = \"{missing} {} {n }\";\n    println(s);",
    ] {
        let found = diagnostics(&file(written, body));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

fn main_of(body: &str) -> String {
    format!(
        "module habit.forms;\n@id(\"habit.mk\")\nfn mk() -> Vec<i64>\n{{\n    [1, 2]\n}}\n\
         @id(\"app.main\")\nfn main() -> i64\n{{\n{body}\n}}\n"
    )
}

/// The refusal of a `for` says what a `for` runs over today and the form to
/// write, and is not repeated for a value that was itself refused.
#[test]
fn a_for_over_a_value_without_a_name_names_the_form() {
    // A call in braces is a vector like any other; so are these forms.
    let call = main_of("    let mut t = 0;\n    for x in { mk() } { t += x; }\n    t");
    assert!(diagnostics(&call).is_empty(), "{:?}", diagnostics(&call));
    let fixed = main_of(
        "    let mut t = 0;\n    let n = 3;\n    for i in 0..n { t += i; }\n    \
         let items: Vec<i64> = mk();\n    for x in items { t += x; }\n    t",
    );
    assert!(diagnostics(&fixed).is_empty(), "{:?}", diagnostics(&fixed));
    let count = only(
        &main_of("    let n = 5;\n    let mut t = 0;\n    for x in n { t += 1; }\n    t"),
        "SPX-T284",
    );
    assert!(help(&count).contains("`for i in 0..n { … }`"), "{count}");
    // An unknown function in the place of the vector is the one refusal.
    let unknown = diagnostics(&main_of(
        "    let mut t = 0;\n    for x in map_keys(t) { t += 1; }\n    t",
    ));
    assert!(
        unknown.iter().any(|row| row.code == "SPX-T203"),
        "{unknown:?}"
    );
    assert!(
        unknown.iter().all(|row| row.code != "SPX-T284"),
        "{unknown:?}"
    );
}

/// A method that a scalar does not have is refused by its name, and an
/// operator that the text spelling wrote around it is not refused beside it.
#[test]
fn an_unknown_method_of_a_scalar_is_refused_once_by_its_name() {
    let source = main_of(
        "    let two: f64 = 2.0;\n    let text = string_format(\"{:.1}\", two.cuberoot());\n    \
         string_len(text)",
    );
    let found = diagnostics(&source);
    let method = only(&source, "SPX-T203");
    assert_eq!(method.message, "`f64` has no method `cuberoot`");
    assert!(
        !help(&method).contains("scalars have no methods"),
        "{method}"
    );
    assert!(found.iter().all(|row| row.code != "SPX-T208"), "{found:?}");
    // The methods that scalars have stay accepted.
    let known = main_of(
        "    let one: f64 = 1.0;\n    let c = 'a';\n    if c.is_digit() { 0 } else { \
         string_len(string_from_f64(one.exp())) }",
    );
    assert!(diagnostics(&known).is_empty(), "{:?}", diagnostics(&known));
}

/// A missing effect beside an output effect that the parser wrote names the
/// set to write, not a line to replace that the file may not have.
#[test]
fn a_missing_effect_beside_an_implied_one_names_the_set_to_write() {
    let refusal = only(
        &main_of("    println(\"x\");\n    i64_from_usize(args_len())"),
        "SPX-E102",
    );
    let shown = help(&refusal);
    assert!(
        shown.contains("write `uses { process.args.read, process.stdout.write }` between"),
        "{refusal}"
    );
    assert!(
        shown.contains("write `permit { process.args.read, process.stdout.write }` below"),
        "{refusal}"
    );
    assert!(!shown.contains("replace `"), "{refusal}");
}

/// An `i64` against a length or an index had no help; the conversions are
/// named with the name that needs one. The parser converts a type it knows; the
/// field of a record is not one.
#[test]
fn an_i64_against_a_usize_names_the_conversions() {
    let program = |test: &str| {
        main_of(&format!(
            "    let cut = Cut {{ field: 2 }};\n    let field = cut.field;\n    \
             let parts: Vec<string> = [\"a\"];\n    \
             if {test} <= parts.len() {{ 1 }} else {{ 0 }}"
        ))
        .replace(
            "@id(\"habit.mk\")",
            "@id(\"habit.cut\")\nrecord Cut {\n    @id(\"habit.cut.field\")\n    field: i64,\n}\n\
             @id(\"habit.mk\")",
        )
    };
    // The count is compared as an `i64`, and the written conversion stays.
    for test in ["field", "usize_from_i64(field)"] {
        let found = diagnostics(&program(test));
        assert!(found.is_empty(), "{test}: {found:?}");
    }
}

/// An exit inside an operand names the `let` that admits it, and the form
/// verifies.
#[test]
fn an_exit_inside_an_assigned_value_names_the_let_form() {
    let source = main_of(
        "    let mut limit = 10;\n    let text = \"7\";\n    limit = 1 + match string_to_i64(text) \
         { Some(n) => n, None => { eprintln(\"bad\"); return 2; }, };\n    limit",
    );
    let error = semaprax::parse(&source, std::path::Path::new("forms.spx")).unwrap_err();
    assert_eq!(error.code, "SPX-P106");
    let shown = error.help.as_deref().unwrap_or("");
    assert!(shown.contains("`let parsed = match"), "{shown}");
    let fixed = main_of(
        "    let mut limit = 10;\n    let text = \"7\";\n    let parsed = match \
         string_to_i64(text) { Some(n) => n, None => { eprintln(\"bad\"); return 2; }, };\n    \
         limit = parsed;\n    limit",
    );
    assert!(diagnostics(&fixed).is_empty(), "{:?}", diagnostics(&fixed));
}

/// A text that a call took and that a later statement replaces: the earlier
/// use passes a copy, so the assignment has a text to release. It was
/// `SPX-O101` "String replacement starts with an unavailable owner". A name
/// of a built-in text is copied for this only; a later read keeps `SPX-O101`.
#[test]
fn a_replaced_text_that_was_taken_names_where_it_was_passed() {
    for (first, value) in [("string_from_i64(0)", "2"), ("\"\"", "1")] {
        let source = main_of(&format!(
            "    let mut previous = {first};\n    let line: string = \"a\";\n    \
             let shown = string_len(string_format(\"{{}}\", previous));\n    previous = line;\n    \
             shown + string_len(previous)"
        ));
        assert!(
            diagnostics(&source).is_empty(),
            "{:?}",
            diagnostics(&source)
        );
        let output = crate::probes::run_cli(&source, "replaced-text", false);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            value,
            "{source}"
        );
    }
    let read = main_of(
        "    let mut previous = string_from_i64(0);\n    let line: string = \"a\";\n    \
         let shown = string_len(string_format(\"{}\", previous));\n    \
         let kept = string_len(previous);\n    previous = line;\n    \
         shown + kept + string_len(previous)",
    );
    assert_eq!(only(&read, "SPX-O101").span.unwrap().line, 13);
}

/// A case or trim method names the function for an owned and a borrowed text
/// and says that it reads ASCII only.
#[test]
fn a_text_method_with_another_meaning_names_the_function() {
    for (method, form) in [
        (
            "to_upper",
            "`string_to_upper(s)` changes ASCII letters only",
        ),
        (
            "toLowerCase",
            "`string_to_lower(s)` changes ASCII letters only",
        ),
        ("trim", "`string_trim(s)` removes ASCII whitespace"),
    ] {
        for kind in ["string", "borrow str"] {
            let refusal = only(
                &format!(
                    "module habit.text;\n@id(\"habit.f\")\nfn f(name: {kind}) -> string\n{{\n    name.{method}()\n}}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    0\n}}\n"
                ),
                "SPX-T203",
            );
            assert!(help(&refusal).contains(form), "{kind}: {refusal}");
        }
    }
}

/// `Result` of a list of lists names the outcome that holds one (#3055). A
/// list of scalars, texts, records or variants is a result since #3068.
#[test]
fn a_result_of_a_list_names_the_outcome_that_holds_one() {
    let refused = diagnostics(
        "fn build(count: i64) -> Result<Vec<Vec<i64>>, i64> {\n    if count < 0 {\n        return Err(7);\n    }\n    let rows: Vec<Vec<i64>> = [];\n    Ok(rows)\n}\n\nfn main() -> i64 {\n    0\n}\n",
    );
    let first = refused
        .iter()
        .find(|diagnostic| diagnostic.code == "SPX-T223")
        .unwrap_or_else(|| panic!("{refused:?}"));
    assert_eq!(
        help(first),
        "`Result` carries Copy scalars, not the list `Vec<Vec<i64>>`; declare a variant with an identity and a case per outcome, `@id(\"app.made\") variant Made { Built { value: Vec<Vec<i64>> }, Refused { code: i64 } }`, return `Made::Built { value: … }`, and read it with `match own made { Made::Built { value: list } => …, Made::Refused { code: code } => … }`"
    );
}

/// A `Map` holds one scalar or one text for a key. A non-Copy variant or an `Option`
/// as its value, and a variant as its key, are refused with the form to
/// write, which runs as written (#3055).
#[test]
fn a_map_of_cases_names_the_form_to_write() {
    let declarations = "variant Label { Text { s: string }, Blank }\nvariant Dir { Up, Down }\n\
                        variant Wide { A { a: i64, b: i64, c: i64, d: i64 }, \
                        B { e: i64, f: i64, g: i64, h: i64 } }\n\n";
    let refused = |declared: &str| {
        let source = format!(
            "{declarations}fn main() -> i64 {{\n    let mut m: {declared} = Map::new();\n    0\n}}\n"
        );
        let refusal = semaprax::parse(&source, std::path::Path::new("habit.spx")).unwrap_err();
        assert_eq!(refusal.code, "SPX-T274", "{refusal}");
        refusal.help.unwrap_or_default()
    };
    assert_eq!(
        refused("Map<string, Label>"),
        "`Label` does not fit a map row. A local variant may have at most seven payload fields across all cases, each a Copy scalar or a reference to itself. Write `Map<string, i64>` with a case number for each key and keep other data separately"
    );
    assert!(refused("Map<bool, Wide>").contains("at most seven payload fields"));
    assert_eq!(
        refused("Map<i64, Option<i64>>"),
        "a `Map` holds no `Option`: a key that is absent is the `None`; write `Map<i64, i64>` and read it with `match m.get(key) { Some(v) => …, None => … }`"
    );
    assert_eq!(
        refused("Map<Dir, i64>"),
        "a `Map` has no variant as its key: give each case of `Dir` a number in a function, `fn number(value: Dir) -> i64 { match value { … } }`, and write `Map<i64, V>` with `m[number(value)]`"
    );
}

/// A vector stores a recursive variant of Copy scalars and nodes of itself.
/// One with a text is refused with what a vector stores and the chain to
/// write instead (#3055).
#[test]
fn a_list_of_trees_with_a_text_names_what_a_list_stores() {
    let tree = "variant Tree { Leaf { value: i64 }, Node { left: Tree, right: Tree } }\n\n";
    let stored = diagnostics(&format!(
        "{tree}fn main() -> i64 {{\n    let mut trees: Vec<Tree> = [];\n    trees.push(Tree::Leaf {{ value: 1 }});\n    0\n}}\n"
    ));
    assert!(
        stored
            .iter()
            .all(|diagnostic| diagnostic.code != "SPX-T281"),
        "{stored:?}"
    );
    let named = "variant Expr { Name { text: string }, Sum { left: Expr, right: Expr } }\n\n";
    let refused = diagnostics(&format!(
        "{named}fn main() -> i64 {{\n    let mut terms: Vec<Expr> = [];\n    terms.push(Expr::Name {{ text: \"x\" }});\n    0\n}}\n"
    ));
    let first = refused
        .iter()
        .find(|diagnostic| diagnostic.code == "SPX-T281")
        .unwrap_or_else(|| panic!("{refused:?}"));
    assert_eq!(
        help(first),
        "a recursive variant holds no vector, and a vector stores one only where its cases carry Copy scalars and nodes of the variant itself, at most 7 values over all cases: chain the values with `variant ExprList { End, Item { first: Expr, rest: ExprList } }`, or keep the scalars of one node in a record and store the index of the next one"
    );
}
