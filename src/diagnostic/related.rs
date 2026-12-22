//! Optional locations that explain a diagnostic: the declaration that set the
//! expectation a value does not meet.
//!
//! They are additive. A diagnostic without one keeps its exact human, JSON and
//! `Debug` bytes, and the closed six-field [`Diagnostic::json`] never shows
//! them. A location on the reported line itself is dropped from every output,
//! because it would repeat what the reader already sees.

use super::{terminal_field, writer::quoted, Diagnostic};
use crate::ast::Span;
use std::fmt;

/// Shown locations per diagnostic, so that a report stays cheap to read.
pub const MAX_RELATED: usize = 2;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RelatedLocation {
    pub path: Option<String>,
    pub span: Span,
    pub label: String,
    /// Persistent identity of the function that owns the location, which a
    /// project may declare in another file. The verifier cannot name that file.
    pub(crate) owner: Option<String>,
}

impl RelatedLocation {
    pub(crate) fn declared(name: &str, span: Span) -> Self {
        Self {
            path: None,
            span,
            label: format!("`{name}` is declared here"),
            owner: None,
        }
    }

    pub(crate) fn owned_by(mut self, stable_id: &str) -> Self {
        self.owner = Some(stable_id.to_owned());
        self
    }
}

impl Diagnostic {
    /// Attach a location in the file of this diagnostic. Synthesized code has
    /// no location to show.
    pub(crate) fn with_related(mut self, mut location: RelatedLocation) -> Self {
        if location.span.line != 0 {
            location.path.clone_from(&self.path);
            self.related.push(location);
        }
        self
    }

    /// The locations every output shows, in order.
    pub fn shown_related(&self) -> impl Iterator<Item = &RelatedLocation> {
        self.related
            .iter()
            .filter(|location| {
                location.path != self.path
                    || self.span.map(|span| span.line) != Some(location.span.line)
            })
            .take(MAX_RELATED)
    }

    pub(super) fn write_related(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for location in self.shown_related() {
            out.write_str("\n  related: ")?;
            if let Some(path) = location
                .path
                .as_ref()
                .filter(|_| location.path != self.path)
            {
                write!(out, "{}:", terminal_field(path))?;
            }
            let (line, column) = (location.span.line, location.span.column);
            write!(out, "{line}:{column} {}", terminal_field(&location.label))?;
        }
        Ok(())
    }

    /// The six-field JSON row, plus an additive `related` member when there is
    /// a location to show.
    pub fn write_json_row(&self, out: &mut (impl fmt::Write + ?Sized)) -> fmt::Result {
        if self.shown_related().next().is_none() {
            return self.write_json(out);
        }
        let row = self.json();
        out.write_str(row.strip_suffix('}').unwrap_or(&row))?;
        let mut separator = ",\"related\":[";
        for location in self.shown_related() {
            out.write_str(separator)?;
            separator = ",";
            out.write_str("{\"path\":")?;
            match &location.path {
                Some(path) => quoted(out, path)?,
                None => out.write_str("null")?,
            }
            let (line, column) = (location.span.line, location.span.column);
            write!(out, ",\"line\":{line},\"column\":{column},\"label\":")?;
            quoted(out, &location.label)?;
            out.write_char('}')?;
        }
        out.write_str("]}")
    }
}

impl fmt::Debug for Diagnostic {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut fields = out.debug_struct("Diagnostic");
        fields
            .field("code", &self.code)
            .field("severity", &self.severity)
            .field("message", &self.message)
            .field("path", &self.path)
            .field("span", &self.span)
            .field("help", &self.help);
        if !self.related.is_empty() {
            fields.field("related", &self.related);
        }
        fields.finish()
    }
}

/// The retained historical verifiers that unit tests compare against predate
/// related locations, so equality covers the six original fields.
#[cfg(test)]
impl PartialEq for Diagnostic {
    fn eq(&self, other: &Self) -> bool {
        (self.code, self.severity, &self.message) == (other.code, other.severity, &other.message)
            && (&self.path, self.span, &self.help) == (&other.path, other.span, &other.help)
    }
}

#[cfg(test)]
impl Eq for Diagnostic {}
