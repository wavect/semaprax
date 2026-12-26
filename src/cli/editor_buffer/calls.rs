//! Byte-bounded views over the ordinary standalone call-site index.
use super::{envelope, MAX_REPORT};
use semaprax::editor_sites::{grouped_calls, grouped_calls_at, CallDirection, NeighborCalls};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

const MAX_SOURCE: u64 = 1024 * 1024;
const SCHEMA: &str = "semaprax.calls.v1";

struct Page<'a> {
    digest: &'a str,
    id: &'a str,
    direction: &'a str,
    groups: &'a [NeighborCalls],
    total: usize,
}

impl Page<'_> {
    // Public checksum for accidental drift, never authority over the source.
    fn cursor(&self, offset: usize) -> Option<String> {
        let binding =
            serde_json::to_vec(&(SCHEMA, self.digest, self.id, self.direction, offset)).ok()?;
        Some(format!(
            "{offset}.{:x}",
            semaprax::digest_hex::LowerHex(Sha256::digest(binding))
        ))
    }

    fn start(&self, cursor: Option<&String>) -> Option<usize> {
        let Some(token) = cursor else { return Some(0) };
        if token.len() > 70 {
            return None;
        }
        let offset = token.split_once('.')?.0.parse::<usize>().ok()?;
        (offset > 0 && offset < self.total && self.cursor(offset)? == *token).then_some(offset)
    }

    fn render(&self, start: usize, next: Option<String>, groups: Vec<Value>) -> Option<Vec<u8>> {
        let projection = json!({
            "schema": SCHEMA, "id": self.id, "direction": self.direction,
            "neighbors": self.groups.len(), "sites": self.total,
            "offset": start, "next": next, "groups": groups
        });
        let mut bytes = serde_json::to_vec(&envelope("calls", self.digest, projection)).ok()?;
        bytes.push(b'\n');
        Some(bytes)
    }

    // Count complete site prefixes with the real JSON envelope and group
    // escaping. A final null cursor may make the complete page *smaller*
    // than a shorter prefix. Stop only when even the null form cannot fit.
    fn fit(&self, start: usize, budget: usize) -> Option<Vec<u8>> {
        let empty = self.render(start, None, Vec::new())?;
        if empty.len() > budget {
            return None;
        }
        if self.total == 0 {
            return Some(empty);
        }
        let mut used = empty.len();
        let mut end = start;
        let mut best = start;
        let mut skip = start;
        'groups: for group in self.groups {
            if skip >= group.sites.len() {
                skip -= group.sites.len();
                continue;
            }
            let shell = json!({"id": group.id, "sites": []});
            used += usize::from(end > start) + serde_json::to_vec(&shell).ok()?.len();
            for (n, site) in group.sites[skip..].iter().enumerate() {
                used += usize::from(n > 0) + serde_json::to_vec(site).ok()?.len();
                if used > budget {
                    break 'groups;
                }
                end += 1;
                // Replace null by a quoted decimal offset, dot and 64 hex digits.
                let extra = if end == self.total {
                    0
                } else {
                    end.to_string().len() + 2 + 1 + 64 - 4
                };
                if used + extra <= budget {
                    best = end;
                }
            }
            skip = 0;
        }
        if best == start {
            return None;
        }
        let mut rows = Vec::new();
        let mut base = 0;
        for group in self.groups {
            if base >= best {
                break;
            }
            let limit = base + group.sites.len();
            if limit > start {
                let range = start.saturating_sub(base)..(best.min(limit) - base);
                rows.push(json!({"id":group.id, "sites":group.sites[range]}));
            }
            base = limit;
        }
        let next = if best == self.total {
            None
        } else {
            Some(self.cursor(best)?)
        };
        let bytes = self.render(start, next, rows)?;
        (bytes.len() <= budget).then_some(bytes)
    }
}

pub(super) fn run(operation: &str, args: &[String]) -> Result<(), u8> {
    let bad_args = || {
        eprintln!("invalid editor-buffer {operation} arguments");
        2u8
    };
    let [selector, direction, size, rest @ ..] = args else {
        return Err(bad_args());
    };
    let offset = match operation {
        "calls" if !selector.is_empty() && selector.len() <= 256 => None,
        "calls-at" if selector.bytes().all(|b| b.is_ascii_digit()) => {
            Some(selector.parse::<usize>().map_err(|_| bad_args())?)
        }
        _ => return Err(bad_args()),
    };
    let way = match direction.as_str() {
        "incoming" => CallDirection::Incoming,
        "outgoing" => CallDirection::Outgoing,
        _ => return Err(bad_args()),
    };
    let budget = size.parse::<usize>().map_err(|_| bad_args())?;
    if rest.len() > 1
        || !size.bytes().all(|b| b.is_ascii_digit())
        || !(1..=MAX_REPORT).contains(&budget)
    {
        return Err(bad_args());
    }
    let refused = || {
        eprintln!("editor-buffer {operation} refused source, identity, cursor or budget");
        1u8
    };
    let mut source = String::new();
    std::io::stdin()
        .lock()
        .take(MAX_SOURCE + 1)
        .read_to_string(&mut source)
        .map_err(|_| refused())?;
    if source.len() as u64 > MAX_SOURCE {
        return Err(refused());
    }
    let (id, groups) = match offset {
        Some(at) => grouped_calls_at(&source, at, way).ok_or_else(refused)?,
        None => (
            selector.clone(),
            grouped_calls(&source, selector, way).ok_or_else(refused)?,
        ),
    };
    let digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    );
    let page = Page {
        digest: &digest,
        id: &id,
        direction,
        groups: &groups,
        total: groups.iter().map(|g| g.sites.len()).sum(),
    };
    let start = page.start(rest.first()).ok_or_else(refused)?;
    let bytes = page.fit(start, budget).ok_or_else(refused)?;
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&bytes)
        .and_then(|_| stdout.flush())
        .map_err(|_| 1u8)
}
