//! Authenticated Project v1 entry point and canonical Project SDK subject.

use super::authority::build_project_native_rust_sdk_inner;
use super::*;
use semaprax::project::{native_sdk_subject_version, ProjectNativeSdkSubjectVersion};

const MAX_PROJECT_SUBJECT_BYTES: usize = 1_048_576;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ProjectSourceFact {
    path: String,
    source_graph_schema: String,
    source_revision: String,
    source_digest: String,
    bytes: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ProjectExportFact {
    pub(super) id: String,
    module: String,
    path: String,
}

/// Target-neutral authenticated Project authority. The private descriptor,
/// inner bundle, and outer SDK manifest bind the current target separately.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ProjectSdkSubject {
    pub(super) canonical: String,
    pub(super) digest: String,
    pub(super) name: String,
    pub(super) manifest: String,
    pub(super) manifest_digest: String,
    pub(super) manifest_bytes: usize,
    pub(super) project_revision: String,
    pub(super) workspace_revision: String,
    pub(super) entry_module: String,
    pub(super) project_schema: String,
    pub(super) graph_schema: String,
    pub(super) graph_digest: String,
    pub(super) sources: Vec<ProjectSourceFact>,
    pub(super) exports: Vec<ProjectExportFact>,
    pub(super) imports: Vec<String>,
    pub(super) capabilities: Vec<String>,
}

/// Builds one fresh Native Rust SDK from the exact authenticated linked entry
/// program and stable-ID scalar export set of a Project v1 manifest. Its
/// Project subject is target-neutral; the generated descriptor owns the exact
/// current-target ABI facts. A Project with a profile is refused: its packages
/// are those of `semaprax build --target rust`.
pub fn build_project_native_rust_sdk(
    manifest_path: &Path,
    output: &Path,
) -> Result<ProjectNativeRustSdkBundle, Vec<Diagnostic>> {
    semaprax::project::with_authenticated_project(manifest_path, |snapshot| {
        require_standalone(snapshot)?;
        build_authenticated_project_native_rust_sdk(snapshot, output)
    })
}

fn require_standalone(
    snapshot: &semaprax::project::ProjectSnapshot,
) -> Result<(), Vec<Diagnostic>> {
    let manifest = snapshot.manifest();
    if manifest.schema() != semaprax::project::PROJECT_SCHEMA {
        return Err(vec![Diagnostic::io(
            "SPX-J114",
            format!(
                "a Project with profile `{}` has no standalone Native Rust SDK; use `semaprax build --target rust`",
                manifest.profile().unwrap_or(manifest.schema())
            ),
        )]);
    }
    Ok(())
}

/// Read-only signatures for one authenticated Project and the current target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectNativeRustSdkPreview {
    pub module: String,
    pub project_revision: String,
    pub workspace_revision: String,
    pub subject_digest: String,
    pub descriptor_digest: String,
    pub target_triple: String,
    pub capabilities: Vec<String>,
    pub exports: Vec<NativeRustSdkExport>,
    pub imports: Vec<NativeRustSdkImport>,
}

/// Authenticate the ordinary Project SDK inputs and replay Phase A without
/// invoking tools or publishing a package. A build reopens its own inputs.
pub fn preview_project_native_rust_sdk(
    manifest_path: &Path,
) -> Result<ProjectNativeRustSdkPreview, Vec<Diagnostic>> {
    let (subject, preview) = project_signatures(manifest_path)?;
    let facts = preview.descriptor;
    let (exports, imports) = package::preview::signatures(&facts);
    Ok(ProjectNativeRustSdkPreview {
        module: facts.module,
        project_revision: subject.project_revision,
        workspace_revision: subject.workspace_revision,
        subject_digest: subject.digest,
        descriptor_digest: preview.digest,
        target_triple: facts.target,
        capabilities: preview.capabilities,
        exports,
        imports,
    })
}

fn project_signatures(
    manifest_path: &Path,
) -> Result<(ProjectSdkSubject, call_plan::PreviewFacts), Vec<Diagnostic>> {
    let (subject, preview, ()) = project_preview(manifest_path, |program, bytes| {
        crate::implementation::prepare_project_native_rust_interop(program, bytes).map(|p| (p, ()))
    })?;
    Ok((subject, preview))
}

/// Render editable, fail-closed Rust callbacks from one authenticated Project.
pub fn preview_project_native_rust_sdk_named_callbacks(
    manifest_path: &Path,
) -> Result<String, Vec<Diagnostic>> {
    let (_, preview) = project_signatures(manifest_path)?;
    package::preview::named_callbacks(&preview.descriptor)
}

/// Inspect the authenticated Project's named calls, batch capacity and
/// callback fields without a build. The returned text has no final newline.
pub fn preview_project_native_rust_sdk_rust_api(
    manifest_path: &Path,
) -> Result<String, Vec<Diagnostic>> {
    let (_, preview, counts) = project_preview(
        manifest_path,
        crate::implementation::prepare_project_call_plan,
    )?;
    package::preview::rust_api(preview, counts)
}

/// Preview named arguments and conservative crossing bounds for the
/// authenticated linked Project. Returns compact JSON without a newline.
pub fn preview_project_native_rust_sdk_call_plan_json(
    manifest_path: &Path,
) -> Result<String, Vec<Diagnostic>> {
    let (subject, preview, counts) = project_preview(
        manifest_path,
        crate::implementation::prepare_project_call_plan,
    )?;
    preview.call_plan(counts, Some(&subject))
}

fn project_preview<T>(
    manifest_path: &Path,
    prepare: call_plan::Prepare<semaprax::hir::ResolvedProgram, T>,
) -> Result<(ProjectSdkSubject, call_plan::PreviewFacts, T), Vec<Diagnostic>> {
    semaprax::project::with_authenticated_project(manifest_path, |snapshot| {
        require_standalone(snapshot)?;
        snapshot.with_authenticated_native_rust_sdk_subject(|input| {
            let subject = ProjectSdkSubject::from_authenticated(&input)?;
            verify_project_subject(subject.canonical.as_bytes(), &subject)
                .map_err(|error| vec![error])?;
            let (options, target) = build::selection(subject.options()).map_err(|e| vec![e])?;
            let program = input.program();
            if program.module != subject.entry_module {
                return Err(vec![sdk_error(
                    "Native Rust Project SDK subject replay failed",
                )]);
            }
            let (prepared, extra) = prepare(program, subject.canonical.as_bytes())?;
            let facts = descriptor::parse_project_descriptor(
                prepared.descriptor().as_bytes(),
                &program.module,
                &subject.digest,
                target,
                &options,
            )
            .map_err(|e| vec![e])?;
            Ok((
                subject,
                call_plan::PreviewFacts {
                    descriptor: facts,
                    digest: prepared.descriptor_digest().to_owned(),
                    capabilities: options.capabilities,
                },
                extra,
            ))
        })
    })
}

/// Builds from a caller-held authenticated snapshot without reopening any
/// Project authority. This is the full-toolchain CLI's publication boundary.
pub fn build_authenticated_project_native_rust_sdk(
    snapshot: &mut semaprax::project::ProjectSnapshot,
    output: &Path,
) -> Result<ProjectNativeRustSdkBundle, Vec<Diagnostic>> {
    snapshot.with_authenticated_native_rust_sdk_subject(|input| {
        let subject = ProjectSdkSubject::from_authenticated(&input)?;
        verify_project_subject(subject.canonical.as_bytes(), &subject)
            .map_err(|error| vec![error])?;
        let sdk = build_project_native_rust_sdk_inner(input.program(), &subject, output)
            .map_err(PublicBuildError::into_diagnostics)?;
        Ok(ProjectNativeRustSdkBundle {
            sdk,
            project_revision: subject.project_revision.clone(),
            workspace_revision: subject.workspace_revision.clone(),
            subject_digest: subject.digest.clone(),
            guarded_frontier: None,
        })
    })
}

impl ProjectSdkSubject {
    pub(super) fn options(&self) -> NativeRustSdkOptions {
        NativeRustSdkOptions {
            exports: self.exports.iter().map(|fact| fact.id.clone()).collect(),
            imports: self.imports.clone(),
            capabilities: self.capabilities.clone(),
        }
    }

    pub(super) fn from_authenticated(
        input: &semaprax::project::ProjectNativeSdkSubject<'_>,
    ) -> Result<Self, Vec<Diagnostic>> {
        let manifest = input.canonical_manifest();
        let sources = input
            .sources()
            .iter()
            .map(|source| ProjectSourceFact {
                path: source.path().to_owned(),
                source_graph_schema: source.source_graph_schema().to_owned(),
                source_revision: source.source_revision().to_owned(),
                source_digest: source.source_digest().to_owned(),
                bytes: source.source().len(),
            })
            .collect::<Vec<_>>();
        let exports = input
            .exports()
            .iter()
            .map(|export| ProjectExportFact {
                id: export.stable_id().to_owned(),
                module: export.module().to_owned(),
                path: export.path().to_owned(),
            })
            .collect::<Vec<_>>();
        // Every native Rust import the authenticated entry program declares is
        // selected, and the capabilities are exactly the union of their
        // declared effects. Phase A independently re-derives the reached set
        // and rejects any disagreement.
        let mut imports = Vec::new();
        let mut effects = BTreeSet::new();
        for interface in &input.program().interfaces {
            for import in &interface.imports {
                if !import.native_rust {
                    continue;
                }
                imports.push(import.id.as_str().to_owned());
                for effect in &import.effects {
                    effects.insert(effect.as_str());
                }
            }
        }
        imports.sort();
        let capabilities = effects.into_iter().map(str::to_owned).collect::<Vec<_>>();
        if sources.len() > semaprax::project::MAX_SOURCES
            || sources
                .windows(2)
                .any(|rows| rows[0].path.as_bytes() >= rows[1].path.as_bytes())
            || exports.is_empty()
            || exports.len() > semaprax::project::MAX_WEB_EXPORTS
            || exports
                .windows(2)
                .any(|rows| rows[0].id.as_bytes() >= rows[1].id.as_bytes())
            || imports.len() > MAX_IMPORTS
            || imports
                .windows(2)
                .any(|rows| rows[0].as_bytes() >= rows[1].as_bytes())
            || capabilities.len() > MAX_EFFECTS
            || capabilities
                .windows(2)
                .any(|rows| rows[0].as_bytes() >= rows[1].as_bytes())
        {
            return Err(vec![sdk_error(
                "Native Rust Project SDK subject facts are not canonical",
            )]);
        }
        let graph_digest = input.project_graph_digest().to_owned();
        native_sdk_subject_version(input.project_schema(), input.project_graph_schema())
            .map_err(|message| vec![Diagnostic::io("SPX-B112", message)])?;
        let mut subject = Self {
            canonical: String::new(),
            digest: String::new(),
            name: input.project_name().to_owned(),
            manifest: manifest.to_owned(),
            manifest_digest: raw_digest(manifest.as_bytes()),
            manifest_bytes: manifest.len(),
            project_revision: input.project_revision().to_owned(),
            workspace_revision: input.workspace_revision().to_owned(),
            entry_module: input.entry_module().to_owned(),
            project_schema: input.project_schema().to_owned(),
            graph_schema: input.project_graph_schema().to_owned(),
            graph_digest,
            sources,
            exports,
            imports,
            capabilities,
        };
        subject.canonical = render_project_subject(&subject)?;
        subject.digest = domain_digest(subject.domain()?, subject.canonical.as_bytes());
        Ok(subject)
    }

    fn version(&self) -> Result<ProjectNativeSdkSubjectVersion, Vec<Diagnostic>> {
        native_sdk_subject_version(&self.project_schema, &self.graph_schema)
            .map_err(|message| vec![Diagnostic::io("SPX-B112", message)])
    }

    fn schema(&self) -> Result<&'static str, Vec<Diagnostic>> {
        Ok(match self.version()? {
            ProjectNativeSdkSubjectVersion::V1 => PROJECT_NATIVE_RUST_SUBJECT_SCHEMA,
            ProjectNativeSdkSubjectVersion::V2 => PROJECT_NATIVE_RUST_SUBJECT_SCHEMA_V2,
        })
    }

    fn domain(&self) -> Result<&'static [u8], Vec<Diagnostic>> {
        Ok(match self.version()? {
            ProjectNativeSdkSubjectVersion::V1 => PROJECT_SUBJECT_DOMAIN,
            ProjectNativeSdkSubjectVersion::V2 => PROJECT_SUBJECT_DOMAIN_V2,
        })
    }
}

fn render_project_subject(subject: &ProjectSdkSubject) -> Result<String, Vec<Diagnostic>> {
    let mut output = String::with_capacity(16_384);
    output.push_str("{\"schema\":");
    json_string(&mut output, subject.schema()?);
    output.push_str(",\"project_schema\":");
    json_string(&mut output, &subject.project_schema);
    output.push_str(",\"name\":");
    json_string(&mut output, &subject.name);
    write!(
        output,
        ",\"manifest\":{{\"bytes\":{}",
        subject.manifest_bytes
    )
    .expect("String writing cannot fail");
    output.push_str(",\"digest\":");
    json_string(&mut output, &subject.manifest_digest);
    output.push_str(",\"canonical\":");
    json_string(&mut output, &subject.manifest);
    output.push_str("},\"project_revision\":");
    json_string(&mut output, &subject.project_revision);
    output.push_str(",\"workspace_revision\":");
    json_string(&mut output, &subject.workspace_revision);
    output.push_str(",\"project_graph\":{\"schema\":");
    json_string(&mut output, &subject.graph_schema);
    output.push_str(",\"digest\":");
    json_string(&mut output, &subject.graph_digest);
    output.push_str("},\"entry_module\":");
    json_string(&mut output, &subject.entry_module);
    output.push_str(",\"sources\":[");
    for (index, source) in subject.sources.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        output.push_str("{\"path\":");
        json_string(&mut output, &source.path);
        output.push_str(",\"source_graph_schema\":");
        json_string(&mut output, &source.source_graph_schema);
        output.push_str(",\"source_revision\":");
        json_string(&mut output, &source.source_revision);
        output.push_str(",\"source_digest\":");
        json_string(&mut output, &source.source_digest);
        write!(output, ",\"bytes\":{}}}", source.bytes).expect("String writing cannot fail");
    }
    output.push_str("],\"exports\":[");
    for (index, export) in subject.exports.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        output.push_str("{\"stable_id\":");
        json_string(&mut output, &export.id);
        output.push_str(",\"module\":");
        json_string(&mut output, &export.module);
        output.push_str(",\"path\":");
        json_string(&mut output, &export.path);
        output.push('}');
    }
    output.push_str("],\"imports\":");
    string_array(&mut output, &subject.imports);
    output.push_str(",\"capabilities\":");
    string_array(&mut output, &subject.capabilities);
    output.push_str("}\n");
    if output.len() > MAX_PROJECT_SUBJECT_BYTES {
        return Err(vec![sdk_error(
            "Native Rust Project SDK subject exceeds its bound",
        )]);
    }
    Ok(output)
}

pub(super) fn verify_project_subject(
    bytes: &[u8],
    expected: &ProjectSdkSubject,
) -> Result<(), Diagnostic> {
    if bytes.len() > MAX_PROJECT_SUBJECT_BYTES || !bytes.ends_with(b"\n") {
        return Err(sdk_error("Native Rust Project SDK subject replay failed"));
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| sdk_error("Native Rust Project SDK subject replay failed"))?;
    let root = value
        .as_object()
        .filter(|root| root.len() == 12)
        .ok_or_else(|| sdk_error("Native Rust Project SDK subject replay failed"))?;
    let manifest = project_object(&value, "manifest")?;
    let graph = project_object(&value, "project_graph")?;
    // A subject that names a schema of its own is refused by that name.
    if let (Some(project), Some(graph)) = (
        root.get("project_schema").and_then(Value::as_str),
        graph.get("schema").and_then(Value::as_str),
    ) {
        native_sdk_subject_version(project, graph)
            .map_err(|message| Diagnostic::io("SPX-B112", message))?;
    }
    let replay_failed = |_| sdk_error("Native Rust Project SDK subject replay failed");
    let schema = expected.schema().map_err(replay_failed)?;
    let domain = expected.domain().map_err(replay_failed)?;
    if root.get("schema").and_then(Value::as_str) != Some(schema)
        || root.get("project_schema").and_then(Value::as_str)
            != Some(expected.project_schema.as_str())
        || root.get("name").and_then(Value::as_str) != Some(expected.name.as_str())
        || manifest.len() != 3
        || manifest.get("digest").and_then(Value::as_str) != Some(expected.manifest_digest.as_str())
        || manifest.get("bytes").and_then(Value::as_u64)
            != u64::try_from(expected.manifest_bytes).ok()
        || manifest.get("canonical").and_then(Value::as_str) != Some(expected.manifest.as_str())
        || expected.manifest.len() != expected.manifest_bytes
        || raw_digest(expected.manifest.as_bytes()) != expected.manifest_digest
        || root.get("project_revision").and_then(Value::as_str)
            != Some(expected.project_revision.as_str())
        || root.get("workspace_revision").and_then(Value::as_str)
            != Some(expected.workspace_revision.as_str())
        || root.get("entry_module").and_then(Value::as_str) != Some(expected.entry_module.as_str())
        || graph.len() != 2
        || graph.get("schema").and_then(Value::as_str) != Some(expected.graph_schema.as_str())
        || graph.get("digest").and_then(Value::as_str) != Some(expected.graph_digest.as_str())
    {
        return Err(sdk_error("Native Rust Project SDK subject replay failed"));
    }
    project_string_array(root, "imports", &expected.imports)?;
    project_string_array(root, "capabilities", &expected.capabilities)?;
    let sources = root
        .get("sources")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() == expected.sources.len())
        .ok_or_else(|| sdk_error("Native Rust Project SDK subject replay failed"))?;
    for (row, expected) in sources.iter().zip(&expected.sources) {
        let row = row
            .as_object()
            .filter(|row| row.len() == 5)
            .ok_or_else(|| sdk_error("Native Rust Project SDK subject replay failed"))?;
        if row.get("path").and_then(Value::as_str) != Some(expected.path.as_str())
            || row.get("source_graph_schema").and_then(Value::as_str)
                != Some(expected.source_graph_schema.as_str())
            || row.get("source_revision").and_then(Value::as_str)
                != Some(expected.source_revision.as_str())
            || row.get("source_digest").and_then(Value::as_str)
                != Some(expected.source_digest.as_str())
            || row.get("bytes").and_then(Value::as_u64) != u64::try_from(expected.bytes).ok()
        {
            return Err(sdk_error("Native Rust Project SDK subject replay failed"));
        }
    }
    let exports = root
        .get("exports")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() == expected.exports.len())
        .ok_or_else(|| sdk_error("Native Rust Project SDK subject replay failed"))?;
    for (row, expected) in exports.iter().zip(&expected.exports) {
        let row = row
            .as_object()
            .filter(|row| row.len() == 3)
            .ok_or_else(|| sdk_error("Native Rust Project SDK subject replay failed"))?;
        if row.get("stable_id").and_then(Value::as_str) != Some(expected.id.as_str())
            || row.get("module").and_then(Value::as_str) != Some(expected.module.as_str())
            || row.get("path").and_then(Value::as_str) != Some(expected.path.as_str())
        {
            return Err(sdk_error("Native Rust Project SDK subject replay failed"));
        }
    }
    let canonical = render_project_subject(expected)
        .map_err(|_| sdk_error("Native Rust Project SDK subject replay failed"))?;
    let manifest = semaprax::project::ProjectManifest::parse(&expected.manifest)
        .map_err(|_| sdk_error("Native Rust Project SDK subject replay failed"))?;
    if manifest.name() != expected.name
        || manifest.schema() != expected.project_schema
        || manifest.entry() != expected.entry_module
        || manifest.sources().len() > expected.sources.len()
        || manifest
            .sources()
            .iter()
            .any(|path| !expected.sources.iter().any(|source| path == &source.path))
        || expected.sources.iter().any(|source| {
            !manifest.sources().contains(&source.path) && !source.path.starts_with("dependencies/")
        })
        || manifest.web_exports().len() != expected.exports.len()
        || manifest
            .web_exports()
            .iter()
            .zip(&expected.exports)
            .any(|(id, export)| id != &export.id)
    {
        return Err(sdk_error("Native Rust Project SDK subject replay failed"));
    }
    if bytes != canonical.as_bytes() || domain_digest(domain, bytes) != expected.digest {
        return Err(sdk_error("Native Rust Project SDK subject replay failed"));
    }
    Ok(())
}

/// Replays one canonical string array against its exact expected elements.
fn project_string_array(
    root: &Map<String, Value>,
    key: &str,
    expected: &[String],
) -> Result<(), Diagnostic> {
    let rows = root
        .get(key)
        .and_then(Value::as_array)
        .filter(|rows| rows.len() == expected.len())
        .ok_or_else(|| sdk_error("Native Rust Project SDK subject replay failed"))?;
    if rows
        .iter()
        .zip(expected)
        .any(|(row, expected)| row.as_str() != Some(expected.as_str()))
    {
        return Err(sdk_error("Native Rust Project SDK subject replay failed"));
    }
    Ok(())
}

fn project_object<'a>(value: &'a Value, key: &str) -> Result<&'a Map<String, Value>, Diagnostic> {
    value
        .get(key)
        .and_then(Value::as_object)
        .ok_or_else(|| sdk_error("Native Rust Project SDK subject replay failed"))
}

#[cfg(test)]
mod tests {
    use super::super::package::{
        render_sdk_manifest, verify_sdk_manifest, SdkManifestInputs, SdkManifestSubject,
    };
    use super::*;

    fn subject() -> ProjectSdkSubject {
        let manifest = concat!(
            "schema = \"semaprax.project.v1\"\n",
            "name = \"calculator\"\n",
            "entry = \"calculator.app\"\n",
            "sources = [\"src/app.spx\", \"src/math.spx\"]\n",
            "web_exports = [\"calculator.add\"]\n",
            "tests = [\"calculator.tests\"]\n",
        )
        .to_owned();
        let manifest_digest = raw_digest(manifest.as_bytes());
        let mut subject = ProjectSdkSubject {
            canonical: String::new(),
            digest: String::new(),
            name: "calculator".to_owned(),
            manifest_bytes: manifest.len(),
            manifest,
            manifest_digest,
            project_revision: format!("sha256:{}", "2".repeat(64)),
            workspace_revision: format!("sha256:{}", "3".repeat(64)),
            entry_module: "calculator.app".to_owned(),
            project_schema: semaprax::project::PROJECT_SCHEMA.to_owned(),
            graph_schema: semaprax::project::PROJECT_SEMANTIC_GRAPH_SCHEMA.to_owned(),
            graph_digest: format!("sha256:{}", "4".repeat(64)),
            sources: vec![
                ProjectSourceFact {
                    path: "src/app.spx".to_owned(),
                    source_graph_schema: "semaprax.semantic-graph.v14".to_owned(),
                    source_revision: format!("sha256:{}", "5".repeat(64)),
                    source_digest: format!("sha256:{}", "6".repeat(64)),
                    bytes: 127,
                },
                ProjectSourceFact {
                    path: "src/math.spx".to_owned(),
                    source_graph_schema: "semaprax.semantic-graph.v14".to_owned(),
                    source_revision: format!("sha256:{}", "7".repeat(64)),
                    source_digest: format!("sha256:{}", "8".repeat(64)),
                    bytes: 311,
                },
            ],
            exports: vec![ProjectExportFact {
                id: "calculator.add".to_owned(),
                module: "calculator.math".to_owned(),
                path: "src/math.spx".to_owned(),
            }],
            imports: Vec::new(),
            capabilities: Vec::new(),
        };
        settle(&mut subject);
        subject
    }

    fn settle(subject: &mut ProjectSdkSubject) {
        subject.canonical = render_project_subject(subject).unwrap();
        subject.digest = domain_digest(subject.domain().unwrap(), subject.canonical.as_bytes());
    }

    #[test]
    fn a_subject_of_graph_v1_keeps_its_bytes_and_another_graph_selects_subject_v2() {
        let v1 = subject();
        assert_eq!(
            v1.digest,
            "sha256:5c772d0369ff7ba9485be528d8509f4775f7d343dcabc3202784a936ab6d111f"
        );
        let mut v2 = subject();
        v2.graph_schema = "semaprax.project-semantic-graph.v5".to_owned();
        settle(&mut v2);
        assert_eq!(
            v2.canonical,
            v1.canonical
                .replacen("native-rust-subject.v1", "native-rust-subject.v2", 1)
                .replacen("semantic-graph.v1\"", "semantic-graph.v5\"", 1)
        );
        assert_eq!(
            v2.digest,
            "sha256:b6a2ebe6a9aa72a9cf4d5ab1c9d949ade52d6e92ccbf3cb545067d8217aa0949"
        );
        verify_project_subject(v2.canonical.as_bytes(), &v2).unwrap();
        assert!(verify_project_subject(v1.canonical.as_bytes(), &v2).is_err());
        assert!(verify_project_subject(v2.canonical.as_bytes(), &v1).is_err());
    }

    #[test]
    fn a_subject_version_with_the_other_versions_schemas_is_refused() {
        let v1 = subject();
        let mut v2 = subject();
        v2.graph_schema = "semaprax.project-semantic-graph.v7".to_owned();
        settle(&mut v2);
        for (subject, from, to) in [
            (&v1, "native-rust-subject.v1", "native-rust-subject.v2"),
            (&v2, "native-rust-subject.v2", "native-rust-subject.v1"),
        ] {
            let forged = subject.canonical.replacen(from, to, 1);
            assert!(verify_project_subject(forged.as_bytes(), subject).is_err());
        }
        let unknown = v2
            .canonical
            .replacen("semantic-graph.v7", "semantic-graph.v9", 1);
        let error = verify_project_subject(unknown.as_bytes(), &v2).unwrap_err();
        assert!(
            error
                .message
                .contains("`semaprax.project-semantic-graph.v9`"),
            "{}",
            error.message
        );
        // The manifest inside a subject has the schema the subject names.
        let mut other = subject();
        other.project_schema = semaprax::project::PROJECT_SCHEMA_V22.to_owned();
        settle(&mut other);
        assert!(verify_project_subject(other.canonical.as_bytes(), &other).is_err());
    }

    #[test]
    fn project_subject_is_exact_and_replayed_independently() {
        let subject = subject();
        assert!(subject.canonical.starts_with(
            "{\"schema\":\"semaprax.project-native-rust-subject.v1\",\"project_schema\":\"semaprax.project.v1\""
        ));
        assert!(subject
            .canonical
            .ends_with("\"imports\":[],\"capabilities\":[]}\n"));
        assert!(!subject.canonical.contains("\"target\""));
        verify_project_subject(subject.canonical.as_bytes(), &subject).unwrap();

        let forged = subject
            .canonical
            .replacen("\"bytes\":127", "\"bytes\":128", 1);
        assert!(verify_project_subject(forged.as_bytes(), &subject).is_err());
    }

    #[test]
    fn project_sdk_manifest_replays_only_with_its_closed_subject() {
        let subject = subject();
        let facts = DescriptorFacts {
            module: subject.entry_module.clone(),
            source_revision: subject.digest.clone(),
            target: "x86_64-unknown-linux-gnu".to_owned(),
            exports: Vec::new(),
            imports: Vec::new(),
        };
        let options = NativeRustSdkOptions {
            exports: Vec::new(),
            imports: Vec::new(),
            capabilities: Vec::new(),
        };
        let sources = PackageSources {
            cargo_toml: "cargo".to_owned(),
            build_rs: "build".to_owned(),
            lib_rs: "lib".to_owned(),
        };
        let inputs = SdkManifestInputs {
            facts: &facts,
            options: &options,
            descriptor: b"project descriptor",
            inner_manifest: b"project inner manifest",
            sources: &sources,
            safe_inner: b"safe",
            ffi_inner: b"ffi",
            archive: b"archive",
        };
        let manifest = render_sdk_manifest(inputs, SdkManifestSubject::Project(&subject)).unwrap();
        verify_sdk_manifest(
            manifest.as_bytes(),
            inputs,
            SdkManifestSubject::Project(&subject),
        )
        .unwrap();
        assert!(manifest.starts_with("{\"schema\":\"semaprax.project-native-rust-sdk.v1\""));
        assert!(
            verify_sdk_manifest(manifest.as_bytes(), inputs, SdkManifestSubject::Source,).is_err()
        );
    }
}
