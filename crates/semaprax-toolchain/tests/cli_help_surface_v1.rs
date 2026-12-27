#[path = "../../../tests/support/cli_help.rs"]
mod cli_help;
use cli_help::*;

const CLI_BINARY: &str = env!("CARGO_BIN_EXE_semaprax-full");
#[cfg(unix)]
#[path = "cli_help_surface_v1/native_pure_routes.rs"]
mod native_pure_routes;
#[cfg(unix)]
#[path = "cli_help_surface_v1/source_agent_hot_reload.rs"]
mod source_agent_hot_reload;
#[cfg(unix)]
#[path = "../examples/fixtures/opencode_source_fixture.rs"]
mod source_fixture;
const SHAPES_CATALOG_PATH: &str = "../../docs/LANGUAGE-SHAPES-CATALOG.md";
const BUILD_SOURCE_LINE: &str =
    "semaprax build <file> [--target native] [-o|--output path] [--json]\n";
const BUILD_PROJECT_LINE: &str = "semaprax build [<dir>|semaprax.toml|--manifest-path path] [--target native|web|wasm|npm|oci|rust] [-o|--output path] [--json]\n";
const JSON_CODEC_HELP: &str = "Derives checked ordinary source for explicit scalar records; opt-in identifier-views.v1, request-views.v1 and stream-request-views.v1 add bounded identifier/array views; owned-request.v1 and stream-owned-request.v1 materialize bounded identifier String/record collections under an owning runtime profile. UTF-8 owned request profiles bound each decoded string with --max-string-bytes (1..64 UTF-8 bytes). bounded-collection-response.v1 selects an encode-only nested collection view and also requires that bound. bounded-nested-request.v1 requires both --max-string-bytes (1..64) and --max-array-items (1..256); direct decoding only, under the independently admitted caller Project profile. bounded-stream-nested-request.v1 uses the same bounds, original schema stdin permit and a computed normalized spelling envelope; it adds no raw-input or whitespace cap. bounded-nested-response.v1 requires the same two bounds and derives encode-only borrowed finite nested records; primitive Vec<string> refuses. Contract: docs/APPLICATION-JSON-NESTED-RESPONSE-V1.md. bounded-nested-response.v2 adds named borrowed Vec<string> slot reads with the same caps and distinct generated identities. Contract: docs/APPLICATION-JSON-NESTED-RESPONSE-V2.md.\nDecode-only v1: --profile owned-request-decode-only.v1, stream-owned-request-decode-only.v1, utf8-owned-request-decode-only.v1 or stream-utf8-owned-request-decode-only.v1. Same decode/bounds/checks; old profiles unchanged. See codec contract.\nRequires declared std.data.json scan/token/digits/write dependencies. Publishes a new complete module replacement; never overwrites source.\nAdd --plan <plan-json> --output <new-bundle> instead of single-codec selectors to derive 1..8 distinct replacements against one immutable revision and validate the complete candidate. The deterministic JSON bundle preserves authored schema bytes, complete candidate sources and exact per-entry evidence; no authority to install it. Existing destinations refuse. Plan contract: docs/APPLICATION-JSON-CODEC-PLAN-V1.md.\nFull-host fresh application assembly: semaprax-full new <fresh-directory> --from <project> --codec-plan <plan-json> --command-profile <exact-profile> [--command-path <declared-path> --command-source <source-file>]. Reuses this plan and complete ordinary checks; preserves the manifest grant, writes canonical authored inventory and generation/source receipts through held-parent no-replace publication. Only direct src/*.spx modules (1..32); source-command v26/v28/v33/v34 and collection-record v31. V31 explicitly selects test --target native-collection-record-pure.v1, a pure typed declared-test successor; --target native retains its old refusal. Installation executes no native code; unresolved source-capacity/compiler admission still refuses before publication. Standalone new has no installer authority. Contract: docs/APPLICATION-STARTER-V1.md.\nRead-only shape discovery: json-codec <project> --explain --type <stable-id> [--source <path>] [--target native64|wasm32] [--max-string-bytes N] [--max-array-items N] [--max-bytes N] [--revision <digest>] [--offset N]. Reports actual shape predicates and explicit unmet policy; candidate/backend admission remains unperformed. Continuations require the returned project revision. Contract: docs/JSON-CODEC-SUITABILITY-V1.md\nRetained receipt publication may add --receipt-stdout-seal <nonce>: 1..64 ASCII letters/digits/_/-, with no leading --. The compiler publishes the exact receipt first, then writes and flushes its byte count and SHA-256 seal to stdout; a stdout failure leaves the published receipt intact. Contract: docs/JSON-CODEC-PUBLICATION-SEAL-V1.md\nContract and typed failure codes: docs/APPLICATION-JSON-CODECS-V1.md\nAdd --retained-receipt to the single-codec form to publish one JSON receipt bundle instead of source: exact held original manifest/source/dependency bytes, resolved sources and two ordinary derivations from one retained revision. No independent execution or binary authentication claim. Contract: docs/JSON-CODEC-RETAINED-RECEIPT-V1.md\n";

#[test]
fn full_help_is_exact_capability_aware_and_inert() {
    let empty = help_output(&[]);
    assert_eq!(empty.status.code(), Some(2));
    assert!(empty.stderr.is_empty());

    for alias in ["help", "--help", "-h"] {
        let output = help_output(&[alias]);
        assert!(output.status.success(), "{alias}");
        assert!(output.stderr.is_empty(), "{alias}");
        assert_eq!(output.stdout, empty.stdout, "{alias}");
    }

    let guide = String::from_utf8(empty.stdout.clone()).unwrap();
    assert!(guide.starts_with(BANNER));
    assert!(guide.len() <= GUIDE_MAX_BYTES, "{} bytes", guide.len());
    assert_eq!(guide.matches("\n  new ").count(), 1);
    assert_eq!(guide.matches("\n  doctor ").count(), 1);
    assert_eq!(guide.matches("\n  help all ").count(), 1);
    assert!(guide.contains("`help language author:routes`"));
    assert!(guide.contains("semaprax help diagnostic <code>`\n"));
    assert_eq!(guide.matches("\nsemaprax ").count(), 0);
    for name in guide_commands(&guide) {
        let output = help_output(&["help", name]);
        assert!(
            output.status.success(),
            "guided entry `{name}` must have scoped help"
        );
        assert!(output.stderr.is_empty(), "{name}");
    }

    let all = help_output(&["help", "all"]);
    assert!(all.status.success());
    assert!(all.stderr.is_empty());
    let help = String::from_utf8(all.stdout.clone()).unwrap();
    assert_catalog_prefix(&help);
    assert_eq!(help.matches(DOCTOR_LINE).count(), 1);
    assert_eq!(help.matches(NEW_LINE).count(), 1);
    assert_eq!(help.matches(PROJECT_SCAFFOLD_LINE).count(), 1);
    assert_eq!(help.matches(BUILD_SOURCE_LINE).count(), 1);
    assert_eq!(help.matches(BUILD_PROJECT_LINE).count(), 1);
    let doctor = help.find(DOCTOR_LINE).unwrap();
    let new = help.find(NEW_LINE).unwrap();
    let scaffold = help.find(PROJECT_SCAFFOLD_LINE).unwrap();
    let build = help.find(BUILD_SOURCE_LINE).unwrap();
    assert!(doctor < new && new < scaffold && scaffold < build);

    let unknown = help_output(&["not-a-command"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert_eq!(unknown.stdout, empty.stdout);
    assert_eq!(unknown.stderr, b"unknown command `not-a-command`\n\n");

    let typo = help_output(&["doctro"]);
    assert_eq!(typo.status.code(), Some(2));
    assert_eq!(typo.stdout, empty.stdout);
    assert_eq!(
        typo.stderr,
        b"unknown command `doctro`; did you mean `doctor`?\n\n"
    );

    let malformed_known = help_output(&["doctor", "--unknown"]);
    assert_eq!(malformed_known.status.code(), Some(2));
    assert!(malformed_known.stdout.is_empty());
    assert_eq!(
        malformed_known.stderr,
        b"doctor: unknown doctor option `--unknown`\nhint: run `semaprax doctor --help` for usage\n"
    );
}

#[test]
fn full_scoped_help_is_exhaustive_exact_capability_aware_and_inert() {
    let global = help_output(&["--help"]);
    let catalog = help_output(&["help", "all"]);
    let global_text = String::from_utf8(catalog.stdout.clone()).unwrap();
    let usages: Vec<_> = global_text
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("semaprax "))
        .collect();
    assert!(!usages.is_empty());
    for usage in usages {
        let command = usage.split_whitespace().next().unwrap();
        // `mcp` is another name of `service`; both show the lines of both.
        let names: &[&str] = match command {
            "service" | "mcp" => &["service", "mcp"],
            _ => &[command],
        };
        let expected: String = global_text
            .lines()
            .filter_map(|line| {
                let line = line.trim_start();
                let word = line
                    .strip_prefix("semaprax ")
                    .and_then(|line| line.split_whitespace().next());
                word.is_some_and(|word| names.contains(&word))
                    .then(|| format!("  {line}\n"))
            })
            .collect();
        let expected = if command == "new" {
            format!("{expected}  semaprax-full new <fresh-directory> --from <project> --codec-plan <plan-json> --command-profile <exact-profile> [--command-path <declared-path> --command-source <source-file>]\n")
        } else {
            expected
        };
        let expected = format!(
            "Usage:\n{expected}{}",
            if command == "json-codec" {
                JSON_CODEC_HELP
            } else {
                ""
            }
        );
        for arguments in [
            vec!["help", command],
            vec![command, "--help"],
            vec![command, "-h"],
        ] {
            let output = help_output(&arguments);
            assert!(output.status.success(), "{arguments:?}");
            assert!(output.stderr.is_empty(), "{arguments:?}");
            assert_eq!(output.stdout, expected.as_bytes(), "{arguments:?}");
        }
    }

    let language = help_output(&["help", "language"]);
    assert!(language.status.success());
    assert!(language.stderr.is_empty());
    let guide = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/AGENT-AUTHORING-GUIDE.md"),
    )
    .unwrap();
    assert_eq!(language.stdout, guide);
    assert!(language.stdout.len() <= 2_048);
    assert!(std::str::from_utf8(&language.stdout)
        .unwrap()
        .contains("`semaprax help language author:tasks`"));
    for selector in [
        "author:routes",
        "author:tasks",
        "author:stdin-json",
        "author:nested-outcomes",
        "author:record-field-views",
        "author:string-from-utf8",
        "author:json-nested-response",
        "author:file-text",
        "author:source-web",
        "find:json:0",
    ] {
        let page = help_output(&["help", "language", selector]);
        assert!(page.status.success(), "{selector}: {page:?}");
        assert!(page.stderr.is_empty());
        assert!(page.stdout.len() <= 2_048);
    }
    for selector in ["author:unknown", "find:json:00", "find:json:0:extra"] {
        let page = help_output(&["help", "language", selector]);
        assert_eq!(page.status.code(), Some(2));
        assert!(page.stdout.is_empty());
    }
    let language_all = help_output(&["help", "language", "all"]);
    assert!(language_all.status.success());
    assert!(language_all.stderr.is_empty());
    let card = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/AGENT-QUICK-REFERENCE.md"),
    )
    .unwrap();
    assert_eq!(language_all.stdout, card);
    assert!(language_all
        .stdout
        .starts_with(b"# Agent quick reference\n"));
    let topics = help_output(&["help", "language", "topics"]);
    assert!(topics.status.success());
    assert!(topics.stderr.is_empty());
    assert_eq!(topics.stdout, LANGUAGE_TOPICS.as_bytes());
    assert!(topics.stdout.len() <= 768);
    let json_topic = help_output(&["help", "language", "json"]);
    assert!(json_topic.status.success());
    assert!(json_topic.stderr.is_empty());
    let card_text = std::str::from_utf8(&card).unwrap();
    let start = card_text.find("## JSON documents and cursors\n").unwrap();
    let section = &card_text[start..];
    let end = section.find("\n## ").unwrap_or(section.len());
    assert_eq!(json_topic.stdout, &section.as_bytes()[..end]);
    let scalars = help_output(&["help", "language", "scalars"]);
    assert!(scalars.status.success());
    assert!(scalars.stderr.is_empty());
    assert!(scalars.stdout.starts_with(b"## Scalars and literals\n"));
    assert!(scalars
        .stdout
        .windows(b"- `u8`:".len())
        .any(|window| window == b"- `u8`:"));
    assert!(!scalars
        .stdout
        .windows(b"## Control flow".len())
        .any(|window| window == b"## Control flow"));
    assert!(scalars.stdout.len() <= 1_024);
    assert!(scalars.stdout.len() * 20 < card.len());
    let scalar_units =
        semaprax::agent_economics::lexical_tokens(std::str::from_utf8(&scalars.stdout).unwrap());
    let card_units = semaprax::agent_economics::lexical_tokens(std::str::from_utf8(&card).unwrap());
    assert!(scalar_units <= 300);
    assert!(scalar_units * 20 < card_units);
    let diagnostic_codes = help_output(&["help", "diagnostic", "codes"]);
    assert!(diagnostic_codes.status.success());
    assert!(diagnostic_codes.stderr.is_empty());
    assert_eq!(diagnostic_codes.stdout, DIAGNOSTIC_CODES.as_bytes());
    assert!(diagnostic_codes.stdout.len() <= 256);
    let diagnostic = help_output(&["help", "diagnostic", "SPX-T208"]);
    assert!(diagnostic.status.success());
    assert!(diagnostic.stderr.is_empty());
    assert_eq!(diagnostic.stdout, DIAGNOSTIC_T208.as_bytes());
    assert!(diagnostic.stdout.len() <= 256);
    let mistakes = help_output(&["help", "language", "mistakes-index"]);
    assert!(mistakes.status.success());
    assert!(mistakes.stderr.is_empty());
    assert!(mistakes
        .stdout
        .starts_with(b"## Habits from other languages: diagnostic index\n"));
    let reference = help_output(&["help", "language", "all"]);
    assert!(reference.status.success());
    assert!(reference.stderr.is_empty());
    let reference = std::str::from_utf8(&reference.stdout).unwrap();
    let marker = "## Habits from other languages: diagnostic index\n";
    let index = reference
        .split_once(marker)
        .unwrap()
        .1
        .split("\n## ")
        .next()
        .unwrap();
    assert!(diagnostic.stdout.len() * 20 < index.len());
    assert!(
        semaprax::agent_economics::lexical_tokens(DIAGNOSTIC_T208) * 20
            < semaprax::agent_economics::lexical_tokens(index)
    );
    let g171 = help_output(&["help", "diagnostic", "SPX-G171"]);
    assert!(g171.status.success());
    assert!(g171.stderr.is_empty());
    assert_eq!(g171.stdout, DIAGNOSTIC_G171.as_bytes());
    assert!(g171.stdout.len() <= 256);
    let p106 = help_output(&["help", "diagnostic", "SPX-P106"]);
    assert!(p106.status.success());
    assert!(p106.stderr.is_empty());
    // Pin each example and its fix in the order of the language reference.
    assert_eq!(
        p106.stdout,
        concat!(
            "SPX-P106\n",
            "wrote: return; without a value\n",
            "fix: return 42; or the tail expression 42\n",
            "\n",
            "wrote: tuple of unknown element types\n",
            "fix: let t: (i64, i64) = (x, y); nested or 5+: declare a record\n",
            "\n",
            "wrote: missing arm comma\n",
            "fix: Arm commas; last arm/field/case comma optional\n",
            "\n",
            "wrote: ternary expression\n",
            "fix: if c { a } else { b }\n",
            "\n",
            "wrote: break / continue without semicolon\n",
            "fix: Use break; or continue; in the nearest enclosing loop\n",
            "\n",
            "wrote: x as i32, or x of undeclared type\n",
            "fix: Suffix literals; let n: i64 = …; n as f64\n",
            "\n",
            "wrote: fn f() { 1 }\n",
            "fix: fn f() -> i64 { 1 }; omit the type only without a value\n",
            "\n",
            "wrote: a[0] on bytes or an undeclared list\n",
            "fix: byte_get(array_as_slice(a), 0usize) (Option<u8>); let v: Vec<T> = … then v[0]\n",
        )
        .as_bytes()
    );
    assert!(p106.stdout.len() <= 1_024);
    let missing_diagnostic = help_output(&["help", "diagnostic", "spx-t208"]);
    assert_eq!(missing_diagnostic.status.code(), Some(2));
    assert!(missing_diagnostic.stdout.is_empty());
    assert_eq!(
        missing_diagnostic.stderr,
        b"diagnostic help has no exact match for `spx-t208`\n"
    );
    let diagnostic_extra = help_output(&["help", "diagnostic", "SPX-T208", "extra"]);
    assert_eq!(diagnostic_extra.status.code(), Some(2));
    assert!(diagnostic_extra.stdout.is_empty());
    assert_eq!(
        diagnostic_extra.stderr,
        b"help accepts exactly one operand; unexpected extra operand `extra`\n"
    );
    let library_index = help_output(&["help", "library"]);
    assert!(library_index.status.success());
    assert!(library_index.stderr.is_empty());
    assert!(library_index.stdout.len() <= 1_024);
    let index = String::from_utf8(library_index.stdout).unwrap();
    assert!(index.contains("std.int.decimal"));
    assert!(index.contains("semaprax help library all"));
    let library = help_output(&["help", "library", "all"]);
    assert!(library.status.success());
    assert!(library.stderr.is_empty());
    let catalog = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/STANDARD-LIBRARY-CATALOG.md"),
    )
    .unwrap();
    assert_eq!(library.stdout, catalog);
    assert!(library.stdout.starts_with(b"# Standard library catalog\n"));
    assert!(library.stdout.ends_with(b"\n"));
    let shapes = help_output(&["help", "shapes"]);
    assert!(shapes.status.success());
    assert!(shapes.stderr.is_empty());
    let shapes_catalog =
        std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(SHAPES_CATALOG_PATH))
            .unwrap();
    assert_eq!(shapes.stdout, shapes_catalog);
    assert!(shapes.stdout.starts_with(b"# Language shapes catalog\n"));
    let expected_kinds = concat!(
        "Language shape kinds (8):\n",
        "  class\n",
        "  function\n",
        "  interface\n",
        "  method\n",
        "  record\n",
        "  resource\n",
        "  session_protocol\n",
        "  variant\n",
        "Exact exemplar: semaprax help shapes <kind>\n",
        "Full catalog: semaprax help shapes\n",
    );
    let kinds = help_output(&["help", "shapes", "kinds"]);
    assert!(kinds.status.success());
    assert!(kinds.stderr.is_empty());
    assert_eq!(kinds.stdout, expected_kinds.as_bytes());
    assert!(kinds.stdout.len() <= 2_048);
    assert!(semaprax::agent_economics::lexical_tokens(expected_kinds) <= 256);
    for selector in ["Kinds", "kin"] {
        let output = help_output(&["help", "shapes", selector]);
        assert_eq!(output.status.code(), Some(2), "{selector}");
        assert!(output.stdout.is_empty(), "{selector}");
        assert_eq!(
            output.stderr,
            format!("language shapes catalog has no exact match for `{selector}`\n").as_bytes()
        );
    }
    let kinds_extra = help_output(&["help", "shapes", "kinds", "extra"]);
    assert_eq!(kinds_extra.status.code(), Some(2));
    assert!(kinds_extra.stdout.is_empty());
    assert_eq!(
        kinds_extra.stderr,
        b"help accepts exactly one operand; unexpected extra operand `extra`\n"
    );
    let expected_add = b"function calculator.add\nsource examples/calculator.spx\n@id(\"calculator.add\")\nfn add(left: i64, right: i64) -> i64\n";
    let shape = help_output(&["help", "shapes", "calculator.add"]);
    assert!(shape.status.success());
    assert!(shape.stderr.is_empty());
    assert_eq!(shape.stdout, expected_add);
    assert!(shape.stdout.len() <= 512);
    assert!(shape.stdout.len() * 40 < shapes_catalog.len());
    let shape_units =
        semaprax::agent_economics::lexical_tokens(std::str::from_utf8(&shape.stdout).unwrap());
    let shapes_catalog_units =
        semaprax::agent_economics::lexical_tokens(std::str::from_utf8(&shapes_catalog).unwrap());
    assert!(shape_units <= 128);
    assert!(shape_units * 40 < shapes_catalog_units);
    let representative = help_output(&["help", "shapes", "record"]);
    assert!(representative.status.success());
    assert!(representative.stderr.is_empty());
    assert!(representative
        .stdout
        .starts_with(b"representative record\nsource "));
    assert!(representative.stdout.len() <= 512);
    assert!(representative.stdout.len() * 40 < shapes_catalog.len());
    assert!(
        semaprax::agent_economics::lexical_tokens(
            std::str::from_utf8(&representative.stdout).unwrap()
        ) <= 128
    );
    let disambiguated = help_output(&["help", "shapes", "examples/calculator.spx#app.main"]);
    assert!(disambiguated.status.success());
    assert!(disambiguated.stderr.is_empty());
    assert!(disambiguated
        .stdout
        .starts_with(b"function app.main\nsource examples/calculator.spx\n"));
    let missing_shape = help_output(&["help", "shapes", "not_a_shape"]);
    assert_eq!(missing_shape.status.code(), Some(2));
    assert!(missing_shape.stdout.is_empty());
    assert_eq!(
        missing_shape.stderr,
        b"language shapes catalog has no exact match for `not_a_shape`\n"
    );
    let shape_extra = help_output(&["help", "shapes", "record", "extra"]);
    assert_eq!(shape_extra.status.code(), Some(2));
    assert!(shape_extra.stdout.is_empty());
    assert_eq!(
        shape_extra.stderr,
        b"help accepts exactly one operand; unexpected extra operand `extra`\n"
    );
    let expected_compare = b"std.core.compare\ndependency std.core = \"^0.1.0\"\nprofile scalar\nfn compare(left: i64, right: i64) -> i64\n    ensures result >= -1 && result <= 1\n    ensures result != 0 || left == right\n    ensures result == 0 || left != right\n";
    let expected_decimal = b"std.int.decimal.compare\ndependency std.int.decimal = \"^0.1.0\"\nprofile owned-data-api.v1\nfn compare(left: borrow str, right: borrow str) -> i64\n    requires valid(left) && valid(right)\n    ensures result >= -1 && result <= 1\n";
    for (selector, expected) in [
        ("std.core.compare", expected_compare.as_slice()),
        ("std.int.decimal.compare", expected_decimal.as_slice()),
    ] {
        let entry = help_output(&["help", "library", selector]);
        assert!(entry.status.success());
        assert!(entry.stderr.is_empty());
        assert_eq!(entry.stdout, expected);
        assert!(entry.stdout.len() <= 512);
        assert!(entry.stdout.len() * 50 < catalog.len());
        let entry_units =
            semaprax::agent_economics::lexical_tokens(std::str::from_utf8(&entry.stdout).unwrap());
        let catalog_units =
            semaprax::agent_economics::lexical_tokens(std::str::from_utf8(&catalog).unwrap());
        assert!(entry_units <= 128);
        assert!(entry_units * 50 < catalog_units);
    }
    let ambiguous = help_output(&["help", "library", "compare"]);
    assert!(ambiguous.status.success());
    assert!(ambiguous.stderr.is_empty());
    assert_eq!(
        ambiguous.stdout,
        [
            expected_compare.as_slice(),
            b"\n",
            expected_decimal.as_slice()
        ]
        .concat()
    );
    assert!(ambiguous.stdout.len() <= 512);
    assert!(ambiguous.stdout.len() * 50 < catalog.len());
    let combined_units =
        semaprax::agent_economics::lexical_tokens(std::str::from_utf8(&ambiguous.stdout).unwrap());
    assert!(combined_units <= 2 * 128);
    assert!(
        combined_units * 50
            < semaprax::agent_economics::lexical_tokens(std::str::from_utf8(&catalog).unwrap())
    );
    let module = help_output(&["help", "library", "std.core"]);
    assert!(module.status.success());
    assert!(module.stderr.is_empty());
    let module = String::from_utf8(module.stdout).unwrap();
    assert!(module.starts_with("std.core.ordering.less\n"));
    assert!(module.contains("\nstd.core.compare\n"));
    assert!(!module.contains("std.bytes."));
    let missing_library = help_output(&["help", "library", "not_a_library_function"]);
    assert_eq!(missing_library.status.code(), Some(2));
    assert!(missing_library.stdout.is_empty());
    assert_eq!(
        missing_library.stderr,
        b"standard library has no exact match for `not_a_library_function`\n"
    );
    let missing_topic = help_output(&["help", "language", "not-a-topic"]);
    assert_eq!(missing_topic.status.code(), Some(2));
    assert!(missing_topic.stdout.is_empty());
    assert_eq!(
        missing_topic.stderr,
        b"language card has no exact topic `not-a-topic`\n"
    );
    let language_extra = help_output(&["help", "language", "scalars", "extra"]);
    assert_eq!(language_extra.status.code(), Some(2));
    assert!(language_extra.stdout.is_empty());
    assert_eq!(
        language_extra.stderr,
        b"help accepts exactly one operand; unexpected extra operand `extra`\n"
    );
    let all_extra = help_output(&["help", "all", "extra"]);
    assert_eq!(all_extra.status.code(), Some(2));
    assert!(all_extra.stdout.is_empty());
    assert_eq!(
        all_extra.stderr,
        b"help accepts exactly one operand; unexpected extra operand `extra`\n"
    );
    let version_alias = help_output(&["-V", "--help"]);
    assert!(version_alias.status.success());
    assert!(version_alias.stderr.is_empty());
    assert_eq!(version_alias.stdout, b"Usage:\n  semaprax --version\n");
    for name in ["help", "--help", "-h"] {
        let output = help_output(&["help", name]);
        assert!(output.status.success(), "{name}");
        assert_eq!(output.stdout, HELP_USAGE.as_bytes());
        assert!(output.stderr.is_empty());
    }

    let typo = help_output(&["help", "buidl"]);
    assert_eq!(typo.status.code(), Some(2));
    assert_eq!(typo.stdout, global.stdout);
    assert_eq!(
        typo.stderr,
        b"unknown command `buidl`; did you mean `build`?\n\n"
    );

    let malformed = help_output(&["help", "build", "extra"]);
    assert_eq!(malformed.status.code(), Some(2));
    assert!(malformed.stdout.is_empty());
    assert_eq!(
        malformed.stderr,
        b"help accepts exactly one operand; unexpected extra operand `extra`\n"
    );
    let (embedded, embedded_dir) = invoke(&["fmt", "effectful.spx", "--help"]);
    assert_eq!(embedded.status.code(), Some(2));
    assert!(embedded.stdout.is_empty());
    assert_eq!(
        embedded.stderr,
        b"help flags are admitted only as the sole operand of a command\n"
    );
    assert!(!embedded_dir.join("effectful.spx").exists());
    let (embedded_short, embedded_short_dir) = invoke(&["fmt", "effectful.spx", "-h"]);
    assert_eq!(embedded_short.status.code(), Some(2));
    assert!(embedded_short.stdout.is_empty());
    assert_eq!(embedded_short.stderr, embedded.stderr);
    assert!(!embedded_short_dir.join("effectful.spx").exists());
    std::fs::remove_dir(embedded_short_dir).unwrap();
    std::fs::remove_dir(embedded_dir).unwrap();
}

#[path = "../../../tests/cli_help_surface_v1/task_pages.rs"]
mod task_pages;
