//! Bounded line locations for the table grammar; never echo malformed input.
use super::*;
use crate::ast::Span;
use crate::diagnostic::RelatedLocation;
use std::collections::BTreeMap;

fn at(errors: Vec<Diagnostic>, span: Span, first: Option<Span>) -> Vec<Diagnostic> {
    errors
        .into_iter()
        .map(|error| {
            let error = error.at_path("semaprax.toml").placed(span);
            if let Some(first) = first {
                error.with_related(RelatedLocation::declared("first occurrence", first))
            } else {
                error
            }
        })
        .collect()
}

pub(super) fn scan<'a>(lines: &[&'a str]) -> Result<Vec<Table<'a>>, Vec<Diagnostic>> {
    let mut tables: Vec<Table<'a>> = Vec::new();
    let mut seen_tables = BTreeMap::new();
    let mut seen_keys = BTreeMap::new();
    let mut offset = lines[0].len() + 1;
    for (index, line) in lines[1..lines.len() - 1].iter().enumerate() {
        let span = Span {
            start: offset,
            end: offset + line.len(),
            line: index + 2,
            column: 1,
        };
        offset += line.len() + 1;
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            if !valid_table_name(name) {
                return Err(at(
                    grammar(format!("{LABEL} table names are lowercase [a-z][a-z-]*")),
                    span,
                    None,
                ));
            }
            if let Some(first) = seen_tables.get(name) {
                return Err(at(
                    grammar(format!("{LABEL} table `[{name}]` appears twice")),
                    span,
                    Some(*first),
                ));
            }
            if PACKAGE_MANIFEST_RESERVED_TABLES.contains(&name) {
                return Err(at(unadmitted(format!("table `[{name}]` is reserved for an additive {LABEL} revision and is not admitted by this toolchain")), span, None));
            }
            if !PACKAGE_MANIFEST_TABLES.contains(&name) {
                return Err(at(
                    unadmitted(format!(
                        "{LABEL} does not admit table `[{name}]`; admitted tables are {}",
                        PACKAGE_MANIFEST_TABLES
                            .iter()
                            .map(|table| format!("`[{table}]`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
                    span,
                    None,
                ));
            }
            seen_tables.insert(name, span);
            tables.push(Table {
                name,
                entries: Vec::new(),
            });
            continue;
        }
        let Some(table) = tables.last_mut() else {
            return Err(at(
                grammar(format!(
                    "{LABEL} admits only `schema` before the first table"
                )),
                span,
                None,
            ));
        };
        let (key, value) = parse_assignment(line, table.name).map_err(|e| at(e, span, None))?;
        let key_span = Span {
            end: span.start + key.len(),
            ..span
        };
        if let Some(first) = seen_keys.get(&(table.name, key)) {
            return Err(at(
                grammar(format!(
                    "{LABEL} key `{key}` appears twice in `[{}]`",
                    table.name
                )),
                key_span,
                Some(*first),
            ));
        }
        seen_keys.insert((table.name, key), key_span);
        table.entries.push((key, value));
    }
    Ok(tables)
}

// Run only on a semantic range error, after the grammar has proved the
// key and table unique. Reuse the held text instead of reopening the path.
pub(super) fn dependency(
    lines: &[&str],
    table: &str,
    name: &str,
    errors: Vec<Diagnostic>,
) -> Vec<Diagnostic> {
    let header = format!("[{table}]");
    let mut offset = 0;
    let mut selected = false;
    for (index, line) in lines.iter().enumerate() {
        if line.starts_with('[') {
            selected = *line == header;
        }
        if selected && line.split_once(" = ").is_some_and(|(key, _)| key == name) {
            let span = Span {
                start: offset,
                end: offset + line.len(),
                line: index + 1,
                column: 1,
            };
            return at(errors, span, None);
        }
        offset += line.len() + 1;
    }
    errors
}
