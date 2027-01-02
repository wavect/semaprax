//! Publication of one live Project snapshot as an installable npm package.

use std::path::Path;

use crate::diagnostic::{quote_json, Diagnostic};
use crate::project::{
    ProjectManifest, ProjectProfile, ProjectSnapshot, MAX_PROJECT_NPM_BUILD_BYTES,
    NPM_PUBLICATION_SUBJECT, WEB_PUBLICATION_SUBJECT,
};

use super::{ProjectNpmBuild, PublicationTarget};

/// A package held in memory, before any recheck or publication.
enum ProfilePackage {
    Command(crate::wasm::stream_command::Prepared),
    Npm(Box<ProjectNpmBuild>),
}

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
        if self.manifest.project_profile() == ProjectProfile::ScalarV1 {
            return self.build_scalar_npm(output);
        }
        let prepared = self
            .prepare_profile_package(PublicationTarget::Npm)
            .map_err(|error| vec![error])?;
        self.publish_profile_package(&prepared, output, PublicationTarget::Npm)
    }

    /// Build and publish the Web package of a profile other than scalar v1.
    pub(in crate::project) fn build_profile_web(
        &mut self,
        output: &Path,
    ) -> Result<(), Vec<Diagnostic>> {
        let prepared = self
            .prepare_profile_package(PublicationTarget::Web)
            .map_err(|error| vec![error])?;
        self.publish_profile_package(&prepared, output, PublicationTarget::Web)
    }

    /// Run the admission and in-memory preparation of `build_web` for a profile
    /// other than scalar v1, then discard the package. This neither rechecks the
    /// sources nor publishes, so it says nothing about the output or the host.
    pub(crate) fn observe_profile_web(&self) -> Result<(), Vec<Diagnostic>> {
        self.prepare_profile_package(PublicationTarget::Web)
            .map(drop)
            .map_err(|error| vec![error])
    }

    /// Select and prepare the one JavaScript product of a profile other than
    /// scalar v1. `web` and `npm` differ only in their early refusals.
    fn prepare_profile_package(
        &self,
        target: PublicationTarget,
    ) -> Result<ProfilePackage, Diagnostic> {
        let profile = self.manifest.project_profile();
        if profile == ProjectProfile::ScalarV1 {
            return Err(super::validation::unsupported_profile(&self.manifest));
        }
        if profile.is_source_local_future() {
            return Err(super::package_error(match target {
                PublicationTarget::Web => "source-local-future.v1 has no Web emitter",
                PublicationTarget::Npm => "source-local-future.v1 has no npm emitter",
            }));
        }
        if profile == ProjectProfile::PublicGenericWasmProviderV1 {
            return Err(super::package_error(match target {
                PublicationTarget::Web => "public-generic-wasm-provider.v1 has a compiler API for its Core Wasm provider, but no Web package yet",
                PublicationTarget::Npm => {
                    "public-generic-wasm-provider.v1 has no npm/package provider route yet"
                }
            }));
        }
        if self.manifest.has_command_package() {
            return self.prepare_command_package().map(ProfilePackage::Command);
        }
        super::prepare(
            &self.manifest,
            &self.public_api_program,
            &self.project_revision,
            &self.workspace_revision,
            self.semantic.graph_digest(),
            MAX_PROJECT_NPM_BUILD_BYTES,
        )
        .map(Box::new)
        .map(ProfilePackage::Npm)
    }

    fn publish_profile_package(
        &mut self,
        prepared: &ProfilePackage,
        output: &Path,
        target: PublicationTarget,
    ) -> Result<(), Vec<Diagnostic>> {
        self.recheck()?;
        match (prepared, target) {
            (ProfilePackage::Command(package), _) => package.publish(output),
            (ProfilePackage::Npm(package), PublicationTarget::Web) => package.publish_web(output),
            (ProfilePackage::Npm(package), PublicationTarget::Npm) => package.publish(output),
        }
        .map_err(|error| vec![error])?;
        self.published_subject = Some(match target {
            PublicationTarget::Web => WEB_PUBLICATION_SUBJECT,
            PublicationTarget::Npm => NPM_PUBLICATION_SUBJECT,
        });
        self.recheck()
            .map_err(|drift| self.publication_uncertainty(drift))
    }

    /// These commands have one package for `web`, `wasm` and `npm`. It has no inline
    /// carrier.
    fn prepare_command_package(&self) -> Result<crate::wasm::stream_command::Prepared, Diagnostic> {
        crate::wasm::stream_command::prepare(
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
