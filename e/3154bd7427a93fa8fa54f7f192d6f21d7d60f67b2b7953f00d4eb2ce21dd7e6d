#![allow(clippy::duplicate_mod)]

use std::path::{Path, PathBuf};

#[path = "support/temp_dir.rs"]
mod temp_dir;

#[path = "documentation/archived_sources.rs"]
mod archived_sources;
#[path = "documentation/held_auth_sources.rs"]
mod held_auth_sources;

#[path = "documentation/agent_cli.rs"]
mod agent_cli;
#[path = "documentation/agent_entry_files.rs"]
mod agent_entry_files;
#[path = "documentation/benchmark_fixtures.rs"]
mod benchmark_fixtures;
#[path = "documentation/benchmark_project_equivalence.rs"]
mod benchmark_project_equivalence;
#[path = "documentation/cross_language_benchmark_suite.rs"]
mod cross_language_benchmark_suite;
#[path = "documentation/diagnostic_advice.rs"]
mod diagnostic_advice;
#[path = "documentation/diagnostic_extractor.rs"]
mod diagnostic_extractor;
#[path = "documentation/performance_benchmark_suite.rs"]
mod performance_benchmark_suite;
#[path = "documentation/release_pins.rs"]
mod release_pins;
#[cfg(feature = "unstable-workflow-profiling")]
#[path = "documentation/workflow_profile.rs"]
mod workflow_profile;

#[test]
fn local_markdown_links_resolve() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut documents = [
        "AGENTS.md",
        "CLAUDE.md",
        "CHANGELOG.md",
        "CONTRIBUTING.md",
        "README.md",
        "SECURITY.md",
    ]
    .into_iter()
    .map(|path| root.join(path))
    .collect::<Vec<_>>();
    collect_markdown(&root.join("docs"), &mut documents);
    documents.sort();

    for document in documents {
        let source = std::fs::read_to_string(&document).unwrap();
        let origin = archived_sources::origin(root, &document);
        let link_source = origin.as_deref().unwrap_or(&document);
        for target in markdown_targets(&source) {
            if target.starts_with("https://")
                || target.starts_with("http://")
                || target.starts_with('#')
                || target.starts_with("mailto:")
            {
                continue;
            }
            let target = target.split('#').next().unwrap();
            if target.is_empty() {
                continue;
            }
            let resolved = link_source.parent().unwrap().join(target);
            assert!(
                resolved.exists(),
                "{} links to missing local target {target}",
                document.display()
            );
        }
    }
}

#[test]
fn documentation_catalog_and_metadata_are_complete() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let docs = root.join("docs");
    let summary = std::fs::read_to_string(docs.join("SUMMARY.md")).unwrap();
    let mut documents = Vec::new();
    collect_markdown(&docs, &mut documents);
    documents.sort();

    for document in documents {
        // Byte-locked copies are authenticated evidence of an original
        // document, which is separately checked and cataloged at its live path.
        if archived_sources::origin(root, &document).is_some() {
            continue;
        }
        let source = std::fs::read_to_string(&document).unwrap();
        let mut lines = source.lines();
        let title = lines.next().unwrap_or_default();
        assert!(
            title.starts_with("# "),
            "{} must start with one H1 title",
            document.display()
        );

        let metadata = source.lines().take(12).collect::<Vec<_>>();
        assert!(
            metadata.iter().any(|line| line
                .strip_prefix("- ")
                .unwrap_or(line)
                .starts_with("Status:")),
            "{} must state its status within the first 12 lines",
            document.display()
        );
        assert!(
            metadata.iter().any(|line| line
                .strip_prefix("- ")
                .unwrap_or(line)
                .starts_with("Audience:")),
            "{} must state its audience within the first 12 lines",
            document.display()
        );

        if document
            .file_name()
            .is_some_and(|name| name == "SUMMARY.md")
        {
            continue;
        }
        let relative = document.strip_prefix(&docs).unwrap();
        let catalog_entry = format!("]({})", relative.to_string_lossy().replace('\\', "/"));
        assert_eq!(
            summary.matches(&catalog_entry).count(),
            1,
            "{} must appear exactly once in docs/SUMMARY.md",
            document.display()
        );
    }
}

/// The VS Code extension's declarative `.spx` language contribution. These
/// cases bind the manifest, grammar, and language configuration to each other
/// and to the parser's keyword vocabulary, so highlighting cannot silently lag
/// the language.
mod editor_grammar {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    const EXTENSION: &str = "editors/vscode";

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(EXTENSION)
    }

    fn json(path: &Path) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap())
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// Every identifier the parser tests for with `keyword("…")` or
    /// `at_keyword("…")`, plus the contextual words it matches by value.
    fn parser_keywords() -> BTreeSet<String> {
        let parser = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/parser");
        let mut sources = vec![parser.with_extension("rs")];
        for entry in std::fs::read_dir(&parser).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "rs") {
                sources.push(path);
            }
        }
        let mut keywords: BTreeSet<String> = ["match", "true", "false", "super"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        for source in sources {
            let text = std::fs::read_to_string(&source).unwrap();
            for marker in ["at_keyword(\"", "keyword(\""] {
                for (index, _) in text.match_indices(marker) {
                    let rest = &text[index + marker.len()..];
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_lowercase() || *c == '_')
                        .collect();
                    if !name.is_empty() && rest[name.len()..].starts_with('"') {
                        keywords.insert(name);
                    }
                }
            }
        }
        assert!(
            keywords.len() > 30,
            "parser keyword extraction found {keywords:?}"
        );
        keywords
    }

    /// Every identifier-shaped run inside every `match` pattern of the grammar.
    fn grammar_words(value: &serde_json::Value, words: &mut BTreeSet<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    if key == "match" {
                        if let Some(pattern) = value.as_str() {
                            let mut word = String::new();
                            for c in pattern.chars().chain(std::iter::once(' ')) {
                                if c.is_ascii_alphanumeric() || c == '_' {
                                    word.push(c);
                                } else if !word.is_empty() {
                                    words.insert(std::mem::take(&mut word));
                                }
                            }
                        }
                    }
                    grammar_words(value, words);
                }
            }
            serde_json::Value::Array(items) => {
                items.iter().for_each(|item| grammar_words(item, words))
            }
            _ => {}
        }
    }

    #[test]
    fn manifest_grammar_and_configuration_agree_on_the_spx_language() {
        let root = root();
        let manifest = json(&root.join("package.json"));
        let languages = manifest["contributes"]["languages"].as_array().unwrap();
        assert_eq!(languages.len(), 1);
        let language = &languages[0];
        assert_eq!(language["id"], "semaprax");
        assert_eq!(language["extensions"], serde_json::json!([".spx"]));
        let configuration = root.join(language["configuration"].as_str().unwrap());
        let configuration = json(&configuration);
        assert_eq!(configuration["comments"]["lineComment"], "//");

        let grammars = manifest["contributes"]["grammars"].as_array().unwrap();
        assert_eq!(grammars.len(), 1);
        assert_eq!(grammars[0]["language"], "semaprax");
        let grammar = json(&root.join(grammars[0]["path"].as_str().unwrap()));
        assert_eq!(grammar["scopeName"], grammars[0]["scopeName"]);
        assert_eq!(grammar["fileTypes"], serde_json::json!(["spx"]));
        // The declarative contribution itself widens nothing. The language
        // activation arms check-on-save; the remaining routes require their
        // explicit commands and configured compiler. Configure Compiler only
        // opens the picker; it probes nothing until the user selects a file.
        assert_eq!(
            manifest["activationEvents"],
            serde_json::json!([
                "onCommand:semaprax.previewProof",
                "onCommand:semaprax.configureCompiler",
                "onCommand:semaprax.start",
                "onCommand:semaprax.startHotReload",
                "onLanguage:semaprax",
                "onCommand:semaprax.checkProject",
                "onCommand:semaprax.openExplorer",
                "onCommand:semaprax.exploreSelection",
                "onCommand:semaprax.reviewCandidateGraph",
                "onCommand:semaprax.showTokenReport"
            ])
        );
        let commands = manifest["contributes"]["commands"].as_array().unwrap();
        assert!(commands
            .iter()
            .any(|command| command["command"] == "semaprax.checkProject"));
        let check_on_save =
            &manifest["contributes"]["configuration"]["properties"]["semaprax.checkOnSave"];
        assert_eq!(check_on_save["type"], "boolean");
        assert_eq!(check_on_save["default"], true);
        assert_eq!(check_on_save["scope"], "machine");
    }

    #[test]
    fn grammar_names_every_parser_keyword() {
        let grammar = json(&root().join("syntaxes/semaprax.tmLanguage.json"));
        let mut words = BTreeSet::new();
        grammar_words(&grammar, &mut words);
        let missing: Vec<_> = parser_keywords()
            .into_iter()
            .filter(|keyword| !words.contains(keyword))
            .collect();
        assert!(
            missing.is_empty(),
            "syntaxes/semaprax.tmLanguage.json does not highlight parser keywords {missing:?}"
        );
        for suffix in ["i32", "u8", "usize", "f32"] {
            assert!(
                words.contains(suffix),
                "literal suffix {suffix} is not highlighted"
            );
        }
    }
}

mod language_tour {
    use std::path::{Path, PathBuf};

    const TOUR: &str = "docs/LANGUAGE-TOUR.md";
    const FENCE: &str = "```semaprax";
    const CITATION_PREFIX: &str = "../examples/";

    #[test]
    fn every_tour_code_block_is_a_verbatim_example_excerpt() {
        let tour = tour_path();
        let source = read_normalized(&tour);
        let lines = source.lines().collect::<Vec<_>>();
        let mut blocks = 0usize;
        let mut index = 0usize;

        while index < lines.len() {
            if lines[index].trim() != FENCE {
                index += 1;
                continue;
            }

            let mut cursor = index;
            while cursor > 0 && lines[cursor - 1].trim().is_empty() {
                cursor -= 1;
            }
            assert!(
                cursor > 0,
                "{TOUR} line {}: a {FENCE} block must be preceded by a line citing its example",
                index + 1
            );
            let citation = lines[cursor - 1];
            let Some(relative) = example_link(citation) else {
                panic!(
                    "{TOUR} line {}: the line before a {FENCE} block must link exactly one \
                     {CITATION_PREFIX}<name>.spx file, found {citation:?}",
                    index + 1
                );
            };
            let example = tour.parent().unwrap().join(relative);
            assert!(
                example.exists(),
                "{TOUR} line {} cites missing example {relative}",
                index + 1
            );

            let start = index + 1;
            let mut end = start;
            while end < lines.len() && lines[end].trim_end() != "```" {
                end += 1;
            }
            assert!(
                end < lines.len(),
                "{TOUR} line {}: unterminated {FENCE} block",
                index + 1
            );

            let block = lines[start..end].join("\n");
            assert!(
                !block.trim().is_empty(),
                "{TOUR} line {}: empty {FENCE} block",
                index + 1
            );
            let example_source = read_normalized(&example);
            assert!(
                example_source.contains(&block),
                "{TOUR} lines {}-{} are not a verbatim excerpt of {relative}; \
                 update the tour or the example so the block matches byte for byte",
                start + 1,
                end
            );

            blocks += 1;
            index = end + 1;
        }

        assert!(
            blocks >= 12,
            "{TOUR} must keep at least twelve verified SEMAPRAX excerpts, found {blocks}"
        );
    }

    #[test]
    fn every_example_the_tour_cites_exists() {
        let tour = tour_path();
        let source = read_normalized(&tour);
        let mut cited = 0usize;

        for target in super::markdown_targets(&source) {
            if !target.starts_with(CITATION_PREFIX) {
                continue;
            }
            let resolved = tour.parent().unwrap().join(target);
            assert!(
                resolved.exists(),
                "{TOUR} cites missing example path {target}"
            );
            cited += 1;
        }

        assert!(
            cited >= 12,
            "{TOUR} must cite its examples by link, found {cited}"
        );
    }

    fn tour_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(TOUR)
    }

    fn read_normalized(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap().replace("\r\n", "\n")
    }

    fn example_link(line: &str) -> Option<&str> {
        let mut links = super::markdown_targets(line)
            .into_iter()
            .filter(|target| target.starts_with(CITATION_PREFIX) && target.ends_with(".spx"));
        let first = links.next()?;
        if links.next().is_some() {
            return None;
        }
        Some(first)
    }
}

fn collect_markdown(directory: &Path, output: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_markdown(&path, output);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            output.push(path);
        }
    }
}

fn markdown_targets(source: &str) -> Vec<&str> {
    let mut targets = Vec::new();
    let mut remaining = source;
    while let Some(start) = remaining.find("](") {
        remaining = &remaining[start + 2..];
        let Some(end) = remaining.find(')') else {
            break;
        };
        targets.push(remaining[..end].trim_matches(['<', '>']));
        remaining = &remaining[end + 1..];
    }
    targets
}

mod agent_quick_reference {
    //! Every `semaprax` block in the agent quick reference is a complete module
    //! the compiler agrees with. An unmarked block verifies without diagnostics
    //! and is already canonical, so an agent that copies it never pays for a
    //! `fmt` or `check` round trip. A block preceded by
    //! `<!-- expect: SPX-XNNN -->` must produce exactly that diagnostic code, so
    //! the page's "what the compiler says" claims cannot drift from the parser
    //! and verifier.

    use std::collections::BTreeMap;
    use std::path::Path;

    use semaprax::{format, parse, verify};

    const REFERENCE: &str = "docs/AGENT-QUICK-REFERENCE.md";
    const FENCE: &str = "```semaprax";
    const MARKER_PREFIX: &str = "<!-- expect: ";
    const MARKER_SUFFIX: &str = " -->";
    const DIAGNOSTIC_HEADING: &str = "## Habits from other languages: diagnostic index\n";
    const DIAGNOSTIC_HELP: &str = "docs/AGENT-DIAGNOSTIC-HELP.json";
    const DIAGNOSTIC_SCHEMA: &str = "semaprax.agent-diagnostic-help.v1";

    struct Block {
        line: usize,
        source: String,
        expect: Option<String>,
    }

    fn blocks() -> Vec<Block> {
        blocks_of(REFERENCE)
    }

    fn blocks_of(reference: &str) -> Vec<Block> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(reference);
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        let lines = text.lines().collect::<Vec<_>>();
        let mut blocks = Vec::new();
        let mut index = 0usize;
        while index < lines.len() {
            if lines[index].trim() != FENCE {
                index += 1;
                continue;
            }
            let mut cursor = index;
            while cursor > 0 && lines[cursor - 1].trim().is_empty() {
                cursor -= 1;
            }
            let expect = cursor
                .checked_sub(1)
                .map(|previous| lines[previous].trim())
                .and_then(|line| {
                    line.strip_prefix(MARKER_PREFIX)?
                        .strip_suffix(MARKER_SUFFIX)
                        .map(str::to_owned)
                });
            let start = index + 1;
            let mut end = start;
            while end < lines.len() && lines[end].trim_end() != "```" {
                end += 1;
            }
            assert!(
                end < lines.len(),
                "{reference} line {}: unterminated {FENCE} block",
                index + 1
            );
            let mut source = lines[start..end].join("\n");
            source.push('\n');
            blocks.push(Block {
                line: index + 1,
                source,
                expect,
            });
            index = end + 1;
        }
        blocks
    }

    fn reference_text() -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(REFERENCE))
            .unwrap()
            .replace("\r\n", "\n")
    }

    fn diagnostic_rows() -> BTreeMap<String, Vec<serde_json::Value>> {
        let text = reference_text();
        let section = text
            .split_once(DIAGNOSTIC_HEADING)
            .expect("the agent reference must contain the diagnostic index")
            .1;
        let section = section.split("\n## ").next().unwrap();
        let mut rows = BTreeMap::<String, Vec<serde_json::Value>>::new();
        for line in section.lines().filter(|line| line.starts_with("| ")) {
            let cells = line
                .trim_matches('|')
                .split('|')
                .map(str::trim)
                .collect::<Vec<_>>();
            assert_eq!(
                cells.len(),
                3,
                "diagnostic table row must have three cells: {line}"
            );
            if cells[0] == "You wrote" || cells[0].starts_with("---") {
                continue;
            }
            let codes = cells[1]
                .split('`')
                .filter(|part| part.starts_with("SPX-"))
                .collect::<Vec<_>>();
            assert!(
                !codes.is_empty(),
                "diagnostic table row has no SPX code: {line}"
            );
            for code in codes {
                rows.entry(code.to_owned())
                    .or_default()
                    .push(serde_json::json!({
                        "wrote": cells[0],
                        "fix": cells[2],
                    }));
            }
        }
        rows
    }

    fn diagnostic_help_json() -> String {
        let entries = diagnostic_rows()
            .into_iter()
            .map(|(code, rows)| serde_json::json!({ "code": code, "rows": rows }))
            .collect::<Vec<_>>();
        let mut output = serde_json::to_string_pretty(&serde_json::json!({
            "schema": DIAGNOSTIC_SCHEMA,
            "entries": entries,
        }))
        .unwrap();
        output.push('\n');
        output
    }

    #[test]
    fn typed_json_application_routes_keep_exact_ownership_and_replay_boundaries() {
        let text = reference_text();
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for required in [
            "vec_field<Row>(value.items,index,\"field\")",
            "index` is `usize`",
            "Copy returns by value; String/Bytes return nonescaping",
            "temporary/call roots and escaped/stale views refuse",
            "reads apply only in v30/v31/v32, not public ABIs",
            "derive both outputs from the unchanged bootstrap",
            "before copying either output",
            "standard_library::application_json::owned::catalog_scoped_records::",
            "Installing one generated module first changes the revision",
            "Outcome::Ready { value } => match own value",
            "OrderRequest { configuration, lines, urgent }",
            "do not retain a borrowed Ready byte slice",
            "byte_range(bytes_as_slice(bytes), 0usize, length)",
            "bounded-nested-response.v1",
            "bounded-nested-response.v2",
            "vec_str_at(values, at)",
            "nested-response-v2",
            "up to two expanded Vec fields",
            "Primitive `Vec<string>` refuses",
            "SPX-J180",
            "264 new-String census does not limit this response selector",
            "output only after complete preflight",
            "author:nested-outcomes",
            "SPX-G172",
            "match-arm comma **inside** its closing brace",
            "ordinary String/general variant joins do not gain that authority",
        ] {
            assert!(
                normalized.contains(required),
                "typed JSON authoring guidance omits `{required}`"
            );
        }
    }

    #[test]
    fn diagnostic_help_is_pinned_and_covers_compiler_checked_examples() {
        let generated = diagnostic_help_json();
        let pinned =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(DIAGNOSTIC_HELP))
                .unwrap();
        assert_eq!(pinned, generated, "regenerate {DIAGNOSTIC_HELP}");

        let rows = diagnostic_rows();
        assert!(
            rows.len() >= 20,
            "diagnostic help must retain broad coverage"
        );
        for expected in blocks().into_iter().filter_map(|block| block.expect) {
            assert!(
                rows.contains_key(&expected),
                "compiler-checked example `{expected}` must have indexed help"
            );
        }
    }

    #[test]
    #[ignore = "regenerates the pinned agent diagnostic help projection"]
    fn regenerate_diagnostic_help() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(DIAGNOSTIC_HELP);
        let generated = diagnostic_help_json();
        if std::fs::read(&path).ok().as_deref() != Some(generated.as_bytes()) {
            std::fs::write(path, generated).unwrap();
        }
    }

    #[test]
    fn unmarked_blocks_verify_cleanly_and_are_canonical() {
        let mut checked = 0usize;
        for block in blocks().into_iter().filter(|block| block.expect.is_none()) {
            let path = format!("agent-quick-reference-{}.spx", block.line);
            let program = parse(&block.source, Path::new(&path)).unwrap_or_else(|diagnostic| {
                panic!(
                    "{REFERENCE} line {}: block does not parse: {diagnostic}",
                    block.line
                )
            });
            let diagnostics = verify::verify(&program);
            assert!(
                diagnostics.is_empty(),
                "{REFERENCE} line {}: block must verify without diagnostics, found {:?}",
                block.line,
                diagnostics
                    .iter()
                    .map(|diagnostic| diagnostic.to_string())
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                format::canonical(&program),
                block.source,
                "{REFERENCE} line {}: block is not canonical; paste the formatter output",
                block.line
            );
            checked += 1;
        }
        assert!(
            checked >= 5,
            "{REFERENCE} must keep at least five verified clean modules, found {checked}"
        );
    }

    #[test]
    fn marked_blocks_produce_exactly_the_named_diagnostic() {
        let mut checked = 0usize;
        for block in blocks() {
            let Some(expected) = block.expect.as_deref() else {
                continue;
            };
            let path = format!("agent-quick-reference-{}.spx", block.line);
            let codes = match parse(&block.source, Path::new(&path)) {
                Err(diagnostic) => vec![diagnostic.code.to_owned()],
                Ok(program) => verify::verify(&program)
                    .into_iter()
                    .filter(|diagnostic| diagnostic.severity.is_error())
                    .map(|diagnostic| diagnostic.code.to_owned())
                    .collect(),
            };
            assert!(
                !codes.is_empty(),
                "{REFERENCE} line {}: block is marked `expect: {expected}` but verifies",
                block.line
            );
            assert!(
                codes.iter().all(|code| code == expected),
                "{REFERENCE} line {}: block is marked `expect: {expected}` but produced {codes:?}; \
                 a habit example must demonstrate one diagnostic",
                block.line
            );
            checked += 1;
        }
        assert!(
            checked >= 5,
            "{REFERENCE} must keep at least five diagnostic demonstrations, found {checked}"
        );
    }

    /// The effect-vocabulary block in the standard-library contract is a
    /// complete verified module too, so the hosted signatures it teaches
    /// cannot drift from the verifier.
    #[test]
    fn standard_library_effect_blocks_verify_cleanly_and_are_canonical() {
        const STANDARD_LIBRARY: &str = "docs/STANDARD-LIBRARY-V1.md";
        let blocks = blocks_of(STANDARD_LIBRARY);
        assert!(
            !blocks.is_empty(),
            "{STANDARD_LIBRARY} must keep its verified effect-vocabulary module"
        );
        for block in blocks {
            assert!(
                block.expect.is_none(),
                "{STANDARD_LIBRARY} line {}: the contract demonstrates verified modules only",
                block.line
            );
            let path = format!("standard-library-{}.spx", block.line);
            let program = parse(&block.source, Path::new(&path)).unwrap_or_else(|diagnostic| {
                panic!(
                    "{STANDARD_LIBRARY} line {}: block does not parse: {diagnostic}",
                    block.line
                )
            });
            let diagnostics = verify::verify(&program);
            assert!(
                diagnostics.is_empty(),
                "{STANDARD_LIBRARY} line {}: block must verify without diagnostics, found {:?}",
                block.line,
                diagnostics
                    .iter()
                    .map(|diagnostic| diagnostic.to_string())
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                format::canonical(&program),
                block.source,
                "{STANDARD_LIBRARY} line {}: block is not canonical; paste the formatter output",
                block.line
            );
        }
    }
}

#[path = "documentation/source_spellings.rs"]
mod source_spellings;
