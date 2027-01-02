//! The public interface that a package source declares for its consumers
//! (`docs/PACKAGE-EXPORTS-V1.md`). It is not the Web export list.
use super::{ModuleUseKind, Span};

/// The version word of the one admitted `export v1 { … }` block.
pub const VERSION: &str = "v1";
pub const SCHEMA: &str = "semaprax.package-exports.v1";
/// The most identities that one block may list.
pub const MAX_EXPORTS: usize = 1024;

/// Each list is strictly sorted. A listed type admits its constructors, and
/// `effects` is a ceiling for what the listed functions may use.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PackageExports {
    pub functions: Vec<String>,
    pub types: Vec<String>,
    pub protocols: Vec<String>,
    pub effects: Vec<String>,
    pub span: Span,
}

impl PackageExports {
    fn listed(list: &[String], id: &str) -> bool {
        list.binary_search_by(|listed| listed.as_str().cmp(id))
            .is_ok()
    }

    /// Whether a consumer may import `id` as this kind of declaration.
    pub fn admits(&self, kind: ModuleUseKind, id: &str) -> bool {
        Self::listed(
            match kind {
                ModuleUseKind::Function => &self.functions,
                ModuleUseKind::Type => &self.types,
                ModuleUseKind::Protocol => &self.protocols,
            },
            id,
        )
    }

    /// Whether `id` is public as any kind of declaration.
    pub fn exposes(&self, id: &str) -> bool {
        [&self.functions, &self.types, &self.protocols]
            .into_iter()
            .any(|list| Self::listed(list, id))
    }
}
