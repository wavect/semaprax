use std::path::Path;

use semaprax::graph::{self, AgentContextFilter, AgentContextOptions};
use semaprax::parse;
use sha2::{Digest, Sha256};

const SOURCE: &str = r#"
module test.graph_variants;
@id("test.choice")
variant Choice {
    @id("test.choice.none") None,
    @id("test.choice.number") Number {
        @id("test.choice.number.value") value: i64,
    },
    @id("test.choice.flag") Flag {
        @id("test.choice.flag.value") value: bool,
    },
}
@id("test.unrelated")
variant Unrelated { @id("test.unrelated.unit") Unit, }
@id("test.inspect")
fn inspect(choice: Choice) -> i64 {
    match choice {
        Choice::Number { value: number } => number,
        Choice::Flag { value: flag } => if flag { 1 } else { 0 },
        _ => 0,
    }
}
@id("app.main")
fn main() -> i64 { inspect(Choice::Number { value: 42 }) }
"#;

fn program() -> semaprax::ast::Program {
    parse(SOURCE, Path::new("graph-variants.spx")).unwrap()
}

#[test]
fn graph_v10_exposes_variant_case_field_construction_and_match_meaning() {
    let json = graph::to_json(&program()).unwrap();
    assert!(json.starts_with("{\"schema\":\"semaprax.graph.v10\""));
    assert!(!json.contains("semaprax.graph.v8"));
    assert!(json.contains("\"match_arms\":\"revision-scoped-structural\""));
    assert!(json.contains("\"patterns\":\"revision-scoped-structural\""));
    assert!(json.contains("\"id\":\"test.choice\",\"kind\":\"variant\",\"name\":\"Choice\""));
    assert!(json.contains(
        "\"id\":\"test.choice.number\",\"kind\":\"variant_case\",\"name\":\"Number\",\"identity_origin\":\"explicit\",\"persistent\":true,\"owner\":\"test.choice\",\"index\":1"
    ));
    assert!(json.contains(
        "\"id\":\"test.choice.number.value\",\"kind\":\"case_field\",\"name\":\"value\""
    ));
    assert!(json.contains(
        "\"kind\":\"construct_variant\",\"variant\":\"test.choice\",\"case\":\"test.choice.number\""
    ));
    assert!(json.contains("\"kind\":\"match\",\"exhaustive\":true"));
    assert!(json.contains("\"kind\":\"match_arm\""));
    assert!(json.contains("\"kind\":\"variant_pattern\",\"variant\":\"test.choice\""));
    assert!(json.contains("\"kind\":\"wildcard_pattern\""));
    assert!(json.contains("\"field\":\"test.choice.number.value\",\"binding\":{\"id\":"));
    assert!(json.contains("\"kind\":\"variant_case\",\"scrutinee\":"));
    assert!(json.contains("\"case\":\"test.choice.number\",\"matches\":true"));

    let digest = format!(
        "{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(json.as_bytes()))
    );
    assert_eq!(digest.len(), 64);
    assert_eq!(
        digest,
        "fc5e9a53f0da90fa3a5402bad86fda1684840143336dae14bc6ae5089289c0d6"
    );
    assert_eq!(json, graph::to_json(&program()).unwrap());
}

#[test]
fn graph_and_agent_context_close_over_referenced_variants_only() {
    let program = program();
    let context = graph::context_json(&program, "test.inspect", 0)
        .unwrap()
        .unwrap();
    for id in [
        "test.choice",
        "test.choice.none",
        "test.choice.number",
        "test.choice.number.value",
        "test.choice.flag",
        "test.choice.flag.value",
    ] {
        assert!(
            context.contains(&format!("\"id\":\"{id}\"")),
            "missing {id}"
        );
    }
    assert!(!context.contains("test.unrelated"));

    let options = AgentContextOptions::new(
        0,
        16 * 1024,
        8,
        [AgentContextFilter::Types, AgentContextFilter::Ownership],
    )
    .unwrap();
    let agent = graph::agent_context_json(&program, "test.inspect", &options)
        .unwrap()
        .unwrap();
    assert!(agent.contains("\"schema\":\"semaprax.agent-context.v1\""));
    assert!(agent.contains("\"source_graph_schema\":\"semaprax.graph.v10\""));
    assert!(agent.contains("\"kind\":\"variant\""));
    assert!(agent.contains("test.choice.number.value"));
    assert!(!agent.contains("test.unrelated"));
}

#[test]
fn graph_v9_version_confusion_is_rejected_by_the_exact_v10_contract() {
    fn accepts_v10(bytes: &str) -> bool {
        bytes.starts_with("{\"schema\":\"semaprax.graph.v10\",")
            && !bytes.contains("\"schema\":\"semaprax.graph.v9\"")
            && bytes.ends_with('}')
    }

    let graph = graph::to_json(&program()).unwrap();
    assert!(accepts_v10(&graph));
    let hostile = graph.replacen("semaprax.graph.v10", "semaprax.graph.v9", 1);
    assert!(!accepts_v10(&hostile));
    assert!(!accepts_v10(&format!("{graph}x")));
}

/// A vector of a variant of Copy scalars (#3055): the canonical text of the
/// program checks again and prints itself, and both have one graph. Each source
/// names its identities, since a printed text makes automatic ones explicit.
#[test]
fn a_list_of_cases_round_trips_through_the_canonical_text_and_the_graph() {
    for (name, source) in [
        ("Step", "module t;\n@id(\"t.step\")\nvariant Step {\n    @id(\"t.step.add\") Add { @id(\"t.step.add.n\") n: i64 },\n    @id(\"t.step.scale\") Scale { @id(\"t.step.scale.by\") by: i64, @id(\"t.step.scale.then\") then: i64 },\n    @id(\"t.step.stop\") Stop,\n}\n\
         @id(\"t.main\")\nfn main() -> i64 {\n    let mut steps = [Step::Add { n: 4 }, Step::Scale { by: 3, then: 1 }];\n    steps.push(Step::Stop);\n    steps[0] = Step::Add { n: 5 };\n    let mut value = 1;\n    for i in 0usize..steps.len() {\n        value = match steps[i] {\n            Step::Add { n } => value + n,\n            Step::Scale { by, then } => value * by + then,\n            Step::Stop => value,\n        };\n    }\n    value\n}\n"),
        // A recursive variant: a row holds the address of a node.
        ("Tree", "module t;\n@id(\"t.tree\")\nvariant Tree {\n    @id(\"t.tree.leaf\") Leaf { @id(\"t.tree.leaf.value\") value: i64 },\n    @id(\"t.tree.node\") Node { @id(\"t.tree.node.left\") left: Tree, @id(\"t.tree.node.right\") right: Tree },\n}\n\
         @id(\"t.sum\")\nfn sum(t: Tree) -> i64 {\n    match t {\n        Tree::Leaf { value } => value,\n        Tree::Node { left, right } => sum(left) + sum(right),\n    }\n}\n\
         @id(\"t.main\")\nfn main() -> i64 {\n    let mut trees: Vec<Tree> = [];\n    trees.push(Tree::Leaf { value: 5 });\n    let first = trees[0];\n    trees[0] = Tree::Node { left: first, right: Tree::Leaf { value: 4 } };\n    let tree = trees[0];\n    sum(tree)\n}\n"),
        ("Step", "module t;\n@id(\"t.step\")\nvariant Step {\n    @id(\"t.step.add\") Add { @id(\"t.step.add.n\") n: i64 },\n    @id(\"t.step.stop\") Stop,\n}\n\
         @id(\"t.main\")\nfn main() -> i64 {\n    let mut steps = vec_with_capacity<Step>(2usize);\n    steps = vec_push<Step>(steps, Step::Add { n: 41 });\n    steps = vec_push<Step>(steps, Step::Stop {});\n    match vec_get<Step>(steps, 0usize) {\n        Step::Add { n } => n + 1,\n        Step::Stop {} => 0,\n    }\n}\n"),
    ] {
        let path = "variant-list.spx";
        let checked = semaprax::check(source, path).unwrap();
        let (_, canonical) = semaprax::parse_canonical(source, path).unwrap();
        let again = semaprax::check(&canonical, path).unwrap();
        assert_eq!(
            semaprax::parse_canonical(&canonical, path).unwrap().1,
            canonical
        );
        let json = graph::to_json(&checked).unwrap();
        assert_eq!(json, graph::to_json(&again).unwrap());
        // What `semaprax fmt` prints is read as the same program and printed
        // as itself.
        let printed = semaprax::formatted(source, path).unwrap();
        assert_eq!(semaprax::formatted(&printed, path).unwrap(), printed);
        let read = semaprax::check(&printed, path).unwrap();
        assert_eq!(json, graph::to_json(&read).unwrap());
        assert!(json.contains(&format!(
            "\"kind\":\"variant\",\"name\":\"{name}\""
        )));
    }
}

/// `[None; n]` of a declared `Vec<Option<i64>>` (#3055) stays as written in
/// the text that `fmt` prints, which has the graph of the source.
#[test]
fn a_memo_table_of_options_round_trips_through_the_canonical_text_and_the_graph() {
    let source = "module t;\n@id(\"t.main\")\nfn main() -> i64 {\n    let mut memo: Vec<Option<i64>> = [None; 50];\n    memo[3] = Some(7);\n    match memo[3] {\n        Some(v) => v,\n        None => 0,\n    }\n}\n";
    let path = "memo.spx";
    let checked = semaprax::check(source, path).unwrap();
    let printed = semaprax::formatted(source, path).unwrap();
    assert!(printed.contains("[None; 50]"), "{printed}");
    assert!(!printed.contains("vec_filled_option_i64"), "{printed}");
    assert_eq!(semaprax::formatted(&printed, path).unwrap(), printed);
    let again = semaprax::check(&printed, path).unwrap();
    assert_eq!(
        graph::to_json(&checked).unwrap(),
        graph::to_json(&again).unwrap()
    );
}

/// `[Dir::Up; n]` is a block that fills the list (#3055). `fmt` prints the
/// literal again, and the text it prints has the graph of the source.
#[test]
fn a_repeated_case_round_trips_through_the_text_that_fmt_prints() {
    let source = "module t;\n@id(\"t.dir\")\nvariant Dir {\n    @id(\"t.dir.up\") Up,\n    @id(\"t.dir.down\") Down,\n}\n@id(\"t.main\")\nfn main() -> i64 {\n    let n = 3;\n    let mut ds = [Dir::Up; 4];\n    ds[2] = Dir::Down;\n    let more = [Dir::Down; n];\n    let mut downs = 0;\n    for i in 0usize..ds.len() {\n        downs += match ds[i] {\n            Dir::Up => 0,\n            Dir::Down => 1,\n        };\n    }\n    for i in 0usize..more.len() {\n        downs += 1;\n    }\n    downs\n}\n";
    let path = "repeated.spx";
    let checked = semaprax::check(source, path).unwrap();
    let printed = semaprax::formatted(source, path).unwrap();
    assert_eq!(semaprax::formatted(&printed, path).unwrap(), printed);
    let again = semaprax::check(&printed, path).unwrap();
    assert_eq!(
        graph::to_json(&checked).unwrap(),
        graph::to_json(&again).unwrap()
    );
    assert!(printed.contains("; 4]"), "{printed}");
    assert!(printed.contains("; n]"), "{printed}");
    assert!(!printed.contains("vec_with_capacity"), "{printed}");
}
