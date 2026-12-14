//! Glue between the compiler's selected, replayable scalar-Web or Useful Data
//! npm build envelope and the dependency-inverted
//! private `crate::oci_package` module.
//!
//! This module owns no OCI rendering or publication logic itself -- that
//! authority lives entirely in `crate::oci_package`, which knows neither
//! HIR nor Project manifests. This module's only job is to independently
//! replay an already-produced carrier, extract its identity and `app.wasm`
//! artifact, and hand them across that boundary exactly as received. The npm
//! route is deliberately an exact Project v3/v16 Useful Data seam, not a
//! general npm-to-OCI converter. See `docs/OCI-DEPLOYABLE-ARTIFACT-V1.md`.

use std::path::Path;

use serde_json::Value;

use crate::diagnostic::Diagnostic;
use crate::project::ProjectNpmBuild;
use crate::wasm::ProjectWebBuild;

fn error(code: &'static str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::io(code, message.into())
}

/// Independently replay `build`, extract the Project v1 identity and the
/// `app.wasm` artifact bytes from its canonical envelope, and publish the
/// deterministic OCI Image Layout at `output`.
pub(super) fn build_and_publish(
    build: &ProjectWebBuild,
    output: &Path,
) -> Result<crate::oci_package::OciBundle, Diagnostic> {
    build.verify().map_err(|_| {
        error(
            "SPX-J143",
            "OCI packaging input failed independent Web build replay",
        )
    })?;
    let envelope: Value = serde_json::from_str(build.envelope())
        .map_err(|_| error("SPX-J143", "OCI packaging input envelope is not valid JSON"))?;
    let object = envelope.as_object().ok_or_else(|| {
        error(
            "SPX-J143",
            "OCI packaging input envelope is not one JSON object",
        )
    })?;

    let text = |key: &str| -> Result<String, Diagnostic> {
        object
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                error(
                    "SPX-J143",
                    format!("OCI packaging input envelope is missing `{key}`"),
                )
            })
    };
    let project_name = text("project")?;
    let project_revision = text("project_revision")?;
    let workspace_revision = text("workspace_revision")?;
    let project_graph_digest = text("project_graph_digest")?;
    let entry_module = text("entry_module")?;

    let artifacts = object
        .get("artifacts")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            error(
                "SPX-J143",
                "OCI packaging input envelope is missing `artifacts`",
            )
        })?;
    let wasm_artifact = artifacts
        .first()
        .and_then(Value::as_object)
        .filter(|artifact| artifact.get("path").and_then(Value::as_str) == Some("app.wasm"))
        .ok_or_else(|| {
            error(
                "SPX-J143",
                "OCI packaging input envelope's first artifact is not `app.wasm`",
            )
        })?;
    let content_hex = wasm_artifact
        .get("content_hex")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            error(
                "SPX-J143",
                "OCI packaging input envelope's app.wasm artifact carries no content",
            )
        })?;
    let wasm_bytes = crate::digest_hex::decode_bytes(content_hex, usize::MAX).ok_or_else(|| {
        error(
            "SPX-J143",
            "OCI packaging input envelope's app.wasm content is not lowercase hex",
        )
    })?;
    let wasm_sha256 = wasm_artifact
        .get("sha256")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            error(
                "SPX-J143",
                "OCI packaging input envelope's app.wasm artifact carries no sha256",
            )
        })?;

    let plan = crate::oci_package::OciPlan {
        project_name,
        project_revision,
        workspace_revision,
        project_graph_digest,
        entry_module,
        wasm_bytes,
        wasm_sha256,
    };
    publish(plan, output)
}

/// Independently replay one admitted Project v3/v16 Useful Data package
/// carrier and publish its already-verified `app.wasm` as the OCI artifact's
/// sole content layer. The snapshot supplies `entry_module`; the recovered
/// project revision commits to the manifest that selected it.
pub(super) fn build_and_publish_useful_data(
    build: &ProjectNpmBuild,
    entry_module: &str,
    output: &Path,
) -> Result<crate::oci_package::OciBundle, Diagnostic> {
    let subject = build.useful_data_oci_subject().map_err(|_| {
        error(
            "SPX-J145",
            "OCI packaging input failed independent Useful Data package replay",
        )
    })?;
    let plan = crate::oci_package::OciPlan {
        project_name: subject.project_name,
        project_revision: subject.project_revision,
        workspace_revision: subject.workspace_revision,
        project_graph_digest: subject.project_graph_digest,
        entry_module: entry_module.to_owned(),
        wasm_bytes: subject.wasm_bytes,
        wasm_sha256: subject.wasm_sha256,
    };
    publish(plan, output)
}

fn publish(
    plan: crate::oci_package::OciPlan,
    output: &Path,
) -> Result<crate::oci_package::OciBundle, Diagnostic> {
    crate::oci_package::build_and_publish(plan, output)
        .map_err(|_| error("SPX-J144", "OCI artifact publication failed"))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use crate::project::with_authenticated_project;

    static SERIAL: AtomicU64 = AtomicU64::new(0);

    /// A minimal Project v1 scalar-profile fixture: one entry closure and
    /// one test closure, nothing else. `oci` packaging only admits this
    /// profile today.
    fn scalar_fixture(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "semaprax-oci-glue-{name}-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        let app_source =
            format!("module {name}.app;\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n");
        let tests_source =
            format!("module {name}.tests;\n@id(\"tests.main\") fn main() -> i64 {{ 0 }}\n");
        for (file, source) in [
            ("app.spx", app_source.as_str()),
            ("tests.spx", tests_source.as_str()),
        ] {
            let parsed = crate::parse(source, root.join("src").join(file)).unwrap();
            std::fs::write(
                root.join("src").join(file),
                crate::format::canonical(&parsed),
            )
            .unwrap();
        }
        std::fs::write(
            root.join("semaprax.toml"),
            format!(
                "schema = \"semaprax.project.v1\"\nname = \"{name}\"\nentry = \"{name}.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\nweb_exports = [\"app.main\"]\ntests = [\"{name}.tests\"]\n"
            ),
        )
        .unwrap();
        root
    }

    /// A v16 Useful Data fixture keeps an authored owned record private while
    /// publishing one byte-slice export. That is the profile seam v2 adds
    /// beyond Project v3, and proves OCI consumes the exact shared data
    /// carrier rather than treating v2 as scalar or owned-data packaging.
    fn useful_data_v2_fixture(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "semaprax-oci-glue-{name}-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        let app_source = format!(
            "module {name}.app;\n@id(\"app.reader\") record Reader {{ @id(\"app.reader.data\") data:Bytes, }}\n@id(\"app.private\") fn private_reader(value:own Reader)->Reader {{value}}\n@id(\"app.length\") fn length(value:borrow Slice<u8>)->usize {{byte_len(value)}}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
        );
        let tests_source =
            format!("module {name}.tests;\n@id(\"tests.main\") fn main() -> i64 {{ 0 }}\n");
        for (file, source) in [
            ("app.spx", app_source.as_str()),
            ("tests.spx", tests_source.as_str()),
        ] {
            let parsed = crate::parse(source, root.join("src").join(file)).unwrap();
            std::fs::write(
                root.join("src").join(file),
                crate::format::canonical(&parsed),
            )
            .unwrap();
        }
        std::fs::write(
            root.join("semaprax.toml"),
            format!(
                "schema = \"semaprax.project.v16\"\nname = \"{name}\"\nversion = \"1.0.0\"\nprofile = \"useful-data.v2\"\nentry = \"{name}.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\nweb_exports = [\"app.length\"]\ntests = [\"{name}.tests\"]\n"
            ),
        )
        .unwrap();
        root
    }

    /// Would fail if the emitter dropped a required layout file, wrote fewer
    /// or more than one manifest entry into `index.json`, or if the
    /// `src/project/oci.rs` glue silently swallowed a real project's Wasm
    /// build instead of packaging it.
    #[test]
    fn scalar_project_publishes_a_structurally_valid_oci_layout() {
        let _guard = crate::oci_package::tests::TEST_LOCK.lock().unwrap();
        let root = scalar_fixture("ocilayout");
        let output = root.join("oci-out");
        with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
            snapshot.build_oci(&output)
        })
        .unwrap();
        assert!(output.join("oci-layout").is_file());
        assert!(output.join("index.json").is_file());
        assert!(output.join("blobs").join("sha256").is_dir());
        let index: serde_json::Value =
            serde_json::from_slice(&std::fs::read(output.join("index.json")).unwrap()).unwrap();
        assert_eq!(index["manifests"].as_array().unwrap().len(), 1);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Would fail if Project v16 is left on the generic refusal path, if the
    /// v2 carrier stops replaying as the closed Useful Data inventory, or if
    /// private-owned-record admission ceases to compose with a public export.
    #[test]
    fn useful_data_v2_project_publishes_a_structurally_valid_oci_layout() {
        let _guard = crate::oci_package::tests::TEST_LOCK.lock().unwrap();
        let root = useful_data_v2_fixture("ociv2");
        let output = root.join("oci-out");
        with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
            snapshot.build_oci(&output)
        })
        .unwrap();
        assert!(output.join("oci-layout").is_file());
        let index: serde_json::Value =
            serde_json::from_slice(&std::fs::read(output.join("index.json")).unwrap()).unwrap();
        assert_eq!(index["manifests"].as_array().unwrap().len(), 1);
        assert_eq!(
            index["manifests"][0]["artifactType"],
            "application/vnd.semaprax.oci-deployable.v1+json"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// Would fail if the closed profile gate in `ProjectSnapshot::build_oci`
    /// were removed or bypassed: a v8 owned-data-api.v1 project must be
    /// refused with `SPX-J142` before any Wasm build or filesystem write is
    /// attempted, not packaged as if it were scalar.
    #[test]
    fn non_scalar_project_is_refused_before_any_packaging() {
        let _guard = crate::oci_package::tests::TEST_LOCK.lock().unwrap();
        let root = scalar_fixture("ocinonscalar");
        std::fs::write(
            root.join("semaprax.toml"),
            "schema = \"semaprax.project.v8\"\nname = \"ocinonscalar\"\nversion = \"1.0.0\"\nprofile = \"owned-data-api.v1\"\nentry = \"ocinonscalar.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\nweb_exports = [\"api.value\"]\ntests = [\"ocinonscalar.tests\"]\n",
        )
        .unwrap();
        let app_source = "module ocinonscalar.app;\n@id(\"api.value\") fn value(input: borrow Slice<u8>) -> Bytes { bytes_copy(input) }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
        let parsed = crate::parse(app_source, root.join("src/app.spx")).unwrap();
        std::fs::write(root.join("src/app.spx"), crate::format::canonical(&parsed)).unwrap();
        let output = root.join("oci-out");
        let errors = with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
            snapshot.build_oci(&output)
        })
        .unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "SPX-J142");
        assert!(!output.exists());
        std::fs::remove_dir_all(&root).ok();
    }
}
