//! `vec_pop<T>`, `v.pop()` and `v.last()` (`docs/VEC-POP-V1.md`): one result on
//! the interpreter, native C11 and the web package, whose module keeps the
//! vectors in its own memory.
use super::wasm_text_memory::{agree_in_the_interpreter, agree_on_the_web, program};
use crate::backend_tools::command_available;
use semaprax::{format, wasm};

const SOURCE: &str = r#"module test.vec_pop;

@id("pop.Step")
record Step { @id("pop.Step.at") at: i64, @id("pop.Step.wide") wide: bool }

@id("pop.Task")
record Task { @id("pop.Task.name") name: string, @id("pop.Task.cost") cost: i64 }

// 3 4 + 2 * 7 - in postfix form.
@id("pop.postfix")
fn postfix() -> i64
{
    let mut stack: Vec<i64> = [];
    let words = "3 4 + 2 * 7 -".split(" ");
    for word in words {
        if word == "+" || word == "*" || word == "-" {
            let right = stack.pop();
            let left = stack.pop();
            stack.push(if word == "+" { left + right } else if word == "*" { left * right } else { left - right });
        } else {
            let number = match string_to_i64(string_from_str(word)) { Some(n) => n, None => 0, };
            stack.push(number);
        }
    }
    stack.pop();
    stack.push(41);
    let top = stack.last();
    top * 10 + i64_from_usize(stack.len())
}

@id("pop.texts")
fn texts() -> i64
{
    let mut names: Vec<string> = ["ab", "cde", "f"];
    let mut size = 0;
    for round in 0..50 {
        names.push("wxyz");
        let taken: string = names.pop();
        size += string_len(taken) + round * 0;
        names.pop();
        names.push("gh");
    }
    size + str_len_bytes(names.last()) * 1000 + i64_from_usize(names.len()) * 10000
}

@id("pop.rows")
fn rows() -> i64
{
    let mut steps: Vec<Step> = [Step { at: 1, wide: false }, Step { at: 5, wide: true }];
    let mut tasks: Vec<Task> = vec_with_capacity<Task>(3usize);
    tasks.push(Task { name: "long", cost: 2 });
    tasks.push(Task { name: "short", cost: 3 });
    let step = steps.pop();
    let task = tasks.pop();
    tasks.pop();
    let mut table = vec_with_capacity<Vec<i64>>(2usize);
    table = vec_push<Vec<i64>>(table, vec_of<i64>(1, 2));
    table = vec_push<Vec<i64>>(table, vec_of<i64>(3));
    table = vec_pop<Vec<i64>>(table);
    let left = steps.last();
    let sizes = i64_from_usize(steps.len() + tasks.len() + vec_len<Vec<i64>>(table));
    let row = i64_from_usize(vec_row_len<Vec<i64>>(table, 0usize));
    step.at * 100000 + task.cost * 10000 + string_len(task.name) * 1000 + left.at * 100 + sizes * 10 + row
}

@id("pop.kept")
fn kept() -> i64
{
    let mut flags: Vec<u8> = vec_with_capacity<u8>(9usize);
    flags = vec_push<u8>(flags, 7u8);
    flags = vec_pop<u8>(flags);
    i64_from_usize(vec_capacity<u8>(flags)) * 10 + i64_from_usize(vec_len<u8>(flags))
}

@id("pop.none")
fn none() -> i64
{
    let mut v = vec_with_capacity<i64>(4usize);
    v.pop();
    1
}

@id("pop.no_text")
fn no_text() -> i64
{
    let mut v = vec_with_capacity<string>(4usize);
    v.pop();
    1
}

@id("pop.no_row")
fn no_row() -> i64
{
    let mut v = vec_with_capacity<Step>(4usize);
    v.pop();
    1
}

@id("pop.nothing_read")
fn nothing_read() -> i64
{
    let mut v = vec_with_capacity<i64>(4usize);
    let x = v.pop();
    x
}

"#;

const CASES: &[(&str, &str, u32)] = &[
    ("postfix", "ok|411", 0),
    ("texts", "ok|32200", 0),
    ("rows", "ok|535122", 0),
    ("kept", "ok|90", 0),
    ("none", "semaprax.vec.v1|2", 0),
    ("no_text", "semaprax.vec.v1|2", 0),
    ("no_row", "semaprax.vec.v1|2", 0),
    ("nothing_read", "semaprax.arithmetic.v1|2", 0),
];

#[test]
fn pop_in_the_interpreter() {
    agree_in_the_interpreter(SOURCE, CASES);
}

#[test]
fn pop_in_the_memory_of_the_web_module() {
    agree_on_the_web(SOURCE, CASES, "vec");
}

#[test]
fn pop_in_native_code() {
    if !command_available("clang") {
        return;
    }
    for (name, expected, _) in CASES {
        let (source, _) = program(SOURCE, name);
        let output = crate::probes::run_cli(&source, "vec-pop", true);
        match expected.split_once('|').unwrap() {
            ("ok", value) => {
                assert!(output.status.success(), "{name}: {output:?}");
                assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), value);
            }
            _ => assert!(!output.status.success(), "{name}"),
        }
    }
}

/// A standalone module keeps its vectors at the host, and imports the operation
/// only where the program has it.
#[test]
fn a_module_without_memory_imports_the_operation() {
    let imports = |name: &str| {
        let (_, program) = program(SOURCE, name);
        let bytes = wasm::emit_module(&program).unwrap();
        wasmparser::Validator::new().validate_all(&bytes).unwrap();
        String::from_utf8_lossy(&bytes).contains("spx_vec_pop_v1")
    };
    assert!(imports("none"));
    let plain = "module test.plain;\n\n@id(\"plain.one\")\nfn one() -> i64\n{\n    let v = vec_of<i64>(1);\n    vec_get<i64>(v, 0usize)\n}\n\n";
    let bytes = wasm::emit_module(&program(plain, "one").1).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("spx_vec_pop_v1"));
}

#[test]
fn the_statements_are_the_explicit_forms() {
    let (_, program) = program(SOURCE, "none");
    let canonical = format::canonical(&program);
    for form in [
        "let right = vec_get<i64>(stack, vec_len<i64>(stack) - 1usize);",
        "stack = vec_pop<i64>(stack);",
        "let top = vec_get<i64>(stack, vec_len<i64>(stack) - 1usize);",
        "let taken: string = vec_clone_at<string>(names, vec_len<string>(names) - 1usize);",
        "names = vec_pop<string>(names);",
        "let step = vec_get<Step>(steps, vec_len<Step>(steps) - 1usize);",
        "let task = vec_clone_at<Task>(tasks, vec_len<Task>(tasks) - 1usize);",
    ] {
        assert!(canonical.contains(form), "{form}\n{canonical}");
    }
}

#[test]
fn a_pop_inside_an_expression_and_of_bytes_is_refused() {
    for (body, help) in [
        (
            "let mut v: Vec<i64> = [1];\n    v.pop() + 1",
            "`let x = v.pop();`",
        ),
        (
            "let mut v = vec_with_capacity<Bytes>(1usize);\n    v = vec_pop<Bytes>(v);\n    0",
            "",
        ),
    ] {
        let source =
            format!("module test.l;\n@id(\"main\")\nfn main() -> i64\n{{\n    {body}\n}}\n");
        let parsed = semaprax::parse(&source, std::path::Path::new("pop.spx")).unwrap();
        let found = semaprax::verify::verify(&parsed);
        let error = found.iter().find(|item| item.severity.is_error());
        let error = error.unwrap_or_else(|| panic!("accepted:\n{source}"));
        assert!(error.help.clone().unwrap_or_default().contains(help));
    }
}
