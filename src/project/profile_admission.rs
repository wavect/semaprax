//! Share the build's in-memory preparation without reserving output or invoking a host.
use super::{ProjectProfile, ProjectSnapshot};
use crate::backend_blockers::{Decision, Explanation, Target, MAX_REPORT_BYTES};
use crate::diagnostic::Diagnostic;
use serde_json::json;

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
        let manifest = self.manifest();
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
            vec![self.entry_program().entrypoint.as_str()]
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
        if admission.is_ok() {
            let prepared = if target == Target::Native {
                self.admit_native_emission()
                    .and_then(|()| self.prepare_native_emission().map(drop))
            } else {
                self.observe_profile_web()
            };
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
        let report = json!({
            "schema": "semaprax.profile-admission.v1",
            "revision": self.project_revision(),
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
        })
        .to_string();
        let limit = max_bytes.min(MAX_REPORT_BYTES);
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
            omitted: 0,
            report,
        })
    }
}
