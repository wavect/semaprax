//! Instrumentation must leave every canonical product and work counter intact.

#[path = "../../benches/support/project_equivalence.rs"]
mod project_equivalence;
#[path = "../../benches/support/project_fixture.rs"]
mod project_fixture;

use semaprax::project::{ProjectFrontendCache, ProjectFrontendSource, ProjectManifest};
use semaprax::workflow_profile::{capture, Stage};

/// A profiled build publishes a working program and one complete report. A
/// refused build leaves no report, and old evidence is never reused.
#[test]
fn native_build_profile_reports_only_a_fresh_successful_build() {
    use semaprax::workflow_profile::native_build::{Phase, DIRECTORY_VARIABLE, SCHEMA};
    use std::process::Command;

    let root = std::env::temp_dir().join(format!("semaprax-build-profile-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let source = root.join("hello.spx");
    std::fs::write(
        &source,
        "module bench.line;\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    println(\"edit-1\");\n    0\n}\n",
    )
    .unwrap();
    let build = |output: &str, profile: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        command
            .arg("build")
            .arg(&source)
            .args(["--target", "native", "--output"])
            .arg(root.join(output))
            .env_remove(DIRECTORY_VARIABLE);
        if let Some(profile) = profile {
            let directory = root.join(profile);
            std::fs::create_dir_all(&directory).unwrap();
            command.env(DIRECTORY_VARIABLE, directory);
        }
        command.output().unwrap()
    };

    let plain = build("plain.exe", None);
    let observed = build("observed.exe", Some("report"));
    for (output, result) in [("plain.exe", &plain), ("observed.exe", &observed)] {
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{stderr}");
        let run = Command::new(root.join(output)).output().unwrap();
        assert!(run.status.success());
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim_end(), "edit-1");
    }
    assert_eq!(plain.stderr, observed.stderr);

    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("report/phases.json")).unwrap()).unwrap();
    assert_eq!(report["schema"], SCHEMA);
    assert_eq!(report["complete"], true);
    let phase = |phase: Phase| report["phases_ns"][phase.name()].as_u64().unwrap();
    assert_eq!(
        Phase::ALL.into_iter().map(phase).sum::<u64>(),
        report["total_ns"].as_u64().unwrap()
    );
    for required in [Phase::Frontend, Phase::CEmission, Phase::ToolProcess] {
        assert!(phase(required) > 0, "{}", required.name());
    }
    assert!(
        report["c_emission_stages"]["resolve"]["calls"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(!std::fs::read(root.join("report/emitted.c"))
        .unwrap()
        .is_empty());

    let occupied = build("observed.exe", Some("refused"));
    assert!(!occupied.status.success());
    assert!(String::from_utf8_lossy(&occupied.stderr).contains("SPX-I307"));
    assert!(std::fs::read_dir(root.join("refused"))
        .unwrap()
        .next()
        .is_none());

    let reused = build("unbuilt.exe", Some("report"));
    assert!(!reused.status.success());
    assert!(!root.join("unbuilt.exe").exists());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn observing_cold_and_unchanged_builds_preserves_products_and_exposes_repeated_work() {
    let fixture = project_fixture::generate(1);
    let manifest = ProjectManifest::parse(&fixture.manifest).unwrap();
    let sources = fixture
        .sources
        .iter()
        .map(|(path, text)| ProjectFrontendSource::new(path, text).unwrap())
        .collect::<Vec<_>>();
    let ordinary = ProjectFrontendCache::new()
        .build(&manifest, &sources)
        .unwrap();
    let mut cache = ProjectFrontendCache::new();
    let (cold, cold_profile) = capture(|| cache.build(&manifest, &sources)).unwrap();
    let cold = cold.unwrap();
    assert!(cold_profile.complete);
    assert_eq!(cold.to_json(), ordinary.to_json());
    project_equivalence::assert_revision_equivalent(cold.revision(), ordinary.into_revision());

    let (warm, warm_profile) = capture(|| cache.build(&manifest, &sources)).unwrap();
    let warm = warm.unwrap();
    assert!(warm_profile.complete);
    project_equivalence::assert_revision_equivalent(warm.revision(), cold.into_revision());
    assert_eq!(
        cold_profile.stages[Stage::Parse as usize].calls,
        sources.len() as u64
    );
    assert_eq!(warm_profile.stages[Stage::Parse as usize].calls, 0);
    for phase in [
        Stage::Resolve,
        Stage::HirValidate,
        Stage::GraphRender,
        Stage::AnalysisIndex,
        Stage::TargetAdmission,
    ] {
        assert!(
            warm_profile.stages[phase as usize].calls > 0,
            "{} must still execute",
            phase.name()
        );
    }
    for report in [&cold_profile, &warm_profile] {
        let self_ns = report
            .stages
            .iter()
            .map(|stage| stage.self_ns)
            .sum::<u128>();
        assert!(self_ns <= report.total_ns);
    }
}
