//! The project that owns an open document, read as `semaprax check` reads it.
//!
//! Only `semaprax.toml` and the sources it lists are read, and only below a
//! folder the client opened. Links are refused. Open documents replace the
//! saved text of their file, so a project with an error on disk still checks.
use super::super::super::lint;
use super::text;
use semaprax::diagnostic::Diagnostic;
use semaprax::project::{
    self, ProjectFrontendBuild, ProjectFrontendCache, ProjectFrontendSource, ProjectManifest,
    MAX_MANIFEST_BYTES, MAX_TOTAL_SOURCE_BYTES,
};
use std::io::Read;
use std::path::{Path, PathBuf};

const MANIFEST_FILE: &str = "semaprax.toml";
type Result<T> = std::result::Result<T, Vec<Diagnostic>>;

pub(super) struct Source {
    pub(super) relative: String,
    pub(super) uri: String,
    pub(super) text: String,
    edited: bool,
}

pub(super) struct Project {
    /// The project directory with every link resolved.
    real: PathBuf,
    manifest: ProjectManifest,
    pub(super) sources: Vec<Source>,
}

/// The nearest directory with a manifest, up to the opened folder.
pub(super) fn locate(document: &Path, folders: &[PathBuf]) -> Option<PathBuf> {
    let within = |directory: &Path| {
        let real = std::fs::canonicalize(directory);
        folders.iter().any(|folder| {
            directory.starts_with(folder)
                && matches!((&real, std::fs::canonicalize(folder)), (Ok(real), Ok(folder)) if real.starts_with(&folder))
        })
    };
    document
        .ancestors()
        .skip(1)
        .take_while(|directory| within(directory))
        .find(|directory| regular(&directory.join(MANIFEST_FILE)))
        .map(Path::to_path_buf)
}

fn regular(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|data| data.is_file())
}

fn refused(path: &Path, reason: &str) -> Vec<Diagnostic> {
    let message = format!("cannot read {}: {reason}", path.display());
    vec![Diagnostic::io("SPX-I001", message)]
}

fn read(path: &Path, limit: usize) -> Result<String> {
    let resolved =
        std::fs::canonicalize(path).map_err(|error| refused(path, &error.to_string()))?;
    if resolved != path || !regular(path) {
        return Err(refused(path, "not a regular file reached without links"));
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(limit as u64 + 1).read_to_string(&mut text))
        .map_err(|error| refused(path, &error.to_string()))?;
    if text.len() > limit {
        return Err(refused(path, "file exceeds its byte bound"));
    }
    Ok(text)
}

impl Project {
    /// `open` returns the URI and text of a document the client has open.
    pub(super) fn load(
        root: PathBuf,
        open: impl Fn(&Path) -> Option<(String, String)>,
    ) -> Result<Self> {
        let real = std::fs::canonicalize(&root).map_err(|e| refused(&root, &e.to_string()))?;
        let manifest = read(&real.join(MANIFEST_FILE), MAX_MANIFEST_BYTES)?;
        let manifest = ProjectManifest::parse(&manifest)?;
        let mut remaining = MAX_TOTAL_SOURCE_BYTES;
        let mut sources = Vec::new();
        for relative in manifest.sources() {
            let below = |base: &Path| {
                let mut path = base.to_path_buf();
                path.extend(relative.split('/'));
                path
            };
            let named = below(&root);
            let saved = read(&below(&real), remaining);
            let (uri, text, edited) = match open(&named) {
                Some((uri, text)) => {
                    let edited = saved.map_or(true, |saved| saved != text);
                    (uri, text, edited)
                }
                None => {
                    let uri = text::uri(&named)
                        .ok_or_else(|| refused(&named, "its name is not Unicode"))?;
                    (uri, saved?, false)
                }
            };
            remaining = remaining
                .checked_sub(text.len())
                .ok_or_else(|| refused(&named, "sources exceed their combined byte bound"))?;
            sources.push(Source {
                relative: relative.clone(),
                uri,
                text,
                edited,
            });
        }
        Ok(Self {
            real,
            manifest,
            sources,
        })
    }

    /// Check the complete project with the open documents in place. A project
    /// without errors has the warnings of `semaprax check --lint`.
    pub(super) fn check(&self, cache: &mut ProjectFrontendCache, limit: usize) -> Vec<Diagnostic> {
        match self.build(cache) {
            Ok(build) => lint::project_warnings(build.revision(), |_| true, limit)
                .map_or_else(|errors| errors, |(warnings, ..)| warnings),
            // The authenticated loader adds help that needs the saved files.
            Err(errors) if !self.sources.iter().any(|source| source.edited) => {
                let manifest = self.real.join(MANIFEST_FILE);
                project::with_authenticated_project(&manifest, |snapshot| snapshot.check())
                    .err()
                    .unwrap_or(errors)
            }
            Err(errors) => errors,
        }
    }

    /// The checked edits for the lint findings in `range` of one source.
    pub(super) fn fixes(
        mut self,
        cache: &mut ProjectFrontendCache,
        path: &Path,
        range: std::ops::Range<usize>,
    ) -> Vec<lint::Fix> {
        let named = |source: &Source| text::path(&source.uri).as_deref() == Some(path);
        let Some(index) = self.sources.iter().position(named) else {
            return Vec::new();
        };
        let Ok(build) = self.build(cache) else {
            return Vec::new();
        };
        let relative = self.sources[index].relative.clone();
        lint::project_fixes(build.revision(), &relative, range, |text| {
            self.sources[index].text = text.to_owned();
            let build = self.build(cache).ok()?;
            Some(build.into_revision())
        })
    }

    /// The checked project with the open documents in place.
    pub(super) fn build(&self, cache: &mut ProjectFrontendCache) -> Result<ProjectFrontendBuild> {
        let mut inputs = self
            .sources
            .iter()
            .map(|source| ProjectFrontendSource::new(&source.relative, &source.text))
            .collect::<Result<Vec<_>>>()?;
        if !self.manifest.dependency_sources().is_empty() {
            // Package members come from the authenticated saved project.
            let manifest = self.real.join(MANIFEST_FILE);
            let saved = project::with_authenticated_project(&manifest, |snapshot| {
                Ok(snapshot.retain_revision())
            })?;
            for source in saved.sources() {
                if !self.sources.iter().any(|s| s.relative == source.path()) {
                    inputs.push(ProjectFrontendSource::new(source.path(), source.source())?);
                }
            }
        }
        let build = cache.build(&self.manifest, &inputs)?;
        build.revision().check()?;
        Ok(build)
    }
}
