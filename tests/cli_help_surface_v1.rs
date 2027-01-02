use std::process::Command;

#[path = "support/cli_help.rs"]
mod cli_help;
use cli_help::*;

const CLI_BINARY: &str = env!("CARGO_BIN_EXE_semaprax");
const SHAPES_CATALOG_PATH: &str = "docs/LANGUAGE-SHAPES-CATALOG.md";
const BUILD_SOURCE_LINE: &str =
    "semaprax build <file> [--target native] [-o|--output path] [--json]\n";
const BUILD_PROJECT_LINE: &str = "semaprax build [<dir>|semaprax.toml|--manifest-path path] [--target native|web|wasm|npm|oci] [-o|--output path] [--json]\n";
const JSON_CODEC_HELP: &str = "Derives checked ordinary source for explicit scalar records; opt-in identifier-views.v1, request-views.v1 and stream-request-views.v1 add bounded identifier/array views; owned-request.v1 and stream-owned-request.v1 materialize bounded identifier String/record collections under an owning runtime profile. UTF-8 owned request profiles bound each decoded string with --max-string-bytes (1..64 UTF-8 bytes). bounded-collection-response.v1 selects an encode-only nested collection view and also requires that bound. bounded-nested-request.v1 requires both --max-string-bytes (1..64) and --max-array-items (1..256); direct decoding only, under the independently admitted caller Project profile. bounded-stream-nested-request.v1 uses the same bounds, original schema stdin permit and a computed normalized spelling envelope; it adds no raw-input or whitespace cap. bounded-nested-response.v1 requires the same two bounds and derives encode-only borrowed finite nested records; primitive Vec<string> refuses. Contract: docs/APPLICATION-JSON-NESTED-RESPONSE-V1.md. bounded-nested-response.v2 adds named borrowed Vec<string> slot reads with the same caps and distinct generated identities. Contract: docs/APPLICATION-JSON-NESTED-RESPONSE-V2.md.\nDecode-only v1: --profile owned-request-decode-only.v1, stream-owned-request-decode-only.v1, utf8-owned-request-decode-only.v1 or stream-utf8-owned-request-decode-only.v1. Same decode/bounds/checks; old profiles unchanged. See codec contract.\nRequires declared std.data.json scan/token/digits/write dependencies. Publishes a new complete module replacement; never overwrites source.\nAdd --plan <plan-json> --output <new-bundle> instead of single-codec selectors to derive 1..8 distinct replacements against one immutable revision and validate the complete candidate. The deterministic JSON bundle preserves authored schema bytes, complete candidate sources and exact per-entry evidence; no authority to install it. Existing destinations refuse. Plan contract: docs/APPLICATION-JSON-CODEC-PLAN-V1.md.\nFull-host fresh application assembly: semaprax-full new <fresh-directory> --from <project> --codec-plan <plan-json> --command-profile <exact-profile> [--command-path <declared-path> --command-source <source-file>]. Reuses this plan and complete ordinary checks; preserves the manifest grant, writes canonical authored inventory and generation/source receipts through held-parent no-replace publication. Only direct src/*.spx modules (1..32); source-command v26/v28/v33/v34 and collection-record v31. V31 explicitly selects test --target native-collection-record-pure.v1, a pure typed declared-test successor; --target native retains its old refusal. Installation executes no native code; unresolved source-capacity/compiler admission still refuses before publication. Standalone new has no installer authority. Contract: docs/APPLICATION-STARTER-V1.md.\nRead-only shape discovery: json-codec <project> --explain --type <stable-id> [--source <path>] [--target native64|wasm32] [--max-string-bytes N] [--max-array-items N] [--max-bytes N] [--revision <digest>] [--offset N]. Reports actual shape predicates and explicit unmet policy; candidate/backend admission remains unperformed. Continuations require the returned project revision. Contract: docs/JSON-CODEC-SUITABILITY-V1.md\nRetained receipt publication may add --receipt-stdout-seal <nonce>: 1..64 ASCII letters/digits/_/-, with no leading --. The compiler publishes the exact receipt first, then writes and flushes its byte count and SHA-256 seal to stdout; a stdout failure leaves the published receipt intact. Contract: docs/JSON-CODEC-PUBLICATION-SEAL-V1.md\nContract and typed failure codes: docs/APPLICATION-JSON-CODECS-V1.md\nAdd --retained-receipt to the single-codec form to publish one JSON receipt bundle instead of source: exact held original manifest/source/dependency bytes, resolved sources and two ordinary derivations from one retained revision. No independent execution or binary authentication claim. Contract: docs/JSON-CODEC-RETAINED-RECEIPT-V1.md\n";
/// The guided overview must stay one screen; CLI Help v4 fixes the bound.
const GUIDE_HEADINGS: &[&str] = &[
    "Write, check, and run",
    "Inspect meaning",
    "Change by meaning",
    "Start a project",
    "Toolchain",
];
const DIAGNOSTIC_T267: &str = concat!(
    "SPX-T267\n",
    "wrote: Bytes allocation capacity: loop/cycle, per-value or full-path bound\n",
    "fix: Follow the diagnostic's named limit; reduce complete allocation/input-read demand or per-value capacity. Keep Bytes allocation/copy and allocating calls out of ordinary while/cycles; nonallocating updates may fill a live owner where equivalent. Drops do not refund cumulative limits. Separate finite scratch/fused routes need their own proof/profile and qualification; help grants no admission. [Bytes](OWNED-BOUNDED-BYTE-BUFFER-V1.md)\n",
);

// These topic checks cover guidance and ordering across display line wraps.
fn language_card_prose(topic: &str) -> String {
    let output = help_output(&["help", "language", topic]);
    assert!(output.status.success(), "language help failed for {topic}");
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout)
        .unwrap()
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn cli_language_help_documents_run_string_fallback_and_json_schemas() {
    let help = language_card_prose("cli");
    for detail in [
        "Pure single-file `run`: `semaprax.interpret.v1`, then internal Strings for owned",
        "`string` parameters/results (`SPX-F102`). Both refuse: ordinary diagnostic.",
        "Retry JSON `schema`: `semaprax.interpret.internal-strings.v1`.",
        "`semaprax.interpret.v1`",
        "`semaprax.interpret.internal-strings.v1`",
        "Permit-selected",
        "command/stdout skip fallback.",
        "Both refuse: ordinary diagnostic.",
    ] {
        assert!(help.contains(detail), "missing help detail: {detail}");
    }
}

#[test]
fn cli_language_web_distinguishes_offline_runtime_checks_from_the_server_check() {
    let help = language_card_prose("web");
    for detail in [
        "node out/server.mjs --self-test-offline",
        "deterministic in-memory runtime checks with no data directory, listener, or child",
        "`--self-test [--data DIR]` remains the real loopback-server check",
        "full acceptance remains mandatory",
    ] {
        assert!(help.contains(detail), "missing web help detail: {detail}");
    }
}

#[test]
fn cli_language_projects_distinguishes_the_private_stream_data_profile() {
    let help = language_card_prose("projects");
    for detail in [
        "`stdin-stream-text` stays v25 for private owned-String helpers.",
        "`language-command-io.stream-data.v1`",
        "V27 admits immutable `borrow Vec<T>` for all eight Copy scalars",
        "(`i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, `bool`)",
        "pure `main`/test closures may interpret without authority",
        "without authority, stdin provider, or command adapter",
        "v24/v25 retain closed helper boundaries",
        "Web/Wasm/npm refuse v27",
    ] {
        assert!(
            help.contains(detail),
            "missing project help detail: {detail}"
        );
    }
    let index = help
        .find("Start with `help library` for the module index")
        .unwrap();
    let exact = help.find("`help library <module|name|stable-id>`").unwrap();
    let page = help.find("`help language find:<word>:0`").unwrap();
    let export = help
        .find("Use `help library all` only for an explicit full offline")
        .unwrap();
    assert!(index < exact && exact < page && page < export);
}

#[test]
fn standalone_help_is_exact_capability_aware_and_inert() {
    let empty = help_output(&[]);
    // Bare `semaprax` is the first contact anyone has with the tool: it prints
    // the guide and exits 2. Carry the child's stderr into the failure so an
    // abort inside the guide's own one-screen assertion names itself instead
    // of arriving as an unattributed 101.
    assert_eq!(
        empty.status.code(),
        Some(2),
        "bare `semaprax` must print guided help, not abort: {}",
        String::from_utf8_lossy(&empty.stderr)
    );
    assert!(empty.stderr.is_empty());

    for alias in ["help", "--help", "-h"] {
        let output = help_output(&[alias]);
        assert!(output.status.success(), "{alias}");
        assert!(output.stderr.is_empty(), "{alias}");
        assert_eq!(output.stdout, empty.stdout, "{alias}");
    }

    // The global form is the guided one-screen overview owned by CLI Help v4.
    let guide = String::from_utf8(empty.stdout.clone()).unwrap();
    assert!(guide.starts_with(BANNER));
    assert!(guide.len() <= GUIDE_MAX_BYTES, "{} bytes", guide.len());
    assert!(guide.contains("\nUsage: semaprax <command> [arguments]\n"));
    for heading in GUIDE_HEADINGS {
        assert_eq!(
            guide.matches(&format!("\n{heading}:\n")).count(),
            1,
            "{heading}"
        );
    }
    assert_eq!(guide.matches("\n  help all ").count(), 1);
    assert_eq!(guide.matches("\n  help language ").count(), 1);
    assert!(guide.contains("`help language author:routes`"));
    assert_eq!(guide.matches("\n  help shapes ").count(), 1);
    assert!(guide.contains("kinds` lists exact selectors"));
    assert!(guide.contains("semaprax help diagnostic <code>`\n"));
    assert_eq!(guide.matches("\n  project-scaffold ").count(), 1);
    assert_eq!(guide.matches("\n  new ").count(), 1);
    assert_eq!(guide.matches("\n  doctor ").count(), 1);
    assert_eq!(guide.matches("|rust").count(), 0);
    assert_eq!(guide.matches("\nsemaprax ").count(), 0);
    for name in guide_commands(&guide) {
        let output = help_output(&["help", name]);
        assert!(
            output.status.success(),
            "guided entry `{name}` must have scoped help"
        );
        assert!(output.stderr.is_empty(), "{name}");
        assert!(String::from_utf8(output.stdout)
            .unwrap()
            .starts_with("Usage:\n  semaprax "));
    }

    // `help all` is the exhaustive catalog: the exact global bytes of v1..v3.
    let all = help_output(&["help", "all"]);
    assert!(all.status.success());
    assert!(all.stderr.is_empty());
    let help = String::from_utf8(all.stdout.clone()).unwrap();
    assert_catalog_prefix(&help);
    assert_eq!(help.matches(BUILD_SOURCE_LINE).count(), 1);
    assert_eq!(help.matches(BUILD_PROJECT_LINE).count(), 1);
    assert_eq!(help.matches(DOCTOR_LINE).count(), 1);
    assert_eq!(help.matches(NEW_LINE).count(), 1);
    assert_eq!(help.matches(PROJECT_SCAFFOLD_LINE).count(), 1);
    assert!(help.find(NEW_LINE).unwrap() < help.find(PROJECT_SCAFFOLD_LINE).unwrap());
    assert!(help.find(PROJECT_SCAFFOLD_LINE).unwrap() < help.find(BUILD_SOURCE_LINE).unwrap());
    assert_eq!(
        help.matches("native|native-callable|web|wasm|npm|oci|rust")
            .count(),
        0
    );
    assert!(help.len() > guide.len());

    let unknown = help_output(&["not-a-command"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert_eq!(unknown.stdout, empty.stdout);
    assert_eq!(unknown.stderr, b"unknown command `not-a-command`\n\n");

    let typo = help_output(&["chek"]);
    assert_eq!(typo.status.code(), Some(2));
    assert_eq!(typo.stdout, empty.stdout);
    assert_eq!(
        typo.stderr,
        b"unknown command `chek`; did you mean `check`?\n\n"
    );

    // `doctor` is catalogued by both binaries, so its typo is suggested too.
    let hidden_typo = help_output(&["doctro"]);
    assert_eq!(hidden_typo.status.code(), Some(2));
    assert_eq!(hidden_typo.stdout, empty.stdout);
    assert_eq!(
        hidden_typo.stderr,
        b"unknown command `doctro`; did you mean `doctor`?\n\n"
    );

    let malformed_known = help_output(&["check", "--unknown"]);
    assert_eq!(malformed_known.status.code(), Some(2));
    assert!(malformed_known.stdout.is_empty());
    assert_eq!(
        malformed_known.stderr,
        b"unknown check option `--unknown`\nhint: run `semaprax check --help` for usage\n"
    );

    // `doctor` is admitted by both binaries; its option grammar is closed.
    let hidden_known = help_output(&["doctor", "--unknown"]);
    assert_eq!(hidden_known.status.code(), Some(2));
    assert!(hidden_known.stdout.is_empty());
    assert_eq!(
        hidden_known.stderr,
        b"doctor: unknown doctor option `--unknown`\nhint: run `semaprax doctor --help` for usage\n"
    );

    let help_extra = help_output(&["help", "all", "extra"]);
    assert_eq!(help_extra.status.code(), Some(2));
    assert!(help_extra.stdout.is_empty());
    assert_eq!(
        help_extra.stderr,
        b"help accepts exactly one operand; unexpected extra operand `extra`\n"
    );
}

#[test]
fn standalone_scoped_help_is_exhaustive_exact_capability_aware_and_inert() {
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
        // The exhaustive catalog carries exact grammar only. Scoped codec
        // help deliberately appends its profile contract, which is part of
        // the public no-side-effect authoring surface.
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

    // No command is hidden by a capability boundary any more: `doctor` has
    // scoped help in the standalone binary too.
    let hidden = help_output(&["help", "doctor"]);
    assert!(hidden.status.success());
    assert!(hidden.stderr.is_empty());
    assert_eq!(
        hidden.stdout,
        format!("Usage:\n  {DOCTOR_LINE}  semaprax doctor verify-release <release-dir> --trusted-root-sha256 <64-lowercase-hex>\n")
            .as_bytes()
    );
    let language = help_output(&["help", "language"]);
    assert!(language.status.success());
    assert!(language.stderr.is_empty());
    let guide = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/AGENT-AUTHORING-GUIDE.md"),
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
        "author:static-utf8",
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
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/AGENT-QUICK-REFERENCE.md"),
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
    let scalar_text = std::str::from_utf8(&scalars.stdout).unwrap();
    assert!(scalar_text.contains("`str\"text\"` is static borrowed UTF-8"));
    assert!(!scalar_text.contains("`str`: no literal"));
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
    let bare_diagnostic = help_output(&["help", "diagnostic"]);
    assert!(bare_diagnostic.status.success());
    assert_eq!(bare_diagnostic.stdout, DIAGNOSTIC_CODES.as_bytes());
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
    let t267 = help_output(&["help", "diagnostic", "SPX-T267"]);
    assert!(t267.status.success());
    assert!(t267.stderr.is_empty());
    assert_eq!(t267.stdout, DIAGNOSTIC_T267.as_bytes());
    assert!(t267.stdout.len() <= 768);
    let p106 = help_output(&["help", "diagnostic", "SPX-P106"]);
    assert!(p106.status.success());
    assert!(p106.stderr.is_empty());
    assert_eq!(
        p106.stdout
            .windows(b"\nwrote: ".len())
            .filter(|window| *window == b"\nwrote: ")
            .count(),
        8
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
    let library = help_output(&["help", "library"]);
    assert!(library.status.success());
    assert!(library.stderr.is_empty());
    let library_index = std::str::from_utf8(&library.stdout).unwrap();
    let catalog: serde_json::Value = serde_json::from_str(include_str!("../std/catalog.json"))
        .expect("checked-in standard-library catalog is valid JSON");
    let expected_modules = catalog["modules"]
        .as_array()
        .expect("catalog has a module list")
        .iter()
        .map(|module| {
            module["module"]
                .as_str()
                .expect("catalog module has a stable identity")
        })
        .collect::<Vec<_>>();
    let expected_header = format!("{} modules:\n", expected_modules.len());
    assert!(library_index.starts_with(&expected_header));
    assert_eq!(
        library_index.lines().nth(1),
        Some("Prefix each name with std. (example: semaprax help library std.data.json.scan)")
    );
    assert!(library_index.contains("\n  int.decimal\n"));
    assert!(library_index.contains("\n  data.json.scan\n"));
    assert!(library_index.contains("semaprax help library <module|name|stable-id>"));
    assert!(library_index.contains("semaprax help library all"));
    let indexed_modules = library_index
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .map(|suffix| format!("std.{suffix}"))
        .collect::<Vec<_>>();
    assert_eq!(indexed_modules, expected_modules);
    assert_eq!(
        library
            .stdout
            .split(|byte| *byte == b'\n')
            .filter(|line| line.starts_with(b"  "))
            .count(),
        expected_modules.len()
    );
    assert!(library.stdout.len() <= 2_048);
    assert!(semaprax::agent_economics::lexical_tokens(library_index) <= 256);
    let catalog = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/STANDARD-LIBRARY-CATALOG.md"),
    )
    .unwrap();
    let all_library = help_output(&["help", "library", "all"]);
    assert!(all_library.status.success());
    assert!(all_library.stderr.is_empty());
    assert_eq!(all_library.stdout, catalog);
    let shapes = help_output(&["help", "shapes"]);
    assert!(shapes.status.success());
    assert!(shapes.stderr.is_empty());
    let shapes_catalog =
        std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(SHAPES_CATALOG_PATH))
            .unwrap();
    assert_eq!(shapes.stdout, shapes_catalog);
    assert!(shapes.stdout.starts_with(b"# Language shapes catalog\n"));
    let kinds_expected = concat!(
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
    assert_eq!(kinds.stdout, kinds_expected.as_bytes());
    assert!(kinds.stdout.len() <= 2_048);
    assert!(semaprax::agent_economics::lexical_tokens(kinds_expected) <= 256);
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
    let all_extra = help_output(&["help", "all", "extra"]);
    assert_eq!(all_extra.status.code(), Some(2));
    assert!(all_extra.stdout.is_empty());
    assert_eq!(
        all_extra.stderr,
        b"help accepts exactly one operand; unexpected extra operand `extra`\n"
    );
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

#[test]
fn fmt_and_context_failures_keep_stable_diagnostic_codes() {
    let directory = empty_working_directory();
    let source_path = directory.join("module.spx");
    std::fs::write(
        &source_path,
        "module cli.diagnostics;\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
    )
    .unwrap();

    let context = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(&directory)
        .args(["context", "module.spx", "missing"])
        .output()
        .unwrap();
    assert_eq!(context.status.code(), Some(1));
    let stderr = String::from_utf8(context.stderr).unwrap();
    assert!(stderr.contains("error[SPX-G404]"), "{stderr}");
    assert!(stderr.contains("module.spx"), "{stderr}");

    let missing_source = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(&directory)
        .args(["fmt", "missing.spx"])
        .output()
        .unwrap();
    assert_eq!(missing_source.status.code(), Some(1));
    assert!(String::from_utf8(missing_source.stderr)
        .unwrap()
        .contains("error[SPX-I001]"));

    let empty_project = directory.join("empty-project");
    std::fs::create_dir(&empty_project).unwrap();
    let missing_manifest = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(&directory)
        .args(["fmt", "empty-project"])
        .output()
        .unwrap();
    assert_eq!(missing_manifest.status.code(), Some(1));
    let stderr = String::from_utf8(missing_manifest.stderr).unwrap();
    assert!(stderr.contains("error[SPX-J102]"), "{stderr}");
    assert!(stderr.contains("help:"), "{stderr}");

    std::fs::remove_dir(empty_project).unwrap();
    std::fs::remove_file(source_path).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[path = "cli_help_surface_v1/language_details.rs"]
mod language_details;

#[test]
fn cli_authoring_card_search_is_bounded_exact_and_inert() {
    for (selector, expected) in [
        ("author:find:string_take:0", "author:string-take"),
        ("author:find:core.string.take:0", "author:string-take"),
        ("author:find:byte-traversal:0", "author:byte-traversal"),
    ] {
        let (page, directory) = invoke(&["help", "language", selector]);
        assert!(page.status.success(), "{selector}: {page:?}");
        assert!(page.stderr.is_empty());
        assert!(page.stdout.len() <= 2_048);
        let text = std::str::from_utf8(&page.stdout).unwrap();
        assert!(text.contains(expected));
        assert!(text.contains("Coverage: complete matching authoring cards."));
        assert!(text.contains("Library declarations: help language find:"));
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
        std::fs::remove_dir(directory).unwrap();
    }
    for selector in [
        "author:find::0",
        "author:find:string_take:00",
        "author:find:string_take:999999",
        "author:find:core.string.no_take:0",
        "author:find:string_take:0:extra",
    ] {
        let (page, directory) = invoke(&["help", "language", selector]);
        assert_eq!(page.status.code(), Some(2), "{selector}: {page:?}");
        assert!(page.stdout.is_empty());
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
        std::fs::remove_dir(directory).unwrap();
    }
}

#[path = "cli_help_surface_v1/task_pages.rs"]
mod task_pages;

#[test]
fn standalone_application_starter_options_explain_full_host_and_leave_no_files() {
    for option in [
        "--from",
        "--codec-plan",
        "--command-profile",
        "--command-path",
        "--command-source",
    ] {
        let (output, directory) = invoke(&["new", "fresh", option, "missing"]);
        assert_eq!(output.status.code(), Some(2), "{option}: {output:?}");
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8(output.stderr).unwrap().contains(
            "new application starters require semaprax-full; use `semaprax-full help new`"
        ));
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
        std::fs::remove_dir(directory).unwrap();
    }
}

fn library_find_page(selector: &str) -> String {
    let output = help_output(&["help", "library", selector]);
    assert!(output.status.success(), "{selector} {output:?}");
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.ends_with('\n'));
    assert!(text.len() <= 1024);
    assert!(semaprax::agent_economics::lexical_tokens(&text) <= 192);
    text
}

#[test]
fn library_find_compounds_ranking_and_exact_lookups() {
    let guide = library_find_page("find");
    assert!(guide.contains("semaprax help library find:<words>:<offset>"));
    assert!(guide.contains("docs/CLI-HELP-V7.md"));
    assert!(guide.contains("pick:<words>"));
    for (query, id) in [
        ("strings+has", "std.text.contains"),
        ("StRiNgS+has+has", "std.text.contains"),
        ("vector+push", "std.collections.vec.push"),
        ("file+read", "std.fs.read"),
        ("bytes.index-of", "std.bytes.index_of"),
    ] {
        let expected = format!("matches 1 start 0\n{id}\ncomplete\n");
        assert_eq!(library_find_page(&format!("find:{query}:0")), expected);
        assert_eq!(library_find_page(&format!("find:{id}:0")), expected);
        let card = help_output(&["help", "library", id]);
        assert!(card.status.success() && card.stderr.is_empty());
        let card = String::from_utf8(card.stdout).unwrap();
        assert!(card.starts_with(&format!("{id}\ndependency ")));
        assert!(card.contains("\nprofile "));
        assert_eq!(library_find_page(&format!("pick:{query}")), card);
        assert_eq!(library_find_page(&format!("pick:{id}")), card);
    }
    assert_eq!(
        library_find_page("find:get:0"),
        "matches 5 start 0\nstd.collections.vec.get\nstd.mem.box.get\nstd.bytes.get_or\nstd.list.get_or\nstd.option.get_or_else\ncomplete\n"
    );
    assert_eq!(
        library_find_page("find:json+decoded_token_eq:0"),
        "matches 2 start 0\nstd.data.json.dec.decoded_token_eq\nstd.data.json.query.decoded_token_eq\ncomplete\n"
    );
    // Literal file words precede even a lexically earlier fs alias.
    let file = library_find_page("find:file:0");
    assert!(file.find("std.path.file_name_start\n").unwrap() < file.find("std.fs.read\n").unwrap());
    for query in ["Map.has", "std.contains.text", "std.fs.rea", "ontain"] {
        assert_eq!(
            library_find_page(&format!("find:{query}:0")),
            "matches 0 start 0\ncomplete\n"
        );
    }
}

#[test]
fn library_find_pick_preserves_first_page_when_no_single_card_fits() {
    for query in [
        "get",
        "file",
        "json+decoded_token_eq",
        "std",
        "Map.has",
        "std.fs.rea",
        "STD.text.contains",
    ] {
        assert_eq!(
            library_find_page(&format!("pick:{query}")),
            library_find_page(&format!("find:{query}:0")),
            "{query}"
        );
    }

    let id = "std.data.ndjson.frame-at";
    let card = help_output(&["help", "library", id]);
    assert!(card.status.success() && card.stderr.is_empty());
    assert!(card.stdout.len() > 1024);
    let first = library_find_page(&format!("find:{id}:0"));
    assert_eq!(first, format!("matches 1 start 0\n{id}\ncomplete\n"));
    assert_eq!(library_find_page(&format!("pick:{id}")), first);
}

#[test]
fn library_find_pick_rejects_bad_words_and_offsets() {
    for selector in [
        "pick:",
        "pick::",
        "pick:get:0",
        "pick:vec++push",
        "pick:has!",
        "pick:é",
        "pick:.abc",
        "pick:abc-",
        &format!("pick:{}", "a".repeat(65)),
    ] {
        let result = help_output(&["help", "library", selector]);
        assert_eq!(result.status.code(), Some(2), "{selector}");
        assert!(result.stdout.is_empty());
        assert_eq!(
            String::from_utf8(result.stderr).unwrap(),
            "expected pick:<words> (see semaprax help library find)\n"
        );
    }
}

#[test]
fn library_find_walks_entire_embedded_catalog_once() {
    let catalog: serde_json::Value =
        serde_json::from_str(include_str!("../std/catalog.json")).unwrap();
    let mut ids = Vec::new();
    for module in catalog["modules"].as_array().unwrap() {
        for entry in module["declarations"].as_array().unwrap() {
            assert_ne!(
                entry["name"].as_str(),
                Some("find"),
                "reserved selector collision"
            );
            ids.push(entry["id"].as_str().unwrap());
        }
    }
    ids.sort_unstable();
    assert!(ids.windows(2).all(|pair| pair[0] != pair[1]));
    let mut start = 0;
    while start < ids.len() {
        let query = format!("find:std:{start}");
        let page = library_find_page(&query);
        if start == 0 {
            assert_eq!(page, library_find_page(&query));
        }
        let mut lines = page.lines();
        assert_eq!(
            lines.next().unwrap(),
            format!("matches {} start {start}", ids.len())
        );
        let footer = lines.next_back().unwrap();
        let rows: Vec<_> = lines.collect();
        assert!(!rows.is_empty());
        assert_eq!(rows, &ids[start..start + rows.len()]);
        start += rows.len();
        if start == ids.len() {
            assert_eq!(footer, "complete");
        } else {
            assert_eq!(
                footer,
                format!("next semaprax help library find:std:{start}")
            );
        }
    }
    let long = format!("find:{}:0", ["std"; 16].join("+"));
    assert!(library_find_page(&long).contains("next semaprax help library find:"));
}

#[test]
fn library_find_rejects_malformed_and_out_of_range_selectors() {
    for selector in [
        "find:",
        "find::0",
        "find:get",
        "find:get:0:1",
        "find:vec++push:0",
        "find:has!:0",
        "find:é:0",
        "find:.abc:0",
        "find:abc-:0",
        "find:get:00",
        "find:get:+1",
        "find:get:-1",
        "find:get:5",
        "find:Map.has:1",
        "find:get:9999999999999999999999999",
        &format!("find:{}:0", "a".repeat(65)),
    ] {
        let result = help_output(&["help", "library", selector]);
        assert_eq!(result.status.code(), Some(2), "{selector}");
        assert!(result.stdout.is_empty());
        let message = String::from_utf8(result.stderr).unwrap();
        assert!(matches!(
            message.as_str(),
            "expected find:<words>:<offset> (see semaprax help library find)\n"
                | "library find offset must be canonical unsigned decimal\n"
                | "library find offset is outside its matching inventory\n"
        ));
    }
}

#[test]
fn run_explains_misplaced_program_arguments_and_consumes_one_separator() {
    let directory = empty_working_directory();
    std::fs::write(
        directory.join("app.spx"),
        r#"module cli.arguments;
permit { process.args.read, process.stdout.write }
@id("app.main")
fn main() -> i64 {
    println(string_from_str(arg_utf8(0usize)));
    println(string_from_str(arg_utf8(1usize)));
    println(string_from_str(arg_utf8(2usize)));
    println(string_from_str(arg_utf8(3usize)));
    if args_len() == 4usize { 0 } else { 1 }
}
"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(CLI_BINARY)
            .current_dir(&directory)
            .args(args)
            .output()
            .unwrap()
    };
    let example = "semaprax run app.spx -- --help";
    for operand in ["--application-flag", "input.txt"] {
        let out = run(&["run", "app.spx", operand]);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(
            error.contains(example) && error.contains("without the first"),
            "{error}"
        );
    }
    for args in [
        ["test", "app.spx", "--unknown"],
        ["run", "semaprax.toml", "--unknown"],
    ] {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(2));
        assert!(!String::from_utf8_lossy(&out.stderr).contains(example));
    }
    let help = run(&["run", "--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("[-- <arg>...]"));
    let out = run(&["run", "app.spx", "--", "--help", "--json", "--", ""]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"--help\n--json\n--\n\n");
    assert!(out.stderr.is_empty());
    std::fs::remove_dir_all(directory).unwrap();
}
