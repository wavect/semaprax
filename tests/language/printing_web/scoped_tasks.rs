//! Local scoped task expressions (#4144).
use super::{default_fails, default_prints, ARITHMETIC};
use semaprax::{format, parse};
use std::path::Path;

const DIAMOND: &str = r#"module app.main;

@id("seed") fn seed(x: i64) -> i64 { x + 1 }
@id("left") fn left(x: i64) -> i64 { x * 2 }
@id("right") fn right(x: i64) -> i64 { x + 3 }
@id("combine") fn combine(x: i64, y: i64) -> i64 { x * 10 + y }
@id("unrelated") fn unrelated() -> i64 { 7 }
@id("main") fn main() -> i64 {
    let x = 2;
    tasks {
        let root = seed(x);
        let a = left(root);
        let extra = unrelated();
        let b = right(root);
        let result = combine(a, b);
        join result
    }
}
"#;

#[test]
fn diamond_and_unrelated_task_round_trip_across_engines() {
    default_prints(DIAMOND, 66, "");
    let path = Path::new("tasks.spx");
    let program = parse(DIAMOND, path).unwrap();
    let text = format::canonical(&program);
    assert!(text.contains("tasks {"), "{text}");
    // The ordinary result-name rewrite (#3054) must cover the join too.
    assert!(
        text.contains("let outcome = combine(a, b); join outcome"),
        "{text}"
    );
    let again = parse(&text, path).unwrap();
    assert_eq!(format::canonical(&again), text);
    default_prints(&text, 66, "");
}

#[test]
fn ordinary_functions_keep_contextual_names() {
    let source = r#"module app.main;
@id("parallel") fn parallel(x: i64) -> i64 { x + 1 }
@id("tasks") fn tasks(x: i64) -> i64 { x + 2 }
@id("join") fn join(x: i64) -> i64 { x + 3 }
@id("main") fn main() -> i64 { join(tasks(parallel(1))) }
"#;
    default_prints(source, 7, "");
    let path = Path::new("names.spx");
    let text = format::canonical(&parse(source, path).unwrap());
    assert_eq!(format::canonical(&parse(&text, path).unwrap()), text);
    default_prints(&text, 7, "");
}

#[test]
fn failure_selection_and_untaken_branch() {
    let two_failures = DIAMOND
        .replace("x + 1", "1 / x")
        .replace(
            "fn unrelated() -> i64 { 7 }",
            "fn unrelated() -> i64 requires false { 7 }",
        )
        .replace("let x = 2;", "let x = 0;");
    default_fails(&two_failures, ARITHMETIC, "semaprax.arithmetic.v1 4");

    let unrelated_failure = DIAMOND.replace(
        "fn unrelated() -> i64 { 7 }",
        "fn unrelated() -> i64 { 1 / 0 }",
    );
    default_fails(&unrelated_failure, ARITHMETIC, "semaprax.arithmetic.v1 4");

    let untaken = DIAMOND
        .replace(
            "fn unrelated() -> i64 { 7 }",
            "fn unrelated() -> i64 { 1 / 0 }",
        )
        .replace("    tasks {", "    if x == 0 { tasks {")
        .replace(
            "        join result\n    }",
            "        join result\n    } } else { 42 }",
        );
    default_prints(&untaken, 42, "");
}

#[test]
fn invalid_task_dependencies_and_joins_have_stable_diagnostic() {
    for body in [
        "let a = seed(b); let b = seed(a); join a",
        "let a = seed(b); let b = seed(1); join a",
        "let a = seed(1);",
        "let a = seed(1); let a = seed(2); join a",
        "let a = seed(1); join missing",
    ] {
        let source = format!("module app.main; @id(\"seed\") fn seed(x: i64) -> i64 {{ x }} @id(\"main\") fn main() -> i64 {{ tasks {{ {body} }} }}");
        let diagnostic = parse(&source, Path::new("invalid-tasks.spx")).unwrap_err();
        assert_eq!(diagnostic.code, "SPX-P199", "{body}: {diagnostic:?}");
    }
}

#[test]
fn task_graph_and_context_agree_on_typed_edges_and_spans() {
    use semaprax::graph::{
        self, AgentContextDirection, AgentContextFilter, AgentContextV2Options as Options,
    };
    use serde_json::Value;
    let path = Path::new("diamond.spx");
    let canonical = semaprax::formatted(DIAMOND, path).unwrap();
    for source in [DIAMOND, canonical.as_str()] {
        let program = parse(source, path).unwrap();
        let graph: Value = serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap();
        let function = graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == "main")
            .unwrap();
        let scope = &function["task_scopes"][0];
        let tasks = scope["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 5);
        assert_eq!(scope["schedule"], "source_order");
        assert_eq!(scope["join"], tasks[4]["id"]);
        for (i, parents) in [vec![], vec![0usize], vec![], vec![0], vec![1, 3]]
            .iter()
            .enumerate()
        {
            let item = &tasks[i];
            assert_eq!(
                item["callee"],
                ["seed", "left", "unrelated", "right", "combine"][i]
            );
            assert_eq!(item["type"], "i64");
            let span = &item["span"];
            let statement =
                &source[span[0].as_u64().unwrap() as usize..span[1].as_u64().unwrap() as usize];
            let name = item["name"].as_str().unwrap();
            let spelling = if i == 4 && source == DIAMOND {
                assert_eq!(name, "outcome");
                "result"
            } else {
                name
            };
            assert!(
                statement.starts_with(&format!("let {spelling} =")),
                "{statement}"
            );
            let edges = item["dependencies"].as_array().unwrap();
            assert_eq!(edges.len(), parents.len());
            for (position, &parent) in parents.iter().enumerate() {
                let edge = &edges[position];
                assert_eq!(edge["task"], tasks[parent]["id"]);
                assert_eq!(edge["argument"], position);
                let read = &edge["span"];
                assert_eq!(
                    &source[read[0].as_u64().unwrap() as usize..read[1].as_u64().unwrap() as usize],
                    tasks[parent]["name"].as_str().unwrap()
                );
            }
        }
        let context = |bytes| {
            graph::agent_context_v2_json(
                &program,
                "main",
                &Options::new(
                    0,
                    bytes,
                    1,
                    [AgentContextFilter::Effects],
                    AgentContextDirection::Forward,
                )
                .unwrap(),
            )
        };
        let json = context(16384).unwrap().unwrap();
        let page: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(page["budget"]["used_bytes"], json.len());
        assert_eq!(page["facts"][0]["task_scopes"][0], *scope);
        match context(graph::MIN_AGENT_CONTEXT_BYTES) {
            Ok(Some(s)) => {
                assert!(s.len() <= graph::MIN_AGENT_CONTEXT_BYTES);
                let page: Value = serde_json::from_str(&s).unwrap();
                assert!(page["facts"].as_array().unwrap().is_empty());
            }
            Err(errors) => assert!(errors.iter().all(|d| d.code == "SPX-G004")),
            Ok(None) => panic!("missing main"),
        }
    }
}

#[test]
fn mixed_task_provenance_is_refused_when_revalidating_hir() {
    use semaprax::hir::{self, ResolvedExprKind, ResolvedStatement};
    let mut resolved = hir::resolve(&parse(DIAMOND, "tasks.spx").unwrap()).unwrap();
    let main = resolved
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "main")
        .unwrap();
    let ResolvedExprKind::Block { tail, .. } = &mut main.body.kind else {
        panic!("missing body")
    };
    let ResolvedExprKind::Block { statements, .. } = &mut tail.kind else {
        panic!("missing tasks")
    };
    let ResolvedStatement::Let { task, .. } = &mut statements[0] else {
        panic!("missing first task")
    };
    assert!(*task);
    *task = false;
    assert_eq!(hir::validate(&resolved).unwrap_err().code, "SPX-H006");
}

#[test]
fn dependencies_and_joined_values_cannot_escape_their_scope() {
    for source in [
        DIAMOND.replace("seed(x);", "seed(missing);"),
        DIAMOND
            .replace("    tasks {", "    let answer = tasks {")
            .replace("join result\n    }", "join result\n    };\n    root"),
    ] {
        let errors = semaprax::check(&source, "tasks.spx").unwrap_err();
        assert!(errors.iter().any(|d| d.code == "SPX-T202"), "{errors:?}");
    }
}

#[test]
fn task_limits_and_comment_round_trip() {
    let path = Path::new("tasks.spx");
    let source = DIAMOND.replace(
        "let a = left(root);",
        "// branch A\n        let a = left(root);",
    );
    let text = semaprax::formatted(&source, path).unwrap();
    assert!(text.contains("// branch A"), "{text}");
    assert!(
        text.contains("tasks {") && text.contains("join outcome"),
        "{text}"
    );
    assert_eq!(text, semaprax::formatted(&text, path).unwrap());
    semaprax::check(&text, path).unwrap();
    let chain = |count| {
        let lets = (0..count)
            .map(|i| format!("let t{i} = seed(1); "))
            .collect::<String>();
        format!(
            r#"module task.limits;
@id("seed") fn seed(x: i64) -> i64 {{ x }}
@id("main") fn main() -> i64 {{ tasks {{ {lets} join t0 }} }}"#
        )
    };
    semaprax::check(&chain(32), path).unwrap();
    assert_eq!(parse(&chain(33), path).unwrap_err().code, "SPX-P199");
    assert_eq!(
        parse(
            &chain(1).replace("seed(1)", "seed(1,2,3,4,5,6,7,8,9)"),
            path
        )
        .unwrap_err()
        .code,
        "SPX-P199"
    );
}
