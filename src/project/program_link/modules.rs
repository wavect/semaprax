//! The modules of a joined program, for advisory reviews.
//!
//! A review reports per source file. This splits the one checked program back
//! into the sources that it was joined from; nothing is read or checked again.
//! All spans stay those of the joined text until [`ProjectProgram::locate`].
use super::{placed_source, ProjectProgram};
use crate::project::CheckedModule;

/// One source of a joined program.
pub struct JoinedSource<'a> {
    pub path: &'a str,
    /// The line breaks of the joined text before this source.
    pub lines: usize,
    bytes: usize,
    source: &'a str,
}

impl JoinedSource<'_> {
    /// The authored bytes held during checking, without the join separator.
    pub fn text(&self) -> &str {
        self.source
    }

    /// The source behind blank text, as it was parsed for the join: parsing it
    /// again gives the spans of the checked program.
    pub fn placed(&self) -> String {
        placed_source(self.bytes, self.lines, self.source)
    }
}

impl ProjectProgram {
    /// The sources, the entry module first and the dependencies last.
    pub fn joined_sources(&self) -> Vec<JoinedSource<'_>> {
        let parts = &self.layout.parts;
        let ends = parts.iter().skip(1).map(|next| next.bytes);
        let ends = ends.chain([self.layout.text.len()]);
        parts
            .iter()
            .zip(ends)
            .map(|(part, end)| JoinedSource {
                path: &part.path,
                lines: part.lines,
                bytes: part.bytes,
                // The join put one line break behind each source.
                source: &self.layout.text[part.bytes..end - 1],
            })
            .collect()
    }

    /// The checked declarations of each of [`Self::joined_sources`], in the
    /// same order. An instance belongs to the source of its template. A
    /// declaration without a place belongs to the entry module.
    pub fn checked_modules(&self) -> Vec<CheckedModule<'_>> {
        let parts = self.layout.parts.iter();
        let mut modules: Vec<_> = parts
            .map(|part| CheckedModule {
                path: &part.path,
                functions: Vec::new(),
                instances: Vec::new(),
                types: Vec::new(),
            })
            .collect();
        let owner = |line| self.layout.index(line);
        for function in &self.whole.functions {
            modules[owner(function.span.line)].functions.push(function);
        }
        for instance in &self.whole.function_instances {
            let line = instance.function.span.line;
            modules[owner(line)].instances.push(instance);
        }
        for declared in &self.whole.types {
            modules[owner(declared.span.line)].types.push(declared);
        }
        modules
    }
}
