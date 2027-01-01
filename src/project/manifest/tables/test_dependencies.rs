//! `[test-dependencies]` and `[test-dependency-sources]`.
//!
//! The two tables add packages to the closure of the test module only. They
//! cannot repeat a production row: tests always run against the production
//! versions, and a second row could only disagree with the first.

use super::*;

pub(super) const TABLE: &str = "test-dependencies";
pub(super) const SOURCES_TABLE: &str = "test-dependency-sources";

/// The rows of both tables. Empty when the manifest has neither.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(in crate::project) struct TestDependencies {
    requirements: Vec<PackageDependency>,
    sources: Vec<PackageDependencySource>,
}

/// The production facts that the test tables are checked against.
pub(super) struct Production<'a> {
    pub(super) profile: ProjectProfile,
    pub(super) sources: &'a [String],
    pub(super) dependencies: &'a [PackageDependency],
    pub(super) dependency_sources: &'a [PackageDependencySource],
    pub(super) policy: bool,
}

impl TestDependencies {
    pub(super) fn parse(
        tables: &[Table<'_>],
        lines: &[&str],
        production: Production<'_>,
    ) -> Result<Self, Vec<Diagnostic>> {
        let requirements = match optional_table(tables, TABLE) {
            None => Vec::new(),
            Some(table) => parse_dependencies(table, lines)?,
        };
        let sources = match optional_table(tables, SOURCES_TABLE) {
            None => Vec::new(),
            Some(_) if requirements.is_empty() => {
                return Err(grammar(format!(
                    "{LABEL} `[{SOURCES_TABLE}]` requires a `[{TABLE}]` root requirement"
                )));
            }
            Some(table) => parse_dependency_sources(table, &requirements)?,
        };
        if requirements.is_empty() {
            return Ok(Self::default());
        }
        if production.profile != ProjectProfile::ScalarV1 {
            return Err(grammar(format!(
                "{LABEL} `[{TABLE}]` requires the scalar profile"
            )));
        }
        for row in &requirements {
            if production.dependencies.iter().any(|d| d.name == row.name) {
                return Err(repeated(TABLE, "dependencies", &row.name));
            }
        }
        for row in &sources {
            if production
                .dependency_sources
                .iter()
                .any(|source| source.name == row.name)
            {
                return Err(repeated(SOURCES_TABLE, "dependency-sources", &row.name));
            }
        }
        // A pin covers the production closure only. Without this refusal a
        // test helper would silently escape the declared cooldown.
        if production.policy && !sources.is_empty() {
            return Err(grammar(format!(
                "{LABEL} `[{SOURCES_TABLE}]` cannot be combined with `[dependency-policy]`, whose pins do not cover test packages"
            )));
        }
        if production
            .sources
            .iter()
            .any(|path| path.starts_with("dependencies/"))
        {
            return Err(grammar(format!(
                "{LABEL} project sources may not use the reserved `dependencies/` prefix when `[{TABLE}]` is present"
            )));
        }
        Ok(Self {
            requirements,
            sources,
        })
    }

    pub(super) fn render(&self, blocks: &mut Vec<String>) {
        let requirements = self.requirements.iter().map(|row| (&row.name, &row.range));
        let sources = self.sources.iter().map(|row| (&row.name, &row.path));
        for (table, rows) in [
            (TABLE, requirements.collect::<Vec<_>>()),
            (SOURCES_TABLE, sources.collect::<Vec<_>>()),
        ] {
            if rows.is_empty() {
                continue;
            }
            let mut block = format!("[{table}]\n");
            for (name, value) in rows {
                block.push_str(&format!("{name} = \"{value}\"\n"));
            }
            blocks.push(block);
        }
    }
}

fn repeated(table: &str, production: &str, name: &str) -> Vec<Diagnostic> {
    vec![Diagnostic::io(
        "SPX-J100",
        format!("{LABEL} `[{table}]` repeats `{name}`, which `[{production}]` already declares"),
    )
    .with_help(
        "tests use the production version of a shared package; keep only the production row",
    )]
}

impl ProjectManifest {
    /// Packages that only the test module may import, in byte-sorted order.
    pub fn test_dependencies(&self) -> &[PackageDependency] {
        &self.test_dependencies.requirements
    }

    /// Exact local subjects that the test closure adds to
    /// [`Self::dependency_sources`].
    pub fn test_dependency_sources(&self) -> &[PackageDependencySource] {
        &self.test_dependencies.sources
    }

    /// Whether any package file, for production or for tests, is listed.
    pub(crate) fn has_package_sources(&self) -> bool {
        !self.dependency_sources.is_empty() || !self.test_dependencies.sources.is_empty()
    }

    /// The manifest that production artifacts are built from.
    pub(in crate::project) fn without_test_dependencies(&self) -> Self {
        Self {
            test_dependencies: TestDependencies::default(),
            ..self.clone()
        }
    }
}
