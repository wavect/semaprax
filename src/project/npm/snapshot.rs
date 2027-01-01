//! Publication of one live Project snapshot as an installable npm package.

use std::path::Path;

use crate::diagnostic::{quote_json, Diagnostic};
use crate::project::{
    ProjectManifest, ProjectProfile, ProjectSnapshot, MAX_PROJECT_NPM_BUILD_BYTES,
    NPM_PUBLICATION_SUBJECT,
};

impl ProjectManifest {
    /// Whether the Web package holds the command itself: it streams its standard
    /// input, or is a source command that names `wasm32`.
    pub(in crate::project) fn has_command_package(&self) -> bool {
        self.project_profile().is_stdin_stream()
            || self.project_profile() == ProjectProfile::SourceCommandV1
                && self.admit_build_target("web").is_ok()
    }
}

impl ProjectSnapshot {
    /// Build and publish the exact installable schema-selected npm package.
    pub fn build_npm(&mut self, output: &Path) -> Result<(), Vec<Diagnostic>> {
        if self.manifest.project_profile().is_source_local_future() {
            return Err(vec![Diagnostic::io(
                "SPX-W120",
                "source-local-future.v1 has no npm emitter",
            )]);
        }
        if self.manifest.project_profile() == ProjectProfile::PublicGenericWasmProviderV1 {
            return Err(vec![Diagnostic::io(
                "SPX-W120",
                "public-generic-wasm-provider.v1 has no npm/package provider route yet",
            )]);
        }
        if self.manifest.project_profile() == ProjectProfile::ScalarV1 {
            return self.build_scalar_npm(output);
        }
        if self.manifest.has_command_package() {
            return self.build_command_package(output, NPM_PUBLICATION_SUBJECT);
        }
        let prepared = super::prepare(
            &self.manifest,
            &self.public_api_program,
            &self.project_revision,
            &self.workspace_revision,
            self.semantic.graph_digest(),
            MAX_PROJECT_NPM_BUILD_BYTES,
        )
        .map_err(|error| vec![error])?;
        self.recheck()?;
        prepared.publish(output).map_err(|error| vec![error])?;
        self.published_subject = Some(NPM_PUBLICATION_SUBJECT);
        self.recheck()
            .map_err(|drift| self.publication_uncertainty(drift))
    }

    /// These commands have one package for `web`, `wasm` and `npm`. It has no inline
    /// carrier.
    pub(in crate::project) fn build_command_package(
        &mut self,
        output: &Path,
        subject: &'static str,
    ) -> Result<(), Vec<Diagnostic>> {
        let prepared = crate::wasm::stream_command::prepare(
            if self.manifest.project_profile().is_source_command() {
                &self.entry_program
            } else {
                &self.public_api_program
            },
            &crate::wasm::stream_command::Identity {
                package: self.manifest.name(),
                version: self.manifest.package_version(),
                profile: self.manifest.profile().unwrap_or(""),
                command: self.manifest.command().unwrap_or(""),
                project_revision: &self.project_revision,
                workspace_revision: &self.workspace_revision,
                project_graph_digest: self.semantic.graph_digest(),
            },
        )
        .map_err(|error| vec![error])?;
        self.recheck()?;
        prepared.publish(output).map_err(|error| vec![error])?;
        self.published_subject = Some(subject);
        self.recheck()
            .map_err(|drift| self.publication_uncertainty(drift))
    }

    /// The scalar Web package is an ES module already; npm also needs its
    /// name and version.
    fn build_scalar_npm(&mut self, output: &Path) -> Result<(), Vec<Diagnostic>> {
        let production = self.production_revision();
        let prepared = crate::wasm::prepare_project_web_with_scalar_exports(
            &production.public_api_program,
            production.manifest.name(),
            &production.project_revision,
            &production.workspace_revision,
            production.semantic.graph_digest(),
            production.manifest.entry(),
            production.manifest.web_exports(),
        )
        .map_err(|error| vec![error])?;
        let package = scalar_package_json(&production.manifest);
        self.recheck()?;
        prepared
            .publish_npm(&package, output)
            .map_err(|error| vec![error])?;
        self.published_subject = Some(NPM_PUBLICATION_SUBJECT);
        self.recheck()
            .map_err(|drift| self.publication_uncertainty(drift))
    }
}

/// A Project without a version installs from its folder or tarball, and
/// `private` keeps the registry closed to it.
fn scalar_package_json(manifest: &ProjectManifest) -> String {
    let (version, private) = match manifest.package_version() {
        Some(version) => (version, ""),
        None => ("0.0.0", "\"private\":true,"),
    };
    format!(
        "{{\"name\":{},\"version\":{},{private}\"type\":\"module\",\"sideEffects\":false,\"exports\":{{\".\":{{\"types\":\"./semaprax.bindings.d.ts\",\"import\":\"./semaprax.bindings.js\"}},\"./app.wasm\":\"./app.wasm\",\"./manifest\":\"./semaprax.scalar-exports.json\"}},\"types\":\"./semaprax.bindings.d.ts\"}}\n",
        quote_json(manifest.name()),
        quote_json(version),
    )
}
