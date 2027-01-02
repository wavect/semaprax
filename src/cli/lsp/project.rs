//! The project that owns an open document, read as `semaprax check` reads it.
//!
//! Only `semaprax.toml` and the sources it lists are read, and only below a
//! folder the client opened. Links are refused. Open documents replace the
//! saved text of their file, so a project with an error on disk still checks.
use super::super::super::lint;
use super::text;
use semaprax::diagnostic::Diagnostic;
use semaprax::project::references::editor::{self, RenamedSource};
use semaprax::project::{
    self, ProjectFrontendCache, ProjectFrontendSource, ProjectManifest, ProjectProgram,
    ProjectRevision, MAX_MANIFEST_BYTES, MAX_TOTAL_SOURCE_BYTES,
};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MANIFEST_FILE: &str = "semaprax.toml";
type Result<T> = std::result::Result<T, Vec<Diagnostic>>;
type Overlay<'a> = std::result::Result<(&'a str, &'a str), &'static str>;

#[derive(Clone)]
pub(super) struct Source {
    pub(super) relative: String,
    pub(super) uri: String,
    pub(super) text: String,
    edited: bool,
}

impl Source {
    fn is_at(&self, path: &Path) -> bool {
        text::path(&self.uri).as_deref() == Some(path)
    }
}

/// What the server keeps of checked projects: the modules of the last builds, and
/// the last two projects that passed. One of them answers every request until a
/// text changes; after a rename they are the project before and after it.
pub(super) struct Checked {
    cache: ProjectFrontendCache,
    last: Vec<Arc<ProjectRevision>>,
    /// The warnings of the last revision that was checked for them.
    found: Option<(Arc<ProjectRevision>, Vec<Diagnostic>)>,
}

impl Checked {
    pub(super) fn new() -> Self {
        Self {
            cache: ProjectFrontendCache::new_with_semantic_cache(),
            last: Vec::new(),
            found: None,
        }
    }
}

#[derive(Clone)]
pub(super) struct Project {
    /// The project directory with every link resolved.
    real: PathBuf,
    manifest: ProjectManifest,
    pub(super) sources: Vec<Source>,
}

/// Regular manifests from nearest to farthest, within the opened folders.
pub(super) fn roots<'a>(
    document: &'a Path,
    folders: &'a [PathBuf],
) -> impl Iterator<Item = &'a Path> + 'a {
    let within = move |directory: &Path| {
        let real = std::fs::canonicalize(directory);
        folders.iter().any(|folder| {
            directory.starts_with(folder)
                && matches!((&real, std::fs::canonicalize(folder)), (Ok(real), Ok(folder)) if real.starts_with(&folder))
        })
    };
    document
        .ancestors()
        .skip(1)
        .take_while(move |directory| within(directory))
        .filter(|directory| regular(&directory.join(MANIFEST_FILE)))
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

/// The warnings of `revision`: what its build showed, else those already found
/// for it, and only else those of a second check of it.
fn warnings(
    checked: &mut Checked,
    revision: &Arc<ProjectRevision>,
    observed: Option<std::result::Result<lint::Observed, Vec<Diagnostic>>>,
    limit: usize,
) -> Vec<Diagnostic> {
    let read = match observed {
        Some(Ok(read)) if read.is_of(revision) => Ok(read.rows),
        Some(Err(errors)) => Err(errors),
        _ => match &checked.found {
            Some((of, rows)) if Arc::ptr_eq(of, revision) => Ok(rows.clone()),
            _ => lint::project_refutations(revision).and_then(|mut rows| {
                let (warnings, ..) = lint::project_warnings(revision, |_| true, limit)?;
                rows.extend(warnings);
                Ok(rows)
            }),
        },
    };
    match read {
        Ok(mut rows) => {
            rows.truncate(limit);
            checked.found = Some((Arc::clone(revision), rows.clone()));
            rows
        }
        Err(errors) => errors,
    }
}

impl Project {
    /// `open` returns the URI and text of a document the client has open.
    pub(super) fn load<'a>(
        root: &Path,
        document: &Path,
        open: impl Fn(&Path) -> Option<Overlay<'a>>,
    ) -> Result<Option<Self>> {
        let real = std::fs::canonicalize(root).map_err(|e| refused(root, &e.to_string()))?;
        let manifest = read(&real.join(MANIFEST_FILE), MAX_MANIFEST_BYTES)?;
        let manifest = ProjectManifest::parse(&manifest)?;
        // An unavailable overlay must not block unlisted standalone files.
        let listed = document.strip_prefix(root).ok();
        if !manifest
            .sources()
            .iter()
            .any(|name| Some(Path::new(name)) == listed)
        {
            return Ok(None);
        }
        let mut remaining = MAX_TOTAL_SOURCE_BYTES;
        let mut sources = Vec::new();
        for relative in manifest.sources() {
            let below = |base: &Path| {
                let mut path = base.to_path_buf();
                path.extend(relative.split('/'));
                path
            };
            let named = below(root);
            let overlay = open(&named)
                .transpose()
                .map_err(|why| refused(&named, why))?;
            let saved = read(&below(&real), remaining);
            let (uri, text, edited) = match overlay {
                Some((uri, text)) => {
                    let edited = saved.map_or(true, |saved| saved != text);
                    (uri.to_owned(), text.to_owned(), edited)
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
        Ok(Some(Self {
            real,
            manifest,
            sources,
        }))
    }

    /// Check the complete project with the open documents in place. A project
    /// without errors has the warnings of `semaprax check --lint`. `true` says
    /// that a joined project has more of them than are returned.
    pub(super) fn check(&self, checked: &mut Checked, limit: usize) -> (Vec<Diagnostic>, bool) {
        let all: lint::Chosen = Box::new(|_| true);
        let (built, observed) = lint::observing(Some((all, limit)), || self.build(checked));
        match built {
            Ok(revision) => (warnings(checked, &revision, observed, limit), false),
            // The authenticated loader adds help that needs the saved files.
            Err(errors) if !self.edited() => {
                let manifest = self.real.join(MANIFEST_FILE);
                let errors =
                    project::with_authenticated_project(&manifest, |snapshot| snapshot.check())
                        .err()
                        .unwrap_or(errors);
                self.joined(errors, limit)
            }
            Err(errors) => self.joined(errors, limit),
        }
    }

    /// The warnings of the project as one joined program, where `errors` are
    /// refusals of the scalar profile only, as `semaprax check` joins it. The
    /// joined program is that of the open texts. One place of `limit` is left
    /// for the notice that warnings are missing.
    fn joined(&self, errors: Vec<Diagnostic>, limit: usize) -> (Vec<Diagnostic>, bool) {
        if !ProjectProgram::may_follow(&errors) {
            return (errors, false);
        }
        let manifest = self.real.join(MANIFEST_FILE);
        let found = self.inputs().and_then(|own| {
            ProjectProgram::with_overlay_after_refusal(
                &manifest,
                &self.manifest,
                &own,
                errors,
                |linked| lint::joined_warnings(&linked, None, limit + 1),
            )
        });
        match found {
            Ok(mut rows) if rows.len() > limit => {
                rows.truncate(limit - 1);
                (rows, true)
            }
            Ok(rows) | Err(rows) => (rows, false),
        }
    }

    fn edited(&self) -> bool {
        self.sources.iter().any(|source| source.edited)
    }

    /// The listed sources with the open documents in place.
    fn inputs(&self) -> Result<Vec<ProjectFrontendSource>> {
        self.sources
            .iter()
            .map(|source| ProjectFrontendSource::new(&source.relative, &source.text))
            .collect()
    }

    /// The steps that set an expected type, under each type mismatch.
    pub(super) fn explain(&self, errors: &mut [Diagnostic]) {
        let text = |path: &str| self.source_named(path).map(|source| source.text.clone());
        project::type_detail::explain(&self.manifest, text, errors);
    }

    /// The checked edits for the lint findings in `range` of one source.
    pub(super) fn fixes(
        mut self,
        checked: &mut Checked,
        path: &Path,
        range: std::ops::Range<usize>,
    ) -> Vec<lint::Fix> {
        let Some(index) = self.sources.iter().position(|s| s.is_at(path)) else {
            return Vec::new();
        };
        let Ok(revision) = self.build(checked) else {
            return Vec::new();
        };
        let relative = self.sources[index].relative.clone();
        lint::project_fixes(&revision, &relative, range, |text| {
            self.sources[index].text = text.to_owned();
            // A trial: the project that the client shows stays the last one.
            self.compile(&mut checked.cache).ok()
        })
    }

    pub(super) fn source_at(&self, path: &Path) -> Option<&Source> {
        self.sources.iter().find(|source| source.is_at(path))
    }

    pub(super) fn source_named(&self, relative: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.relative == relative)
    }

    /// The new texts of a checked rename. The client applies them next, so the
    /// renamed project becomes the last one.
    pub(super) fn rename(
        &self,
        checked: &mut Checked,
        relative: &str,
        offset: usize,
        name: &str,
    ) -> Result<Vec<RenamedSource>> {
        let revision = self.build(checked)?;
        editor::rename(&revision, relative, offset, name, |renamed| {
            let mut next = self.clone();
            for source in &mut next.sources {
                if let Some(file) = renamed.iter().find(|file| file.path == source.relative) {
                    source.text.clone_from(&file.text);
                }
            }
            next.build(checked)
        })
    }

    /// The checked project with the open documents in place.
    pub(super) fn build(&self, checked: &mut Checked) -> Result<Arc<ProjectRevision>> {
        // The files of a package are not listed, so they are read again.
        let known = match !self.manifest.dependency_sources().is_empty()
            || !self.manifest.test_dependency_sources().is_empty()
        {
            false => checked.last.iter().position(|last| self.is_text_of(last)),
            true => None,
        };
        let revision = match known {
            Some(at) => checked.last.remove(at),
            None => self.compile(&mut checked.cache)?,
        };
        checked.last.insert(0, Arc::clone(&revision));
        checked.last.truncate(2);
        Ok(revision)
    }

    fn is_text_of(&self, revision: &ProjectRevision) -> bool {
        *revision.manifest() == self.manifest
            && self.sources.iter().all(|own| {
                let mut sources = revision.sources().iter();
                sources.any(|s| s.path() == own.relative && s.source() == own.text)
            })
    }

    fn compile(&self, cache: &mut ProjectFrontendCache) -> Result<Arc<ProjectRevision>> {
        let mut inputs = self.inputs()?;
        if !self.manifest.dependency_sources().is_empty()
            || !self.manifest.test_dependency_sources().is_empty()
        {
            // Package members come from the authenticated saved project.
            let manifest = self.real.join(MANIFEST_FILE);
            let saved = project::with_authenticated_project(&manifest, |snapshot| {
                Ok(snapshot.retain_revision())
            });
            match saved {
                Ok(saved) if self.is_text_of(&saved) => {
                    saved.check()?;
                    return Ok(saved);
                }
                Ok(saved) => {
                    for source in saved.sources() {
                        if !self.sources.iter().any(|s| s.relative == source.path()) {
                            inputs
                                .push(ProjectFrontendSource::new(source.path(), source.source())?);
                        }
                    }
                }
                // The refusal is about saved text that an open document replaces.
                Err(_) if self.edited() => {
                    inputs = project::overlay_sources(&manifest, &self.manifest, &inputs)?;
                }
                Err(errors) => return Err(errors),
            }
        }
        let revision = cache.build(&self.manifest, &inputs)?.into_revision();
        revision.check()?;
        Ok(revision)
    }
}
