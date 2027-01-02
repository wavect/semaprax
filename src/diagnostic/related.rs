//! Optional locations that explain a diagnostic: the declaration that set the
//! expectation a value does not meet.
//!
//! They are additive. A diagnostic without one keeps its exact human, JSON and
//! `Debug` bytes, and the closed six-field [`Diagnostic::json`] never shows
//! them. A location on the reported line is normally redundant. Ownership
//! conflicts can name the same place twice on one compact line, so the
//! earlier column matters even when both spans show identical text.

use super::{terminal_field, writer::quoted, Diagnostic};
use crate::ast::Span;
use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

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

/// The locations of one diagnostic, kept beside it under a four-byte key.
///
/// `docs/ARCHITECTURE.md` ("Related locations live outside the diagnostic")
/// explains why. The key fits into the padding after `severity`; a diagnostic
/// without a location holds no key and never locks.
///
/// Each value owns its key alone. A clone gets a new key for the same list, and
/// a drop removes the entry, so no value can reach the list of another one.
/// `mem::forget` leaves an unreachable entry, as it does with any allocation.
/// No output shows a key or walks the table.
pub struct RelatedLocations(NonZeroU32);

#[cfg(target_pointer_width = "64")]
const _: () = assert!(
    std::mem::size_of::<Diagnostic>() == 136,
    "a larger Diagnostic changes the published builder bytes of every program: see \
     `Related locations live outside the diagnostic` in docs/ARCHITECTURE.md"
);

/// Lists under keys. Keys count up. After the last one they start again at 1
/// and pass over every key in use; a removed key has no holder left.
///
/// Public only for the integration tests of the wrap.
#[doc(hidden)]
pub struct Table<T>(Mutex<Kept<T>>);

struct Kept<T> {
    last: NonZeroU32,
    lists: BTreeMap<NonZeroU32, Arc<Vec<T>>>,
}

impl<T> Table<T> {
    pub const fn starting_after(last: NonZeroU32) -> Self {
        Self(Mutex::new(Kept {
            last,
            lists: BTreeMap::new(),
        }))
    }

    /// Every change is one map operation and lists are cloned, changed and
    /// dropped without the lock, so a poisoned lock still guards a whole table.
    fn lock(&self) -> MutexGuard<'_, Kept<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn insert(&self, list: Arc<Vec<T>>) -> NonZeroU32 {
        let mut kept = self.lock();
        let mut key = kept.last;
        loop {
            key = key.checked_add(1).unwrap_or(NonZeroU32::MIN);
            if !kept.lists.contains_key(&key) {
                break;
            }
        }
        kept.last = key;
        kept.lists.insert(key, list);
        key
    }

    pub fn get(&self, key: NonZeroU32) -> Arc<Vec<T>> {
        let found = self.lock().lists.get(&key).cloned();
        found.unwrap_or_default()
    }

    fn replace(&self, key: NonZeroU32, list: Arc<Vec<T>>) {
        let previous = self.lock().lists.insert(key, list);
        drop(previous);
    }

    pub fn remove(&self, key: NonZeroU32) {
        let removed = self.lock().lists.remove(&key);
        drop(removed);
    }

    /// Continue as after the last key.
    pub fn wrap(&self) {
        self.lock().last = NonZeroU32::MAX;
    }

    /// Show the number of entries to `look` while the lock is held. `look` must
    /// not use the table.
    pub fn inspect<R>(&self, look: impl FnOnce(usize) -> R) -> R {
        let kept = self.lock();
        look(kept.lists.len())
    }
}

static KEPT: Table<RelatedLocation> = Table::starting_after(NonZeroU32::MIN);

/// [`Table::inspect`] on the table of this process. For leak checks.
#[doc(hidden)]
pub fn inspect<R>(look: impl FnOnce(usize) -> R) -> R {
    KEPT.inspect(look)
}

impl RelatedLocations {
    fn new(locations: Vec<RelatedLocation>) -> Self {
        Self(KEPT.insert(Arc::new(locations)))
    }

    pub(crate) fn to_vec(&self) -> Vec<RelatedLocation> {
        KEPT.get(self.0).to_vec()
    }

    pub(crate) fn update(&mut self, change: impl FnOnce(&mut Vec<RelatedLocation>)) {
        let mut locations = self.to_vec();
        change(&mut locations);
        KEPT.replace(self.0, Arc::new(locations));
    }
}

impl Clone for RelatedLocations {
    fn clone(&self) -> Self {
        Self(KEPT.insert(KEPT.get(self.0)))
    }
}

impl Drop for RelatedLocations {
    fn drop(&mut self) {
        KEPT.remove(self.0);
    }
}

impl PartialEq for RelatedLocations {
    fn eq(&self, other: &Self) -> bool {
        self.to_vec() == other.to_vec()
    }
}

impl Eq for RelatedLocations {}

impl fmt::Debug for RelatedLocations {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.to_vec().fmt(out)
    }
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
            match &mut self.related {
                Some(related) => related.update(|locations| locations.push(location)),
                None => self.related = Some(RelatedLocations::new(vec![location])),
            }
        }
        self
    }

    /// The locations every output shows, in order.
    pub fn shown_related(&self) -> impl Iterator<Item = RelatedLocation> + '_ {
        self.related
            .iter()
            .flat_map(RelatedLocations::to_vec)
            .filter(|location| {
                location.path != self.path
                    || self.span.is_none_or(|span| {
                        span.line != location.span.line
                            || (matches!(self.code, "SPX-T265" | "SPX-T399")
                                && span.column != location.span.column)
                    })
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
        let hole = crate::typed_holes::json_member(self);
        if self.shown_related().next().is_none() && hole.is_none() {
            return self.write_json(out);
        }
        let row = self.json();
        out.write_str(row.strip_suffix('}').unwrap_or(&row))?;
        if let Some(hole) = hole {
            out.write_str(",\"hole\":")?;
            out.write_str(&hole)?;
        }
        if self.shown_related().next().is_none() {
            return out.write_char('}');
        }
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
        let related = self.related.as_ref().map(RelatedLocations::to_vec);
        if let Some(related) = related.filter(|related| !related.is_empty()) {
            fields.field("related", &related);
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
