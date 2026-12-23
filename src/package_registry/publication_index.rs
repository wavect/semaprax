//! Publication Index v1: the date on which each version of a registry snapshot
//! was published.
//!
//! No registry document records a time, and their schemas are frozen. This
//! index is a separate document that binds one date per coordinate to the
//! snapshot digest and to the `content_digest` that the registry already has,
//! so a date cannot be carried over to other bytes. The date is a claim of the
//! registry operator: nothing here is signed, and nothing reads a clock.

use super::{
    build_snapshot, capacity_error, replay_error, shape_error, validate_digest_shape,
    validate_identity, validate_version, PublishedEntry, MAX_ENTRIES,
};
use crate::diagnostic::{quote_json, Diagnostic};
use crate::package_range::Version;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;

pub const SCHEMA: &str = "semaprax.package-registry-publication-index.v1";
/// The largest index document, checked before it is parsed.
pub const MAX_INDEX_BYTES: usize = 1024 * 1024;
const DIGEST_DOMAIN: &[u8] = b"semaprax.package-registry-publication-index.v1\0";

/// One day of the proleptic Gregorian calendar, written `YYYY-MM-DD`.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Date {
    year: u16,
    month: u8,
    day: u8,
}

impl Date {
    /// Exactly `YYYY-MM-DD`, from 1970-01-01, and only days that exist.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 10
            || bytes.iter().enumerate().any(|(index, byte)| match index {
                4 | 7 => *byte != b'-',
                _ => !byte.is_ascii_digit(),
            })
        {
            return None;
        }
        let date = Self {
            year: text[..4].parse().ok()?,
            month: text[5..7].parse().ok()?,
            day: text[8..].parse().ok()?,
        };
        let leap = date.year.is_multiple_of(4)
            && (!date.year.is_multiple_of(100) || date.year.is_multiple_of(400));
        let days = match date.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => 28 + u8::from(leap),
            _ => return None,
        };
        (date.year >= 1970 && (1..=days).contains(&date.day)).then_some(date)
    }

    /// Days since 1970-01-01.
    #[must_use]
    pub fn day_number(self) -> i64 {
        // March starts the counted year, so a leap day is the last day of one.
        let shifted = i64::from(self.month) + 9;
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let month = shifted % 12;
        let days = 365 * year + year / 4 - year / 100 + year / 400;
        days + (153 * month + 2) / 5 + i64::from(self.day) - 1 - 719_468
    }

    /// Whole days from `earlier` to `self`; negative when `earlier` is later.
    #[must_use]
    pub fn days_since(self, earlier: Self) -> i64 {
        self.day_number() - earlier.day_number()
    }
}

impl fmt::Display for Date {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// What the index says about one coordinate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Publication {
    pub content_digest: String,
    pub published: Date,
}

/// One index whose digest and canonical bytes have been checked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicationIndex {
    snapshot_digest: String,
    rows: BTreeMap<(String, Version), Publication>,
    digest: String,
}

impl PublicationIndex {
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    #[must_use]
    pub fn snapshot_digest(&self) -> &str {
        &self.snapshot_digest
    }

    #[must_use]
    pub fn publication(&self, package: &str, version: &str) -> Option<&Publication> {
        let version = validate_version(version).ok()?;
        self.rows.get(&(package.to_owned(), version))
    }

    /// The canonical document, without a final newline.
    #[must_use]
    pub fn envelope(&self) -> String {
        let payload = self.payload();
        format!(
            "{{\"schema\":{},\"digest\":{},\"bytes\":{},\"payload\":{payload}}}",
            quote_json(SCHEMA),
            quote_json(&self.digest),
            payload.len(),
        )
    }

    fn payload(&self) -> String {
        let rows = self
            .rows
            .iter()
            .map(|((package, version), row)| {
                format!(
                    "{{\"package\":{},\"version\":{},\"content_digest\":{},\"published\":\"{}\"}}",
                    quote_json(package),
                    quote_json(&super::canonical_version_text(*version)),
                    quote_json(&row.content_digest),
                    row.published,
                )
            })
            .collect::<Vec<_>>();
        format!(
            "{{\"schema\":{},\"snapshot_digest\":{},\"entries\":[{}]}}",
            quote_json(SCHEMA),
            quote_json(&self.snapshot_digest),
            rows.join(","),
        )
    }

    fn sealed(snapshot_digest: String, rows: BTreeMap<(String, Version), Publication>) -> Self {
        let mut index = Self {
            snapshot_digest,
            rows,
            digest: String::new(),
        };
        index.digest =
            crate::digest_hex::budgeted_payload_digest(DIGEST_DOMAIN, index.payload().as_bytes());
        index
    }
}

/// Date the versions of one registry. Every registry rule runs first. A version
/// without a date stays out of the index; a policy that needs it then refuses.
pub fn build_index(
    entries: &[PublishedEntry],
    dates: &[(String, String, Date)],
) -> Result<PublicationIndex, Diagnostic> {
    let snapshot = build_snapshot(entries)?;
    let mut rows = BTreeMap::new();
    for (package, version, published) in dates {
        let entry = entries
            .iter()
            .find(|entry| entry.package == *package && entry.version == *version)
            .ok_or_else(|| {
                shape_error(format!(
                    "`{package}@{version}` has a publication date but is not in this registry"
                ))
            })?;
        let row = Publication {
            content_digest: entry.content_digest.clone(),
            published: *published,
        };
        if rows
            .insert((package.clone(), validate_version(version)?), row)
            .is_some()
        {
            return Err(shape_error(format!(
                "`{package}@{version}` has more than one publication date"
            )));
        }
    }
    Ok(PublicationIndex::sealed(snapshot.digest().to_owned(), rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    schema: String,
    digest: String,
    bytes: usize,
    payload: Payload,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    schema: String,
    snapshot_digest: String,
    entries: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    package: String,
    version: String,
    content_digest: String,
    published: String,
}

/// Read an index. A changed date, row or digest no longer replays the document
/// and is refused with `SPX-PKR608`. One final newline is accepted.
pub fn parse_index(text: &str) -> Result<PublicationIndex, Diagnostic> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    if text.len() > MAX_INDEX_BYTES {
        return Err(capacity_error(format!(
            "publication index exceeds {MAX_INDEX_BYTES} bytes"
        )));
    }
    let malformed =
        |message: String| Diagnostic::io("SPX-PKR613", format!("publication index {message}"));
    let envelope: Envelope =
        serde_json::from_str(text).map_err(|error| malformed(format!("is malformed: {error}")))?;
    if envelope.schema != SCHEMA || envelope.payload.schema != SCHEMA {
        return Err(malformed(format!("must declare schema `{SCHEMA}`")));
    }
    if envelope.payload.entries.len() > MAX_ENTRIES {
        return Err(capacity_error(format!(
            "publication index exceeds {MAX_ENTRIES} entries"
        )));
    }
    validate_digest_shape(&envelope.payload.snapshot_digest, "snapshot_digest")?;
    let mut rows = BTreeMap::new();
    for row in envelope.payload.entries {
        validate_identity(&row.package)?;
        validate_digest_shape(&row.content_digest, "content_digest")?;
        let published = Date::parse(&row.published).ok_or_else(|| {
            malformed(format!(
                "dates `{}@{}` with `{}`, which is not a `YYYY-MM-DD` day",
                row.package, row.version, row.published
            ))
        })?;
        let version = validate_version(&row.version)?;
        rows.insert(
            (row.package, version),
            Publication {
                content_digest: row.content_digest,
                published,
            },
        );
    }
    let index = PublicationIndex::sealed(envelope.payload.snapshot_digest, rows);
    if index.digest != envelope.digest {
        return Err(replay_error(format!(
            "publication index digest `{}` does not match its content, whose digest is `{}`; a date, a row or the digest was changed",
            envelope.digest, index.digest
        )));
    }
    if index.payload().len() != envelope.bytes || index.envelope() != text {
        return Err(replay_error(
            "publication index is not the canonical document for its content",
        ));
    }
    Ok(index)
}
