use crate::labeled_sha256 as sha256;
use crate::report_digest::domain_digest;
use semaprax::assurance_manifest::project::{generate_from_snapshot, ProjectAssuranceOptions};
use semaprax::project::{
    derive_project_scaffold_v1, derive_project_scaffold_v1_with_layout, replay_project_scaffold_v1,
    with_authenticated_project, ScaffoldLayout, PROJECT_SCAFFOLD_TEMPLATES,
    PROJECT_SCAFFOLD_TEMPLATE_SOURCE_COMMAND_FILE_TEXT,
    PROJECT_SCAFFOLD_TEMPLATE_STDIN_STREAM_COLLECTION_RECORD,
    PROJECT_SCAFFOLD_TEMPLATE_STDIN_STREAM_DATA,
};

fn materialize_template(template: &str) -> crate::temp_dir::TempDir {
    let layout = if matches!(
        template,
        "service"
            | "stdin-stream-text"
            | "stdin-stream-data"
            | "stdin-stream-collection-record"
            | "source-command-file-text"
    ) {
        ScaffoldLayout::Tables
    } else {
        ScaffoldLayout::Frozen
    };
    let derived = derive_project_scaffold_v1_with_layout(NAME, template, layout)
        .unwrap_or_else(|error| panic!("`{template}` derives: {error:?}"));

    let root = crate::temp_dir::TempDir::new(&format!("scaffold-{template}"));
    for file in derived.files() {
        let path = root.join(file.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, file.utf8()).unwrap();
    }

    root
}

/// Issue #271: `semaprax new --template service` produced a project whose own
/// `project-assurance-manifest` was refused at the default budget —
/// `DEFAULT_MAX_BYTES` was 262,144 and that template's manifest is 317,698
/// bytes — so two consecutive commands from the documented journey could not
/// both succeed. Raising the default fixes today's templates; this is what
/// stops a new or grown template reintroducing it, which is the half that
/// actually prevents recurrence.
///
/// It asserts the DEFAULT options deliberately. A test that passed an explicit
/// budget would prove nothing about the experience a user actually gets.
/// Every shipped template walks its documented journey: a check and semantic
/// graph projection for all templates, plus test/run for interpreter profiles.
/// The Project v26 source-command template instead pins its intentional
/// interpreter refusal; its executable route is the native build gate.
/// V27 keeps the selected streaming command native-only, while its pure entry
/// and test closures use the inherited authority-free Project interpreter.
///
/// `tests/quickstart_v1/installed_journey.rs` walks the same path against a
/// really `cargo install`ed binary, which is stronger evidence — but it covers
/// only the `service` template and is `#[ignore]`d behind a full release
/// build. This runs in-process on every template in seconds, so a
/// template-specific break is caught on the ordinary path rather than waiting
/// for the slow gate.
///
/// That distinction is not hypothetical: #271 was exactly a template-specific
/// break, where `calculator` was fine and `service` was refused, and nothing in
/// the fast suites noticed.
///
/// `run` is asserted to succeed rather than to return a particular value —
/// `calculator` returns 42 and the others 0, which is each template's own
/// business.
#[test]
fn every_shipped_template_walks_the_documented_quickstart_journey() {
    for template in PROJECT_SCAFFOLD_TEMPLATES {
        let root = materialize_template(template);
        let walked = with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
            snapshot.check()?;
            let options = semaprax::project::ProjectExecutionOptions::default();
            let graph_bytes = snapshot.semantic_graph().len();
            if template == PROJECT_SCAFFOLD_TEMPLATE_SOURCE_COMMAND_FILE_TEXT {
                let test_error = snapshot.execute_test(&options).unwrap_err();
                let run_error = snapshot.execute_entry(&options).unwrap_err();
                assert_eq!(test_error.len(), 1);
                assert_eq!(test_error[0].code, "SPX-F102");
                assert_eq!(run_error.len(), 1);
                assert_eq!(run_error[0].code, "SPX-F102");
                Ok((None, None, graph_bytes))
            } else {
                let tested = snapshot.execute_test(&options)?;
                let ran = snapshot.execute_entry(&options)?;
                if template == PROJECT_SCAFFOLD_TEMPLATE_STDIN_STREAM_DATA {
                    assert_eq!(tested.stable_id(), "demo-project.tests.main");
                    assert_eq!(ran.stable_id(), "demo-project.app.main");
                    assert_eq!(
                        ran.outcome(),
                        &semaprax::project::ProjectExecutionOutcome::Returned(0)
                    );
                    semaprax::project::verify_execution_envelope(tested.envelope()).unwrap();
                    semaprax::project::verify_execution_envelope(ran.envelope()).unwrap();
                }
                Ok((
                    Some(format!("{:?}", tested.outcome())),
                    Some(ran.outcome().clone()),
                    graph_bytes,
                ))
            }
        });
        root.close().unwrap();

        let (tested, ran, graph_bytes) = walked
            .unwrap_or_else(|error| panic!("`{template}` fails the documented journey: {error:?}"));
        if template != PROJECT_SCAFFOLD_TEMPLATE_SOURCE_COMMAND_FILE_TEXT {
            let tested = tested.unwrap();
            let ran = ran.unwrap();
            assert!(
                tested.contains("Returned(0)"),
                "`{template}` project tests did not pass: {tested}"
            );
            assert!(
                matches!(ran, semaprax::project::ProjectExecutionOutcome::Returned(_)),
                "`{template}` entry did not run to a value: {ran:?}"
            );
        }
        assert!(
            graph_bytes > 0,
            "`{template}` projected an empty semantic graph"
        );
    }
}

#[test]
fn every_shipped_template_fits_the_default_assurance_budget() {
    for template in PROJECT_SCAFFOLD_TEMPLATES {
        let root = materialize_template(template);
        let manifest = root.join("semaprax.toml");
        let generated = with_authenticated_project(&manifest, |snapshot| {
            generate_from_snapshot(snapshot, &ProjectAssuranceOptions::default())
        });
        root.close().unwrap();

        let document = generated.unwrap_or_else(|error| {
            panic!(
                "`{template}` does not fit the default assurance budget, which is exactly \
                 the issue #271 refusal: {error:?}"
            )
        });
        assert!(
            document.len() <= ProjectAssuranceOptions::default().max_bytes,
            "`{template}` assurance manifest is {} bytes, over the {} default",
            document.len(),
            ProjectAssuranceOptions::default().max_bytes
        );
    }
}

const NAME: &str = "demo-project";
const DIGEST_DOMAIN: &[u8] = b"semaprax.project-scaffold.digest.v2\0";
const ARTIFACT_DIGEST: &str =
    "sha256:9826d7d4096543304b4d9c5d2c5f6d7454dd7e49c8cb7f72233a8f4ca785a7a5";
const FILE_DIGESTS: [&str; 5] = [
    "sha256:abf54a4e33e0f6fa1a6be76dc0d324b713de081bc2529b7cc2b2598477e643ec",
    "sha256:71282a5e4cb99df5d2363246aade5ba0b1ba552a79296f1a9d571924bf42d5f0",
    "sha256:158830289b7204499bd5ab0854ecf57caaa3e2654e6de36aab387ba94f869db3",
    "sha256:f5508160f8d4bd6a406b9a9a51e7765146a79185f6e042cb7b9b8def7765e975",
    "sha256:e570c4d28171cd826038c3f881a51d87693ef1071e14a3c6323d0c69815d8a00",
];
const PATHS: [&str; 5] = [
    "README.md",
    "AGENTS.md",
    "semaprax.toml",
    "src/app.spx",
    "src/tests.spx",
];

fn expected_files() -> [Vec<u8>; 5] {
    [
        b"# demo-project\n\nA small calculator project created by SEMAPRAX.\n\n```sh\nsemaprax check .\nsemaprax test .\nsemaprax run .\nsemaprax build . --target web -o web\n```\n\nRead `AGENTS.md` before editing the source, whether you are a person or a\ncoding agent: it lists the commands and the rules that differ from other\nlanguages.\n".to_vec(),
        b"# Agent guide for demo-project\n\nThis is a SEMAPRAX project. `semaprax.toml` lists its modules; the compiler\nis the authority on what the language admits. Before writing source, list\nthe language topics with `semaprax help language topics` and read only the one\nyou need with `semaprax help language <topic>`.\n\n## Commands\n\n- `semaprax check .` parses, resolves, type-checks, and verifies every module.\n- `semaprax test .` runs `demo_project.tests`; `semaprax run .` runs the entry and prints its `i64`.\n- `semaprax fmt <file>` rewrites one file in canonical form.\n- `semaprax build . --target web -o dist/web` emits a browser package.\n- `semaprax help <command>` prints one command's exact grammar.\n\n## Rules that differ from other languages\n\n- Every file starts with `module dotted.name;`, and every declaration carries\n  `@id(\"...\")`. The id is the stable identity: rename freely, never change an id.\n- A function body is statements followed by exactly one tail expression. There\n  is no `return`, `break`, range `for`, `else if`, cast, tuple, or unit value.\n- `if` always has `else`; a `while` body ends with the bool that decides\n  whether to loop again.\n- Contracts are `requires` and `ensures` lines; effects are `permit` at module\n  level plus `uses` on every function that performs or calls into one.\n- Check the whole project, not one file: modules import each other, so a\n  single file reports `SPX-G172` or `SPX-T105`.\n- A new module must be listed in `sources` in `semaprax.toml`, and a test\n  module in `tests`.\n- Tests live in the `tests` module: `fn main() -> i64` returns 0 on success, and\n  every `fn test_<name>() -> i64` with an `@id` runs as a named case that\n  `semaprax test .` reports on failure.\n- Diagnostics carry stable `SPX-` codes and, where the compiler knows the fix,\n  a `help:` line. Plain output is smaller than `--json`, which is for tools.\n\n## Installed Agent Skill workflow\n\nGenerated from `semaprax agent skill`; each verb names its authority class:\n\n- `apply` (source_write): `semaprax apply-semantic-workspace-change-evidence <root> <proposal.json> <evidence.json>`\n- `context` (read_only): `semaprax context <file|project> <symbol|stable-id> [--direction forward|reverse|both] [--depth N] [--max-bytes N] [--max-nodes N] [--filters ...]`\n- `impact` (read_only): `semaprax impact <file> <patch.spatch> [--depth N] [--max-bytes N] [--max-nodes N]`\n- `inspect` (read_only): `semaprax graph <file>`\n- `propose` (candidate_only): `semaprax change preview <project> <operation> ... [--evidence|--structural-diff]`\n- `publish` (publication): `semaprax project-candidate-git-publish <manifest> <capsule.json> <approved-candidate-digest> <host-policy.json>`\n- `rebase` (candidate_only): `semaprax change rebase <base-project> <operation> ... --onto <onto-project> [--revision digest] [--onto-revision digest]`\n- `repair` (source_write): `semaprax repair <file> <repair-id> --persistent-id <persistent-id>`\n- `review` (read_only): `semaprax review <file> <patch.spatch>`\n- `test` (test_execute): `semaprax test [<dir>|semaprax.toml|--manifest-path path] [--json] [--max-steps N] [--max-bytes N]`\n".to_vec(),
        b"schema = \"semaprax.project.v1\"\nname = \"demo-project\"\nentry = \"demo_project.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\nweb_exports = [\"demo-project.add\"]\ntests = [\"demo_project.tests\"]\n".to_vec(),
        b"module demo_project.app;\n\n@id(\"demo-project.add\")\nfn add(left: i64, right: i64) -> i64\n{\n    left + right\n}\n\n@id(\"demo-project.app.main\")\nfn main() -> i64\n{\n    add(19, 23)\n}\n".to_vec(),
        b"module demo_project.tests;\n\n@id(\"demo-project.tests.main\")\nfn main() -> i64\n{\n    if 19 + 23 == 42 { 0 } else { 1 }\n}\n".to_vec(),
    ]
}

fn assert_digest(value: &str) {
    assert!(value.starts_with("sha256:"), "{value}");
    assert_eq!(value.len(), "sha256:".len() + 64, "{value}");
    assert!(value["sha256:".len()..]
        .bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)));
}

fn artifact_digest(bytes_without_digest: &[u8]) -> String {
    domain_digest(DIGEST_DOMAIN, bytes_without_digest)
}

#[test]
fn derivation_is_literal_ordered_deterministic_and_self_replaying() {
    let derived = derive_project_scaffold_v1(NAME, "calculator").unwrap();
    assert_eq!(derived.schema(), "semaprax.project-scaffold.v2");
    assert_eq!(derived.template(), "calculator");
    assert_eq!(derived.project_schema(), "semaprax.project.v1");
    assert_eq!(derived.project_name(), NAME);
    assert_digest(derived.digest());
    assert_eq!(derived.digest(), ARTIFACT_DIGEST);
    assert_eq!(derived.canonical_bytes().len(), 5100);

    let expected = expected_files();
    assert_eq!(derived.files().len(), PATHS.len());
    for (index, ((file, path), bytes)) in
        derived.files().iter().zip(PATHS).zip(expected).enumerate()
    {
        assert_eq!(file.path(), path);
        assert_eq!(file.bytes(), bytes);
        assert_digest(file.sha256());
        assert_eq!(file.sha256(), sha256(file.bytes()));
        assert_eq!(file.sha256(), FILE_DIGESTS[index]);
    }

    let again = derive_project_scaffold_v1(NAME, "calculator").unwrap();
    assert_eq!(again.canonical_bytes(), derived.canonical_bytes());
    assert_eq!(again.digest(), derived.digest());

    let canonical = derived.canonical_bytes();
    let replayed =
        replay_project_scaffold_v1(NAME, "calculator", &canonical, derived.digest()).unwrap();
    assert_eq!(replayed.schema(), derived.schema());
    assert_eq!(replayed.template(), derived.template());
    assert_eq!(replayed.project_schema(), derived.project_schema());
    assert_eq!(replayed.project_name(), derived.project_name());
    assert_eq!(replayed.canonical_bytes(), derived.canonical_bytes());
    assert_eq!(replayed.digest(), derived.digest());
    for (left, right) in replayed.files().iter().zip(derived.files()) {
        assert_eq!(left.path(), right.path());
        assert_eq!(left.bytes(), right.bytes());
        assert_eq!(left.sha256(), right.sha256());
    }
}

/// `AGENTS.md`'s `## Installed Agent Skill workflow` section is generated
/// from the real, installed `semaprax.agent-skill.v1` bundle's
/// `PUBLIC_WORKFLOW` table, not hand-copied: every verb the installed bundle
/// currently publishes appears with its exact authority class and CLI usage
/// (the positive case), the bullet count matches the table exactly so a
/// stale or duplicated line cannot hide (the completeness case), and a verb
/// name the installed bundle does not publish never appears as a workflow
/// bullet (the negative case the generator's own vacuous-test trap is
/// deleting: it would still be easy to pass a test that only checks the
/// section header exists).
#[test]
fn agents_md_lists_every_installed_public_workflow_verb_and_nothing_else() {
    use semaprax::agent_skill_bundle::PUBLIC_WORKFLOW;

    let derived = derive_project_scaffold_v1(NAME, "calculator").unwrap();
    let agents = derived.files()[1].utf8();
    let workflow_section = agents
        .split("## Installed Agent Skill workflow\n")
        .nth(1)
        .expect("AGENTS.md must carry the installed Agent Skill workflow section");

    // Positive case: every verb the installed bundle currently publishes is
    // listed, paired with its exact authority class and CLI usage.
    for verb in PUBLIC_WORKFLOW {
        let line = format!(
            "- `{}` ({}): `{}`\n",
            verb.verb, verb.authority_class, verb.cli_usage
        );
        assert!(
            workflow_section.contains(&line),
            "installed verb `{}` is missing from AGENTS.md: expected line {line:?}",
            verb.verb
        );
    }

    // Completeness case: exactly one bullet per installed verb, no more. This
    // is what catches a verb quietly removed from `PUBLIC_WORKFLOW` while a
    // stale line kept riding along in a hand-maintained copy.
    let bullet_lines = workflow_section
        .lines()
        .filter(|line| line.starts_with("- `"))
        .count();
    assert_eq!(bullet_lines, PUBLIC_WORKFLOW.len());

    // Negative case: a verb name absent from the installed bundle never
    // appears as a workflow bullet, even though it reads like a plausible
    // sibling of the real ones.
    for absent_verb in ["merge", "deploy", "compile", "format"] {
        assert!(
            !PUBLIC_WORKFLOW.iter().any(|verb| verb.verb == absent_verb),
            "test fixture bug: `{absent_verb}` must not itself be an installed verb"
        );
        let bullet = format!("- `{absent_verb}` (");
        assert!(
            !workflow_section.contains(&bullet),
            "`{absent_verb}` is not part of the installed public workflow and must not appear"
        );
    }
}

#[test]
fn names_templates_and_expected_replay_subject_are_bounded() {
    for name in ["", "Bad_Name", "-leading", "a..b"] {
        let error = derive_project_scaffold_v1(name, "calculator").unwrap_err();
        assert_eq!(error[0].code, "SPX-J115", "{name:?}");
    }
    let oversized = "a".repeat(65);
    let error = derive_project_scaffold_v1(&oversized, "calculator").unwrap_err();
    assert_eq!(error[0].code, "SPX-J116");

    let first = derive_project_scaffold_v1("first-project", "calculator").unwrap();
    let second = derive_project_scaffold_v1("second-project", "calculator").unwrap();
    assert_ne!(first.canonical_bytes(), second.canonical_bytes());
    assert_ne!(first.digest(), second.digest());
    assert_eq!(
        replay_project_scaffold_v1(
            "second-project",
            "calculator",
            &second.canonical_bytes(),
            second.digest(),
        )
        .unwrap()
        .project_name(),
        "second-project"
    );
    let error = replay_project_scaffold_v1(
        "first-project",
        "calculator",
        &second.canonical_bytes(),
        second.digest(),
    )
    .unwrap_err();
    assert_eq!(error[0].code, "SPX-J115");
    let error = derive_project_scaffold_v1(NAME, "remote").unwrap_err();
    assert_eq!(error[0].code, "SPX-J115");
}

/// The library template is the standard-library package shape: one library
/// module with a contract, an examples entry, and a conformance test module.
#[test]
fn library_template_derives_the_package_shape_and_replays_only_as_itself() {
    let derived = derive_project_scaffold_v1(NAME, "library").unwrap();
    assert_eq!(derived.schema(), "semaprax.project-scaffold.v2");
    assert_eq!(derived.template(), "library");
    assert_eq!(derived.project_schema(), "semaprax.project.v1");
    assert_digest(derived.digest());
    assert_eq!(
        derived
            .files()
            .iter()
            .map(|file| file.path())
            .collect::<Vec<_>>(),
        [
            "README.md",
            "AGENTS.md",
            "semaprax.toml",
            "src/examples.spx",
            "src/lib.spx",
            "src/tests.spx",
        ]
    );
    assert_eq!(
        derived.files()[1].bytes(),
        calculator_agents_guide().as_bytes()
    );
    let manifest = derived.files()[2].utf8();
    assert!(manifest.contains("entry = \"demo_project.examples\"\n"));
    assert!(manifest.contains("tests = [\"demo_project.tests\"]\n"));
    let lib = derived.files()[4].utf8();
    assert!(lib.starts_with("module demo_project.lib;\n"));
    assert!(lib.contains("@id(\"demo-project.twice\")\n"));
    assert!(lib.contains("    ensures result == value * 2\n"));
    for file in derived.files() {
        assert_eq!(file.sha256(), sha256(file.bytes()));
    }
    let canonical = derived.canonical_bytes();
    assert!(canonical
        .windows(b"\"template\":\"library\"".len())
        .any(|window| window == b"\"template\":\"library\""));
    let replayed =
        replay_project_scaffold_v1(NAME, "library", &canonical, derived.digest()).unwrap();
    assert_eq!(replayed.canonical_bytes(), canonical);
    let calculator = derive_project_scaffold_v1(NAME, "calculator").unwrap();
    assert_ne!(calculator.canonical_bytes(), canonical);
    assert_eq!(calculator.digest(), ARTIFACT_DIGEST);
    let error =
        replay_project_scaffold_v1(NAME, "calculator", &canonical, derived.digest()).unwrap_err();
    assert_eq!(error[0].code, "SPX-J115");
    let error = replay_project_scaffold_v1(
        NAME,
        "library",
        &calculator.canonical_bytes(),
        calculator.digest(),
    )
    .unwrap_err();
    assert_eq!(error[0].code, "SPX-J115");
}

/// Both templates ship the same `AGENTS.md` for the same project name.
fn calculator_agents_guide() -> String {
    String::from_utf8(expected_files()[1].clone()).unwrap()
}

fn replay_error(bytes: &[u8], digest: &str) {
    let error = replay_project_scaffold_v1(NAME, "calculator", bytes, digest).unwrap_err();
    assert_eq!(error[0].code, "SPX-J115");
}

#[test]
fn replay_rejects_noncanonical_and_semantically_reminted_capsules() {
    let artifact = derive_project_scaffold_v1(NAME, "calculator").unwrap();
    let canonical = artifact.canonical_bytes();
    replay_error(&[], artifact.digest());

    let mut trailing = canonical.to_vec();
    trailing.push(b' ');
    replay_error(&trailing, artifact.digest());

    let mut wrong_schema = canonical.to_vec();
    let schema = b"semaprax.project-scaffold.v2";
    let at = wrong_schema
        .windows(schema.len())
        .position(|window| window == schema)
        .unwrap();
    wrong_schema[at + schema.len() - 1] = b'3';
    replay_error(&wrong_schema, artifact.digest());

    let mut wrong_name = canonical.to_vec();
    let at = wrong_name
        .windows(NAME.len())
        .position(|window| window == NAME.as_bytes())
        .unwrap();
    wrong_name[at] = b'x';
    replay_error(&wrong_name, artifact.digest());

    let mut wrong_file = canonical.to_vec();
    let needle = b"calculator project";
    let at = wrong_file
        .windows(needle.len())
        .position(|window| window == needle)
        .unwrap();
    wrong_file[at] = b'C';
    replay_error(&wrong_file, artifact.digest());

    // Recompute both the changed file hash and the top-level capsule digest.
    // Replay must still reject a correctly reminted document because the
    // expected subject is the freshly derived built-in template, not merely a
    // self-consistent attacker-supplied capsule.
    let canonical_text = String::from_utf8(canonical.to_vec()).unwrap();
    let changed_readme = expected_files()[0]
        .windows(b"A small".len())
        .position(|window| window == b"A small")
        .map(|at| {
            let mut bytes = expected_files()[0].clone();
            bytes[at + 2] = b'S';
            bytes
        })
        .unwrap();
    let reminted_file_digest = sha256(&changed_readme);
    let mut reminted = canonical_text
        .replacen("A small calculator", "A Small calculator", 1)
        .replacen(FILE_DIGESTS[0], &reminted_file_digest, 1);
    let digest_member = format!(",\"digest\":\"{}\"", artifact.digest());
    let without_digest = reminted.replacen(&digest_member, "", 1);
    let reminted_digest = artifact_digest(without_digest.as_bytes());
    reminted = reminted.replacen(artifact.digest(), &reminted_digest, 1);
    replay_error(reminted.as_bytes(), &reminted_digest);

    let mut value: serde_json::Value = serde_json::from_slice(&canonical).unwrap();
    let files = value["files"].as_array_mut().unwrap();
    files.swap(0, 1);
    replay_error(&serde_json::to_vec(&value).unwrap(), artifact.digest());

    let mut value: serde_json::Value = serde_json::from_slice(&canonical).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .insert("unknown".to_owned(), serde_json::Value::Bool(true));
    replay_error(&serde_json::to_vec(&value).unwrap(), artifact.digest());

    let oversized = vec![b'x'; 65_536 + 1];
    let error =
        replay_project_scaffold_v1(NAME, "calculator", &oversized, artifact.digest()).unwrap_err();
    assert_eq!(error[0].code, "SPX-J116");

    let exact = vec![b'x'; 65_536];
    let error =
        replay_project_scaffold_v1(NAME, "calculator", &exact, artifact.digest()).unwrap_err();
    assert_eq!(error[0].code, "SPX-J115");
}

const CALCULATOR_TABLES_MANIFEST: &[u8] = b"schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"demo-project\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"demo_project.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\ntests = [\"demo_project.tests\"]\n\n[exports]\nweb = [\"demo-project.add\"]\n";

const LIBRARY_TABLES_MANIFEST: &[u8] = b"schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"demo-project\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"demo_project.examples\"\nsources = [\"src/examples.spx\", \"src/lib.spx\", \"src/tests.spx\"]\ntests = [\"demo_project.tests\"]\n\n[exports]\nweb = [\"demo-project.twice\"]\n";

#[test]
fn tables_layout_derives_a_v3_capsule_and_replays_only_as_itself() {
    let frozen = derive_project_scaffold_v1(NAME, "calculator").unwrap();
    let tables =
        derive_project_scaffold_v1_with_layout(NAME, "calculator", ScaffoldLayout::Tables).unwrap();

    // A distinct capsule schema; the frozen default stays v2 and byte-for-byte
    // unchanged (the `derivation_is_literal_...` test is the byte guard).
    assert_eq!(tables.schema(), "semaprax.project-scaffold.v3");
    assert_eq!(tables.project_schema(), "semaprax.project.v1");
    assert_eq!(tables.template(), "calculator");
    assert_eq!(tables.project_name(), NAME);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&tables.canonical_bytes()).unwrap()["limits"]
            ["files"],
        6
    );
    assert_digest(tables.digest());
    assert_ne!(tables.digest(), frozen.digest());
    assert_ne!(tables.canonical_bytes(), frozen.canonical_bytes());

    // The table capsule carries the extensible manifest, a separate core
    // module, and one stable-ID import; the frozen v2 bytes remain unchanged.
    assert_eq!(tables.files().len(), 6);
    assert_eq!(frozen.files().len(), 5);
    assert_eq!(
        tables
            .files()
            .iter()
            .map(|file| file.path())
            .collect::<Vec<_>>(),
        [
            "README.md",
            "AGENTS.md",
            "semaprax.toml",
            "src/app.spx",
            "src/core.spx",
            "src/tests.spx",
        ]
    );
    assert_eq!(tables.files()[2].bytes(), CALCULATOR_TABLES_MANIFEST);
    assert!(tables.files()[1]
        .utf8()
        .contains("Project v1 function boundaries"));
    assert!(tables.files()[3]
        .utf8()
        .contains("use function @id(\"demo-project.add\") from demo_project.core as add;"));
    assert!(tables.files()[4]
        .utf8()
        .starts_with("module demo_project.core;\n"));
    for file in tables.files() {
        assert_eq!(file.sha256(), sha256(file.bytes()));
    }

    // Deterministic and self-replaying under its own schema.
    let again =
        derive_project_scaffold_v1_with_layout(NAME, "calculator", ScaffoldLayout::Tables).unwrap();
    assert_eq!(again.canonical_bytes(), tables.canonical_bytes());
    let replayed = replay_project_scaffold_v1(
        NAME,
        "calculator",
        &tables.canonical_bytes(),
        tables.digest(),
    )
    .unwrap();
    assert_eq!(replayed.schema(), "semaprax.project-scaffold.v3");
    assert_eq!(replayed.canonical_bytes(), tables.canonical_bytes());

    // The frozen digest cannot validate the table bytes, and vice versa.
    assert!(replay_project_scaffold_v1(
        NAME,
        "calculator",
        &tables.canonical_bytes(),
        frozen.digest()
    )
    .is_err());
    assert!(replay_project_scaffold_v1(
        NAME,
        "calculator",
        &frozen.canonical_bytes(),
        tables.digest()
    )
    .is_err());

    // The library template also lowers to a v3 table capsule.
    let library =
        derive_project_scaffold_v1_with_layout(NAME, "library", ScaffoldLayout::Tables).unwrap();
    assert_eq!(library.schema(), "semaprax.project-scaffold.v3");
    let manifest = library
        .files()
        .iter()
        .find(|file| file.path() == "semaprax.toml")
        .unwrap();
    assert_eq!(manifest.bytes(), LIBRARY_TABLES_MANIFEST);
}

#[test]
fn stdin_stream_text_template_selects_one_native_v25_command() {
    let long_name = "a".repeat(64);
    let long = derive_project_scaffold_v1_with_layout(
        &long_name,
        "stdin-stream-text",
        ScaffoldLayout::Tables,
    )
    .unwrap();
    let replayed_long = replay_project_scaffold_v1(
        &long_name,
        "stdin-stream-text",
        &long.canonical_bytes(),
        long.digest(),
    )
    .unwrap();
    assert_eq!(replayed_long.canonical_bytes(), long.canonical_bytes());
    let command_line = long.files()[2]
        .utf8()
        .lines()
        .find(|line| line.starts_with("function = "))
        .unwrap();
    let command_id = command_line
        .strip_prefix("function = \"")
        .unwrap()
        .strip_suffix('"')
        .unwrap();
    assert!(command_id.len() <= 32);
    let frozen =
        derive_project_scaffold_v1_with_layout(NAME, "stdin-stream-text", ScaffoldLayout::Frozen)
            .unwrap_err();
    assert_eq!(frozen[0].code, "SPX-J115");

    let derived =
        derive_project_scaffold_v1_with_layout(NAME, "stdin-stream-text", ScaffoldLayout::Tables)
            .unwrap();
    assert_eq!(derived.schema(), "semaprax.project-scaffold.v4");
    assert_eq!(derived.project_schema(), "semaprax.project.v25");
    let descriptor: serde_json::Value = serde_json::from_slice(&derived.canonical_bytes()).unwrap();
    assert_eq!(descriptor["schema"], "semaprax.project-scaffold.v4");
    assert_eq!(descriptor["project_schema"], "semaprax.project.v25");
    assert_eq!(
        derived
            .files()
            .iter()
            .map(|file| file.path())
            .collect::<Vec<_>>(),
        [
            "README.md",
            "AGENTS.md",
            "semaprax.toml",
            "src/app.spx",
            "src/input.spx",
            "src/tests.spx",
        ]
    );

    let manifest = derived.files()[2].utf8();
    assert!(manifest.contains("profile = \"language-command-io.stream-text.v1\""));
    assert!(manifest.contains("sources = [\"src/app.spx\", \"src/input.spx\", \"src/tests.spx\"]"));
    assert!(manifest.contains("web = [\"demo-project.command\"]"));
    assert!(manifest.contains("function = \"demo-project.command\""));
    assert!(manifest.contains("input = \"argv-utf8+stdin-stream.v1\""));
    assert!(manifest.contains("required = [\"process.args.read\", \"process.stderr.write\", \"process.stdin.read\", \"process.stdout.write\"]"));
    assert_eq!(manifest.matches("web = [").count(), 1);
    assert_eq!(manifest.matches("function = ").count(), 1);

    let app = derived.files()[3].utf8();
    assert!(app.contains("@id(\"demo-project.command\")"));
    assert!(app.contains("as normalize;"));
    assert!(app.contains("normalize(\" ready \");"));
    assert!(app.contains("fn main() -> i64"));
    let input = derived.files()[4].utf8();
    for operation in [
        "stdin_stream_open()",
        "stdin_stream_eof(reader)",
        "stdin_stream_chunk(reader)",
        "stdin_stream_next(reader)",
        "fn normalize(text: string) -> string",
        "string_trim(text)",
    ] {
        assert!(input.contains(operation), "missing `{operation}`");
    }
    let guide = derived.files()[1].utf8();
    assert!(guide.contains("doctor --profile` reports compiler support"));
    assert!(guide.contains("Process each borrowed chunk"));
    assert!(!guide.contains("--target web"));
    assert!(!guide.contains("`if` always has `else`"));
    assert!(!guide.contains("body ends with the bool"));
    let tests = derived.files()[5].utf8();
    assert!(tests.contains("demo-project.tests.main"));
    assert!(tests.contains("from demo_project.input as normalize;"));
    assert!(tests.contains("let marker = normalize(\" ready \");"));
    let replayed = replay_project_scaffold_v1(
        NAME,
        "stdin-stream-text",
        &derived.canonical_bytes(),
        derived.digest(),
    )
    .unwrap();
    assert_eq!(replayed.canonical_bytes(), derived.canonical_bytes());
}

#[test]
fn stdin_stream_data_template_selects_one_native_v27_command_and_borrowed_vec_helper() {
    let frozen =
        derive_project_scaffold_v1_with_layout(NAME, "stdin-stream-data", ScaffoldLayout::Frozen)
            .unwrap_err();
    assert_eq!(frozen[0].code, "SPX-J115");

    let derived =
        derive_project_scaffold_v1_with_layout(NAME, "stdin-stream-data", ScaffoldLayout::Tables)
            .unwrap();
    assert_eq!(derived.schema(), "semaprax.project-scaffold.v6");
    assert_eq!(derived.project_schema(), "semaprax.project.v27");
    assert_eq!(
        derived
            .files()
            .iter()
            .map(|file| file.path())
            .collect::<Vec<_>>(),
        [
            "README.md",
            "AGENTS.md",
            "semaprax.toml",
            "src/app.spx",
            "src/input.spx",
            "src/tests.spx",
        ]
    );

    let manifest = derived.files()[2].utf8();
    assert!(manifest.contains("profile = \"language-command-io.stream-data.v1\""));
    assert!(manifest.contains("sources = [\"src/app.spx\", \"src/input.spx\", \"src/tests.spx\"]"));
    assert!(manifest.contains("web = [\"demo-project.command\"]"));
    assert!(manifest.contains("function = \"demo-project.command\""));
    assert!(manifest.contains("input = \"argv-utf8+stdin-stream.v1\""));
    assert!(manifest.contains("required = [\"process.args.read\", \"process.stderr.write\", \"process.stdin.read\", \"process.stdout.write\"]"));

    let app = derived.files()[3].utf8();
    assert!(app.contains("stdin_stream_open()"));
    assert!(app.contains("stdin_stream_eof(reader)"));
    assert!(app.contains("stdin_stream_chunk(reader)"));
    assert!(app.contains("stdin_stream_next(reader)"));
    assert!(app.contains("vec_with_capacity<i64>(1usize)"));
    let input = derived.files()[4].utf8();
    assert!(input.contains("fn count(values: borrow Vec<i64>) -> usize"));
    assert!(input.contains("vec_len<i64>(values)"));
    assert!(input.contains("vec_get<i64>(values, index)"));
    let guide = derived.files()[1].utf8();
    assert!(guide.contains("fixed-capacity sample, not an input buffer"));
    assert!(guide.contains("Web, Wasm, npm, and interpreter execution are not admitted"));

    let replayed = replay_project_scaffold_v1(
        NAME,
        "stdin-stream-data",
        &derived.canonical_bytes(),
        derived.digest(),
    )
    .unwrap();
    assert_eq!(replayed.canonical_bytes(), derived.canonical_bytes());
}

#[test]
fn stdin_stream_collection_record_template_selects_project_v31_and_replays() {
    let frozen = derive_project_scaffold_v1_with_layout(
        NAME,
        PROJECT_SCAFFOLD_TEMPLATE_STDIN_STREAM_COLLECTION_RECORD,
        ScaffoldLayout::Frozen,
    )
    .unwrap_err();
    assert_eq!(frozen[0].code, "SPX-J115");

    let derived = derive_project_scaffold_v1_with_layout(
        NAME,
        PROJECT_SCAFFOLD_TEMPLATE_STDIN_STREAM_COLLECTION_RECORD,
        ScaffoldLayout::Tables,
    )
    .unwrap();
    assert_eq!(derived.schema(), "semaprax.project-scaffold.v7");
    assert_eq!(derived.project_schema(), "semaprax.project.v31");
    assert_eq!(
        derived
            .files()
            .iter()
            .map(|file| file.path())
            .collect::<Vec<_>>(),
        [
            "README.md",
            "AGENTS.md",
            "semaprax.toml",
            "src/app.spx",
            "src/core.spx",
            "src/tests.spx",
        ]
    );
    let manifest = derived.files()[2].utf8();
    assert!(manifest.contains("profile = \"language-command-io.collection-record.v1\""));
    assert!(manifest.contains("input = \"argv-utf8+stdin-stream.v1\""));
    assert!(manifest.contains("matrix = [\"native64\"]"));
    assert!(manifest.contains("required = [\"process.args.read\", \"process.stderr.write\", \"process.stdin.read\", \"process.stdout.write\"]"));
    let core = derived.files()[4].utf8();
    assert!(core.contains("fn inspect(value: borrow Report) -> i64"));
    assert!(core.contains("vec_len<string>(value.items)"));
    assert!(core.contains("metrics: Metrics"));
    let guide = derived.files()[1].utf8();
    assert!(guide.contains("current-head execution qualification is pending"));
    assert!(guide.contains("native64"));

    let replayed = replay_project_scaffold_v1(
        NAME,
        PROJECT_SCAFFOLD_TEMPLATE_STDIN_STREAM_COLLECTION_RECORD,
        &derived.canonical_bytes(),
        derived.digest(),
    )
    .unwrap();
    assert_eq!(replayed.canonical_bytes(), derived.canonical_bytes());
}

#[test]
fn source_command_file_text_template_selects_native_v26_and_decimal_dependency() {
    let long_name = "a".repeat(64);
    let long = derive_project_scaffold_v1_with_layout(
        &long_name,
        "source-command-file-text",
        ScaffoldLayout::Tables,
    )
    .unwrap();
    let command_line = long.files()[2]
        .utf8()
        .lines()
        .find(|line| line.starts_with("function = "))
        .unwrap();
    let command_id = command_line
        .strip_prefix("function = \"")
        .unwrap()
        .strip_suffix('"')
        .unwrap();
    assert!(command_id.len() <= 32);

    let frozen = derive_project_scaffold_v1_with_layout(
        NAME,
        "source-command-file-text",
        ScaffoldLayout::Frozen,
    )
    .unwrap_err();
    assert_eq!(frozen[0].code, "SPX-J115");

    let derived = derive_project_scaffold_v1_with_layout(
        NAME,
        "source-command-file-text",
        ScaffoldLayout::Tables,
    )
    .unwrap();
    assert_eq!(derived.schema(), "semaprax.project-scaffold.v5");
    assert_eq!(derived.project_schema(), "semaprax.project.v26");
    assert_eq!(
        derived
            .files()
            .iter()
            .map(|file| file.path())
            .collect::<Vec<_>>(),
        [
            "README.md",
            "AGENTS.md",
            "semaprax.toml",
            "src/app.spx",
            "src/tests.spx",
            "digits",
        ]
    );

    let manifest = derived.files()[2].utf8();
    assert!(manifest.contains("profile = \"source-command.v1\""));
    assert!(manifest.contains("input = \"argv-utf8+file-text.v1\""));
    assert!(manifest.contains("std.int.decimal = \"=0.1.0\""));
    assert!(manifest.contains("matrix = [\"native64\"]"));
    assert!(manifest.contains("function = \"demo-project.command\""));
    assert!(manifest.contains("required = [\"fs.read\", \"process.args.read\", \"process.stderr.write\", \"process.stdout.write\"]"));

    let app = derived.files()[3].utf8();
    for stable_id in [
        "std.int.decimal.canonicalize",
        "std.int.decimal.add",
        "std.int.decimal.divide",
        "demo-project.command",
    ] {
        assert!(app.contains(stable_id), "missing `{stable_id}`");
    }
    assert_eq!(derived.files()[5].bytes(), b"000999999999999999999999");
    let guide = derived.files()[1].utf8();
    assert!(guide.contains("semaprax help library std.int.decimal"));
    assert!(guide.contains("function exceeds\n4,096 loan program points"));
    assert!(!guide.contains("--target web"));

    let replayed = replay_project_scaffold_v1(
        NAME,
        "source-command-file-text",
        &derived.canonical_bytes(),
        derived.digest(),
    )
    .unwrap();
    assert_eq!(replayed.canonical_bytes(), derived.canonical_bytes());
}

/// The service template composes bundled standard-library dependencies through
/// the extensible table manifest. It only
/// derives under `ScaffoldLayout::Tables`: the frozen layout has no
/// `[dependencies]` table, so that pairing is refused before anything is
/// rendered, and it still passes `validate_rendered_project`'s in-memory
/// check-and-test gate exactly like the calculator and library templates do.
#[test]
fn service_template_composes_bundled_dependencies_and_only_derives_under_tables_layout() {
    let frozen_error =
        derive_project_scaffold_v1_with_layout(NAME, "service", ScaffoldLayout::Frozen)
            .unwrap_err();
    assert_eq!(frozen_error[0].code, "SPX-J115");

    let derived =
        derive_project_scaffold_v1_with_layout(NAME, "service", ScaffoldLayout::Tables).unwrap();
    assert_eq!(derived.schema(), "semaprax.project-scaffold.v3");
    assert_eq!(derived.template(), "service");
    assert_eq!(derived.project_schema(), "semaprax.project.v1");
    assert_eq!(derived.project_name(), NAME);
    assert_digest(derived.digest());
    assert_eq!(
        derived
            .files()
            .iter()
            .map(|file| file.path())
            .collect::<Vec<_>>(),
        [
            "README.md",
            "AGENTS.md",
            "semaprax.toml",
            "src/app.spx",
            "src/core.spx",
            "src/tests.spx",
            "service-config.schema.json",
            "service.config.json",
            "service-host-adapter-request.json",
        ]
    );
    for file in derived.files() {
        assert_eq!(file.sha256(), sha256(file.bytes()));
        assert!(
            !file.utf8().contains("{{"),
            "{} left an unrendered placeholder",
            file.path()
        );
    }

    let manifest = derived.files()[2].utf8();
    assert!(manifest.contains("schema = \"semaprax.manifest.v1\"\n"));
    assert!(manifest.contains("profile = \"useful-data.v1\"\n"));
    assert!(manifest.contains("entry = \"demo_project.app\"\n"));
    assert!(manifest.contains("sources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\n"));
    assert!(manifest.contains("tests = [\"demo_project.tests\"]\n"));
    assert!(manifest.contains(
        "web = [\"demo_project.core.identifier_is_valid\", \"demo_project.core.method_is_rejected\"]\n"
    ));
    assert!(manifest.contains(
        "[dependencies]\nstd.auth = \"=0.1.0\"\nstd.db = \"=0.1.0\"\nstd.export.policy = \"=0.1.0\"\nstd.http = \"=0.1.0\"\nstd.jobs = \"=0.1.0\"\nstd.log = \"=0.1.0\"\nstd.log.redact = \"=0.1.0\"\nstd.metrics = \"=0.1.0\"\nstd.tracing = \"=0.1.0\"\nstd.webhook = \"=0.1.0\"\n"
    ));

    let agents = derived.files()[1].utf8();
    assert!(agents.contains("Project v1 function boundaries"));
    assert!(agents.contains("This template's dependencies"));
    assert!(agents.contains("demo_project.core"));

    let app = derived.files()[3].utf8();
    assert!(app.starts_with("module demo_project.app;\n"));
    assert!(app.contains("@id(\"demo-project.app.main\")\n"));

    let core = derived.files()[4].utf8();
    assert!(core.starts_with("module demo_project.core;\n"));
    assert!(
        core.contains("use function @id(\"std.auth.password.policy_within_bounds\") from std.auth")
    );
    assert!(core.contains("use function @id(\"std.jobs.claim.is_legal\") from std.jobs"));
    assert!(core.contains(
        "use function @id(\"std.metrics.try-admit-labeled-series-guarded\") from std.metrics"
    ));
    assert!(core.contains(
        "use function @id(\"std.tracing.trace_context_fields_admitted_guarded\") from std.tracing"
    ));
    assert!(core.contains(
        "use function @id(\"std.export.policy.export_admitted\") from std.export.policy"
    ));
    assert!(agents.contains("they neither hash a password, open a socket or database"));

    // Deterministic and self-replaying under its own schema.
    let again =
        derive_project_scaffold_v1_with_layout(NAME, "service", ScaffoldLayout::Tables).unwrap();
    assert_eq!(again.canonical_bytes(), derived.canonical_bytes());
    assert_eq!(again.digest(), derived.digest());
    let replayed = replay_project_scaffold_v1(
        NAME,
        "service",
        &derived.canonical_bytes(),
        derived.digest(),
    )
    .unwrap();
    assert_eq!(replayed.canonical_bytes(), derived.canonical_bytes());

    // A service capsule does not replay as a library, and vice versa.
    let library =
        derive_project_scaffold_v1_with_layout(NAME, "library", ScaffoldLayout::Tables).unwrap();
    let error = replay_project_scaffold_v1(
        NAME,
        "library",
        &derived.canonical_bytes(),
        derived.digest(),
    )
    .unwrap_err();
    assert_eq!(error[0].code, "SPX-J115");
    let error = replay_project_scaffold_v1(
        NAME,
        "service",
        &library.canonical_bytes(),
        library.digest(),
    )
    .unwrap_err();
    assert_eq!(error[0].code, "SPX-J115");

    // A different project name changes both the manifest and the digest.
    let other =
        derive_project_scaffold_v1_with_layout("other-project", "service", ScaffoldLayout::Tables)
            .unwrap();
    assert_ne!(other.canonical_bytes(), derived.canonical_bytes());
    assert_ne!(other.digest(), derived.digest());
}

/// The checked-in task-service fixture is a named projection of the service
/// scaffold. Normalize only intentional package/module names, the fixture's
/// version, reference-README path, and its module-scoped versus scaffold
/// package-scoped declaration IDs; the manifest and executable sources must
/// otherwise remain byte-identical.
#[test]
fn checked_in_task_service_matches_the_normalized_service_projection() {
    fn normalize(bytes: &str, package: &str, module: &str) -> String {
        bytes
            .replace(package, "{{package}}")
            .replace(module, "{{module}}")
            .replace("{{package}}.", "{{declaration}}.")
            .replace("{{module}}.app.", "{{declaration}}.app.")
            .replace("{{module}}.core.", "{{declaration}}.")
            .replace("{{module}}.tests.", "{{declaration}}.tests.")
            .replace(
                "examples/task-service-project/README.md",
                "{{reference_readme}}",
            )
            .replace(
                "examples/{{package}}-project/README.md",
                "{{reference_readme}}",
            )
            .replace("version = \"0.1.0\"", "version = \"{{version}}\"")
            .replace("version = \"1.0.0\"", "version = \"{{version}}\"")
    }

    let derived = derive_project_scaffold_v1_with_layout(
        "scaffold-parity",
        "service",
        ScaffoldLayout::Tables,
    )
    .unwrap();
    for (path, reference) in [
        (
            "semaprax.toml",
            include_str!("../../examples/task-service-project/semaprax.toml"),
        ),
        (
            "src/app.spx",
            include_str!("../../examples/task-service-project/src/app.spx"),
        ),
        (
            "src/core.spx",
            include_str!("../../examples/task-service-project/src/core.spx"),
        ),
        (
            "src/tests.spx",
            include_str!("../../examples/task-service-project/src/tests.spx"),
        ),
        (
            "service-config.schema.json",
            include_str!("../../examples/task-service-project/service-config.schema.json"),
        ),
        (
            "service.config.json",
            include_str!("../../examples/task-service-project/service.config.json"),
        ),
        (
            "service-host-adapter-request.json",
            include_str!("../../examples/task-service-project/service-host-adapter-request.json"),
        ),
    ] {
        let generated = derived
            .files()
            .iter()
            .find(|file| file.path() == path)
            .unwrap_or_else(|| panic!("missing service scaffold file `{path}`"))
            .utf8();
        assert_eq!(
            normalize(generated, "scaffold-parity", "scaffold_parity"),
            normalize(reference, "task-service", "task_service"),
            "the checked-in reference drifted from the normalized service projection at `{path}`"
        );
    }
}

#[test]
fn service_scaffold_configuration_is_closed_and_credential_free() {
    let derived = derive_project_scaffold_v1_with_layout(
        "service-config-contract",
        "service",
        ScaffoldLayout::Tables,
    )
    .unwrap();
    let file = |path: &str| {
        derived
            .files()
            .iter()
            .find(|file| file.path() == path)
            .unwrap_or_else(|| panic!("missing service configuration file `{path}`"))
            .utf8()
    };
    let schema: serde_json::Value =
        serde_json::from_str(file("service-config.schema.json")).unwrap();
    let descriptor: serde_json::Value = serde_json::from_slice(&derived.canonical_bytes()).unwrap();
    assert_eq!(descriptor["limits"]["files"], 9);
    replay_project_scaffold_v1(
        "service-config-contract",
        "service",
        &derived.canonical_bytes(),
        derived.digest(),
    )
    .unwrap();
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["required"],
        serde_json::json!(["schema", "mode", "database", "http", "secrets", "telemetry"])
    );
    for object in ["database", "http", "secrets", "telemetry"] {
        assert_eq!(
            schema["properties"][object]["additionalProperties"], false,
            "{object} configuration must remain closed"
        );
    }
    assert_eq!(
        schema["properties"]["database"]["properties"]["adapter"]["enum"],
        serde_json::json!(["fixture", "snapshot", "sqlite"])
    );
    assert_eq!(
        schema["allOf"][1]["then"]["properties"]["database"]["properties"]["adapter"]["enum"],
        serde_json::json!(["snapshot", "sqlite"]),
        "host configuration selects one of the named state profiles"
    );
    assert_eq!(
        schema["allOf"][1]["then"]["properties"]["database"]["properties"]["dsn_secret_ref"]
            ["const"],
        serde_json::Value::Null,
        "host configuration never interprets a DSN as snapshot storage"
    );
    assert_eq!(
        schema["properties"]["telemetry"]["properties"]["adapter"]["enum"],
        serde_json::json!([
            "fixture",
            "semaprax-json-events",
            "semaprax-json-events-v2",
            "otlp-http-json"
        ]),
        "the generated contract names each implemented telemetry profile"
    );

    let fixture: serde_json::Value = serde_json::from_str(file("service.config.json")).unwrap();
    assert_eq!(fixture["schema"], "semaprax.service-config.v1");
    assert_eq!(fixture["mode"], "fixture");
    assert_eq!(fixture["database"]["adapter"], "fixture");
    assert_eq!(fixture["http"]["adapter"], "fixture");
    assert_eq!(fixture["telemetry"]["adapter"], "fixture");
    let adapter_request: serde_json::Value =
        serde_json::from_str(file("service-host-adapter-request.json")).unwrap();
    assert_eq!(
        adapter_request["schema"],
        "semaprax.service-host-adapter-request.v1"
    );
    assert_eq!(adapter_request["mode"], "fixture");
    assert_eq!(adapter_request["capabilities"], serde_json::json!([]));
    assert_eq!(adapter_request["database"]["adapter"], "fixture");
    assert_eq!(adapter_request["http"]["adapter"], "fixture");
    assert_eq!(adapter_request["telemetry"]["adapter"], "fixture");
    for pointer in [
        "/database/dsn_secret_ref",
        "/http/listen_origin",
        "/secrets/password_pepper_ref",
        "/secrets/session_signing_key_ref",
        "/secrets/webhook_signing_key_ref",
        "/telemetry/endpoint_origin",
    ] {
        assert_eq!(fixture.pointer(pointer), Some(&serde_json::Value::Null));
    }
    for forbidden in [
        "secret-value",
        "postgres://",
        "postgresql://",
        "http://",
        "https://",
    ] {
        assert!(!file("service.config.json").contains(forbidden));
    }
    for refused in ["postgresql", "otlp-grpc"] {
        assert!(
            !schema.to_string().contains(refused),
            "unsupported adapter label `{refused}` must not enter the generated configuration vocabulary"
        );
    }
}

/// Issue #2918: the generated test must fail when the generated code is
/// wrong, in every template that has a function of its own.
/// `source-command-file-text` has none besides its command.
#[test]
fn breaking_the_generated_function_fails_the_generated_test() {
    for (template, path, from, to) in [
        ("calculator", "src/core.spx", "left + right", "left - right"),
        (
            "library",
            "src/lib.spx",
            "    value * 2\n}",
            "    value * 3\n}",
        ),
        (
            "service",
            "src/core.spx",
            "task_owner_account_id == session_account_id\n",
            "task_owner_account_id != session_account_id\n",
        ),
        (
            "stdin-stream-text",
            "src/input.spx",
            "string_trim(text)",
            "text",
        ),
        (
            "stdin-stream-data",
            "src/input.spx",
            "{ index }",
            "{ 0usize }",
        ),
        (
            "stdin-stream-collection-record",
            "src/core.spx",
            "selected: 10",
            "selected: 11",
        ),
    ] {
        let scaffold =
            derive_project_scaffold_v1_with_layout(NAME, template, ScaffoldLayout::Current)
                .unwrap();
        let root = crate::temp_dir::TempDir::new(&format!("scaffold-broken-{template}"));
        for file in scaffold.files() {
            let target = root.join(file.path());
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            let mut text = file.utf8().to_owned();
            if file.path() == path {
                assert!(text.contains(from), "{template}: {text}");
                text = text.replacen(from, to, 1);
            }
            std::fs::write(&target, text).unwrap();
        }
        let tested = with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
            snapshot.execute_test(&Default::default())
        });
        root.close().unwrap();
        // A violated contract is a failing test as well as a nonzero result.
        if let Ok(tested) = tested {
            assert_ne!(
                tested.outcome(),
                &semaprax::project::ProjectExecutionOutcome::Returned(0),
                "`{template}` tests pass with a broken function"
            );
        }
    }
}

#[test]
fn current_guidance_capsule_preserves_legacy_sources_and_replays_all_templates() {
    for template in PROJECT_SCAFFOLD_TEMPLATES {
        let legacy = derive_project_scaffold_v1_with_layout(
            "current-guide",
            template,
            ScaffoldLayout::Tables,
        )
        .unwrap();
        let current = derive_project_scaffold_v1_with_layout(
            "current-guide",
            template,
            ScaffoldLayout::Current,
        )
        .unwrap();
        assert_eq!(
            current.schema(),
            semaprax::project::PROJECT_SCAFFOLD_SCHEMA_V9
        );
        let previous = derive_project_scaffold_v1_with_layout(
            "current-guide",
            template,
            ScaffoldLayout::CurrentV8,
        )
        .unwrap();
        assert_eq!(
            previous.schema(),
            semaprax::project::PROJECT_SCAFFOLD_SCHEMA_V8
        );
        assert!(previous.files()[1]
            .utf8()
            .contains("is no range `for`, cast"));
        assert!(!current.files()[1].utf8().contains("is no range `for`"));
        assert!(current.files()[1].utf8().contains("`for i in a..b`"));
        assert_eq!(current.project_schema(), legacy.project_schema());
        assert_ne!(current.digest(), legacy.digest());
        // v9 adds the ignore file; v8 keeps the earlier inventory and bytes.
        assert_eq!(previous.files().len(), legacy.files().len());
        assert_eq!(current.files().len(), legacy.files().len() + 1);
        let ignore = current.files().last().unwrap();
        assert_eq!(ignore.path(), ".gitignore");
        assert_eq!(ignore.utf8(), "/app\n/dist/\n/web/\n");
        for (old, new) in legacy.files().iter().zip(current.files()) {
            assert_eq!(old.path(), new.path());
            if template == "calculator" && old.path() == "src/tests.spx" {
                assert!(new.utf8().contains("add(19, 23) == 42"));
            } else if old.path() != "AGENTS.md" {
                assert_eq!(old.bytes(), new.bytes(), "{template}: {}", old.path());
                assert_eq!(old.sha256(), new.sha256());
            } else {
                let guide = new.utf8();
                assert!(
                    guide.contains("semaprax help language author:routes"),
                    "{template}"
                );
                assert!(
                    guide.contains("semaprax help language author:lexical-exits"),
                    "{template}"
                );
                assert!(
                    guide.contains("A `while` condition decides whether to loop"),
                    "{template}"
                );
                assert!(!guide.contains("is no `return`, `break`"), "{template}");
                assert!(
                    !guide.contains("body ends with the bool that decides"),
                    "{template}"
                );
                assert!(new.bytes().len() <= old.bytes().len() + 1024);
                assert_ne!(old.sha256(), new.sha256());
            }
        }
        for artifact in [&legacy, &previous, &current] {
            let replay = replay_project_scaffold_v1(
                "current-guide",
                template,
                &artifact.canonical_bytes(),
                artifact.digest(),
            )
            .unwrap();
            assert_eq!(replay.canonical_bytes(), artifact.canonical_bytes());
        }
        let bytes = current.canonical_bytes();
        assert_eq!(
            replay_project_scaffold_v1("current-guide", template, &bytes, legacy.digest())
                .unwrap_err()[0]
                .code,
            "SPX-J115"
        );
        let forged =
            String::from_utf8(bytes)
                .unwrap()
                .replacen(current.schema(), legacy.schema(), 1);
        assert_eq!(
            replay_project_scaffold_v1(
                "current-guide",
                template,
                forged.as_bytes(),
                current.digest()
            )
            .unwrap_err()[0]
                .code,
            "SPX-J115"
        );
    }
}
