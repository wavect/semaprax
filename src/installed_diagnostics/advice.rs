//! What `explain` and `help diagnostic` say about one installed code: the
//! curated card where one exists, otherwise the message templates and area
//! generated from the compiler sources.

use std::fmt::Write as _;
use std::sync::OnceLock;

use serde_json::Value;

/// Generated from the quick reference's diagnostic table.
const CURATED: &str = include_str!("../../docs/AGENT-DIAGNOSTIC-HELP.json");
/// Generated from the compiler sources; `tests/documentation.rs` pins it.
const SOURCE_INDEX: &str = include_str!("../../docs/DIAGNOSTIC-SOURCE-INDEX.json");

fn parsed(cell: &'static OnceLock<Value>, text: &str) -> &'static Value {
    cell.get_or_init(|| serde_json::from_str(text).expect("generated diagnostic JSON must parse"))
}

/// The card for an installed code, headed by the code. `None` when the
/// installed compiler has no such code.
pub fn installed_diagnostic_advice(code: &str) -> Option<String> {
    super::GENERATED_CODES
        .binary_search_by_key(&code, |(candidate, _)| *candidate)
        .ok()?;
    Some(format!("{code}\n{}", body(code)))
}

pub(super) fn body(code: &str) -> String {
    static CURATED_CELL: OnceLock<Value> = OnceLock::new();
    let entry = parsed(&CURATED_CELL, CURATED)["entries"]
        .as_array()
        .and_then(|entries| entries.iter().find(|entry| entry["code"] == code));
    let mut output = String::new();
    if let Some(entry) = entry {
        for row in entry["rows"].as_array().into_iter().flatten() {
            writeln!(output, "wrote: {}", text(&row["wrote"])).expect("write to a string");
            writeln!(output, "fix: {}", text(&row["fix"])).expect("write to a string");
        }
    } else if let Some(guidance) = super::guidance(code) {
        writeln!(output, "required: {}", text(&guidance["required_shape"]))
            .expect("write to a string");
        writeln!(output, "fix: {}", text(&guidance["repair"])).expect("write to a string");
    } else {
        from_source(code, &mut output);
    }
    output
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn from_source(code: &str, output: &mut String) {
    static INDEX_CELL: OnceLock<Value> = OnceLock::new();
    let row = &parsed(&INDEX_CELL, SOURCE_INDEX)["codes"][code];
    output.push_str("No curated advice for this code.\n");
    let areas = row["areas"]
        .as_array()
        .map(|areas| areas.iter().map(text).collect::<Vec<_>>().join(", "))
        .unwrap_or_default();
    if !areas.is_empty() {
        let more = match row["more_areas"].as_u64() {
            Some(more) if more > 0 => format!(" and {more} more"),
            _ => String::new(),
        };
        let tests = if row["test_only"] == true {
            " (mentioned only in test sources)"
        } else {
            ""
        };
        writeln!(output, "area: {areas}{more}{tests}").expect("write to a string");
    }
    let messages = row["messages"].as_array().map_or(&[][..], Vec::as_slice);
    if messages.is_empty() {
        output.push_str("No message template could be taken from the source.\n");
    }
    for message in messages {
        writeln!(output, "message: {}", shown(text(message))).expect("write to a string");
    }
    if let Some(more) = row["more"].as_u64().filter(|more| *more > 0) {
        writeln!(output, "({more} more message templates)").expect("write to a string");
    }
    output.push_str(
        "Run `semaprax check <file>`: the message names the place and, where it has a `help:` \
         line, the form to write.\n",
    );
}

/// A message template as a reader meets it: `…` where the compiler puts a
/// name or a value, and one brace where the template escapes one.
fn shown(template: &str) -> String {
    let mut output = String::new();
    let mut rest = template.chars().peekable();
    while let Some(next) = rest.next() {
        match next {
            '{' | '}' if rest.peek() == Some(&next) => {
                rest.next();
                output.push(next);
            }
            '{' => {
                for inner in rest.by_ref() {
                    if inner == '}' {
                        break;
                    }
                }
                output.push('…');
            }
            other => output.push(other),
        }
    }
    output
}
