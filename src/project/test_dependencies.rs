//! Separation of the test closure from everything that a Project ships.
//!
//! A manifest with `[test-dependencies]` is built twice. The complete revision
//! holds the test module and its packages, and it identifies test evidence. The
//! production revision is an ordinary Project build of the same sources without
//! either, and every artifact and target-cache key is derived from it. A change
//! that only tests can see therefore cannot reach an artifact byte.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};

use super::{
    build, checked_modules, standard_dependencies, ProjectManifest, ProjectRevision, ProjectSource,
};
use crate::ast::{Function, ModuleUseKind, Type};
use crate::diagnostic::Diagnostic;
use crate::semantic_workspace::SemanticWorkspaceSource;

pub(super) const SOURCE_PREFIX: &str = "dependencies/test/";
const BUNDLED_PREFIX: &str = "dependencies/std.";
const CODE: &str = "SPX-J148";
const PRODUCTION_KEY_DOMAIN: &[u8] = b"semaprax.project-production-key.v1\0";
const TEST_KEY_DOMAIN: &[u8] = b"semaprax.project-test-key.v1\0";

/// Refuse a production module that imports a test package or the test module.
/// This runs before linking, so that the report names the boundary and not a
/// later consequence of crossing it.
pub(super) fn require_isolated(
    manifest: &ProjectManifest,
    sources: &[SemanticWorkspaceSource],
) -> Result<(), Vec<Diagnostic>> {
    if manifest.test_dependencies().is_empty() {
        return Ok(());
    }
    let mut bundled = Vec::new();
    standard_dependencies::extend_sources(&manifest.without_test_dependencies(), &mut bundled)?;
    let mut test_modules = BTreeSet::new();
    let mut production = Vec::new();
    for source in sources {
        let program = crate::parse(&source.source, &source.path).map_err(|error| vec![error])?;
        let test_only = source.path.starts_with(SOURCE_PREFIX)
            || (source.path.starts_with(BUNDLED_PREFIX)
                && !bundled.iter().any(|own| own.path == source.path));
        if test_only {
            test_modules.insert(program.module.clone());
        } else if program.module != manifest.test_module() {
            production.push((source.path.as_str(), program));
        }
    }

    let mut diagnostics = Vec::new();
    for (path, program) in &production {
        for import in &program.module_uses {
            let target = &import.target_module;
            let origin = if test_modules.contains(target) {
                "the test-only package module"
            } else if target == manifest.test_module() {
                "the test module"
            } else {
                continue;
            };
            diagnostics.push(
                Diagnostic::io(
                    CODE,
                    format!(
                        "production module `{}` imports {origin} `{target}`",
                        program.module
                    ),
                )
                .with_help(format!(
                    "only the test module `{}` may use `[test-dependencies]`; move the use there, or declare the package in `[dependencies]` and `[dependency-sources]`",
                    manifest.test_module()
                ))
                .at_path(*path)
                .placed(import.span),
            );
            if import.kind != ModuleUseKind::Type {
                continue;
            }
            for function in &program.functions {
                if function.explicit_id && signature_names(function, &import.alias) {
                    diagnostics.push(
                        Diagnostic::io(
                            CODE,
                            format!(
                                "public function `{}` exposes the test-only type `{}` of `{target}`",
                                function.stable_id, import.alias
                            ),
                        )
                        .with_help("use a type of a production module in the public signature")
                        .at_path(*path)
                        .placed(import.span),
                    );
                }
            }
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

fn signature_names(function: &Function, alias: &str) -> bool {
    let names = |ty: &Type| {
        ty.to_string()
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|word| word == alias)
    };
    names(&function.return_type) || function.params.iter().any(|param| names(&param.ty))
}

/// Build the production revision of a Project that has test dependencies.
/// `sources` are the admitted sources of the complete build.
pub(super) fn production(
    manifest: &ProjectManifest,
    sources: &[ProjectSource],
) -> Result<Option<Box<ProjectRevision>>, Vec<Diagnostic>> {
    if manifest.test_dependencies().is_empty() {
        return Ok(None);
    }
    let production = manifest.without_test_dependencies();
    // The ordinary build adds the bundled packages that production declares.
    let mut retained = Vec::new();
    let mut test_path = None;
    let mut occupied = BTreeSet::new();
    for source in sources {
        if source.path().starts_with(SOURCE_PREFIX) || source.path().starts_with(BUNDLED_PREFIX) {
            continue;
        }
        let program = crate::parse(source.source(), source.path()).map_err(|error| vec![error])?;
        if program.module == manifest.test_module() {
            test_path = Some(source.path().to_owned());
            continue;
        }
        // Every authored @id uses a decoded string literal. Reserve only the
        // anchor namespace and never consult test bytes to select the ID.
        for token in crate::lexer::lex(source.source(), source.path()).map_err(|e| vec![e])? {
            if let crate::lexer::TokenKind::String(text) = token.kind {
                if text.starts_with(ANCHOR) {
                    occupied.insert(text);
                }
            }
        }
        retained.push(SemanticWorkspaceSource {
            path: source.path().to_owned(),
            source: source.source().to_owned(),
        });
    }
    if let Some(path) = test_path {
        retained.push(SemanticWorkspaceSource {
            path,
            source: test_anchor(manifest.test_module(), &occupied),
        });
        retained.sort_by(|a, b| a.path.cmp(&b.path));
    }
    // An observer of this load has already seen the complete Project.
    let built = checked_modules::observing_checked_modules(
        |_, _, _| {},
        || build::build_owned(&production, retained),
    )?;
    Ok(Some(Box::new(ProjectRevision::from_built(
        production, built,
    ))))
}

const ANCHOR: &str = "production.test-anchor.main";

/// The placeholder depends only on the production namespace. A
/// Project has exactly one test module, so the build needs one at its path.
fn test_anchor(module: &str, occupied: &BTreeSet<String>) -> String {
    let mut id = ANCHOR.to_owned();
    for suffix in 1..=occupied.len() {
        if !occupied.contains(&id) {
            break;
        }
        id = format!("{ANCHOR}.{suffix}");
    }
    format!("module {module};\n\n@id(\"{id}\")\nfn main() -> i64\n{{\n    0\n}}\n")
}

fn key(domain: &[u8], revision: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(domain);
    for field in [env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"), revision] {
        digest.update((field.len() as u64).to_le_bytes());
        digest.update(field.as_bytes());
    }
    format!(
        "sha256:{:x}",
        crate::digest_hex::LowerHex(digest.finalize())
    )
}

impl ProjectRevision {
    /// The revision that artifacts are built from and bound to. It is this
    /// revision unless the manifest declares `[test-dependencies]`.
    pub fn production_revision(&self) -> &ProjectRevision {
        self.production.as_deref().unwrap_or(self)
    }

    /// Cache key for anything derived from production inputs only.
    pub fn production_cache_key(&self) -> String {
        key(
            PRODUCTION_KEY_DOMAIN,
            self.production_revision().project_revision(),
        )
    }

    /// Cache key for test evidence. It covers production and test inputs, and
    /// its domain keeps it apart from every production key.
    pub fn test_cache_key(&self) -> String {
        key(TEST_KEY_DOMAIN, self.project_revision())
    }
}
