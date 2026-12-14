//! Exact subtree movement versus independent recursive unpack/rebuild.
use super::*;
#[path = "subtree/lifetime.rs"]
mod lifetime;
#[path = "subtree/string_transfer.rs"]
mod string_transfer;
const PREFIX: &str = r#"module test.subtree;
@id("metrics") record Metrics {@id("metrics.total") total:i64,}
@id("report") record Report {
 @id("report.bytes") bytes:Bytes,
 @id("report.text") text:string,
 @id("report.words") words:Vec<string>,
 @id("report.metrics") metrics:Metrics,
}
@id("sibling") record Sibling {@id("sibling.bytes") bytes:Bytes,@id("sibling.tag") tag:i64,}
@id("outer") record Outer {@id("outer.valid") valid:bool,@id("outer.report") report:Report,@id("outer.sibling") sibling:Sibling,}
@id("score") fn score(value:own Report)->i64 {
 match own value {Report{bytes,text,words,metrics:Metrics{total}}=>
 i64_from_usize(byte_len(bytes_as_slice(bytes)))+string_len(text)+i64_from_usize(vec_len<string>(words))+total,}
}
"#;
const SUBTREE: &str = r#"@id("forward") fn forward(value:own Outer)->i64 {
 let answer=match own value {Outer{sibling:Sibling{bytes:unused,tag:_},report,valid}=>
 if valid {score(report)}else{0},};
 let mut once=true;
 while once {once=false;if answer==42 {return answer;}else{0} 0}
 answer
}
"#;
const RECURSIVE: &str = r#"@id("forward") fn forward(value:own Outer)->i64 {
 let answer=match own value {Outer{sibling:Sibling{bytes:unused,tag:_},report:Report{bytes,text,words,metrics:Metrics{total}},valid}=>
 if valid {score(Report{bytes:bytes,text:text,words:words,metrics:Metrics{total:total}})}else{0},};
 let mut once=true;
 while once {once=false;if answer==42 {return answer;}else{0} 0}
 answer
}
"#;
fn source(pattern: &str, populated: bool) -> String {
    let words = if populated {
        "vec_push<string>(vec_push<string>(vec_with_capacity<string>(2usize),\"a\"),\"b\")"
    } else {
        "vec_with_capacity<string>(0usize)"
    };
    let total = if populated { 33 } else { 35 };
    format!("{PREFIX}{pattern}@id(\"app.main\") fn main()->i64 {{let outer=Outer{{valid:true,report:Report{{bytes:bytes_zeroed(3usize),text:\"four\",words:{words},metrics:Metrics{{total:{total}}}}},sibling:Sibling{{bytes:bytes_zeroed(1usize),tag:9}}}};forward(outer)}}")
}

#[test]
fn whole_subtree_and_recursive_control_settle_empty_and_full_vec_on_three_backends() {
    for populated in [false, true] {
        let mut oracle = None;
        for (label, pattern) in [("recursive", RECURSIVE), ("subtree", SUBTREE)] {
            let root = directory(label);
            let path = root.join("app.spx");
            let text = source(pattern, populated);
            std::fs::write(&path, &text).unwrap();
            let ast = semaprax::check(&text, &path).unwrap();
            let canonical = semaprax::format::canonical(&ast);
            assert_eq!(
                semaprax::format::canonical(&semaprax::check(&canonical, &path).unwrap()),
                canonical
            );
            let hir = semaprax::hir::resolve(&ast).unwrap();
            semaprax::hir::validate(&hir).unwrap();
            let function = hir
                .functions
                .iter()
                .find(|f| f.id.as_str() == "forward")
                .unwrap();
            assert!(function.cleanup_plan.lexical_control.is_some());
            for _ in 0..3 {
                let execution =
                    interpreter::interpret(&path, "app.main", &[], &InterpreterOptions::default())
                        .unwrap();
                interpreter::verify_envelope(&execution.envelope).unwrap();
                let value: serde_json::Value = serde_json::from_str(&execution.envelope).unwrap();
                assert!(execution.returned, "{label}: {}", execution.envelope);
                assert_eq!(value["payload"]["outcome"]["value"], "42");
                if let Some(expected) = &oracle {
                    assert_eq!(&value["payload"]["outcome"], expected);
                } else {
                    oracle = Some(value["payload"]["outcome"].clone());
                }
            }
            super::super::owned_collection_outcome::run_native(&ast, &root);
            super::super::owned_collection_outcome::run_strict_wasm(&ast, &root);
        }
    }
    // A failed postcondition after the subtree transfer must settle the child
    // and its siblings without publishing the computed scalar result.
    for (label, pattern) in [
        ("recursive-contract", RECURSIVE),
        ("subtree-contract", SUBTREE),
    ] {
        let root = directory(label);
        let path = root.join("app.spx");
        let text = source(pattern, true).replace(
            "fn score(value:own Report)->i64 {",
            "fn score(value:own Report)->i64 ensures false {",
        );
        std::fs::write(&path, &text).unwrap();
        let ast = semaprax::check(&text, &path).unwrap();
        for _ in 0..3 {
            let execution =
                interpreter::interpret(&path, "app.main", &[], &InterpreterOptions::default())
                    .unwrap();
            assert!(!execution.returned, "{label}: {}", execution.envelope);
            interpreter::verify_envelope(&execution.envelope).unwrap();
            assert!(execution
                .envelope
                .contains("\"domain_id\":\"semaprax.contract.v1\""));
            assert!(execution.envelope.contains("\"code\":2"));
        }
        super::failure::native_failure(&ast, &root, "semaprax.contract.v1", 2);
        let bytes = semaprax::wasm::emit_module(&ast).unwrap();
        wasmparser::Validator::new().validate_all(&bytes).unwrap();
        let module = root.join("failure.wasm");
        std::fs::write(&module, bytes).unwrap();
        let host = root.join("host.js");
        std::fs::write(&host, include_str!("../owned_leaf_vec/host.js")).unwrap();
        let result = std::process::Command::new("node")
            .arg(host)
            .arg(module)
            .args(["10", "0", "subtree-contract"])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{label}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

#[test]
fn subtree_transfer_refuses_hidden_owner_borrow_use_after_move_and_live_descendant() {
    let valid = source(SUBTREE, true);
    // Existing rooted String views admit this complete nested collection root.
    // Its positive last-use control independently authenticates the same path
    // before the exact root move; the live case below keeps that view in use.
    let released = valid.replace("let answer=match own value",
        "let view=str_as_bytes(string_as_str(value.report.text));let view_size=byte_len(view);let answer=match own value");
    assert_ne!(released, valid);
    let released = semaprax::check(&released, "subtree-released-view.spx").unwrap();
    let resolved = semaprax::hir::resolve(&released).unwrap();
    semaprax::hir::validate(&resolved).unwrap();
    let forward = resolved
        .functions
        .iter()
        .find(|f| f.id.as_str() == "forward")
        .unwrap();
    assert!(forward.loan_plan.loans.iter().any(|loan| {
        matches!(loan.origin.projections.as_slice(),
            [semaprax::hir::PlaceProjection::Field(report), semaprax::hir::PlaceProjection::Field(text)]
            if report.as_str() == "outer.report" && text.as_str() == "report.text")
    }), "actual current projected descendant loan");
    for (label, from, to, code) in [
        ("wildcard", "report,valid", "report:_,valid", "SPX-O117"),
        (
            "borrow",
            "match own value {Outer",
            "match borrow value {Outer",
            "SPX-O117",
        ),
        (
            "moved",
            "score(report)",
            "score(report)+score(report)",
            "SPX-O101",
        ),
        // The old Bytes-only nested record profile does not admit this
        // String/Vec-bearing root. Keep that exact operand as a closed case.
        (
            "unsupported-bytes-view",
            "let answer=match own value",
            "let view=bytes_as_slice(value.report.bytes);let answer=match own value",
            "SPX-T266",
        ),
        (
            "live",
            "let answer=match own value",
            "let view=str_as_bytes(string_as_str(value.report.text));let answer=match own value",
            "SPX-T265",
        ),
    ] {
        let changed = valid.replace(from, to);
        assert_ne!(changed, valid);
        // Use after the match keeps the descendant loan live at the root move.
        let changed = if label == "live" || label == "unsupported-bytes-view" {
            changed.replace(" answer\n}", " answer+i64_from_usize(byte_len(view))\n}")
        } else {
            changed
        };
        let errors = semaprax::check(&changed, "subtree-hostile.spx").unwrap_err();
        assert!(errors.iter().any(|d| d.code == code), "{label}: {errors:?}");
    }
}

#[test]
fn subtree_cache_cold_warm_and_current_source_drift_replay_exact_graph_facts() {
    let scalar_manifest = semaprax::project::ProjectManifest::parse(
        r#"schema = "semaprax.project.v1"
name = "subtree"
entry = "test.subtree"
sources = ["app.spx", "tests.spx"]
web_exports = ["public.probe"]
tests = ["test.subtree_tests"]
"#,
    )
    .unwrap();
    // The whole original subtree program belongs to the private test route.
    // Its owned Report helper cannot be exposed as a scalar public signature.
    let source =
        source(SUBTREE, true).replacen("module test.subtree;", "module test.subtree_tests;", 1);
    let unsliced_app = "module test.subtree; @id(\"public.probe\") fn probe()->i64 {0} @id(\"public.main\") fn main()->i64 {0}";
    let app = "module test.subtree; @id(\"public.probe\") fn probe(input:borrow Slice<u8>)->i64 {0} @id(\"public.main\") fn main()->i64 {0}";
    let inputs = |text: &str, app: &str| {
        [("app.spx", app), ("tests.spx", text)]
            .into_iter()
            .map(|(path, raw)| {
                let parsed = semaprax::parse(raw, path).unwrap();
                let canonical = semaprax::format::canonical(&parsed);
                assert_eq!(
                    semaprax::format::canonical(&semaprax::parse(&canonical, path).unwrap()),
                    canonical
                );
                semaprax::project::ProjectFrontendSource::new(path, &canonical).unwrap()
            })
            .collect::<Vec<_>>()
    };
    let mut cache = semaprax::project::ProjectFrontendCache::new_with_semantic_cache();
    let outside = format!(
        "{}\n@id(\"public.probe\") fn probe()->i64 {{0}}",
        self::source(SUBTREE, true)
    );
    // The raw fixture remains a negative for the ordinary source protocol.
    let raw = vec![
        semaprax::project::ProjectFrontendSource::new("app.spx", &outside).unwrap(),
        semaprax::project::ProjectFrontendSource::new(
            "tests.spx",
            "module test.subtree_tests; @id(\"tests.main\") fn main()->i64 {0}",
        )
        .unwrap(),
    ];
    let errors = cache.build(&scalar_manifest, &raw).err().unwrap();
    assert!(errors.iter().any(|error| error.code == "SPX-G170"
        && error.message == "workspace semantic source `app.spx` is not canonical"));
    // Preserve the original public-profile refusal independently; canonical
    // formatting must not grant its owned record helper public admission.
    let public_inputs = [
        ("app.spx", outside.as_str()),
        (
            "tests.spx",
            "module test.subtree_tests; @id(\"tests.main\") fn main()->i64 {0}",
        ),
    ]
    .into_iter()
    .map(|(path, raw)| {
        let parsed = semaprax::parse(raw, path).unwrap();
        semaprax::project::ProjectFrontendSource::new(path, &semaprax::format::canonical(&parsed))
            .unwrap()
    })
    .collect::<Vec<_>>();
    let errors = cache.build(&scalar_manifest, &public_inputs).err().unwrap();
    assert!(errors.iter().any(|error| error.code == "SPX-G174"
        && error.message
            == "project function `score` has a signature outside the selected profile"));
    // The entire test source retains its owned helpers under the existing
    // private UsefulDataV2 route; ScalarV1 above still refuses those boundaries.
    let manifest = semaprax::project::ProjectManifest::parse(
        r#"schema = "semaprax.project.v16"
name = "subtree"
version = "0.1.0"
profile = "useful-data.v2"
entry = "test.subtree"
sources = ["app.spx", "tests.spx"]
web_exports = ["public.probe"]
tests = ["test.subtree_tests"]
"#,
    )
    .unwrap();
    // Keep the original unsliced export as a closed-profile negative. The
    // successful cache route retains its full private subtree source and uses
    // the profile's required public slice parameter without changing its body.
    let errors = cache
        .build(&manifest, &inputs(&source, unsliced_app))
        .err()
        .unwrap();
    assert!(errors.iter().any(|error| error.code == "SPX-W122"
        && error.message == "Public Useful Data Export v1 function `public.probe` requires 1..=8 slice parameters"));
    let cold = cache.build(&manifest, &inputs(&source, app)).unwrap();
    let cold_graph = cold.revision().semantic_graph().to_owned();
    let warm = cache.build(&manifest, &inputs(&source, app)).unwrap();
    assert_eq!(warm.revision().semantic_graph(), cold_graph);
    let work: serde_json::Value = serde_json::from_str(warm.to_json()).unwrap();
    assert_eq!(work["work"]["modules_parsed"], 0);
    let drift = source.replace("@id(\"report.bytes\")", "@id(\"report.bytes.current\")");
    assert_ne!(source, drift);
    let current = cache.build(&manifest, &inputs(&drift, app)).unwrap();
    assert_ne!(current.revision().semantic_graph(), cold_graph);
    let malformed = drift.replace("report,valid", "report:_,valid");
    assert_ne!(malformed, drift);
    assert!(cache.build(&manifest, &inputs(&malformed, app)).is_err());
    let restored = cache.build(&manifest, &inputs(&source, app)).unwrap();
    assert_eq!(restored.revision().semantic_graph(), cold_graph);
}
