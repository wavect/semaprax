//! `for ch in text` over the Unicode scalars of a text, and `str_char_at`.

use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::{format, graph, hir, parse, verify, wasm};
use std::path::Path;

/// Loops over a parameter view, an owned name, a literal, a call and a view
/// call; one-, two-, three- and four-byte scalars, NUL and empty text.
const SOURCE: &str = r#"module test.text_for;

@id("text.point")
fn point(ch: char) -> i64
{
    match ch { 'a' => 1, '\0' => 10, 'é' => 100, '€' => 1000, '😀' => 10000, _ => 1000000, }
}

@id("text.sum")
fn sum(text: borrow str) -> i64
{
    let mut total = 0;
    for ch in text {
        total += point(ch);
    }
    total
}

@id("text.name")
fn name() -> string
{
    "a€"
}

@id("text.exits")
fn exits(text: string) -> i64
{
    let mut seen = 0;
    for ch in text {
        if ch == 'b' {
            continue;
        }
        if ch == 'x' {
            break;
        }
        if ch == '!' {
            return -seen;
        }
        seen += 1;
    }
    seen * 100 + string_len(text)
}

@id("text.reverse")
fn reverse(text: string) -> string
{
    let mut out = "";
    for ch in text {
        out = string_concat(string_from_char(ch), out);
    }
    out
}

@id("text.reuse")
fn reuse() -> i64
{
    let mut text = "ab";
    let mut count = 0;
    for round in 0..3 {
        for ch in text {
            for other in text {
                if ch == other {
                    count += 1;
                }
            }
        }
        text = string_concat(text, "c");
    }
    text = "zz";
    count * 10 + string_len(text)
}

@id("text.values")
fn values() -> i64
{
    let mut total = 0;
    for ch in "aé" {
        total += point(ch);
    }
    for ch in name() {
        total += point(ch);
    }
    let owner = "😀";
    for ch in string_as_str(owner) {
        total += point(ch);
    }
    let empty = "";
    for ch in empty {
        total = -1;
    }
    total
}

@id("text.scalars")
fn scalars() -> i64
{
    let text = "a\u{0}é€😀";
    sum(string_as_str(text))
}

@id("text.exit")
fn exit() -> i64
{
    exits("abcxd") * 10 + exits("ac!")
}

@id("text.reversed")
fn reversed() -> i64
{
    if reverse("a€é") == "é€a" { 1 } else { 0 }
}

@id("text.past")
fn past() -> i64
{
    let text = "é";
    let live = "owner";
    let ch = str_char_at(string_as_str(text), 2usize);
    string_len(live)
}

@id("text.inside")
fn inside() -> i64
{
    let text = "a😀";
    let ch = str_char_at(string_as_str(text), 3usize);
    1
}

@id("text.wide")
fn wide() -> i64
{
    let text = "a";
    let ch = str_char_at(string_as_str(text), 18446744073709551615usize);
    1
}

@id("app.main")
fn main() -> i64
{
    scalars() + values()
}
"#;

/// The byte-carrier Core Wasm lane; `byte_widening` runs it beside its peers.
pub(super) const VIEWS: &str = r#"module test.text_for_views;

@id("views.sum")
fn sum(text: borrow str) -> i64
{
    let mut total = 0;
    for ch in text {
        total = total + match ch { 'a' => 1, '\0' => 10, 'é' => 100, '€' => 1000, '😀' => 10000, _ => 1000000, };
    }
    total
}

@id("app.main")
fn main() -> i64
{
    let text = "a\u{0}é€😀";
    let empty = "";
    let mut count = 0;
    for ch in text {
        count += 1;
    }
    sum(string_as_str(text)) * 10 + sum(string_as_str(empty)) + count
}
"#;

const FAILURE: &str = "semaprax.convert.v1|1";
const CASES: &[(&str, &str)] = &[
    ("text.scalars", "ok|11111"),
    // 101 for "aé", 1001 for "a€", 10000 for the emoji.
    ("text.values", "ok|11102"),
    // "abcxd": a and c are seen, length 5; "ac!" returns -2.
    ("text.exit", "ok|2048"),
    ("text.reversed", "ok|1"),
    // Equal pairs in "ab", "abc" and "abcc": 2 + 3 + 6; then "zz".
    ("text.reuse", "ok|112"),
    ("text.past", FAILURE),
    ("text.inside", FAILURE),
    ("text.wide", FAILURE),
];

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("text-for.spx")).unwrap()
}

fn main_body(body: &str) -> String {
    format!("module t;\n@id(\"main\")\nfn main() -> i64\n{{\n{body}\n}}\n")
}

fn codes(source: &str) -> Vec<String> {
    verify::verify(&program(source))
        .into_iter()
        .filter(|item| item.severity.is_error())
        .map(|item| item.code.to_string())
        .collect()
}

#[test]
fn text_for_keeps_its_canonical_spelling() {
    let sugar = program(SOURCE);
    let errors = verify::verify(&sugar);
    assert!(errors.is_empty(), "{errors:?}");
    hir::validate(&hir::resolve(&sugar).unwrap()).unwrap();
    let canonical = format::canonical(&sugar);
    for kept in [
        "    for ch in text {\n        total = total + point(ch);\n        0\n    }\n",
        "        for ch in text {\n            for other in text {\n",
        "for ch in \"aé\" {",
        "for ch in name() {",
        "for ch in string_as_str(owner) {",
    ] {
        assert!(canonical.contains(kept.trim_end()), "{kept}\n{canonical}");
    }
    assert!(!canonical.contains("_if"), "{canonical}");
    let again = program(&canonical);
    assert_eq!(format::canonical(&again), canonical);
    let graph = graph::to_json(&sugar).unwrap();
    assert_eq!(graph, graph::to_json(&again).unwrap());
    assert!(graph.contains("\"callee\":\"core.str.char-at\""));
}

#[test]
fn text_for_agrees_on_the_interpreter_native_c_and_core_wasm() {
    let ast = program(SOURCE);
    let mut fixture = Fixture::new(SOURCE);
    let mut expected = String::new();
    for (id, observation) in CASES {
        let result = interpreter::internal_strings::interpret(
            &fixture.source,
            id,
            &[],
            &InterpreterOptions::default(),
        )
        .unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        let outcome = &envelope["payload"]["outcome"];
        let actual = if result.returned {
            format!("ok|{}", outcome["value"].as_str().unwrap())
        } else {
            format!(
                "{}|{}",
                outcome["status"]["domain_id"].as_str().unwrap_or("none"),
                outcome["status"]["code"]
            )
        };
        assert_eq!(actual, *observation, "{id}: {}", result.envelope);
        expected.push_str(&format!("{id}|{observation}\n"));
    }
    if command_available("clang") {
        let generated = semaprax::codegen::emit_c(&ast).unwrap();
        let mut probe = format!("{}\n{generated}\nint main(void) {{ if(!fixture_binary_stdout()) return 90; struct spx_status_entry entries[32]; struct spx_context context={{0}}; if (!spx_context_init(&context,19,entries,32,NULL,NULL,NULL)) return 91;\n", include_str!("../support/native_fixture_stdio.c"));
        for (id, _) in CASES {
            let symbol = crate::native_names::declaration(id);
            probe.push_str(&format!("{{ int64_t value=INT64_MAX; spx_status_token token={symbol}(&context,&value); if(token==0) printf(\"{id}|ok|%lld\\n\",(long long)value); else {{ const struct spx_normalized_status *status=spx_status_resolve(&context,token); if(value!=INT64_MAX||!status) return 92; printf(\"{id}|%s|%u\\n\",status->domain_id,(unsigned)status->code); }} }}\n"));
        }
        probe.push_str("return 0; }\n");
        for optimization in ["-O0", "-O2"] {
            assert_eq!(fixture.native(&probe, optimization), expected);
        }
    }
    if command_available("node") {
        let ids: Vec<String> = CASES.iter().map(|(id, _)| (*id).to_owned()).collect();
        let artifact =
            wasm::internal_strings::emit_text_toolkit_module(&ast, &ids, Default::default())
                .unwrap();
        let script = format!(
            "import {{readFileSync}} from 'node:fs';\nimport {{instantiate}} from './runtime.mjs';\nconst api=await instantiate(new Uint8Array(readFileSync('app.wasm')));\nlet last;\nfor(let round=0;round<4;round++){{last='';for(const id of {}){{const r=api.call(id);last+=id+'|'+(r.kind==='success'?'ok|'+r.value:r.domain+'|'+r.code)+'\\n';}}}}\nprocess.stdout.write(last);\n",
            serde_json::to_string(&ids).unwrap()
        );
        fixture.write("app.wasm", artifact.wasm_bytes());
        fixture.write("runtime.mjs", artifact.runtime_source());
        let script = fixture.write("probe.mjs", script);
        let output = std::process::Command::new("node")
            .current_dir(&fixture.root)
            .arg(script)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    }
    fixture.cleanup();
}

/// Steps grow with the text, and 1 KiB stays far below the default bound.
#[test]
fn text_for_interpreter_steps_are_linear() {
    let returned = |length: usize, max_steps: usize| {
        let source = main_body(&format!(
            "    let text = \"{}\";\n    let mut n = 0;\n    for ch in text {{\n        n += 1;\n    }}\n    n",
            "a".repeat(length)
        ));
        let fixture = Fixture::new(&source);
        let options = InterpreterOptions::new(1_048_576, max_steps).unwrap();
        let result = interpreter::interpret(&fixture.source, "main", &[], &options).unwrap();
        fixture.cleanup();
        result.returned
    };
    assert!(returned(1024, 1024 * 32));
    assert!(returned(4096, 4096 * 32));
}

#[test]
fn text_for_protects_the_text_and_keeps_other_loops() {
    let looped = |mutable: &str, body: &str| {
        main_body(&format!(
            "    let {mutable}text = \"ab\";\n    let mut n = 0;\n    for ch in text {{\n        {body}\n    }}\n    n"
        ))
    };
    assert!(codes(&looped("", "n += 1;")).is_empty());
    let copy = looped("", "let moved = text; n += string_len(moved);");
    assert!(codes(&copy).is_empty());
    hir::validate(&hir::resolve(&program(&copy)).unwrap()).unwrap();
    for (mutable, body) in [
        ("mut ", "text = \"c\";"),
        ("mut ", "text = string_concat(text, \"c\");"),
        ("", "let moved = string_take(text); n += string_len(moved);"),
    ] {
        let source = looped(mutable, body);
        let refused = !codes(&source).is_empty()
            || hir::resolve(&program(&source)).map_or(true, |hir| hir::validate(&hir).is_err());
        assert!(refused, "{body}");
    }
    // Text the source does not certainly declare keeps the traversal refusal.
    let field = "module t;\n@id(\"p\") record P { @id(\"p.n\") n: string, }\n@id(\"main\") fn main() -> i64 { let p = P { n: \"ab\" }; let mut n = 0; for ch in p.n { n += 1; } n }";
    assert!(codes(field).contains(&"SPX-T284".to_owned()));
    let vector = main_body("    let v = vec_push<i64>(vec_with_capacity<i64>(1usize), 4);\n    let mut n = 0;\n    for x in v { n += x; }\n    n");
    assert!(format::canonical(&program(&vector)).contains("for x in v {"));
}

#[test]
fn str_char_at_keeps_stable_source_refusals() {
    for (body, code) in [
        ("str_char_at(text, str_len_bytes(text))", "SPX-T205"),
        ("str_char_at(text)", "SPX-T204"),
        ("str_char_at(\"owned\", 0usize)", "SPX-T205"),
        ("str_char_at<u8>(text, 0usize)", "SPX-T225"),
    ] {
        let source = format!("module t; @id(\"t.read\") fn read(text: borrow str) -> i64 {{ let c = {body}; 0 }} @id(\"app.main\") fn main() -> i64 {{ 0 }}");
        assert!(codes(&source).contains(&code.to_owned()), "{body}");
    }
    let reserved = "module t; @id(\"t.read\") fn str_char_at(text: borrow str, offset: usize) -> i64 { 0 } @id(\"app.main\") fn main() -> i64 { 0 }";
    assert!(codes(reserved).contains(&"SPX-S113".to_owned()));
}

#[test]
fn comments_stay_in_the_text_loop() {
    let source = main_body("    let text = \"ab\";\n    let mut n = 0;\n    // before\n    for ch in text {\n        // inside\n        n = n + 1;\n        // closing\n        0\n    }\n    // after\n    for ch in string_as_str(text) {\n        // second\n        0\n    }\n    n").replacen("module t;\n", "module t;\n\n", 1);
    let (_, comments) = semaprax::lexer::lex_with_comments(&source, "text-for.spx").unwrap();
    assert_eq!(
        format::comments::canonical_with_comments(&program(&source), &comments),
        source
    );
}

/// The printed explicit form of a changed loop is the documented one.
#[test]
fn a_changed_text_loop_prints_its_ordinary_statements() {
    use semaprax::ast::{ExprKind, Statement};
    let source = "module t;\n@id(\"f\")\nfn f(text: borrow str) -> i64\n{\n    for ch in text {\n    }\n    0\n}\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n";
    let mut changed = program(source);
    let ExprKind::Block { statements, .. } = &mut changed.functions[0].body.kind else {
        panic!("function body");
    };
    let Statement::Let { value, .. } = &mut statements[1] else {
        panic!("offset");
    };
    value.kind = ExprKind::Usize(1);
    let canonical = format::canonical(&changed);
    for part in [
        "let _if1 = usize_from_i64(str_len_bytes(text));",
        "let mut _if2 = 1usize;",
        "while _if2 < _if1 {",
        "let ch = str_char_at(text, _if2);",
    ] {
        assert!(canonical.contains(part), "{part}\n{canonical}");
    }
    assert!(codes(&canonical).is_empty(), "{canonical}");
}
