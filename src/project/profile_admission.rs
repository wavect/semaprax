//! Share the build's in-memory preparation without reserving output or invoking a host.
use super::{ProjectProfile, ProjectSnapshot};
use crate::backend_blockers::{Decision, Explanation, Target, MAX_REPORT_BYTES};
use crate::diagnostic::Diagnostic;
use crate::hir::{DeclarationId, ResolvedProgram};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

impl ProjectSnapshot {
    pub(super) fn admit_native_emission(&self) -> Result<(), Vec<Diagnostic>> {
        if self.manifest.project_profile().is_source_local_future() {
            return Err(vec![Diagnostic::io(
                "SPX-B116",
                "source-local-future.v1 has no ordinary native emitter",
            )]);
        }
        if self.manifest.project_profile() == ProjectProfile::PublicGenericWasmProviderV1 {
            return Err(vec![Diagnostic::io(
                "SPX-B104",
                "public-generic-wasm-provider.v1 does not admit native executable publication",
            )]);
        }
        if self.manifest.project_profile().is_filesystem()
            && (cfg!(windows) || self.manifest.project_profile() != ProjectProfile::FilesystemIoV3)
        {
            return Err(vec![Diagnostic::io(
                "SPX-I308",
                "filesystem execution requires an explicitly injected provider",
            )]);
        }
        Ok(())
    }

    pub(super) fn prepare_native_emission(&self) -> Result<String, Vec<Diagnostic>> {
        match self.manifest.project_profile() {
            ProjectProfile::SourceCommandSelectedFileV1 => {
                crate::codegen::emit_hir_c_with_selected_file_command(&self.entry_program)
            }
            ProjectProfile::SourceCommandSelectedFileResourceV1 => {
                crate::codegen::emit_hir_c_with_selected_file_resource_command(&self.entry_program)
            }
            ProjectProfile::SourceCommandV1 => {
                crate::codegen::emit_hir_c_with_source_command(&self.entry_program)
            }
            ProjectProfile::SourceCommandResourceOutputV1 => {
                crate::codegen::emit_hir_c_with_source_resource_command(&self.entry_program)
            }
            ProjectProfile::UsefulDataCommandV2 => crate::codegen::emit_hir_c_with_native_command(
                &self.public_api_program,
                self.manifest.command().unwrap_or(""),
            ),
            ProjectProfile::LanguageCommandIoV1 => {
                crate::codegen::emit_hir_c_with_language_command_io(
                    &self.public_api_program,
                    self.manifest.command().unwrap_or(""),
                )
            }
            ProjectProfile::StdinStreamCommandIoV1 => crate::codegen::emit_hir_c_with_stdin_stream(
                &self.public_api_program,
                self.manifest.command().unwrap_or(""),
            ),
            ProjectProfile::StdinStreamCommandIoV2 => {
                crate::codegen::emit_hir_c_with_stdin_stream_exit_status(
                    &self.public_api_program,
                    self.manifest.command().unwrap_or(""),
                )
            }
            ProjectProfile::StdinStreamTextCommandIoV1 => {
                crate::codegen::emit_hir_c_with_stdin_stream_text(
                    &self.public_api_program,
                    self.manifest.command().unwrap_or(""),
                )
            }
            ProjectProfile::StdinStreamDataCommandIoV1 => {
                crate::codegen::emit_hir_c_with_stdin_stream_data(
                    &self.public_api_program,
                    self.manifest.command().unwrap_or(""),
                )
            }
            ProjectProfile::StdinStreamDataCommandIoV2 => {
                crate::codegen::emit_hir_c_with_stdin_stream_records(
                    &self.public_api_program,
                    self.manifest.command().unwrap_or(""),
                )
            }
            ProjectProfile::StdinStreamOwnedDataCommandIoV1 => {
                crate::codegen::emit_hir_c_with_stdin_stream_owned_data(
                    &self.public_api_program,
                    self.manifest.command().unwrap_or(""),
                )
            }
            ProjectProfile::StdinStreamCollectionRecordCommandIoV1 => {
                crate::codegen::emit_hir_c_with_stdin_stream_collection_records(
                    &self.public_api_program,
                    self.manifest.command().unwrap_or(""),
                )
            }
            ProjectProfile::StdinStreamNestedOutcomeCommandIoV1 => {
                crate::codegen::emit_hir_c_with_stdin_stream_nested_outcomes(
                    &self.public_api_program,
                    self.manifest.command().unwrap_or(""),
                )
            }
            ProjectProfile::LineCommandIoV1 => crate::codegen::emit_hir_c_with_line_command_io(
                &self.public_api_program,
                self.manifest.command().unwrap_or(""),
            ),
            ProjectProfile::NetworkCommandIoV1 => crate::codegen::emit_hir_c_with_network_io(
                &self.public_api_program,
                self.manifest.command().unwrap_or(""),
            ),
            ProjectProfile::HttpsCommandIoV1 => crate::codegen::emit_hir_c_with_https_io(
                &self.public_api_program,
                self.manifest.command().unwrap_or(""),
            ),
            ProjectProfile::UsefulDataCommandV1 => {
                crate::hir::LinkedCommandGenerics::native_main(&self.entry_program)
                    .and_then(|main| crate::codegen::emit_hir_c(&main))
            }
            ProjectProfile::FilesystemIoV3 => {
                crate::codegen::emit_hir_c_with_filesystem_process_v3(
                    &self.public_api_program,
                    self.manifest.command().unwrap_or(""),
                )
            }
            _ => crate::codegen::emit_hir_c(&self.production_revision().entry_program),
        }
        .map_err(|error| vec![error])
    }

    /// Explain a checked, non-scalar Project at its held revision.
    /// The caller still owns the snapshot recheck. This method neither
    /// opens a publication destination nor starts a host compiler.
    pub fn explain_profile_build(
        &self,
        entry: Option<&str>,
        target: Target,
        max_bytes: usize,
    ) -> Result<Explanation, Vec<Diagnostic>> {
        let prepare = || {
            if target == Target::Native {
                self.admit_native_emission()
                    .and_then(|()| self.prepare_native_emission().map(drop))
            } else {
                self.observe_profile_web()
            }
        };
        Subject {
            manifest: self.manifest(),
            revision: self.project_revision(),
            program: self.profile_route_program(target),
            semantic: &self.semantic,
        }
        .explain(entry, target, max_bytes, None, prepare)
    }

    /// Use the same linked function inventory as the selected emitter.
    fn profile_route_program(&self, target: Target) -> &ResolvedProgram {
        match (target, self.manifest.project_profile()) {
            (Target::Web, _) if !self.manifest.has_command_package() => self.public_api_program(),
            (
                _,
                ProjectProfile::SourceCommandV1
                | ProjectProfile::SourceCommandResourceOutputV1
                | ProjectProfile::SourceCommandSelectedFileV1
                | ProjectProfile::SourceCommandSelectedFileResourceV1
                | ProjectProfile::UsefulDataCommandV1,
            ) => self.entry_program(),
            _ if self.manifest.command().is_some() => self.public_api_program(),
            _ => &self.production_revision().entry_program,
        }
    }
}

/// Carry only a bounded explanation out of a failed profile admission. No
/// partially built snapshot can escape, and the original error still propagates.
pub(super) struct LoadRefusal<'a> {
    pub entry: Option<&'a str>,
    pub target: Target,
    pub max_bytes: usize,
    pub revision: Option<&'a str>,
    pub captured: Option<(Diagnostic, Result<Explanation, Vec<Diagnostic>>)>,
}

impl LoadRefusal<'_> {
    pub fn capture(
        &mut self,
        manifest: &super::ProjectManifest,
        program: &ResolvedProgram,
        subject: super::PublicApiSubject<'_>,
        semantic: &super::semantic::ProjectSemanticState,
        first: &Diagnostic,
    ) {
        if first.message.is_empty()
            || !matches!(
                (self.target, manifest.project_profile()),
                (
                    Target::Web,
                    ProjectProfile::UsefulDataV1 | ProjectProfile::UsefulDataV2
                ) | (
                    Target::Native,
                    ProjectProfile::SourceCommandV1
                        | ProjectProfile::SourceCommandResourceOutputV1
                        | ProjectProfile::SourceCommandSelectedFileV1
                        | ProjectProfile::SourceCommandSelectedFileResourceV1
                )
            )
        {
            return;
        }
        let revision = subject.project_revision;
        let result = if self.revision.is_some_and(|expected| expected != revision) {
            Err(vec![Diagnostic::io(
                "SPX-G527",
                "backend explanation revision changed",
            )])
        } else {
            Subject {
                manifest,
                revision,
                program,
                semantic,
            }
            .explain(self.entry, self.target, self.max_bytes, Some(first), || {
                super::admission::prepare(manifest, program, subject)
                    .map(drop)
                    .map_err(|error| vec![error])
            })
        };
        self.captured = Some((first.clone(), result));
    }
}

struct Subject<'a> {
    manifest: &'a super::ProjectManifest,
    revision: &'a str,
    program: &'a ResolvedProgram,
    semantic: &'a super::semantic::ProjectSemanticState,
}

impl Subject<'_> {
    fn explain(
        &self,
        entry: Option<&str>,
        target: Target,
        max_bytes: usize,
        load_error: Option<&Diagnostic>,
        prepare: impl Fn() -> Result<(), Vec<Diagnostic>>,
    ) -> Result<Explanation, Vec<Diagnostic>> {
        let manifest = self.manifest;
        let Some(profile) = manifest.profile() else {
            return Err(vec![Diagnostic::io(
                "SPX-G172",
                "scalar Projects use the joined program explanation",
            )]);
        };
        let build = match target {
            Target::Native => "native",
            Target::Web => "web",
            Target::CoreWasm => {
                return Err(vec![Diagnostic::io(
                    "SPX-G172",
                    "a Project Web package is not a bare Core Wasm module",
                )])
            }
        };
        // A command profile fixes one public entry. Non-command Web builds
        // prepare the complete export set, including an empty internal library.
        let entries = if let Some(command) = manifest.command() {
            vec![command]
        } else if target == Target::Native {
            vec![self.program.entrypoint.as_str()]
        } else {
            manifest.web_exports().iter().map(String::as_str).collect()
        };
        let selected = match (entry, entries.as_slice()) {
            (None, []) => None,
            (None, [only]) => Some(*only),
            (Some(id), _) if entries.contains(&id) => Some(id),
            _ => {
                return Err(vec![Diagnostic::io(
                    "SPX-G404",
                    "select one of the profile's build entries",
                )
                .with_help(format!("available entries: {}", entries.join(", ")))])
            }
        };

        // Preserve the CLI build order. An excluded family says nothing
        // about whether the profile emitter would accept the source.
        let admission = manifest.admit_build_target(build);
        let mut status = "unobserved";
        let mut errors = Vec::new();
        if let Some(error) = load_error {
            status = "blocked";
            errors.push(error.clone());
        } else if admission.is_ok() {
            let prepared = prepare();
            match prepared {
                Ok(()) => status = "admitted",
                Err(refusals) => {
                    status = "blocked";
                    errors = refusals;
                }
            }
        }
        let admitted = status == "admitted";
        let refusal = errors.first();
        let excluded = admission.as_ref().err().and_then(|errors| errors.first());
        let mut report = json!({
            "schema": "semaprax.profile-admission.v1",
            "revision": self.revision,
            "target": build, "entry": selected, "entries": entries, "profile": profile,
            "decision": if admitted { "admitted" } else { "blocked" },
            "manifest": {
                "admitted": admission.is_ok(), "code": excluded.map(|error| error.code)
            },
            "source": {
                "status": status, "code": refusal.map(|error| error.code),
                "message": refusal.map(|error| &*error.message),
                "location": refusal.and_then(|error| error.span.map(|span| json!({
                    "file": error.path.as_deref(), "line":span.line, "column":span.column,
                    "start":span.start, "end":span.end
                }))),
                "coverage": "first_profile_refusal"
            },
            "host": {"status":"unobserved", "required":manifest.capabilities()},
            "external_tools": {"status":"unobserved"},
            "publication": "unobserved"
        });
        if load_error.is_some() {
            report["manifest"] = json!({"admitted":null, "code":null});
            report["source"]["stage"] = json!("project_admission");
        }
        let limit = max_bytes.min(MAX_REPORT_BYTES);
        let mut omitted = 0;
        if let Some(first) = refusal {
            // The original preparation above remains authoritative. A failed
            // declaration can be skipped only in the second, observed pass.
            let recorded = crate::backend_blockers::profile_refusals(prepare);
            let program = self.program;
            report["source"]["first_scope"] = json!(if recorded
                .first()
                .is_some_and(|(_, err)| { first.code == err.code && first.message == err.message })
            {
                "declaration"
            } else {
                "profile"
            });
            omitted =
                self.add_profile_routes(&mut report, program, &entries, selected, &recorded, limit);
        }
        let report = report.to_string();
        if report.len() > limit {
            return Err(vec![Diagnostic::io(
                "SPX-G004",
                format!(
                    "profile explanation requires {} output bytes but max_bytes is {limit}",
                    report.len()
                ),
            )]);
        }
        Ok(Explanation {
            decision: if admitted {
                Decision::Admitted
            } else {
                Decision::Blocked
            },
            omitted,
            report,
        })
    }

    /// Keep the build diagnostic first, then declaration rows, then routes.
    /// No path is presented as complete if the byte budget hid any evidence.
    fn add_profile_routes(
        &self,
        report: &mut Value,
        program: &ResolvedProgram,
        entries: &[&str],
        selected: Option<&str>,
        recorded: &[(DeclarationId, Diagnostic)],
        limit: usize,
    ) -> usize {
        let total = recorded.len();
        let source = &mut report["source"];
        source["coverage"] = json!(if total == 0 {
            "first_profile_refusal"
        } else {
            "observed_declarations"
        });
        source["blockers"] = json!([]);
        source["omitted"] = json!(total);
        source["routes"] = Value::Null;
        source["unobserved"] = if total == 0 {
            json!(["declaration_refusals", "later_stages"])
        } else {
            json!(["later_stages", "additional_refusals_per_declaration"])
        };
        if total == 0 {
            return 0;
        }
        let mut places = BTreeMap::new();
        for module in self.semantic.image_modules() {
            for function in module.functions().iter() {
                places.insert(function.id.as_str(), (module.path(), function.span));
            }
            for function in module.function_templates().iter() {
                places.insert(function.id.as_str(), (module.path(), function.span));
            }
        }
        let mut used = report.to_string().len();
        let mut ids = BTreeSet::new();
        let mut rows = Vec::new();
        for (id, err) in recorded {
            let place = places.get(id.as_str());
            let row = json!({
                "id": id.as_str(), "code": err.code, "message": &*err.message,
                "declared": place.map(|(file,span)| json!({
                    "file": file, "line":span.line, "column":span.column,
                    "start":span.start, "end":span.end
                })),
                "location": err.span.map(|span| json!({
                    "file":err.path.as_deref().or_else(|| place.map(|p| p.0)),
                    "line":span.line, "column":span.column, "start":span.start, "end":span.end
                }))
            });
            used = used.saturating_add(row.to_string().len() + usize::from(!rows.is_empty()));
            if used > limit {
                break;
            }
            rows.push(row);
            ids.insert(id.clone());
        }
        let omitted = total - rows.len();
        let source = &mut report["source"];
        source["blockers"] = Value::Array(rows);
        source["omitted"] = json!(omitted);
        if omitted == 0 {
            if let Some(mut routes) =
                crate::backend_blockers::profile::routes(program, entries, selected, &ids, 4096)
            {
                // Prune whole trailing roots before dropping all paths.
                // A missing root never establishes unreachability.
                let budget = limit.saturating_sub(used).saturating_add(4);
                if routes.to_string().len() > budget {
                    routes["complete"] = json!(false);
                    routes["reach_complete"] = json!(false);
                    routes["unreached"] = json!([]);
                    let roots = routes["roots"].take();
                    routes["roots"] = json!([]);
                    let mut size = routes.to_string().len();
                    for root in roots.as_array().into_iter().flatten() {
                        size += root.to_string().len() + 1;
                        if size > budget {
                            break;
                        }
                        routes["roots"].as_array_mut().unwrap().push(root.clone());
                    }
                }
                if routes.to_string().len() <= budget {
                    source["routes"] = routes;
                }
            }
        }
        omitted
    }
}
