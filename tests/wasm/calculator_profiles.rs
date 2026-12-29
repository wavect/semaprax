//! The complete baseline and rename must come from the same builder layout.
const HOSTED_CURRENT: [&str; 2] = [
    include_str!(
        "../../docs/evidence/browser-calculator-profiles-20261228/calculator-baseline.json"
    ),
    include_str!(
        "../../docs/evidence/browser-calculator-profiles-20261228/calculator-renamed.json"
    ),
];

const NATIVE_DEC28: [&str; 2] = [
    include_str!(
        "../../docs/evidence/browser-calculator-profiles-20261228/native-calculator-baseline.json"
    ),
    include_str!(
        "../../docs/evidence/browser-calculator-profiles-20261228/native-calculator-renamed.json"
    ),
];

const INTEGRATION: [&str; 2] = [
    include_str!(
        "../../docs/evidence/browser-calculator-profiles-20261228/integration-calculator-baseline.json"
    ),
    include_str!(
        "../../docs/evidence/browser-calculator-profiles-20261228/integration-calculator-renamed.json"
    ),
];

#[test]
fn calculator_rename_keeps_one_complete_builder_profile() {
    let root = crate::calculator_project::calculator("browser-paired-profiles");
    let core = root.join("src/core.spx");
    let original = std::fs::read_to_string(&core).unwrap();
    let renamed = original.replace("\nfn add(", "\nfn sum(");
    assert_ne!(original, renamed);
    let graphs = [original, renamed].map(|text| {
        std::fs::write(&core, text).unwrap();
        semaprax::project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
            let revision = snapshot.retain_revision();
            let graph = revision.semantic_graph();
            let parsed: serde_json::Value = serde_json::from_str(graph).unwrap();
            assert_eq!(parsed["graph_digest"], revision.semantic_graph_digest());
            Ok(graph.to_owned())
        })
        .unwrap()
    });
    let matched = [HOSTED_CURRENT, NATIVE_DEC28, INTEGRATION]
        .iter()
        .any(|pair| {
            graphs
                .iter()
                .zip(pair)
                .all(|(graph, raw)| graph == raw.strip_suffix('\n').unwrap())
        });
    assert!(
        matched,
        "unrecognized calculator pair\nbaseline={}\nrenamed={}",
        graphs[0], graphs[1]
    );
}
