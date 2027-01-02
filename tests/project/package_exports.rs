//! Package exports v1 through authenticated subjects (`docs/PACKAGE-EXPORTS-V1.md`).
use std::fs;
use std::path::Path;

use crate::dependency_fixture::{self, report, subject};
use crate::image_project::ProjectFixture;
use crate::standalone_cli::{cli, stderr, stdout};
use semaprax::package_lock_v3::verify_dependency_subject;
use semaprax::project::ProjectProgram;
use serde_json::{json, Value};

const SUBJECT: &str = "vendor/codec.json";
const EXPORTS: &str = r#"export v1 {
    function "acme.codec.wrap";
    type "acme.codec.token";
    effects {}
}
"#;
// `acme.codec.hide` and `acme.codec.wrap` have one length, so a forger can
// swap them without disturbing any recorded byte count.
const BODY: &str = r#"
@id("acme.codec.token") record Token { @id("acme.codec.token.value") value: i64, }
@id("acme.codec.secret") record Secret { @id("acme.codec.secret.value") value: i64, }
@id("acme.codec.hide") fn hide<T>(value: T) -> T { value }
@id("acme.codec.wrap") fn wrap<T>(value: T) -> T { hide<T>(value) }
@id("acme.codec.main") fn main() -> i64 { wrap<i64>(1) }
"#;
const APP: &str = r#"module consumer.app;
use function @id("acme.codec.wrap") from acme.codec as wrap;
@id("consumer.main") fn main() -> i64 { wrap<i64>(42) }
"#;
const TESTS: &str = "module consumer.tests;\n@id(\"consumer.tests.main\") fn main() -> i64 { 0 }\n";
const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
acme.codec = "^1.0.0"

[dependency-sources]
acme.codec = "vendor/codec.json"
"#;

fn provider(exports: &str) -> String {
    format!("module acme.codec;\n{exports}{BODY}")
}

fn project(label: &str, provider: &str, app: &str) -> ProjectFixture {
    dependency_fixture::project(
        label,
        "acme.codec",
        SUBJECT,
        provider,
        MANIFEST,
        &[("src/app.spx", app), ("src/tests.spx", TESTS)],
    )
}

fn envelope(root: &Path, version: &str, source: &str) -> String {
    let path = root.join("other.spx");
    let program = semaprax::parse(source, &path).unwrap();
    fs::write(&path, semaprax::format::canonical(&program)).unwrap();
    subject("acme.codec", version, &report(&path), &[])
}

#[track_caller]
fn ok(root: &Path, args: &[&str]) -> String {
    let output = cli(root, args);
    assert!(output.status.success(), "{args:?}: {}", stderr(&output));
    stdout(&output).to_owned()
}

#[track_caller]
fn declaration_refusal(source: &str) -> String {
    let error = semaprax::parse(source, Path::new("provider.spx")).unwrap_err();
    assert_eq!(error.code, "SPX-J150", "{}", error.message);
    error.message.into_owned()
}

fn importing(kind: &str, id: &str) -> String {
    format!(
        "module consumer.app;\nuse {kind} @id(\"{id}\") from acme.codec as {};\n\
         @id(\"consumer.main\") fn main() -> i64 {{ 0 }}\n",
        if kind == "type" { "Taken" } else { "taken" }
    )
}

#[test]
fn a_generic_wrapper_runs_over_a_private_identified_helper() {
    let fixture = project("package-exports-run", &provider(EXPORTS), APP);
    let root = fixture.path();
    ok(root, &["lock", ".", "--write"]);
    ok(root, &["lock", ".", "--verify"]);
    assert_eq!(ok(root, &["run", "."]), "42\n");

    let args = ["package", "inspect", ".", "--provider", "acme.codec"];
    let seen: Value = serde_json::from_str(&ok(root, &[&args[..], &["--json"]].concat())).unwrap();
    let ids: Vec<_> = seen["exports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["acme.codec.token", "acme.codec.wrap"]);
    assert_eq!(
        seen["private"],
        json!(["acme.codec.hide", "acme.codec.main", "acme.codec.secret"])
    );
    let interface = &seen["packages"][0]["interface"];
    assert_eq!(interface["status"], "declared");
    assert_eq!(interface["effects"], json!([]));
    // Private is an import rule. The vendored source stays readable.
    assert_eq!(interface["source_readable"], true);
    assert!(ok(root, &args).contains("private acme.codec.hide"));
}

#[test]
fn hidden_functions_and_types_are_refused_in_every_project_route() {
    for (index, (kind, id)) in [
        ("function", "acme.codec.hide"),
        ("type", "acme.codec.secret"),
    ]
    .into_iter()
    .enumerate()
    {
        let app = importing(kind, id);
        let fixture = project(
            &format!("package-exports-hidden-{index}"),
            &provider(EXPORTS),
            &app,
        );
        let errors = ProjectProgram::load(&fixture.manifest())
            .err()
            .expect("a hidden import must not link");
        assert!(
            errors.iter().any(|error| error.code == "SPX-J149"),
            "{id}: {errors:?}"
        );
        for command in ["check", "run"] {
            let output = cli(fixture.path(), &[command, "."]);
            assert!(!output.status.success(), "{command} accepted {id}");
            assert!(stderr(&output).contains("SPX-J149"), "{}", stderr(&output));
        }
    }
}

#[test]
fn a_package_without_a_declaration_keeps_its_identities_importable() {
    let app = importing("function", "acme.codec.hide").replace("{ 0 }", "{ taken<i64>(42) }");
    let fixture = project("package-exports-legacy", &provider(""), &app);
    assert_eq!(ok(fixture.path(), &["run", "."]), "42\n");
}

#[test]
fn a_forged_or_replaced_declaration_is_refused() {
    let fixture = project("package-exports-forged", &provider(EXPORTS), APP);
    let root = fixture.path();
    let honest = fs::read_to_string(root.join(SUBJECT)).unwrap();
    verify_dependency_subject(&honest).unwrap();

    // Publish the helper by editing the carried source in place.
    let (head, tail) = honest.split_once("export v1 {").unwrap();
    let forged = format!(
        "{head}export v1 {{{}",
        tail.replacen("acme.codec.wrap", "acme.codec.hide", 1)
    );
    assert_ne!(forged, honest);
    assert_eq!(forged.len(), honest.len());
    assert!(verify_dependency_subject(&forged).is_err());

    // A well-formed subject with wider exports is another subject to the lock.
    ok(root, &["lock", ".", "--write"]);
    let wider = provider(&EXPORTS.replace(
        "    function",
        "    function \"acme.codec.hide\";\n    function",
    ));
    let wider = envelope(root, "1.0.0", &wider);
    verify_dependency_subject(&wider).unwrap();
    fs::write(root.join(SUBJECT), wider).unwrap();
    let stale = cli(root, &["lock", ".", "--verify"]);
    assert!(!stale.status.success());
    assert!(stderr(&stale).contains("SPX-J123"), "{}", stderr(&stale));
}

#[test]
fn impact_separates_public_changes_from_private_ones() {
    let fixture = project("package-exports-impact", &provider(EXPORTS), APP);
    let root = fixture.path();
    ok(root, &["lock", ".", "--write"]);
    fs::create_dir(root.join("scratch")).unwrap();
    let interface = |source: &str| -> Value {
        fs::write(root.join("next.json"), envelope(root, "1.0.1", source)).unwrap();
        let args = [
            "package",
            "impact",
            SUBJECT,
            "next.json",
            "--scratch",
            "scratch",
            ".",
        ];
        let report: Value = serde_json::from_str(&ok(root, &args)).unwrap();
        report["interface"].clone()
    };

    let renamed = provider(EXPORTS)
        .replace("fn hide<", "fn conceal<")
        .replace("hide<T>(", "conceal<T>(");
    let private = interface(&renamed);
    assert_eq!(private["status"], "unchanged", "{private}");
    assert_eq!(
        private["private_declaration_changes"],
        json!(["acme.codec.hide"])
    );

    let narrowed = interface(&provider(
        &EXPORTS.replace("    type \"acme.codec.token\";\n", ""),
    ));
    assert_eq!(narrowed["status"], "breaking", "{narrowed}");
    assert_eq!(narrowed["changes"][0]["id"], "acme.codec.token");
    assert_eq!(narrowed["changes"][0]["reasons"][0], "identity_removed");
}

#[test]
fn a_declaration_cannot_expose_private_types_or_wider_effects() {
    let exposing = provider(EXPORTS)
        + "@id(\"acme.codec.open\") fn open(secret: Secret) -> i64 { secret.value }\n";
    let exposing = exposing.replace(
        "    function",
        "    function \"acme.codec.open\";\n    function",
    );
    assert!(declaration_refusal(&exposing).contains("exposes private type `Secret`"));

    let writes = "@id(\"m.say\") fn say() -> i64 uses { process.stdout.write } { 0 }\n";
    let module = |effects: &str| {
        format!(
            "module m;\npermit {{ process.stdout.write }}\n\
             export v1 {{ function \"m.say\"; effects {effects} }}\n{writes}"
        )
    };
    assert!(declaration_refusal(&module("{}")).contains("process.stdout.write"));
    semaprax::parse(&module("{ process.stdout.write }"), Path::new("m.spx")).unwrap();
    // The ceiling grants nothing: it must stay within the module's own permit.
    // Output effects are inferred, so use a non-inferred network effect.
    let unpermitted = r#"module m;
export v1 { function "m.main"; effects { network.read } }
@id("m.main") fn main() -> i64 { 0 }
"#;
    assert!(declaration_refusal(unpermitted).contains("does not permit"));

    // A pure export ceiling cannot hide the concrete effects of a callback.
    let callback = r#"module m;
export v1 { function "m.apply"; effects {} }
@id("m.apply") fn apply(f: fn(i64) -> i64, x: i64) -> i64 uses { callback.f } { f(x) }
"#;
    assert!(declaration_refusal(callback).contains("callback.f"));

    for (from, to) in [
        ("acme.codec.wrap\";\n", "acme.codec.none\";\n"),
        ("    effects {}\n", ""),
        ("export v1", "export v2"),
        ("type \"acme.codec.token\"", "function \"acme.codec.wrap\""),
    ] {
        let exports = EXPORTS.replace(from, to);
        assert_ne!(exports, EXPORTS);
        declaration_refusal(&provider(&exports));
    }
}

#[test]
fn proof_coverage_separates_the_public_interface() {
    let coverage = |exports: &str| -> Value {
        let program = semaprax::parse(&provider(exports), Path::new("codec.spx")).unwrap();
        let export = semaprax::proof_export::export_module(&program, "revision");
        serde_json::from_str(&semaprax::proof_export::render_coverage(&export)).unwrap()
    };
    let covers = |side: &Value, id: &str| {
        ["exported", "unsupported"]
            .iter()
            .any(|key| side[*key].as_array().unwrap().contains(&json!(id)))
    };
    let declared = coverage(EXPORTS);
    let interface = &declared["payload"]["package_interface"];
    assert!(covers(&interface["public"], "acme.codec.wrap"));
    assert!(!covers(&interface["public"], "acme.codec.hide"));
    assert!(covers(&interface["private"], "acme.codec.hide"));
    assert!(coverage("")["payload"].get("package_interface").is_none());
}

#[test]
fn narrowed_export_is_rechecked_after_warm_frontend_and_hir_cache_hits() {
    use semaprax::project::{ProjectFrontendCache, ProjectFrontendSource, ProjectManifest};

    let manifest = ProjectManifest::parse(
        r#"schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["dependencies/example/1.0.0/api.spx", "src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]
"#,
    )
    .unwrap();
    let app = importing("function", "acme.codec.hide").replace("{ 0 }", "{ taken<i64>(42) }");
    let wide = provider(&EXPORTS.replace(
        "    function",
        "    function \"acme.codec.hide\";\n    function",
    ));
    let canonical = |path: &str, text: &str| {
        let parsed = semaprax::parse(text, path).unwrap();
        let source = semaprax::format::canonical(&parsed);
        ProjectFrontendSource::new(path, &source).unwrap()
    };
    let sources = |provider: &str| {
        vec![
            // Workspace providers cannot define the package subject's own main.
            canonical(
                "dependencies/example/1.0.0/api.spx",
                &provider.replace(
                    "@id(\"acme.codec.main\") fn main() -> i64 { wrap<i64>(1) }",
                    "",
                ),
            ),
            canonical("src/app.spx", &app),
            canonical("src/tests.spx", TESTS),
        ]
    };
    let mut cache = ProjectFrontendCache::new_with_semantic_cache();
    cache.build(&manifest, &sources(&wide)).unwrap();
    cache.build(&manifest, &sources(&wide)).unwrap();
    let errors = cache
        .build(&manifest, &sources(&provider(EXPORTS)))
        .err()
        .expect("a stale cached consumer must not regain a hidden import");
    assert!(
        errors.iter().any(|error| error.code == "SPX-J149"),
        "{errors:?}"
    );
    // The failed edit cannot poison the retained cache or publish a candidate.
    cache.build(&manifest, &sources(&wide)).unwrap();
}

#[test]
fn boxed_protocol_storage_preserves_program_footprint_and_export_identity() {
    use semaprax::ast::{
        AgentDeclaration, Function, InterfaceDeclaration, ModuleUse, Program, ProtocolDeclaration,
        ProtocolImplementation, SessionProtocolDeclaration, TypeDeclaration,
    };
    // The pre-export carrier, with its original Vec session-protocol list.
    #[allow(dead_code)]
    struct PriorProgram {
        path: String,
        module: String,
        module_uses: Vec<ModuleUse>,
        permits: Vec<String>,
        types: Vec<TypeDeclaration>,
        interfaces: Vec<InterfaceDeclaration>,
        protocols: Vec<ProtocolDeclaration>,
        implementations: Vec<ProtocolImplementation>,
        session_protocols: Vec<SessionProtocolDeclaration>,
        agents: Vec<AgentDeclaration>,
        functions: Vec<Function>,
    }
    assert_eq!(
        std::mem::size_of::<Program>(),
        std::mem::size_of::<PriorProgram>()
    );
    for (source, exports, protocols) in [
        (provider(""), false, 0),
        (provider(EXPORTS), true, 0),
        (
            include_str!("../../src/session_protocol/tests/fixtures/declared.spx").to_owned(),
            false,
            1,
        ),
    ] {
        let ast = semaprax::parse(&source, "carrier.spx").unwrap();
        assert_eq!(ast.exports.is_some(), exports);
        assert_eq!(ast.session_protocols.len(), protocols);
        let canonical = semaprax::format::canonical(&ast);
        let replay = semaprax::parse(&canonical, "carrier.spx").unwrap();
        assert_eq!(replay.exports.is_some(), exports);
        assert_eq!(replay.session_protocols.len(), protocols);
        assert_eq!(semaprax::format::canonical(&replay), canonical);
    }
}
