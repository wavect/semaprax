//! SARIF 2.1.0 bytes for diagnostics over checked UTF-8 snapshots. The same
//! input gives the same bytes: no time, host or absolute path is written.
//! `examples/diagnostic_sarif.rs` includes this file.
use semaprax::diagnostic::{positions::PositionIndex, Diagnostic};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const MAX_SOURCE: u64 = 16 * 1024 * 1024;
const MAX_REPORT: usize = 16 * 1024 * 1024;
const MAX_RESULTS: usize = 8192;
const MAX_SOURCES: usize = 4096;

/// A suggested edit of the source that its diagnostic names.
pub struct Fix {
    pub description: String,
    /// First byte, byte after the last one, and the new text.
    pub edits: Vec<(usize, usize, String)>,
}

// Preserve ordinary project-relative separators for editor navigation. An
// absolute path, parent traversal or platform-specific separator is reduced
// to its final component before percent encoding.
pub fn artifact_uri(path: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let unsafe_path = path.starts_with('/')
        || path.contains('\\')
        || path.contains(':')
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    let label = if unsafe_path {
        path.rsplit(['/', '\\'])
            .find(|part| !part.is_empty() && *part != "." && *part != "..")
            .unwrap_or("source.spx")
    } else {
        path
    };
    let mut result = String::new();
    for &byte in label.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'~' | b'.' | b'/') {
            result.push(char::from(byte));
        } else {
            result.push('%');
            result.push(char::from(HEX[usize::from(byte >> 4)]));
            result.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    result
}

/// One source of the report: its place among the artifacts and its positions.
struct Artifact<'a> {
    index: usize,
    uri: String,
    positions: PositionIndex<'a>,
}

impl Artifact<'_> {
    fn region(&self, start: usize, end: usize) -> Option<Value> {
        if start > end {
            return None;
        }
        let start = self.positions.byte_to_position(start)?;
        let end = self.positions.byte_to_position(end)?;
        Some(json!({
            "startLine":start.line+1,"startColumn":start.character+1,
            "endLine":end.line+1,"endColumn":end.character+1
        }))
    }

    fn location(&self) -> Value {
        json!({"uri":self.uri,"index":self.index})
    }
}

/// `sources` are pairs of path and text. A diagnostic without a path belongs
/// to the only source, when there is one. `fixes` stands beside `diagnostics`
/// and may be shorter.
pub fn render(
    sources: &[(&str, &str)],
    diagnostics: &[Diagnostic],
    fixes: &[Option<Fix>],
) -> Result<Vec<u8>, &'static str> {
    let fits = |(path, text): &(&str, &str)| {
        !path.is_empty() && path.len() <= 4096 && text.len() as u64 <= MAX_SOURCE
    };
    if sources.len() > MAX_SOURCES || diagnostics.len() > MAX_RESULTS || !sources.iter().all(fits) {
        return Err("invalid snapshot");
    }
    let mut sorted = sources.to_vec();
    sorted.sort_unstable_by_key(|(path, _)| *path);
    let mut artifacts = BTreeMap::new();
    let mut listed = Vec::new();
    for (index, (path, text)) in sorted.into_iter().enumerate() {
        let uri = artifact_uri(path);
        let digest = format!(
            "{:x}",
            semaprax::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
        );
        // No text, as for a file that could not be read, has no hash to state.
        listed.push(if text.is_empty() {
            json!({"location":{"uri":uri}})
        } else {
            json!({"location":{"uri":uri},"hashes":{"sha-256":digest}})
        });
        let positions = PositionIndex::new(path, text);
        let artifact = Artifact {
            index,
            uri,
            positions,
        };
        artifacts.insert(path, artifact);
    }
    // One rule for each code. Its help is that of its results when they agree.
    let mut rules: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    for diagnostic in diagnostics {
        let help = diagnostic.help.as_deref();
        let shared = rules.entry(diagnostic.code).or_insert(help);
        if *shared != help {
            *shared = None;
        }
    }
    let rule_index: BTreeMap<&str, usize> = rules
        .keys()
        .enumerate()
        .map(|(index, code)| (*code, index))
        .collect();
    // Bound a conservative escaped-size estimate before accumulating rows.
    let mut estimated = 4096usize;
    let mut results = Vec::new();
    for (row, diagnostic) in diagnostics.iter().enumerate() {
        let fix = fixes.get(row).and_then(Option::as_ref);
        let artifact = match &diagnostic.path {
            Some(path) => Some(
                artifacts
                    .get(path.as_str())
                    .ok_or("diagnostic references another source")?,
            ),
            None if artifacts.len() == 1 => artifacts.values().next(),
            None => None,
        };
        let replaced: usize = fix.map_or(0, |fix| {
            fix.edits.iter().map(|edit| edit.2.len() + 128).sum()
        });
        let fields = diagnostic.message.len() + diagnostic.help.as_deref().map_or(0, str::len);
        let uri = artifact.map_or(0, |artifact| artifact.uri.len());
        estimated = estimated
            .checked_add((fields + replaced).saturating_mul(6) + 2 * uri + 512)
            .ok_or("report too large")?;
        if estimated > MAX_REPORT {
            return Err("report too large");
        }
        let mut result = json!({
            "ruleId":diagnostic.code,
            "ruleIndex":rule_index[diagnostic.code],
            "level":diagnostic.severity.as_str(),
            "message":{"text":diagnostic.message.as_ref()}
        });
        if let Some(help) = &diagnostic.help {
            result["properties"] = json!({"help":help});
        }
        let Some(artifact) = artifact else {
            results.push(result);
            continue;
        };
        if let Some(span) = diagnostic.span {
            let region = artifact
                .region(span.start, span.end)
                .ok_or("invalid span")?;
            result["locations"] = json!([{"physicalLocation":{
                "artifactLocation":artifact.location(),
                "region":region
            }}]);
        }
        // A suggestion whose place cannot be written is left out.
        let replacements = fix.and_then(|fix| {
            fix.edits
                .iter()
                .map(|(start, end, text)| {
                    let region = artifact.region(*start, *end)?;
                    Some(json!({"deletedRegion":region,"insertedContent":{"text":text}}))
                })
                .collect::<Option<Vec<_>>>()
                .filter(|list| !list.is_empty())
        });
        if let (Some(fix), Some(replacements)) = (fix, replacements) {
            result["fixes"] = json!([{
                "description":{"text":fix.description},
                "artifactChanges":[{
                    "artifactLocation":artifact.location(),
                    "replacements":replacements
                }]
            }]);
        }
        results.push(result);
    }
    let rules: Vec<_> = rules
        .into_iter()
        .map(|(code, help)| match help {
            Some(help) => json!({"id":code,"help":{"text":help}}),
            None => json!({"id":code}),
        })
        .collect();
    let report: Value = json!({
        "$schema":"https://json.schemastore.org/sarif-2.1.0.json",
        "version":"2.1.0",
        "runs":[{"tool":{"driver":{"name":"semaprax","version":env!("CARGO_PKG_VERSION"),
                "rules":rules}},
            "columnKind":"utf16CodeUnits",
            "artifacts":listed,
            "results":results}]
    });
    let mut bytes = serde_json::to_vec(&report).map_err(|_| "report encoding")?;
    bytes.push(b'\n');
    if bytes.len() > MAX_REPORT {
        return Err("report too large");
    }
    Ok(bytes)
}
