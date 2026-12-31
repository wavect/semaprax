use std::fs;
use std::path::Path;

use semaprax::hir::{self, function_value, FunctionInstanceId, ResolvedType};
use semaprax::{graph, project::ProjectProgram};

#[test]
fn generic_callback_dependency_links_targets_and_authenticates_graph() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks/cross-language-v1/ailang/pipeline");
    let read = |name: &str| fs::read_to_string(source.join(name)).unwrap();
    let provider = read("provider.spx");
    let manifest = read("semaprax.toml");
    let app = read("src/app.spx");
    let tests = read("src/tests.spx");
    let fixture = crate::dependency_fixture::project(
        "generic-callback-dependency",
        "acme.pipeline",
        "vendor/pipeline.json",
        &provider,
        &manifest,
        &[("src/app.spx", &app), ("src/tests.spx", &tests)],
    );
    let project = ProjectProgram::load(&fixture.manifest()).unwrap();
    let program = project.program();
    let resolved = hir::resolve(program).unwrap();
    hir::validate(&resolved).unwrap();

    assert_eq!(resolved.function_instances.len(), 3);
    let targets = function_value::target_universe(&resolved);
    assert_eq!(
        targets.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
        ["consumer.add", "consumer.even", "consumer.increment"]
    );
    assert!(targets.iter().all(|target| target.effects.is_empty()));
    for (template, callback_index, expected) in [
        ("gc.map", 1, "consumer.increment"),
        ("gc.filter", 1, "consumer.even"),
        ("gc.fold", 2, "consumer.add"),
    ] {
        let instance = resolved
            .function_instances
            .iter()
            .find(|instance| instance.template.as_str() == template)
            .expect("linked generic callback instance");
        assert_eq!(instance.type_arguments, [ResolvedType::I64]);
        assert_eq!(
            instance.id,
            FunctionInstanceId::derive(&instance.template, &instance.type_arguments)
        );
        assert!(instance.function.effects.is_empty());
        let compatible = function_value::compatible_targets(
            &resolved,
            &instance.function.params[callback_index].ty,
        );
        assert_eq!(
            compatible.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
            [expected]
        );
    }

    let json = graph::to_json(program).unwrap();
    assert!(json.contains("semaprax.graph.v36"));
    assert!(json.contains("\"invoke\""));
    graph::verify_json(program, &json).unwrap();
    let forged = json.replace("consumer.increment", "consumer.foreign");
    assert_ne!(forged, json);
    assert!(graph::verify_json(program, &forged).is_err());
}
