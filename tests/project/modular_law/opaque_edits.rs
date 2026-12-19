//! Each sample starts from the same authenticated pre-edit cache.
use super::{Fixture, CORE, REPEATED_CALLS};
use semaprax::agent_runtime::AgentCancellation;
use semaprax::assurance_manifest::modular_law::cache::{
    prove_with_opaque_callees_cached, ProofTaskCache,
};
use semaprax::proof_export::installed::{HostProfile, InstalledProofTool, Limits};
use semaprax::semantic_cache_store::{initialize, load_modular_proofs, persist_modular_proofs};
use std::os::unix::fs::PermissionsExt;
use std::time::Instant;

fn observe(
    f: &Fixture,
    id: &str,
    cache: &mut ProofTaskCache,
    limits: Limits,
) -> (bool, String, usize, usize, u64, u128) {
    let start = Instant::now();
    let tool = InstalledProofTool::open_modular_scalar(
        std::path::Path::new(&std::env::var("SEMAPRAX_LAW_Z3").unwrap()),
        f.path(),
        &std::env::var("SEMAPRAX_LAW_Z3_VERSION").unwrap(),
        HostProfile::TrustedLocal,
        limits,
        AgentCancellation::new(),
    )
    .unwrap();
    let result =
        prove_with_opaque_callees_cached(f.path(), &f.project.revision(), id, &tool, cache);
    let elapsed = start.elapsed().as_micros();
    let queries = tool.work_snapshot().reserved_solver_queries;
    let (ok, trace, fresh, reused) = match result {
        Ok(v) => (true, format!("{:?}", v.proof), v.work.fresh, v.work.reused),
        Err(e) => (false, format!("{e:?}"), 0, 0),
    };
    (
        ok,
        trace,
        fresh as usize,
        reused as usize,
        queries as u64,
        elapsed,
    )
}

#[test]
#[ignore = "focused installed Z3 cache invalidation controls"]
fn opaque_chain_diamond_and_restore() {
    let left="@id(\"accounting.left\") fn left(n: i64) -> i64 requires n >= 0 requires n <= 100 ensures result == n + 1 { base(n) }\n";
    let right = left.replace("left", "right");
    let join="@id(\"accounting.join\") fn join(n: i64) -> i64 requires n >= 0 requires n <= 100 ensures result == n + n + 2 { left(n) + right(n) }\n";
    let f = Fixture::with_main(
        "opaque-diamond",
        CORE,
        &format!("{left}{right}{join}"),
        "join(1) + total(1)",
    );
    let empty = || ProofTaskCache::for_project(f.path()).unwrap();
    let mut hot = empty();
    let check = |cache: &mut ProofTaskCache, id: &str, limits: Limits| {
        let warm = observe(&f, id, cache, limits);
        let cold = observe(&f, id, &mut empty(), limits);
        assert_eq!((&warm.0, &warm.1), (&cold.0, &cold.1));
        warm
    };
    let id = "accounting.join";
    let limits = Limits::default();
    let first = check(&mut hot, id, limits);
    assert!(first.0, "{}", first.1);
    let write = |src: &str| f.project.write_source("src/core.spx", src);
    write(&CORE.replace("{ value + 1 }", "{ 1 + value }"));
    let changed = check(&mut hot, id, limits);
    assert!(changed.0 && changed.2 >= 3 && changed.3 > 0, "{changed:?}");
    let altered = check(
        &mut hot,
        id,
        Limits {
            proof_timeout_ms: 9000,
            ..limits
        },
    );
    assert!(altered.0 && altered.3 == 0);
    for bad in [
        CORE.replace("{ value + 1 }", "{ value }"),
        CORE.replace(">= 0", ">= 1"),
    ] {
        write(&bad);
        assert!(!check(&mut hot, id, limits).0);
    }
    write(CORE);
    // The successful alternate limit replaced every slot. Returning to the original
    // source and limit must pay the cold cost once. Failed edits must never publish.
    let restored = check(&mut hot, id, limits);
    assert_eq!((restored.2, restored.3), (first.2, first.3));
    assert_eq!(check(&mut hot, id, limits).2, 0);
    f.rewrite_app(|s| s.replace("base(n)", "tax(n)"));
    assert!(!check(&mut hot, id, limits).0);
    f.rewrite_app(|s| s.replace("tax(n)", "base(n)"));
    let file = f.path().join("src/core.spx");
    let moved = file.with_extension("absent");
    std::fs::rename(&file, &moved).unwrap();
    assert!(
        semaprax::project::with_authenticated_project(&f.project.manifest(), |_| Ok(())).is_err()
    );
    std::fs::rename(moved, file).unwrap();
    assert_eq!(check(&mut hot, id, limits).2, 0);
}

#[test]
#[ignore = "30 paired edits with separately provisioned Z3"]
fn opaque_edit_distribution() {
    let f = Fixture::with_repeat("opaque-distribution", CORE, REPEATED_CALLS);
    let root = f.path().join("snapshot");
    std::fs::create_dir(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    initialize(&root).unwrap();
    let empty = || ProofTaskCache::for_project(f.path()).unwrap();
    let mut seed = empty();
    let run =
        |cache: &mut ProofTaskCache| observe(&f, "accounting.repeat", cache, Limits::default());
    assert!(run(&mut seed).0);
    let receipt = persist_modular_proofs(&root, &seed).unwrap();
    eprintln!("payload_bytes={}", receipt.payload_bytes());
    for (kind, body, ok) in [
        ("verdict", "{ 1 + value }", true),
        ("diagnostic", "{ value }", false),
    ] {
        f.project
            .write_source("src/core.spx", &CORE.replace("{ value + 1 }", body));
        for n in 0..30 {
            let mut warm = load_modular_proofs(&root, receipt.entry_digest()).unwrap();
            let (w, c) = if n % 2 == 0 {
                (run(&mut warm), run(&mut empty()))
            } else {
                let c = run(&mut empty());
                (run(&mut warm), c)
            };
            assert_eq!(w.0, ok, "{}", w.1);
            assert_eq!(w.1, c.1);
            if ok {
                assert!(w.4 < c.4 && w.3 > 0);
            }
            eprintln!("sample,{kind},{n},{},{},{},{}", w.5, c.5, w.4, c.4);
        }
    }
    let file = root.join(format!(
        "{}.bin",
        receipt.entry_digest().strip_prefix("sha256:").unwrap()
    ));
    let data = std::fs::read(&file).unwrap();
    std::fs::write(&file, &data[..data.len() / 2]).unwrap();
    assert!(load_modular_proofs(&root, receipt.entry_digest()).is_err());
}
