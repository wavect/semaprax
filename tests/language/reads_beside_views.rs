//! A text function reads a named owner while a view of it is still in use.

use semaprax::{parse, verify};
use std::path::Path;

const READS: &str = r#"module test.reads_beside_views;

@id("v.width")
fn width(view: borrow str, more: i64) -> i64
{
    str_len_bytes(view) * 100 + more
}

@id("v.chain")
fn chain() -> i64
{
    let s = "abc";
    let n = "z";
    let view = string_as_str(s);
    let hit = string_is_empty(s) || string_contains(s, n) || string_starts_with(s, n) || str_len_bytes(view) == 3;
    if hit { string_len(s) } else { 0 }
}

@id("v.steps")
fn steps() -> i64
{
    let s = "abc";
    let view = string_as_str(s);
    let mut total = 0;
    for round in 0..2 {
        if s != "ab" && string_contains(s, "b") { total += str_len_bytes(view); }
        if s == "abc" { total += 10; }
    }
    total + width(view, string_len(s)) + width(string_as_str(s), string_len(s))
}
"#;

#[test]
fn text_reads_do_not_end_a_view_on_any_engine() {
    super::text_contracts::assert_outcomes(
        READS,
        &[("v.chain", "chain", "3"), ("v.steps", "steps", "632")],
    );
}

#[test]
fn a_move_or_change_of_the_viewed_text_stays_refused() {
    let refused = |statements: &str| {
        let source = format!(
            "module test.v;\n@id(\"take\")\nfn take(s: string) -> i64\n{{\n    string_len(s)\n}}\n@id(\"main\")\nfn main() -> i64\n{{\n    let mut s = \"abc\";\n    let view = string_as_str(s);\n    {statements}\n    str_len_bytes(view)\n}}\n"
        );
        let program = parse(&source, Path::new("views.spx")).unwrap();
        verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("accepted:\n{source}"))
            .code
    };
    for (statements, code) in [
        ("let n = take(s);", "SPX-T265"),
        ("let n = string_len(s) > 9 || take(s) == 3;", "SPX-T265"),
        ("let other = string_concat(s, \"d\");", "SPX-T265"),
        ("let other = s;", "SPX-T265"),
        ("s = \"d\";", "SPX-T265"),
    ] {
        assert_eq!(refused(statements), code, "{statements}");
    }
}

const MAP_READS: &str = r#"module test.reads_beside_map_loans;

@id("v.sized")
fn sized(m: borrow Map<i64, i64>, more: i64) -> i64
{
    i64_from_usize(map_len(m)) * 10 + more
}

@id("v.named")
fn named(m: borrow Map<string, i64>, more: i64) -> i64
{
    i64_from_usize(map_len(m)) * 10 + more
}

@id("v.numbers")
fn numbers() -> i64
{
    let mut m: Map<i64, i64> = map_new(4usize);
    map_set(m, 1, 5);
    map_set(m, 2, 7);
    let found = if map_has(m, 9) { 1 } else { 0 };
    sized(m, map_get_or(m, 1, 3)) + sized(m, if map_has(m, 9) { 1 } else { found }) + sized(m, m[2])
}

@id("v.words")
fn words() -> i64
{
    let mut m: Map<string, i64> = map_new(4usize);
    map_set(m, "a", 4);
    let lent = named(m, m["a"]) + named(m, i64_from_usize(map_len(m)));
    map_set(m, "b", 1);
    lent + relent(m)
}

@id("v.relent")
fn relent(m: borrow Map<string, i64>) -> i64
{
    named(m, 1) + named(m, 2)
}
"#;

/// The call borrows the map for all its arguments; a read of it inside a later
/// argument is no conflict, as it already was for a declared function.
#[test]
fn map_reads_stand_beside_a_borrow_of_the_map_in_one_call() {
    super::text_contracts::assert_outcomes(
        MAP_READS,
        &[("v.numbers", "numbers", "72"), ("v.words", "words", "68")],
    );
    let moved = MAP_READS.replace(
        "named(m, m[\"a\"])",
        "named(m, taken(m))",
    ) + "\n@id(\"v.taken\")\nfn taken(m: own Map<string, i64>) -> i64\n{\n    i64_from_usize(map_len(m))\n}\n";
    let refused = semaprax::check(&moved, "maps.spx").unwrap_err();
    assert_eq!(refused[0].code, "SPX-T265");
}

const COMPARED: &str = r#"module test.compared_views;

@id("c.row")
record Row { @id("c.row.name") name: string, @id("c.row.n") n: i64, }

@id("c.takev")
fn takev(v: own Vec<string>) -> usize
{
    vec_len<string>(v) - 2usize
}

@id("c.taker")
fn taker(r: own Row) -> usize
{
    (r.n - 4) as usize
}

@id("c.at")
fn at(text: string) -> usize
{
    (string_len(text) - 3) as usize
}

@id("c.plain")
fn plain() -> i64
{
    let s = "abc";
    let names: Vec<string> = ["abc", "zz"];
    let others: Vec<string> = ["abc", "yy"];
    let same = if names[0] == others[vec_len<string>(names) - 2usize] { 1 } else { 2 };
    let twin = if names[0] == names[1] { 10 } else { 20 };
    let text = if s == names[0] { 100 } else { 200 };
    same + twin + text + takev(names) as i64 + at(s) as i64
}

@id("c.bound")
fn bound() -> i64
{
    let names: Vec<string> = ["abc", "zz"];
    let others: Vec<string> = ["abc", "yy"];
    let first = string_from_str(names[0]);
    let slot = takev(names);
    if first == others[slot] { 1 } else { 2 }
}

@id("c.field")
fn field() -> i64
{
    let r = Row { name: "abc", n: 4 };
    let others: Vec<string> = ["abc", "yy"];
    let hit = if string_as_str(r.name) == others[0] { 1 } else { 2 };
    hit + taker(r) as i64
}

@id("app.main")
fn main() -> i64
{
    plain() * 100 + bound() * 10 + field()
}
"#;

/// A view that is the left operand of a comparison is read after the right
/// operand has run. `names[0] == others[takev(names)]` verified, and natively
/// it compared bytes that `takev` had freed: a wrong value under
/// MallocScribble, a fault under Guard Malloc. The view now holds its owner
/// until the comparison is done, as a view argument holds it for its call.
#[test]
fn a_compared_view_holds_its_owner_while_the_other_operand_runs() {
    for native in [false, true] {
        if native && !crate::backend_tools::command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(COMPARED, "compared-views", native);
        let found = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "native={native}: {output:?}");
        assert!(found.contains("12111"), "native={native}: {found}");
    }
    let (head, _) = COMPARED.split_once("@id(\"c.plain\")").unwrap();
    for body in [
        "if names[0] == others[takev(names)] { 1 } else { 2 }",
        "if names[0] != others[takev(names)] { 1 } else { 2 }",
        "if string_as_str(r.name) == others[taker(r)] { 1 } else { 2 }",
        "if s == others[at(s)] { 1 } else { 2 }",
        "if names[0] == others[{ names.push(\"more\"); 0usize }] { 1 } else { 2 }",
    ] {
        let source = format!(
            "{head}@id(\"app.main\")\nfn main() -> i64\n{{\n    let s = \"abc\";\n    let mut names: Vec<string> = [\"abc\", \"zz\"];\n    let others: Vec<string> = [\"abc\", \"yy\"];\n    let r = Row {{ name: \"abc\", n: 4 }};\n    {body}\n}}\n"
        );
        let refused = semaprax::check(&source, "compared-views.spx")
            .expect_err(&format!("{body} is refused"));
        let loan = refused
            .iter()
            .find(|item| item.code == "SPX-T265")
            .unwrap_or_else(|| panic!("{body}: {refused:?}"));
        assert!(
            loan.message.contains("a lexical byte view"),
            "{body}: {loan:?}"
        );
    }
}

const LENT: &str = r#"module test.lent_arguments;

@id("l.takem")
fn takem(m: own Map<string, i64>) -> i64
{
    i64_from_usize(map_len(m)) - 1
}

@id("l.takeim")
fn takeim(m: own Map<i64, i64>) -> i64
{
    i64_from_usize(map_len<i64, i64>(m))
}

@id("l.takeset")
fn takeset(s: own Set<i64>) -> i64
{
    i64_from_usize(set_len<i64>(s)) - 1
}

@id("l.takev")
fn takev(v: own Vec<string>) -> usize
{
    vec_len<string>(v) - 2usize
}

@id("l.takeb")
fn takeb(b: own Bytes) -> usize
{
    byte_len(bytes_as_slice(b)) - 3usize
}

@id("l.kept")
fn kept() -> i64
{
    let names: Vec<string> = ["abc", "zz"];
    let others: Vec<string> = ["abc", "yy"];
    let mut m: Map<string, i64> = map_new(8);
    m["abc"] = 5;
    let mut im: Map<i64, i64> = map_new<i64, i64>(4usize);
    im = map_set<i64, i64>(im, 1, 2);
    let s: Set<i64> = set_new<i64>(4usize);
    let seed = "abc";
    let b = bytes_copy(str_as_bytes(string_as_str(seed)));
    let found = map_get_or(m, names[0], 0) + map_get_or<i64, i64>(im, 1, 7);
    let has = if map_has(m, others[takev(names)]) && !set_has<i64>(s, 3) { 10 } else { 20 };
    let byte = match byte_get(bytes_as_slice(b), 0usize) { Option::Some { value } => if value == 97u8 { 100 } else { 200 }, Option::None {} => 300, };
    found + has + byte + takem(m) + takeim(im) + takeset(s) + takeb(b) as i64
}

@id("app.main")
fn main() -> i64
{
    kept()
}
"#;

/// A built-in that reads a map, a set or a view reads it after all its
/// arguments have run. `map_get_or(m, "zz", takem(m) + 9)` verified and the
/// native program faulted; `set_has<i64>(s, takeset(s))` likewise, and a
/// typed map gave a wrong value under MallocScribble. The owner is now lent
/// for all the arguments, as a vector already was. The view forms were
/// refused only by HIR validation, as a bare `SPX-H006`.
#[test]
fn a_built_in_holds_what_it_reads_in_place_for_all_its_arguments() {
    for native in [false, true] {
        if native && !crate::backend_tools::command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(LENT, "lent-arguments", native);
        let found = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "native={native}: {output:?}");
        assert!(found.contains("117"), "native={native}: {found}");
    }
    let (head, _) = LENT.split_once("    let found").unwrap();
    for body in [
        "map_get_or(m, \"zz\", takem(m) + 9)",
        "if map_has(m, { let k = takem(m); \"zz\" }) { 1 } else { 2 }",
        "map_get_or<i64, i64>(im, takeim(im), 7)",
        "if set_has<i64>(s, takeset(s)) { 1 } else { 2 }",
        "if str_contains(names[0], others[takev(names)]) { 1 } else { 2 }",
        "match byte_get(bytes_as_slice(b), takeb(b)) { Option::Some { value } => if value == 97u8 { 1 } else { 3 }, Option::None {} => 2, }",
    ] {
        let source =
            format!("{head}    {body}\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n    kept()\n}}\n");
        let refused = semaprax::check(&source, "lent-arguments.spx")
            .expect_err(&format!("{body} is refused"));
        let loan = refused
            .iter()
            .find(|item| item.code == "SPX-T265")
            .unwrap_or_else(|| panic!("{body}: {refused:?}"));
        assert!(
            loan.message.contains("a lexical byte view"),
            "{body}: {loan:?}"
        );
    }
}

const HOST: &str = r#"module test.host_views;

permit { fs.read }

@id("h.takeb")
fn takeb(b: own Bytes) -> usize
{
    byte_len(bytes_as_slice(b))
}

@id("h.stat")
fn stat(path: own Bytes) -> usize
    uses { fs.read }
{
    BODY
}

@id("app.main")
fn main() -> i64
{
    0
}
"#;

/// A host operation reads its path view after its length argument has run.
/// `file_stat(bytes_as_slice(path), takeb(path))` verified as a file and as a
/// Project of the filesystem profile; no built-in held the view, and the
/// parameter list of a host operation lends nothing by itself.
#[test]
fn a_host_operation_holds_its_view_for_all_its_arguments() {
    let kept = HOST.replace(
        "BODY",
        "file_stat(bytes_as_slice(path), 3usize) + takeb(path)",
    );
    let program = parse(&kept, Path::new("host-views.spx")).unwrap();
    assert_eq!(verify::verify(&program), Vec::new());
    for body in [
        "file_stat(bytes_as_slice(path), takeb(path))",
        "{ let data = file_read(bytes_as_slice(path), takeb(path), 16usize); byte_len(bytes_as_slice(data)) }",
    ] {
        let program = parse(&HOST.replace("BODY", body), Path::new("host-views.spx")).unwrap();
        let refused = verify::verify(&program);
        let loan = refused
            .iter()
            .find(|item| item.code == "SPX-T265")
            .unwrap_or_else(|| panic!("{body}: {refused:?}"));
        assert!(
            loan.message.contains("a lexical byte view"),
            "{body}: {loan:?}"
        );
    }
}

const ANNOTATED: &str = r#"module test.annotated_borrow;

@id("a.taker")
fn taker(v: own Vec<i64>) -> i64
{
    i64_from_usize(vec_len<i64>(v))
}

@id("a.steal")
fn steal(v: borrow Vec<i64>) -> i64
{
    LET
    BODY
}

@id("app.main")
fn main() -> i64
{
    let v: Vec<i64> = [7, 8];
    steal(v) + vec_get<i64>(v, 0usize)
}
"#;

/// An annotation names the type of a binding and leaves a borrowed value
/// borrowed. `let mine: Vec<i64> = v; taker(mine)` for a `borrow` parameter
/// passed the source verifier as an owned local and stopped as a bare
/// `SPX-H006` of the cleanup plan; without the annotation it was `SPX-O102`.
#[test]
fn an_annotated_binding_of_a_borrowed_value_stays_borrowed() {
    for declaration in ["let mine = v;", "let mine: Vec<i64> = v;"] {
        let source = ANNOTATED.replace("LET", declaration);
        let kept = source.replace("BODY", "i64_from_usize(vec_len<i64>(mine))");
        let program = parse(&kept, Path::new("annotated-borrow.spx")).unwrap();
        assert_eq!(verify::verify(&program), Vec::new(), "{declaration}");
        // The native program had no storage for the name and stopped as
        // `SPX-B103`; the interpreter and Wasm ran it.
        for native in [false, true] {
            if native && !crate::backend_tools::command_available("clang") {
                continue;
            }
            let output = crate::probes::run_cli(&kept, "annotated-borrow", native);
            let found = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "native={native}: {output:?}");
            assert!(found.contains('9'), "native={native}: {found}");
        }
        let taken = source.replace("BODY", "taker(mine)");
        let program = parse(&taken, Path::new("annotated-borrow.spx")).unwrap();
        let refused = verify::verify(&program);
        assert!(
            refused.iter().any(|item| item.code == "SPX-O102"),
            "{declaration}: {refused:?}"
        );
    }
}

const SECOND_NAME: &str = r#"module test.second_name;

@id("r.rec")
record Rec { @id("r.name") name: string, @id("r.n") n: i64, }

@id("s.inner")
fn inner(r: borrow Rec) -> i64
{
    string_len(r.name)
}

@id("s.count")
fn count(r: borrow Rec, o: borrow Result<i64, string>) -> i64
{
    BODY
}

@id("app.main")
fn main() -> i64
{
    let r = Rec { name: "abc", n: 1 };
    let o: Result<i64, string> = Err("abc");
    count(r, o) + string_len(r.name)
}
"#;

/// `let mine = r;` for a borrowed record that owns a text verified, and only
/// the interpreter ran it: `string_len(mine.name) + string_len(r.name)` gave
/// 3 instead of 6 as Wasm, because the copy cleared the caller's field, and
/// stopped natively as `SPX-B103`; a second name of a borrowed
/// `Result<i64, string>` lost its case as Wasm in the same way.
#[test]
fn a_borrowed_owning_aggregate_keeps_one_name() {
    let kept = SECOND_NAME.replace(
        "BODY",
        "let n = r.n;\n    let size = match borrow o { Ok(k) => k, Err(e) => string_len(e), };\n    n + size + inner(r)",
    );
    let program = parse(&kept, Path::new("second-name.spx")).unwrap();
    assert_eq!(verify::verify(&program), Vec::new());
    for body in [
        "let mine = r;\n    string_len(mine.name) + string_len(r.name)",
        "let mine = r;\n    mine.n",
        "let mine = r;\n    inner(mine)",
        "let mine = o;\n    match borrow mine { Ok(n) => n, Err(e) => string_len(e), }",
    ] {
        let source = SECOND_NAME.replace("BODY", body);
        let program = parse(&source, Path::new("second-name.spx")).unwrap();
        let refused = verify::verify(&program);
        let second = refused
            .iter()
            .find(|item| item.code == "SPX-O118")
            .unwrap_or_else(|| panic!("{body}: {refused:?}"));
        assert!(
            second
                .message
                .starts_with("`mine` would be a second name of a borrowed"),
            "{body}: {second:?}"
        );
    }
}

const NAMED_OWNER: &str = r#"module test.named_owner;

@id("r.bag")
record Bag { @id("r.items") items: Vec<i64>, @id("r.name") name: string, @id("r.other") other: string, }

@id("n.size")
fn size(a: borrow Vec<i64>, b: borrow Vec<i64>, r: borrow Bag, first: bool) -> i64
{
    BODY
}

@id("app.main")
fn main() -> i64
{
    let a: Vec<i64> = [7, 8];
    let b: Vec<i64> = [1, 2, 3];
    let r = Bag { items: [4, 5, 6, 7], name: "abc", other: "hello" };
    size(a, b, r, false)
}
"#;

/// A `let` of a borrowed owner names one place. `let name = r.name;` and
/// `let items = r.items;` for a borrowed record verified and ran on the
/// interpreter and as Wasm, and the native build stopped as `SPX-B103`; it
/// builds now. A borrowed owner that an `if`, a `match` or a block selects,
/// and a `let mut` one, stopped natively in the same way and are refused at
/// check instead, with the form to write.
#[test]
fn a_borrowed_owner_is_named_or_refused_never_left_to_the_backend() {
    let kept = NAMED_OWNER.replace(
        "BODY",
        "let name = r.name;\n    let items = r.items;\n    let n = if first { vec_len<i64>(a) } else { vec_len<i64>(b) };\n    string_len(name) * 100 + i64_from_usize(vec_len<i64>(items)) * 10 + i64_from_usize(n)",
    );
    for native in [false, true] {
        if native && !crate::backend_tools::command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(&kept, "named-owner", native);
        let found = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "native={native}: {output:?}");
        assert!(found.contains("343"), "native={native}: {found}");
    }
    for (body, message) in [
        (
            "let mine = if first { a } else { b };\n    i64_from_usize(vec_len<i64>(mine))",
            "would name a borrowed",
        ),
        (
            "let text = match first { true => r.name, _ => r.other, };\n    string_len(text)",
            "would name a borrowed",
        ),
        (
            "let mine = { a };\n    i64_from_usize(vec_len<i64>(mine))",
            "would name a borrowed",
        ),
        (
            "let mut mine = a;\n    i64_from_usize(vec_len<i64>(mine))",
            "is a mutable second name of a borrowed",
        ),
    ] {
        let source = NAMED_OWNER.replace("BODY", body);
        let program = parse(&source, Path::new("named-owner.spx")).unwrap();
        let refused = verify::verify(&program);
        let owner = refused
            .iter()
            .find(|item| item.code == "SPX-O118")
            .unwrap_or_else(|| panic!("{body}: {refused:?}"));
        assert!(owner.message.contains(message), "{body}: {owner:?}");
        assert!(owner.help.is_some(), "{body}: {owner:?}");
    }
}
