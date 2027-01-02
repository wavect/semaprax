use std::fmt::Write as _;

use super::{LIBRARY_CATALOG, LIBRARY_INDEX};

const PATTERN_USAGE: &str = r#"
std.pattern usage (Partial; ASCII byte patterns)
Manifest: [dependencies] std.pattern = "^0.1.0"; library [package] profile = "owned-data-api.v1".
use type @id("std.pattern.matcher") from std.pattern as Matcher;
use function @id("std.pattern.make") from std.pattern as make;
use function @id("std.pattern.compile") from std.pattern as compile;
use function @id("std.pattern.full-match") from std.pattern as full_match;
Call local aliases. Pattern source "\\x41" matches byte A; full_match anchors the entire input.
Name independent pattern/input views (string_as_str then str_as_bytes, or array_as_slice).
let mut m: Matcher = compile(make(), pattern_view, 262144usize);
m = full_match(m, input_view, 262144usize);
Keep each returned owner. Check result_valid before status: 0 ready, 1 match, 2 no-match, 3 invalid, 4 resource.
Captures require status 1 and index < capture_count; byte offsets are relative to that input view.
Guide: std/pattern/README.md
"#;

// Reuse the complete source-owned example rather than a drifting fragment.
const NDJSON_USAGE: &str = concat!(
    "\nstd.data.ndjson usage (authored; qualification pending)\n",
    "Manifest: [dependencies] std.data.ndjson = \"^0.1.0\"; [package] profile = \"owned-data-api.v1\".\n",
    "Check global_fault before framing; body <=65536 bytes, <=256 records; line <=512 bytes.\n",
    "Frame cuts describe CURRENT bytes; frame_matches does not authenticate an owner or generation.\n",
    "basic_fault forms the current receiving range; keep the input owner live. Fault categories: 0 OK, 1 limit, 2 UTF-8, 3 empty.\n",
    "JSON grammar and publication remain the caller's responsibility.\n```spx\n",
    include_str!("../../../std/data-ndjson/src/examples.spx"),
    "```\nGuide: docs/BOUNDED-NDJSON-FRAMING-V1.md\n",
);

pub(crate) fn library_help(query: Option<&str>) -> Result<String, String> {
    match query {
        None => Ok(library_index()),
        Some("all") => Ok(LIBRARY_CATALOG.to_owned()),
        Some(q) if q == "find" || q.starts_with("find:") || q.starts_with("pick:") => {
            find::search(q)
        }
        Some(query) => library_entry(query),
    }
}

pub(super) fn library_index() -> String {
    let catalog: serde_json::Value =
        serde_json::from_str(LIBRARY_INDEX).expect("generated standard-library JSON must parse");
    let modules = catalog["modules"]
        .as_array()
        .expect("generated standard-library JSON must contain modules");
    let mut output = String::new();
    writeln!(output, "{} modules:", modules.len()).expect("writing to a string cannot fail");
    output.push_str(
        "Prefix each name with std. (example: semaprax help library std.data.json.scan)\n",
    );
    for module in modules {
        let id = module["module"]
            .as_str()
            .expect("generated standard-library module must have an identity");
        let suffix = id.strip_prefix("std.").expect("bundled modules use std.");
        writeln!(output, "  {suffix}").expect("writing to a string cannot fail");
    }
    writeln!(output, "\nsemaprax help library <module|name|stable-id>")
        .expect("writing to a string cannot fail");
    writeln!(output, "semaprax help library all").expect("writing to a string cannot fail");
    output
}

pub(crate) fn library_entry(query: &str) -> Result<String, String> {
    let catalog: serde_json::Value =
        serde_json::from_str(LIBRARY_INDEX).expect("generated standard-library JSON must parse");
    entry_from_catalog(&catalog, query)
}

fn entry_from_catalog(catalog: &serde_json::Value, query: &str) -> Result<String, String> {
    let modules = catalog["modules"]
        .as_array()
        .expect("generated standard-library JSON must contain modules");
    let mut output = String::new();
    let mut pattern_selected = false;
    let mut ndjson_selected = false;
    for module in modules {
        let module_id = module["module"]
            .as_str()
            .expect("generated standard-library module must have an identity");
        let whole_module = query == module_id;
        for declaration in module["declarations"]
            .as_array()
            .expect("generated standard-library module must contain declarations")
        {
            let id = declaration["id"]
                .as_str()
                .expect("generated standard-library declaration must have an identity");
            let name = declaration["name"]
                .as_str()
                .expect("generated standard-library declaration must have a name");
            if !whole_module && query != id && query != name {
                continue;
            }
            pattern_selected |= module_id == "std.pattern";
            ndjson_selected |= module_id == "std.data.ndjson";
            if !output.is_empty() {
                output.push('\n');
            }
            writeln!(output, "{id}").expect("writing to a string cannot fail");
            writeln!(
                output,
                "dependency {}",
                module["dependency"]
                    .as_str()
                    .expect("generated standard-library dependency must be text")
            )
            .expect("writing to a string cannot fail");
            writeln!(
                output,
                "profile {}",
                module["required_profile"]
                    .as_str()
                    .expect("generated standard-library profile must be text")
            )
            .expect("writing to a string cannot fail");
            for line in declaration["head"]
                .as_array()
                .expect("generated standard-library declaration must have a head")
            {
                writeln!(
                    output,
                    "{}",
                    line.as_str()
                        .expect("generated standard-library head line must be text")
                )
                .expect("writing to a string cannot fail");
            }
        }
    }
    if output.is_empty() {
        Err(format!("standard library has no exact match for `{query}`"))
    } else {
        if pattern_selected {
            output.push_str(PATTERN_USAGE);
        }
        if ndjson_selected {
            output.push_str(NDJSON_USAGE);
        }
        Ok(output)
    }
}

mod find {
    use super::LIBRARY_INDEX;
    use semaprax::agent_economics::lexical_tokens;
    use std::collections::BTreeSet;

    const GUIDE: &str = concat!(
        "semaprax help library find:<words>:<offset>\n",
        "Start at 0. Join whole words with +. Try find:strings+has:0 or find:vector+push:0.\n",
        "pick:<words> prints a unique match within budget or the first find page.\n",
        "Names, modules and IDs supply words. Exact names rank first, then fewer aliases, then ID.\n",
        "A std. query selects only an exact ID or module. Follow next until complete.\n",
        "For dependencies, profile and signature use semaprax help library <stable-id>.\n",
        "These are discovery hints. Check project and target admission separately.\n",
        "Rules and aliases in docs/CLI-HELP-V7.md\n",
    );
    const BAD_QUERY: &str = "expected find:<words>:<offset> (see semaprax help library find)";
    const BAD_PICK: &str = "expected pick:<words> (see semaprax help library find)";
    const BAD_OFFSET: &str = "library find offset must be canonical unsigned decimal";

    fn words(text: &str) -> impl Iterator<Item = &str> {
        text.split(['.', '_', '-', '+'])
    }

    fn aliases(word: &str) -> &'static [&'static str] {
        match word {
            "str" | "string" => &["text"],
            "strings" => &["text", "string"],
            "has" | "membership" | "substring" => &["contains"],
            "buffers" => &["bytes"],
            "vector" | "list" => &["vec"],
            "file" | "files" | "filesystem" => &["fs"],
            "environment" => &["env"],
            _ => &[],
        }
    }

    fn matches<'a>(catalog: &'a serde_json::Value, query: &str) -> Vec<&'a str> {
        let lower = query.to_ascii_lowercase();
        let wanted = words(&lower).collect::<BTreeSet<_>>();
        let mut hits = Vec::new();
        for module in catalog["modules"].as_array().expect("catalog modules") {
            let path = module["module"].as_str().expect("catalog module");
            for decl in module["declarations"]
                .as_array()
                .expect("catalog declarations")
            {
                let id = decl["id"].as_str().expect("catalog id");
                let name = decl["name"].as_str().expect("catalog name");
                // Never reinterpret a missing qualified ID as loose words.
                if lower.starts_with("std.") {
                    if query == id || query == path {
                        hits.push((false, 0, id));
                    }
                    continue;
                }
                let haystack = format!("{path}.{id}.{name}").to_ascii_lowercase();
                let available = words(&haystack).collect::<BTreeSet<_>>();
                let mut cost = 0;
                let found = wanted.iter().all(|word| {
                    if available.contains(word) {
                        true
                    } else {
                        cost += 1;
                        aliases(word).iter().any(|alias| available.contains(alias))
                    }
                });
                if found {
                    hits.push((name != query, cost, id));
                }
            }
        }
        hits.sort_unstable();
        hits.into_iter().map(|(_, _, id)| id).collect()
    }

    fn fits(bytes: usize, tokens: usize) -> bool {
        bytes <= 1024 && tokens <= 192
    }

    fn page(query: &str, start: usize, hits: &[&str]) -> Result<String, String> {
        if start != 0 && start >= hits.len() {
            return Err("library find offset is outside its matching inventory".to_owned());
        }
        let mut out = format!("matches {} start {start}\n", hits.len());
        let mut count = lexical_tokens(&out);
        let mut footer = String::from("complete\n");
        for (i, id) in hits.iter().enumerate().skip(start) {
            let next = i + 1;
            let suffix = if next == hits.len() {
                String::from("complete\n")
            } else {
                format!("next semaprax help library find:{query}:{next}\n")
            };
            // LF separates every row, so lexical counts add exactly.
            let row = lexical_tokens(id);
            if !fits(
                out.len() + id.len() + 1 + suffix.len(),
                count + row + lexical_tokens(&suffix),
            ) {
                if i == start {
                    return Err("library find entry exceeds page budget".to_owned());
                }
                break;
            }
            out.push_str(id);
            out.push('\n');
            count += row;
            footer = suffix;
        }
        out.push_str(&footer);
        Ok(out)
    }

    pub(super) fn search(selector: &str) -> Result<String, String> {
        if selector == "find" {
            return Ok(GUIDE.to_owned());
        }
        let mut parts = selector.split(':');
        let (query, offset) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some("pick"), Some(query), None, None) => (query, None),
            (Some("pick"), ..) => return Err(BAD_PICK.to_owned()),
            (Some("find"), Some(query), Some(offset), None) => (query, Some(offset)),
            _ => return Err(BAD_QUERY.to_owned()),
        };
        if query.len() > 64
            || words(query).any(|s| s.is_empty() || !s.bytes().all(|c| c.is_ascii_alphanumeric()))
        {
            let usage = if offset.is_none() {
                BAD_PICK
            } else {
                BAD_QUERY
            };
            return Err(usage.to_owned());
        }
        let start = match offset {
            None => 0,
            Some(offset) => offset
                .parse::<usize>()
                .ok()
                .filter(|n| n.to_string() == offset)
                .ok_or_else(|| BAD_OFFSET.to_owned())?,
        };
        let catalog = serde_json::from_str(LIBRARY_INDEX).expect("catalog JSON");
        let hits = matches(&catalog, query);
        if let (None, [id]) = (offset, hits.as_slice()) {
            let card = super::entry_from_catalog(&catalog, id)?;
            if fits(card.len(), lexical_tokens(&card)) {
                return Ok(card);
            }
        }
        page(query, start, &hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_exact_lookup_adds_one_bounded_usage_card_with_real_imports_and_owner_flow() {
        assert!(PATTERN_USAGE.len() <= 1_024);
        assert!(semaprax::agent_economics::lexical_tokens(PATTERN_USAGE) <= 256);
        for query in ["std.pattern", "std.pattern.compile", "compile"] {
            let entry = library_entry(query).unwrap();
            assert!(entry.ends_with(PATTERN_USAGE), "{query}");
            assert_eq!(entry.matches("std.pattern usage (Partial;").count(), 1);
            for required in [
                "use type @id(\"std.pattern.matcher\") from std.pattern as Matcher;",
                "use function @id(\"std.pattern.compile\") from std.pattern as compile;",
                "use function @id(\"std.pattern.full-match\") from std.pattern as full_match;",
                r#"Pattern source "\\x41" matches byte A"#,
                "m = full_match(m, input_view, 262144usize);",
                "Check result_valid before status",
                "byte offsets are relative to that input view",
            ] {
                assert!(entry.contains(required), "{query}: {required}");
            }
            if query == "std.pattern.compile" {
                assert!(entry.starts_with("std.pattern.compile\ndependency std.pattern"));
                assert!(entry.len() <= 2_048);
                assert!(semaprax::agent_economics::lexical_tokens(&entry) <= 512);
            } else if query == "std.pattern" {
                assert!(entry.len() <= 6_144);
            }
        }
        assert!(!library_entry("std.core.compare")
            .unwrap()
            .contains(PATTERN_USAGE));
        assert!(library_entry("std.pattern.internal.read-token").is_err());
        assert_eq!(library_help(Some("all")).unwrap(), LIBRARY_CATALOG);
    }

    #[test]
    fn ndjson_exact_lookup_keeps_complete_source_example_and_current_receiver_rules() {
        assert!(NDJSON_USAGE.len() <= 1536);
        assert!(semaprax::agent_economics::lexical_tokens(NDJSON_USAGE) <= 384);
        let example = include_str!("../../../std/data-ndjson/src/examples.spx");
        assert!(NDJSON_USAGE.contains(&format!("```spx\n{example}```\n")));
        for query in ["std.data.ndjson", "std.data.ndjson.frame-at", "frame_at"] {
            let entry = library_entry(query).unwrap();
            assert!(entry.ends_with(NDJSON_USAGE), "{query}");
            assert_eq!(entry.matches("std.data.ndjson usage (").count(), 1);
            assert!(entry.contains("CURRENT bytes"));
            assert!(entry.contains("does not authenticate an owner or generation"));
            assert!(entry.contains("Check global_fault before framing"));
            assert!(
                entry.contains("JSON grammar and publication remain the caller's responsibility")
            );
            if query == "std.data.ndjson.frame-at" {
                assert!(entry.len() <= 2048);
                assert!(semaprax::agent_economics::lexical_tokens(&entry) <= 512);
            }
        }
        assert!(!library_entry("std.core.compare")
            .unwrap()
            .contains(NDJSON_USAGE));
        assert!(library_entry("std.data.ndjson.internal.frame").is_err());
        assert_eq!(library_help(Some("all")).unwrap(), LIBRARY_CATALOG);
    }

    #[test]
    fn default_is_a_complete_module_index_and_all_selects_the_full_catalog() {
        let index = library_help(None).unwrap();
        let catalog: serde_json::Value = serde_json::from_str(LIBRARY_INDEX).unwrap();
        let modules = catalog["modules"].as_array().unwrap();
        assert!(index.starts_with(&format!("{} modules:\n", modules.len())));
        let indexed: Vec<_> = index
            .lines()
            .filter_map(|line| line.strip_prefix("  "))
            .map(|name| format!("std.{name}"))
            .collect();
        let expected: Vec<_> = modules
            .iter()
            .map(|module| module["module"].as_str().unwrap())
            .collect();
        assert_eq!(indexed, expected);
        assert!(index.contains(
            "Prefix each name with std. (example: semaprax help library std.data.json.scan)"
        ));
        assert!(index.contains("\n  int.decimal\n"));
        assert!(index.contains("\n  data.json.scan\n"));
        assert!(index.contains("\n  pattern\n"));
        assert!(index.contains("semaprax help library <module|name|stable-id>"));
        assert!(index.contains("semaprax help library all"));
        assert!(index.len() <= 2_048);
        assert!(semaprax::agent_economics::lexical_tokens(&index) <= 256);
        assert_eq!(
            index.lines().filter(|line| line.starts_with("  ")).count(),
            modules.len()
        );
        assert_eq!(library_help(Some("all")).unwrap(), LIBRARY_CATALOG);
    }
}
