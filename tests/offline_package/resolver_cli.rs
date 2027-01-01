use crate::temp_dir::TempDir;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use semaprax::package_lock_v2::{self, Coordinate};
use semaprax::package_report_v2::{self, PackageReportV2Options};

fn command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command.arg("package-resolve");
    command
}

fn minimally_shaped(path: &std::path::Path) -> Command {
    let mut command = command();
    command
        .arg(path)
        .arg("--require")
        .arg("example.package:=1.0.0")
        .arg("--target")
        .arg("native64");
    command
}

#[test]
fn help_keeps_frozen_package_resolve_usage_and_current_cli_snapshot() {
    // The bare invocation now prints the guided one-screen page; the complete
    // usage catalog this snapshot pins moved to `help all`.
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["help", "all"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    const NEW_LINE: &str = "semaprax package-resolve <subject.json>... --require <package>:<range> [--require ...] --target <native64|wasm32> [--allow-capability <capability>]... [--max-bytes N]\n";
    // Undo the intentional surface changes made after this ledger was frozen,
    // so every historical witness below still measures the shape it recorded:
    // `semaprax lock` is new; directory inputs were added to check/build/run
    // /test; the scaffold gained a library template, a service template, and
    // a collection-record template; `new` became public; `fmt --manifest`, `doc`, `verify`,
    // `agent`, `query`, `change`, `package`, `add`, `fetch`, `service`, and
    // `review` were added; and `doctor` became standalone.
    const RESTORED: [(&str, &str); 47] = [
        ("semaprax doctor [--profile <id>] [--target native|web|all] [--json]\n", ""),
        ("semaprax agent run <definition.json> <task.json> <transcript.json> [--evidence|--trace]\n", ""),
        ("semaprax agent replay <definition.json> <task.json> <transcript.json> <evidence.json>\n", ""),
        ("semaprax skills get <agent|language|graph|stdlib|packages|effects>\n", ""),
        ("semaprax query --capabilities\n", ""),
        ("semaprax explain <SPX-CODE> [--json]\n", ""),
        ("semaprax fix --plan\n", ""),
        (
            "semaprax fix <file> assign-function-id <automatic-function-id> --plan\n",
            "",
        ),
        ("semaprax service <project> [--mcp]\n", ""),
        (
            "semaprax review <project> <transaction.json> [--evidence]\n",
            "",
        ),
        ("semaprax add <dir>|semaprax.toml <package> <range>\n", ""),
        ("semaprax fetch <cache-dir> <subject.json>...\n", ""),
        ("semaprax context <file|project> <symbol|stable-id> [--direction forward|reverse|both] [--depth N] [--max-bytes N] [--max-nodes N] [--filters contracts,ownership,effects,types,targets,diagnostics,tests,session_protocol]\n", "semaprax context <file> <symbol|stable-id> [--direction forward|reverse|both] [--depth N] [--max-bytes N] [--max-nodes N] [--filters contracts,ownership,effects,types,targets,diagnostics,tests,session_protocol]\n"),
        ("semaprax query <project> declarations [--kind <kind>[,<kind>]] [--name <text>] [--id <prefix>] [--effect <effect>] [--calls <stable-id>] [--called-by <stable-id>] [--offset N] [--limit N] [--revision digest]\n", ""),
        ("semaprax query <project> symbol <stable-id> [--revision digest]\n", ""),
        ("semaprax query <project> context <declaration|capability> <target> [--direction forward|reverse|both] [--depth N] [--max-bytes N] [--max-nodes N] [--revision digest]\n", ""),
        ("semaprax query <project> impact <declaration|capability> <target> [--depth N] [--max-bytes N] [--max-nodes N] [--revision digest]\n", ""),
        ("semaprax query <project> available-operations <stable-id> [--revision digest]\n", ""),
        ("semaprax query <file|project> [--kind <kind>[,<kind>]] [--name <text>] [--id <prefix>] [--effect <effect>] [--calls <stable-id>] [--called-by <stable-id>] [--json]\n", ""),
        ("semaprax change preview <project> rename-display-name <stable-id> <new-name> [--revision digest] [--evidence|--structural-diff]\n", ""),
        ("semaprax change preview <project> replace-expression <stable-id> <expression-id> <replacement-json> [--revision digest] [--evidence|--structural-diff]\n", ""),
        ("semaprax change preview <project> add-contract <stable-id> <requires|ensures> <predicate-json> [--revision digest] [--evidence|--structural-diff]\n", ""),
        ("semaprax change preview <project> add-declaration <anchor-stable-id> <declaration-json> [--revision digest] [--evidence|--structural-diff]\n", ""),
        ("semaprax change rebase <base-project> rename-display-name <stable-id> <new-name> --onto <onto-project> [--revision digest] [--onto-revision digest]\n", ""),
        ("semaprax change merge <project> rename-display-name <left-id> <left-new-name> --with rename-display-name <right-id> <right-new-name> [--revision digest] --order <left-then-right|right-then-left>\n", ""),
        ("semaprax package report <file> [--max-bytes N]\n", ""),
        ("semaprax package lock <subject.json>... [--max-bytes N]\n", ""),
        ("semaprax package resolve <subject.json>... --require <package>:<range> [--require ...] --target <native64|wasm32> [--allow-capability <capability>]... [--max-bytes N]\n", ""),
        ("semaprax doc <file|project> [--module <source-path>] [--json]\n", ""),
        ("semaprax verify <file> <patch.spatch> <evidence.json>\n", ""),
        ("semaprax verify <root> <patch.wspatch>|<proposal.json> <evidence.json>\n", ""),
        ("semaprax verify <definition.json> <profile.json> <graph.json>\n", ""),
        ("semaprax verify <manifest> <image.json>\n", ""),
        ("semaprax agent inspect <definition.json> [--profile]\n", ""),
        ("semaprax agent client <semaprax.toml> --agent <stable-id> [--proposal <file>]\n", ""),
        (
            "semaprax lock [<dir>|semaprax.toml] [--write|--verify|--compare <baseline.lock>|--emit-interface|--compare-interface <baseline.json>]\n",
            "",
        ),
        (
            "semaprax resolve [<dir>|semaprax.toml] --target <native64|wasm32> --cache <dir> [--write|--verify] [--max-bytes N]\n",
            "",
        ),
        (
            "semaprax check [<file>|<dir>|semaprax.toml|--manifest-path path] [--json]\n",
            "semaprax check [<file>|semaprax.toml|--manifest-path path] [--json]\n",
        ),
        (
            "semaprax fmt <file>|<dir>|semaprax.toml [--check]\n",
            "semaprax fmt <file> [--check]\n",
        ),
        ("semaprax fmt --manifest <semaprax.toml> [--check]\n", ""),
        (
            "semaprax project-scaffold --name project-name [--template calculator|library|service|stdin-stream-text|stdin-stream-data|stdin-stream-collection-record|source-command-file-text] [--layout frozen|tables|current]\n",
            "semaprax project-scaffold --name project-name [--template calculator]\n",
        ),
        (
            concat!(
                "semaprax build <file> [--target native] [-o|--output path] [--json]\n",
                "semaprax build <file> --target native-callable --function stable-id [-o|--output path] [--json]\n",
                "semaprax build <file> --target web|wasm [--profile internal-strings-v1|text-toolkit-v1] [--export stable-id ...] [-o|--output path] [--json]\n",
                "semaprax build [<dir>|semaprax.toml|--manifest-path path] [--target native|web|wasm|npm|oci] [-o|--output path] [--json]\n",
            ),
            "semaprax build [<file>|semaprax.toml|--manifest-path path] [--target native|native-callable|web|wasm|npm] [--profile internal-strings-v1] [--function stable-id] [--export stable-id ...] [-o path]\n",
        ),
        (
            "semaprax run <file> [--json] [--max-steps N] [--max-bytes N] [--native] [-- <arg>...]\n",
            "semaprax run <file>\n",
        ),
        (
            "semaprax run [<dir>|semaprax.toml|--manifest-path path] [--json] [--max-steps N] [--max-bytes N]\n",
            "semaprax run [semaprax.toml|--manifest-path path] [--json] [--max-steps N] [--max-bytes N]\n",
        ),
        (
            "semaprax network-run [<dir>|semaprax.toml|--manifest-path path] --fixture fixture.json [--arg UTF8]... [--stdin path] [--max-steps N]\n",
            "",
        ),
        (
            "semaprax test [<dir>|semaprax.toml|--manifest-path path] [--json] [--max-steps N] [--max-bytes N] [--target interpreter]\n",
            "semaprax test [semaprax.toml|--manifest-path path] [--json] [--max-steps N] [--max-bytes N]\n",
        ),
        (
            "semaprax test [<dir>|semaprax.toml|--manifest-path path] [--json] --target native [--native-timeout-ms N] [--native-max-output-bytes N]\n",
            "",
        ),
        (
            "semaprax new <destination> [--name project-name] [--template calculator|library|service|stdin-stream-text|stdin-stream-data|stdin-stream-collection-record|source-command-file-text]\n",
            "",
        ),
    ];
    let mut stdout = String::from_utf8(output.stdout).unwrap();
    const PACK: &str = "semaprax source-packet pack\n";
    assert_eq!(stdout.matches(PACK).count(), 1);
    assert!(stdout.contains("semaprax source-packet pack\nsemaprax source-packet unpack\n"));
    stdout = stdout.replacen(PACK, "", 1);
    const PACKET: &str = "semaprax source-packet unpack\n";
    assert_eq!(stdout.matches(PACKET).count(), 1);
    assert!(stdout.contains("semaprax source-packet unpack\nsemaprax compact graph|"));
    // Authenticate the new usage lines and invert just that extension
    // before comparing every byte with the previous full catalog.
    for (current, previous) in [
        ("semaprax graph --examples <file>\n", ""),
        ("semaprax package impact BASE.json CANDIDATE.json --scratch DIR CONSUMER_DIR [CONSUMER_DIR ...]\n", ""),
        ("semaprax test PROJECT --private-files DIR --private-access read|write|read-write --private-timeout-ms N [--case ID] [--json]\n", ""),
        ("semaprax test <file.spx> --case <stable-id>... (--json|--summary) [--max-steps N]\n", ""),
        ("semaprax test [<file.spx>|<dir>|semaprax.toml|--manifest-path path] --case-timeout-ms N [--case <stable-id>...] [--json|--summary] [--fail-undecided] [--max-steps N]\n", ""),
        (PACKET, ""),
        ("semaprax context <project> <stable-id> --indexed [--direction forward|reverse|both] [--depth N] [--max-bytes N] [--max-nodes N]\n", ""),
        (
            "semaprax test [<dir>|semaprax.toml|--manifest-path path] [--json] [--fail-undecided] [--max-steps N] [--max-bytes N] [--target interpreter]\n",
            "semaprax test [<dir>|semaprax.toml|--manifest-path path] [--json] [--max-steps N] [--max-bytes N] [--target interpreter]\n",
        ),
        ("semaprax certificate explain <app.wasm>\n", ""),
        ("semaprax certificate verify <app.wasm> --checker <certificate.py> --lean <lean> --scratch <directory> [--python <absolute-path>] [--source <file>] [--replay <leanchecker>]\n", ""),
        ("semaprax certificate export-checker <directory>\n", ""),
        ("semaprax run <file> --allow-https HOST[:PORT] ... [--https-fixture FILE] [--native]\n", ""),
        ("semaprax run [<dir>|semaprax.toml|--manifest-path path] [--json] [--max-steps N] [--max-bytes N] [--native] [-- <arg>...]\n", "semaprax run [<dir>|semaprax.toml|--manifest-path path] [--json] [--max-steps N] [--max-bytes N]\n"),
        ("semaprax run <file> --caps <effects|none> --policy <file> [--policy-preview] [--native|--wasm|[--json] [--max-steps N]] [-- <arg>...]\n", ""),
        ("semaprax run <file> --caps <effects|none> --policy <file> --record <new-file> [--json] [--max-steps N] [-- <arg>...]\n", ""),
        ("semaprax run <file> --caps <effects|none> --policy <file> --replay <file> [--json]\n", ""),
        ("semaprax run <file> --caps <effects|none> --policy <file> --record-denials <new-file> [--json] [--max-steps N] [-- <arg>...]\n", ""),
        ("semaprax run <file> --caps <effects|none> --policy <file> --replay-denials <file> [--json]\n", ""),
        ("semaprax query <project> references (--id <stable-id>|--at <source-path> <byte-offset>) [--max-bytes N] [--after <cursor>] [--json]\n", ""),
        ("semaprax query <project> --inspect-project [--kind <kind>[,<kind>]] [--name <text>] [--id <prefix>] [--effect <effect>] [--calls <stable-id>] [--called-by <stable-id>] [--json]\n", ""),
        (
            "semaprax fmt <file>|<dir>|semaprax.toml [--check [--json|--edits]]\n",
            "semaprax fmt <file>|<dir>|semaprax.toml [--check]\n",
        ),
        (
            "semaprax fmt --manifest <semaprax.toml> [--check [--json|--edits]]\n",
            "semaprax fmt --manifest <semaprax.toml> [--check]\n",
        ),
        ("semaprax fmt <dir>|semaprax.toml --check --batch\n", ""),
        ("semaprax fmt --readable <file>|<dir>|semaprax.toml [--check [--json|--edits|--batch]|--print [--json]]\n", ""),
        (
            "semaprax fmt --compact <file.spx> [--check [--json|--edits]]\nsemaprax fmt --explicit <file.spx> [--check [--json|--edits]]\n",
            "semaprax fmt --compact <file.spx> [--check [--json|--edits]]\n",
        ),
        ("semaprax fmt --compact <file.spx> [--check [--json|--edits]]\n", ""),
        ("semaprax doc <file|project> --max-bytes N [--module <source-path>]\n", ""),
        ("semaprax lock [<dir>|semaprax.toml] --contracts [--write|--verify]\n", ""),
        (
            "semaprax assurance-diff <base-file> <candidate-file> --profile <require-static|allow-runtime-guard|allow-test-evidence|report-only> [--as-of YYYY-MM-DD] [--max-bytes N] [--max-obligations N] [--strict]\n",
            "semaprax assurance-diff <base-file> <candidate-file> --profile <require-static|allow-runtime-guard|allow-test-evidence|report-only> [--as-of YYYY-MM-DD] [--max-bytes N] [--max-obligations N]\n",
        ),
        ("semaprax doc <file|project> (--id <persistent-id>|--links) [--module <source-path>] [--max-bytes N] [--json]\n", ""),
        ("semaprax doc --diff BEFORE.spx AFTER.spx [--expect-before SHA256] [--max-bytes N]\n", ""),
        ("semaprax doc <file|project> --contracts [--module <source-path>] [--json]\n", ""),
        ("semaprax fix <file> --apply <source-sha256> [--accept <identity|permit>]\n", ""),
        ("semaprax check --batch-json\n", ""),
        ("semaprax lsp\n", ""),
        ("semaprax skills get language --text\n", ""),
        ("semaprax skills install [<dir>]\n", ""),
        ("semaprax mcp [root] [--all-tools]\n", ""),
        ("semaprax check <semaprax.toml> --preview-import [--if-inputs <sha256>] --json\n", ""),
        ("semaprax check <semaprax.toml> --overlay [--compare-cold] --json\n", ""),
        ("semaprax check <semaprax.toml> --overlay-session [--compare-cold] [--brief] --json\n", ""),
        (
            "semaprax resolve [<dir>|semaprax.toml] --target <native64|wasm32> --cache <dir> [--write|--verify] [--index <index.json>] [--as-of <YYYY-MM-DD>] [--max-bytes N]\n",
            "semaprax resolve [<dir>|semaprax.toml] --target <native64|wasm32> --cache <dir> [--write|--verify] [--max-bytes N]\n",
        ),
        ("semaprax registry index <registry.json> --published <package>@<version>=<YYYY-MM-DD>...\n", ""),
        ("semaprax resolve [<dir>|semaprax.toml] --target <native64|wasm32> --cache <dir> --review <baseline-manifest> --baseline-cache <dir> [--baseline-index <index.json>] [--index <index.json>] [--as-of <YYYY-MM-DD>] [--strict] [--max-bytes N]\n", ""),
        ("semaprax test [<dir>|semaprax.toml|--manifest-path path] --list|--case <stable-id>... (--json [--brief]|--lines) [--if-revision <revision>] [--max-steps N] [--max-bytes N]\n", ""),
        ("semaprax test [<dir>|semaprax.toml|--manifest-path path] --summary [--case <stable-id>... [--if-revision <revision>]] [--max-steps N] [--max-bytes N]\n", ""),
        ("semaprax run [<file>|<dir>|semaprax.toml|--manifest-path path] --step-profile N [--json] [--max-steps N] [--max-bytes N] [-- <arg>...]\n", ""),
        ("semaprax run <file> --call-trace N [--json] [--max-steps N] [--max-bytes N] [-- <arg>...]\n", ""),
        ("semaprax test [<dir>|semaprax.toml|--manifest-path path] --coverage [--summary] [--max-steps N] [--max-bytes N]\n", ""),
        ("semaprax interpret <file> --function <stable-id> [--arg <literal>]... --failure-site [--max-steps N] [--max-bytes N] [--verify <receipt>]\n", ""),
        ("semaprax interpret <file|project> --function <name|stable-id> --explain-admission [--revision <revision>] [--max-bytes N] [--json]\n", ""),
        ("semaprax interpret --session-json\n", ""),
        ("semaprax interpret --session-json --project <semaprax.toml> --source <listed-path>\n", ""),
        ("semaprax interpret --session-controlled [--project <semaprax.toml> --source <listed-path>]\n", ""),
        ("semaprax interpret --session [--project <semaprax.toml> --source <listed-path>]\n", ""),
        ("semaprax properties <file> --fixtures <request.json> [--strict] [--verify <receipt>]\n", ""),
        ("semaprax properties <file> --instance <template-id> <type[,type...]> [--instance <template-id> <type[,type...]>]... [--max-cases N] [--seed N] [--case-timeout-ms N] [--strict] [--verify <receipt>]\n", ""),
        ("semaprax properties <file> --guided <stable-id> [--mutate-results] [--max-cases N] [--seed N] [--max-probes N] [--case-timeout-ms N] [--strict] [--verify <receipt>] [--brief|--expand <sha256>]\n", ""),
        ("semaprax properties <file> [--max-cases N] [--max-functions N] [--max-bytes N] [--seed N] [--case-timeout-ms N] [--strict] [--brief]\n", "semaprax properties <file> [--max-cases N] [--max-functions N] [--max-bytes N] [--seed N]\n"),
        ("semaprax build <file> --target native --dev [-o|--output path] [--json]\n", ""),
        ("semaprax build <file> --target wasm --certify [--export stable-id ...] [-o|--output path] [--json]\n", ""),
        ("semaprax project-assurance-manifest <semaprax.toml> --goal-catalog --json\n", ""),
        ("semaprax project-assurance-manifest <semaprax.toml> --goals [--strict] --json\n", ""),
        ("semaprax check <semaprax.toml> --editor-project [--contracts] [--overlay|--if-revision <digest>] --json\n", ""),
        ("semaprax check <semaprax.toml> --editor-project [--contracts] --wide [--overlay] [--if-revision <revision>] --json\n", ""),
        ("semaprax check <semaprax.toml> --editor-project [--contracts] --session [--wide] --json\n", ""),
        ("semaprax check <file|project> --lint [--json]\n", ""),
        ("semaprax check <file|project> --lint --fatal-warnings [--json]\n", ""),
        ("semaprax check <file|project> --lint --frames [--json]\n", ""),
        ("semaprax check <file|project> --lint --prepends [--json]\n", ""),
        ("semaprax check <file> --lint --fix-plan [--json]\n", ""),
        ("semaprax check <file> --lint --fix-preview <source-sha256>\n", ""),
        ("semaprax check <file> --lint --review [--brief] --json\n", ""),
        ("semaprax check <file> --lint --review <--summary|--lines>\n", ""),
        ("semaprax check <file> --lint --rename-plan --json\n", ""),
        ("semaprax check <file> --lint --rename-preview <source-sha256>\n", ""),
        ("semaprax check <file.md> --examples [--run] [--json]\n", ""),
        ("semaprax check <file|project> --type-detail [--json]\n", ""),
        ("semaprax check --readable [<dir>|semaprax.toml|--manifest-path path] [--json]\n", ""),
        (
            "semaprax check [<file>|<dir>|semaprax.toml|--manifest-path path] [--lint [--fatal-warnings]] --sarif\n",
            "",
        ),
        ("semaprax graph --batch-json\n", ""),
        ("semaprax graph --joined PROJECT\n", ""),
        ("semaprax check --verdict-json\n", ""),
        ("semaprax check --triage-json\n", ""),
        ("semaprax check --brief-json\n", ""),
        ("semaprax check --fs-readonly-json\n", ""),
        ("semaprax check --edits-json [--multi] [--full|--summary]\n", ""),
        ("semaprax check --session-json [--verdict-json|--triage-json|--editor-json]\n", ""),
        ("semaprax editor-buffer query|format-edits|check|create <max-bytes>|sketch|sketch-batch|sketch-check|sketch-review <max-bytes> [--brief|--compact|--edits]|sketch-session <max-bytes> [--incremental]|complete <offset> <max-bytes>|hints <start> <end> <max-bytes>|hierarchy <stable-id> <max-bytes>|calls <stable-id> <incoming|outgoing> <max-bytes> [<cursor>]|calls-at <byte> <incoming|outgoing> <max-bytes> [<cursor>]|triage <max-bytes>|suggest <max-bytes>|preview <source-sha256> <candidate-sha256>|suggest-markers <max-bytes>|preview-markers <source-sha256> <candidate-sha256>|explain <offset> <max-bytes>|symbols|outline|at <byte>|at-batch <byte>...|local-references <byte>|local-rename <byte> [name]|member-rename <byte> [name]|rename <stable-id> <new-name>|compact-source <max-bytes>|compact-source-text <max-bytes>|compact-source-reversible <max-bytes>|compact-source-replay <source-sha256> <candidate-sha256>\n", ""),
        ("semaprax check <project> --targets [--target <name>]\n", ""),
        (
            "semaprax check <project> --targets --target <native|web|wasm> --explain [--entry <stable-id>] [--revision <revision>] [--max-bytes N]\n",
            "",
        ),
        (
            "semaprax check <file> --diagnostics <1..128> [--code <SPX-code>] [--after <cursor>]\n",
            "",
        ),
        (
            "semaprax check <file> --diagnostics runs [--code <SPX-code>] [--after <cursor>]\n",
            "",
        ),
        (
            "semaprax add <dir>|semaprax.toml <package> <range> [--external]\n",
            "semaprax add <dir>|semaprax.toml <package> <range>\n",
        ),
        (
            "semaprax check <file|project> --contract-verdict [--include-dependencies] [--require-proof] [--json]\n",
            "",
        ),
        (
            "semaprax test [<dir>|semaprax.toml|--manifest-path path] --case|--affected-by <stable-id>... --decisions [--if-revision <revision>] [--max-steps N] [--max-bytes N]\n",
            "",
        ),
        (
            "semaprax test [<dir>|semaprax.toml|--manifest-path path] --affected-by <stable-id>... [--summary|--json] [--if-revision <revision>] [--max-steps N] [--max-bytes N]\n",
            "",
        ),
        (
            "semaprax test <file.spx> [--json|--summary] [--fail-undecided] [--max-steps N] [--target native|wasm [--native-timeout-ms N]]\n",
            "",
        ),
        (
            "semaprax test <file.spx> --from-recording <recording.json> [--name test_<name>]\n",
            "",
        ),
        (
            "semaprax test [<file.spx>|<dir>|semaprax.toml|--manifest-path path] --boundary-answers [--max-steps N] [--json]\n",
            "",
        ),
        (
            "semaprax test <before.spx|project> --against <after.spx|project> [--allow <case-id>:<position>:<operation>:<changed|added|removed>]... [--max-steps N] [--json]\n",
            "",
        ),
        (
            "semaprax test <before.spx> --against <after.spx> --as-test <case-id>[#<run>] [--name test_<name>] [--max-steps N]\n",
            "",
        ),
        (
            "semaprax test <before.spx|project> --against <after.spx|project> (--only <stable-id>[,<stable-id>...]|--only-file <path>)... [--json]\n",
            "",
        ),
        (
            "semaprax webapp <file> --rust-client --pin-projection [--title text] [--read-only] [--sessions] [--entity <path>]...\n",
            "",
        ),
        ("semaprax package quality FILE --target <native|wasm> --json\n", ""),
        ("semaprax package catalog --out DIR --issued N --expires N SUBJECT... [--command FILE]...\n", ""),
        ("semaprax package command install DEST PACKAGE@X.Y.Z NAME --entry ID --target native64 [--allow-capability NAME]... (--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network]\n", ""),
        ("semaprax package command inspect DEST NAME [--receipt sha256:HEX] [(--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network]]\n", ""),
        ("semaprax package command upgrade DEST PACKAGE@X.Y.Z NAME [--receipt sha256:HEX] --entry ID --target native64 [--allow-capability NAME]... (--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network]\n", ""),
        ("semaprax package command remove DEST NAME [--receipt sha256:HEX]\n", ""),
        ("semaprax package search QUERY (--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network]\n", ""),
        ("semaprax package install PROJECT PACKAGE@X.Y.Z --out NEW_DIR (--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network] [--advisories DIR --root-pin sha256:HEX]\n", ""),
        ("semaprax package update PROJECT PACKAGE@X.Y.Z --out NEW_DIR (--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network] [--index FILE] [--advisories DIR --root-pin sha256:HEX] [--approve sha256:HEX]\n", ""),
        ("semaprax package audit PROJECT --advisories DIR --root-pin sha256:HEX --at N [--first-use]\n", ""),
        ("semaprax package subject FILE --version X.Y.Z [--minimum-compiler SEMVER]\nsemaprax package subject --project DIR\n", ""),
        ("semaprax package inspect PROJECT [--provider PACKAGE] [--json] [--max-bytes N]\n", ""),
        ("semaprax package instances <manifest> <template-id> [--require <instance-id>] [--page-size N] [--cursor <cursor>]\n", ""),
        ("semaprax verify --fault-targets <file|semaprax.toml>\n", ""),
        ("semaprax verify --contract-source <semaprax.toml>\n", ""),
        ("semaprax verify --check-solver <absolute-python>\n", ""),
        ("semaprax verify --install-solver <absolute-wheel> --sha256 <hex> --python <absolute-python> --out <new-absolute-dir>\n", ""),
        ("semaprax verify --contracts --batch <file> <file>... --full --solver <absolute-python> --scratch <dir> [--replay <receipt>] [--timeout-ms N]\n", ""),
        ("semaprax verify --contracts <file|semaprax.toml> --solver <absolute-python> --scratch <dir> [--full|--explain] [--replay <receipt>] [--timeout-ms N] [--list-laws | --record-rank FUNCTION_ID FIELD_ID ...] [--exercise [--exercise-limit N] | --faults MANIFEST] [--strict-coverage]\n", ""),
        ("semaprax webapp <file> --verify-site <dir> [--title text]\n", ""),
        ("semaprax webapp --new <fresh-directory>\n", ""),
        ("semaprax webapp <file> --graph\n", ""),
        (
            "semaprax webapp <file> (--api [--json] | (--rust-client | --rust-api) [--read-only] [--sessions]) [--entity <path>]...\n",
            "semaprax webapp <file> (--api [--json] | --rust-client | --rust-api) [--entity <path>]...\n",
        ),
        (
            "semaprax webapp <file> (--api [--json] | --rust-client | --rust-api) [--entity <path>]...\n",
            "semaprax webapp <file> (--api [--json] | --rust-client) [--entity <path>]...\n",
        ),
        (
            "semaprax webapp <file> (--api [--json] | --rust-client) [--entity <path>]...\n",
            "semaprax webapp <file> (--api --json | --rust-client)\n",
        ),
        ("semaprax webapp <file> (--api --json | --rust-client)\n", ""),
    ] {
        assert_eq!(stdout.matches(current).count(), 1);
        stdout = stdout.replacen(current, previous, 1);
    }
    assert_eq!(
        stdout,
        include_str!("../../docs/evidence/sourceguard-input-domains-7a87/current-help-all.txt")
    );
    for (current_line, prior_line) in [
        ("semaprax test [<dir>|semaprax.toml|--manifest-path path] [--json] --target native [--native-timeout-ms N] [--native-max-output-bytes N] [--native-timing]\n", "semaprax test [<dir>|semaprax.toml|--manifest-path path] [--json] --target native [--native-timeout-ms N] [--native-max-output-bytes N]\n"),
        ("semaprax test [<dir>|semaprax.toml|--manifest-path path] --target native-collection-record-pure.v1 [--json] [--native-timeout-ms N] [--native-max-output-bytes N]\n", ""),
        ("semaprax-full new <fresh-directory> --from <project> --codec-plan <plan-json> --command-profile <exact-profile> [--command-path <declared-path> --command-source <source-file>]\n", ""),
        ("semaprax json-codec <project> --source <module-path> --type <record-id> --output <new-file> [--profile <selector>] [--max-string-bytes <1..64>] [--max-array-items <1..256>]\n", ""),
        ("semaprax json-codec <project> --plan <plan-json> --output <new-bundle>\n", ""),
        ("semaprax build <file> --profile fused-construction-v1 --managed-bytes N --target native|wasm [-o|--output fresh-path] [--json]\n", ""),
        ("semaprax run <file> --profile fused-construction-v1 --managed-bytes N [--json] [--max-steps N|--native]\n", ""),
        ("semaprax build <file> --profile byte-partition-v1 --target native|wasm [-o|--output path] [--json]\n", ""),
        ("semaprax run <file> --profile byte-partition-v1 --managed-bytes N [--json]\n", ""),
    ] {
        assert_eq!(stdout.matches(current_line).count(), 1, "current admitted usage");
        stdout = stdout.replacen(current_line, prior_line, 1);
    }
    assert_eq!(
        stdout,
        include_str!("../../docs/evidence/sourceguard-input-domains-7a87/frozen-help-input.txt")
    );
    for (current_line, restored) in RESTORED {
        assert_eq!(stdout.matches(current_line).count(), 1, "{current_line}");
        stdout = stdout.replacen(current_line, restored, 1);
    }
    let stdout = stdout;
    assert_eq!(stdout.matches(NEW_LINE).count(), 1);
    let mut current = stdout.replacen(NEW_LINE, "", 1);
    const MCP_LINE: &str = "semaprax serve-workspace-mcp <manifest> <host-policy.json>\n";
    assert_eq!(current.matches(MCP_LINE).count(), 1);
    current = current.replacen(MCP_LINE, "", 1);
    // These read-only explorer, indexed context, and Project proof commands
    // were added after the retained historical help witnesses.
    const RECENT_READ_LINES: [&str; 5] = [
        "semaprax explore <manifest> [--target <id> --depth <n>] [--candidate-capsule <path> --expect-candidate <digest>] --format html|json|markdown|svg --output <path>\n",
        "semaprax context <file.spx> <selected-rust-import-id|rust-path> --rust-index <canonical-index.json> [--max-bytes N]\n",
        "semaprax context <saved-file.spx> <rust-path-prefix> --rust-index <canonical-index.json> --candidates [--max-bytes N]\n",
        "semaprax project-proof-check <absolute-manifest> --tool lean|z3 --executable <absolute-path> --version-line <exact-version> --host-profile trusted-local|confined (--law <stable-id> | --source <project-path> --declaration <stable-id> --ensures <index>)\n",
        "semaprax project-proof-check <absolute-manifest> --workflow summary|detail --law <selected-id> --tool lean|z3 --executable <absolute-path> --version-line <exact-version> --host-profile trusted-local [--source <project-path> --declaration <stable-id> --ensures <index>] [--offset <n> --limit <n> --max-bytes <n>] [--show-witness-values]\n",
    ];
    for line in RECENT_READ_LINES {
        assert_eq!(current.matches(line).count(), 1);
        current = current.replacen(line, "", 1);
    }
    // The hot-reload development entry point and authenticated patch receipt
    // verbs were admitted after the frozen help witness.
    const RECENT_PROJECT_LINES: [&str; 8] = [
        "semaprax dev <semaprax.toml> --jsonl|--human [--interpreter|--source-agent]\n",
        "semaprax patch-receipt <project> render <transaction-json> <candidate-digest>\n",
        "semaprax patch-receipt <project> verify <transaction-json> <candidate-digest> <receipt-json>\n",
        "semaprax patch-receipt <project> refusal <transaction-json> <requested-candidate-digest>\n",
        "semaprax patch-receipt <project> verify-refusal <transaction-json> <requested-candidate-digest> <receipt-json>\n",
        "semaprax patch-receipt <project> compare <left-transaction-json> <left-candidate-digest> <left-receipt-json> <right-transaction-json> <right-candidate-digest> <right-receipt-json>\n",
        "semaprax patch-receipt <project> evidence-summary <transaction-json> <candidate-digest>\n",
        "semaprax patch-receipt <project> evidence-page <transaction-json> <candidate-digest> <evidence-id> <handle> <cursor|->\n",
    ];
    for line in RECENT_PROJECT_LINES {
        assert_eq!(current.matches(line).count(), 1);
        current = current.replacen(line, "", 1);
    }
    // `context`'s `session_protocol` filter (issue #206) was added after
    // these witnesses were pinned. Normalize it away here, exactly as every
    // other intentional usage addition above is, so the historical byte and
    // digest pins below keep describing the surface they were taken from.
    const SESSION_PROTOCOL_FILTER_LINE: &str = "semaprax context <file> <symbol|stable-id> [--direction forward|reverse|both] [--depth N] [--max-bytes N] [--max-nodes N] [--filters contracts,ownership,effects,types,targets,diagnostics,tests,session_protocol]\n";
    const LEGACY_FILTER_LINE: &str = "semaprax context <file> <symbol|stable-id> [--direction forward|reverse|both] [--depth N] [--max-bytes N] [--max-nodes N] [--filters contracts,ownership,effects,types,targets,diagnostics,tests]\n";
    assert_eq!(current.matches(SESSION_PROTOCOL_FILTER_LINE).count(), 1);
    current = current.replacen(SESSION_PROTOCOL_FILTER_LINE, LEGACY_FILTER_LINE, 1);
    const CACHE_LINES: [&str; 5] = [
        "semaprax semantic-cache-init <store-root>\n",
        "semaprax semantic-cache-persist <manifest> <store-root>\n",
        "semaprax semantic-cache-load <store-root> <entry-digest>\n",
        "semaprax semantic-cache-evict <store-root> <entry-digest>\n",
        "semaprax semantic-cache-lifecycle <manifest> <empty-store-root>\n",
    ];
    assert_eq!(current.matches(CACHE_LINES.concat().as_str()).count(), 1);
    for line in CACHE_LINES {
        assert_eq!(current.matches(line).count(), 1);
        current = current.replacen(line, "", 1);
    }
    const ARCHIVE_LINES: [&str; 2] = [
        "semaprax project-candidate-persist <manifest> <capsule.json> <store-root>\n",
        "semaprax project-candidate-load <store-root> <archive-digest> <candidate-digest>\n",
    ];
    let archive_lines = ARCHIVE_LINES.concat();
    assert_eq!(current.matches(archive_lines.as_str()).count(), 1);
    for line in ARCHIVE_LINES {
        assert_eq!(current.matches(line).count(), 1);
        current = current.replacen(line, "", 1);
    }
    const DRAFT_ARCHIVE_LINES: [&str; 2] = [
        "semaprax project-draft-persist <manifest> <draft-capsule.json> <store-root>\n",
        "semaprax project-draft-load <store-root> <archive-digest> <draft-digest>\n",
    ];
    assert_eq!(
        current
            .matches(DRAFT_ARCHIVE_LINES.concat().as_str())
            .count(),
        1
    );
    for line in DRAFT_ARCHIVE_LINES {
        assert_eq!(current.matches(line).count(), 1);
        current = current.replacen(line, "", 1);
    }
    const RETENTION_LINES: [&str; 4] = [
        "semaprax retention-metadata-inventory <declarations.json>\n",
        "semaprax retention-metadata-plan <inventory.json> <sequence> <max-subjects> <max-bytes> <protected-generations> <previous-checkpoint.json|none> <previous-digest|none> <previous-predecessor-digest|none>\n",
        "semaprax retention-metadata-persist <store-root> <checkpoint.json> <checkpoint-digest> <previous-digest|none> <plan.json> <plan-digest>\n",
        "semaprax retention-metadata-load <store-root> <checkpoint-digest> <previous-digest|none> <plan-digest>\n",
    ];
    assert_eq!(
        current.matches(RETENTION_LINES.concat().as_str()).count(),
        1
    );
    for line in RETENTION_LINES {
        assert_eq!(current.matches(line).count(), 1);
        current = current.replacen(line, "", 1);
    }
    const CXX_PACKAGE_LINE: &str =
        "semaprax cxx-package <file> --function name|stable-id[,...] [--function ...] [--max-bytes N]\n";
    assert_eq!(current.matches(CXX_PACKAGE_LINE).count(), 1);
    current = current.replacen(CXX_PACKAGE_LINE, "", 1);
    // `semaprax agent skill` was added by #196 (commit 251e157f) after these
    // witnesses were pinned. Normalize it away here, exactly as every other
    // intentional usage addition above is, so the historical byte and digest
    // pins below keep describing the surface they were taken from.
    const AGENT_SKILL_LINE: &str = "semaprax agent skill [--require-schema <schema>]\n";
    assert_eq!(current.matches(AGENT_SKILL_LINE).count(), 1);
    current = current.replacen(AGENT_SKILL_LINE, "", 1);
    // `semaprax assurance-policy`/`assurance-diff` were added by #187 after
    // these witnesses were pinned. Normalize them away here, exactly as
    // every other intentional usage addition above is, so the historical
    // byte and digest pins below keep describing the surface they were
    // taken from.
    const ASSURANCE_POLICY_LINE: &str = "semaprax assurance-policy <file> --profile <require-static|allow-runtime-guard|allow-test-evidence|report-only> [--max-bytes N] [--max-obligations N]\n";
    assert_eq!(current.matches(ASSURANCE_POLICY_LINE).count(), 1);
    current = current.replacen(ASSURANCE_POLICY_LINE, "", 1);
    const ASSURANCE_DIFF_LINE: &str = "semaprax assurance-diff <base-file> <candidate-file> --profile <require-static|allow-runtime-guard|allow-test-evidence|report-only> [--as-of YYYY-MM-DD] [--max-bytes N] [--max-obligations N]\n";
    assert_eq!(current.matches(ASSURANCE_DIFF_LINE).count(), 1);
    current = current.replacen(ASSURANCE_DIFF_LINE, "", 1);
    // `semaprax assurance-manifest` was added by #214's predecessor (commit
    // 549af884) after these witnesses were pinned, and its normalization was
    // not added with it -- which is why this test was red on `main`.
    // Normalized away here exactly as every other intentional usage addition
    // above is, so the historical byte and digest pins below keep describing
    // the surface they were taken from.
    const ASSURANCE_MANIFEST_LINE: &str =
        "semaprax assurance-manifest <file> [--max-bytes N] [--max-obligations N]\n";
    assert_eq!(current.matches(ASSURANCE_MANIFEST_LINE).count(), 1);
    current = current.replacen(ASSURANCE_MANIFEST_LINE, "", 1);
    const PROJECT_ASSURANCE_MANIFEST_LINE: &str = "semaprax project-assurance-manifest <manifest> [--max-bytes N] [--max-obligations N] [--forbid-reaches <claim-id> <from-id> <to-id>]...\n";
    assert_eq!(current.matches(PROJECT_ASSURANCE_MANIFEST_LINE).count(), 1);
    current = current.replacen(PROJECT_ASSURANCE_MANIFEST_LINE, "", 1);
    // `semaprax release verify` was added by #197 (commit 732970db) and the two
    // persistent-semantic-cache open verbs by #130 (commit d3be06ec), all after
    // these witnesses were pinned. Normalize them away here, exactly as every
    // other intentional usage addition above is, so the historical byte and
    // digest pins below keep describing the surface they were taken from.
    const RELEASE_VERIFY_LINE: &str = "semaprax release verify <release-dir>\n";
    assert_eq!(current.matches(RELEASE_VERIFY_LINE).count(), 1);
    current = current.replacen(RELEASE_VERIFY_LINE, "", 1);
    // The lock-bound fetch and explicit-root doctor verifier were added after
    // the historical help witness was pinned. Keep both additions visible in
    // current help while comparing the original bytes below.
    for added_line in [
        "semaprax fetch --lock <lock.json> <cache-dir> <subject.json>...\n",
        "semaprax doctor verify-release <release-dir> --trusted-root-sha256 <64-lowercase-hex>\n",
    ] {
        assert_eq!(current.matches(added_line).count(), 1);
        current = current.replacen(added_line, "", 1);
    }
    // `semaprax audit inspect|verify|diff` was added by #209 (commit 918fe5b0),
    // also after these witnesses were pinned, and its three usages are the
    // 272 bytes that otherwise push the length pin below off by exactly that
    // much. Normalize them away for the same reason as the release verb above.
    // `verify`'s own usage later grew a `--trust-roster <path.json>` flag
    // (issue #209's forged-signature residue, wiring `check_signature_policy`'s
    // trust roster in from the command line) -- normalized away here too, so
    // it never needs to touch the historical pins below either.
    const AUDIT_LINES: [&str; 3] = [
        "semaprax audit inspect <capsule.json>\n",
        "semaprax audit verify <capsule.json> <objects-dir> [--require-role <role>]... [--revoke <identity>]... [--trust-log <log-id>]... [--trust-roster <path.json>] [--min-checkpoint-size <n>] [--now <unix-seconds>]\n",
        "semaprax audit diff <capsule-a.json> <capsule-b.json>\n",
    ];
    for line in AUDIT_LINES {
        assert_eq!(current.matches(line).count(), 1);
        current = current.replacen(line, "", 1);
    }
    // `semaprax workflow inspect|validate|checkpoint|dispatch` was added by
    // issue #208's CLI/API surface, also after these witnesses were pinned.
    // Normalize it away here, exactly as every other intentional usage
    // addition above is, so the historical byte and digest pins below keep
    // describing the surface they were taken from.
    const WORKFLOW_LINES: [&str; 4] = [
        "semaprax workflow inspect <workflow.json>\n",
        "semaprax workflow validate <workflow.json>\n",
        "semaprax workflow checkpoint <checkpoint.json>\n",
        "semaprax workflow dispatch <policy.json> <request.json>\n",
    ];
    for line in WORKFLOW_LINES {
        assert_eq!(current.matches(line).count(), 1);
        current = current.replacen(line, "", 1);
    }
    // `semaprax registry search|add|lock|fetch|verify|publish` was added by
    // issue #195's CLI surface, also after these witnesses were pinned.
    // Normalized away here for the same reason as the workflow block above,
    // so the historical byte and digest pins below keep describing the
    // surface they were taken from.
    const REGISTRY_LINES: [&str; 7] = [
        "semaprax registry search <registry.json> <query>\n",
        "semaprax registry add <registry.json> <package> <range>\n",
        "semaprax registry lock <registry.json> <template.json> [--raw]\n",
        "semaprax registry fetch <registry.json> <package> <version> [--raw]\n",
        "semaprax registry verify <registry.json> <snapshot-evidence.json>\n",
        "semaprax registry verify <registry.json> <template.json> <lock-evidence.json>\n",
        "semaprax registry publish <registry.json> <entry.json>\n",
    ];
    for line in REGISTRY_LINES {
        assert_eq!(current.matches(line).count(), 1);
        current = current.replacen(line, "", 1);
    }
    const CACHE_OPEN_LINES: [&str; 3] = [
        "semaprax semantic-cache-cold-open <manifest>\n",
        "semaprax semantic-cache-warm-open <manifest> <store-root> <entry-digest>\n",
        "semaprax semantic-cache-refresh <manifest> <store-root> <entry-digest>\n",
    ];
    for line in CACHE_OPEN_LINES {
        assert_eq!(current.matches(line).count(), 1);
        current = current.replacen(line, "", 1);
    }
    // `webapp` (e8fd30e56) was added after this snapshot was frozen.
    const WEBAPP_LINE: &str = "semaprax webapp <file> [-o|--output dir] [--title text] [--api]\n";
    assert_eq!(current.matches(WEBAPP_LINE).count(), 1);
    current = current.replacen(WEBAPP_LINE, "", 1);
    const GIT_PUBLISH_LINE: &str = "semaprax project-candidate-git-publish <manifest> <capsule.json> <approved-candidate-digest> <host-policy.json>\n";
    const WORKSPACE_LINE: &str = "semaprax serve-workspace <manifest> <host-policy.json>\n";
    const PROFILE_DOCTOR_LINE: &str =
        "semaprax doctor [--profile <id>] [--target native|web|all] [--json]\n";
    const NEW_PROJECT_LINE: &str =
        "semaprax new <destination> [--name project-name] [--template calculator]\n";
    const BUILD_LINE: &str = "semaprax build [<file>|semaprax.toml|--manifest-path path] [--target native|native-callable|web|wasm|npm] [--profile internal-strings-v1] [--function stable-id] [--export stable-id ...] [-o path]\n";
    const LEGACY_DOCTOR_LINE: &str = "semaprax doctor [--target native|web|all] [--json]\n";
    assert_eq!(current.matches(PROFILE_DOCTOR_LINE).count(), 0);
    assert_eq!(current.matches(NEW_PROJECT_LINE).count(), 0);
    assert_eq!(current.matches(BUILD_LINE).count(), 1);
    current = current.replacen(
        BUILD_LINE,
        &format!("{PROFILE_DOCTOR_LINE}{NEW_PROJECT_LINE}{BUILD_LINE}"),
        1,
    );
    // Data-only literal decoding, calibrated against the retained old pin below.
    // Restore only this intentional usage change before all historical witnesses.
    assert_eq!(current.len(), 6_628);
    assert_eq!(fnv1a64(current.as_bytes()), 0xf7af_6dba_98e3_b6c5);
    assert_eq!(current.matches(PROFILE_DOCTOR_LINE).count(), 1);
    assert_eq!(current.matches(LEGACY_DOCTOR_LINE).count(), 0);
    let current = current.replacen(PROFILE_DOCTOR_LINE, LEGACY_DOCTOR_LINE, 1);
    assert_eq!(current.len(), 6_611);
    assert_eq!(fnv1a64(current.as_bytes()), 0x9bf2_5887_156a_e19b);
    assert_eq!(current.matches(WORKSPACE_LINE).count(), 1);
    assert_eq!(current.matches(GIT_PUBLISH_LINE).count(), 1);
    // The thirteen additive Project-image commands contribute exactly 642 bytes.
    // This pin was derived by data-only help-literal decoding, calibrated
    // against both historical whole-output pins below; no CLI was executed.
    const PROJECT_IMAGE_LINES: [&str; 13] = [
        "semaprax project-image <manifest>\n",
        "semaprax project-image-store <manifest> <store-root>\n",
        "semaprax project-image-load <store-root> <receipt.json> <expected-image-digest>\n",
        "semaprax project-image-verify <manifest> <image.json>\n",
        "semaprax project-symbol <manifest> <stable-id>\n",
        "semaprax project-candidate-preview <manifest> <change.json>\n",
        "semaprax project-candidate-export <manifest> <change.json>\n",
        "semaprax project-candidate-restore <manifest> <capsule.json>\n",
        "semaprax serve-image <manifest>\n",
        "semaprax serve-candidates <manifest>\n",
        "semaprax serve-test-candidates <manifest>\n",
        "semaprax serve-diagnostics <manifest>\n",
        "semaprax serve-diagnostics-tested <manifest>\n",
    ];
    // Preserve both additive blocks before removing their respective new lines,
    // then retain every earlier whole-output pin below.
    let image_lines = PROJECT_IMAGE_LINES.concat();
    let current_image_lines = image_lines.replacen(
        PROJECT_IMAGE_LINES[7],
        &format!("{}{GIT_PUBLISH_LINE}", PROJECT_IMAGE_LINES[7]),
        1,
    );
    let workspace_image_lines = current_image_lines.replacen(
        GIT_PUBLISH_LINE,
        &format!("{GIT_PUBLISH_LINE}{WORKSPACE_LINE}"),
        1,
    );
    assert_eq!(current.matches(workspace_image_lines.as_str()).count(), 1);
    let current = current.replacen(WORKSPACE_LINE, "", 1);
    assert_eq!(current.len(), 6_556);
    assert_eq!(fnv1a64(current.as_bytes()), 0x4099_6832_a0d0_146f);
    assert_eq!(current.matches(current_image_lines.as_str()).count(), 1);
    let current = current.replacen(GIT_PUBLISH_LINE, "", 1);
    assert_eq!(current.len(), 6_444);
    assert_eq!(fnv1a64(current.as_bytes()), 0x94b0_a750_eec0_30eb);
    // Also retain upstream's exact contiguous-block assertion.
    assert_eq!(current.matches(image_lines.as_str()).count(), 1);
    let before_store_and_diagnostics = current
        .replacen(PROJECT_IMAGE_LINES[1], "", 1)
        .replacen(PROJECT_IMAGE_LINES[2], "", 1)
        .replacen(PROJECT_IMAGE_LINES[11], "", 1)
        .replacen(PROJECT_IMAGE_LINES[12], "", 1);
    assert_eq!(before_store_and_diagnostics.len(), 6_228);
    assert_eq!(
        fnv1a64(before_store_and_diagnostics.as_bytes()),
        0x98c8_57a3_cc94_5db2
    );
    let before_test_candidates =
        before_store_and_diagnostics.replacen(PROJECT_IMAGE_LINES[10], "", 1);
    assert_eq!(before_test_candidates.len(), 6_186);
    assert_eq!(
        fnv1a64(before_test_candidates.as_bytes()),
        0xa3b3_5e2f_0b32_1ae1
    );
    let before_recovery = before_test_candidates
        .replacen(PROJECT_IMAGE_LINES[6], "", 1)
        .replacen(PROJECT_IMAGE_LINES[7], "", 1);
    assert_eq!(before_recovery.len(), 6_066);
    assert_eq!(fnv1a64(before_recovery.as_bytes()), 0xab0d_98b4_b1a8_f9d8);
    let before_holes = before_recovery.replacen(PROJECT_IMAGE_LINES[9], "", 1);
    assert_eq!(before_holes.len(), 6_029);
    assert_eq!(fnv1a64(before_holes.as_bytes()), 0xd536_df67_3cb8_a1f6);
    let before_candidates = before_holes
        .replacen(PROJECT_IMAGE_LINES[5], "", 1)
        .replacen(PROJECT_IMAGE_LINES[8], "", 1);
    assert_eq!(before_candidates.len(), 5_937);
    assert_eq!(fnv1a64(before_candidates.as_bytes()), 0xecf8_0ad5_3994_259f);
    let mut legacy = current;
    for line in PROJECT_IMAGE_LINES {
        assert_eq!(legacy.matches(line).count(), 1);
        legacy = legacy.replacen(line, "", 1);
    }
    // The additive interpret-strings command contributes exactly 106 bytes;
    // the explicit internal-String Web profile contributes another 32 bytes.
    // Keep a whole-output known answer; do not relax unrelated help preservation.
    const STRINGS_LINE: &str = "semaprax interpret-strings <file> --function <name|stable-id> [--arg <scalar literal>]... [--max-bytes N]\n";
    assert_eq!(legacy.matches(STRINGS_LINE).count(), 1);
    const WEB_PROFILE: &str = " [--profile internal-strings-v1]";
    assert_eq!(legacy.matches(WEB_PROFILE).count(), 1);
    assert_eq!(legacy.len(), 5_802);
    assert_eq!(fnv1a64(legacy.as_bytes()), 0x4348_1c7a_053a_9739);
    // Preserve the historical whole-output pin as an independent control too.
    let previous = legacy.replacen(WEB_PROFILE, "", 1);
    assert_eq!(previous.len(), 5_770);
    assert_eq!(fnv1a64(previous.as_bytes()), 0x3f52_e229_c16a_1830);
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    })
}

#[test]
fn exact_subject_resolves_to_one_canonical_stdout_line() {
    let root = TempDir::new("package-resolver-cli");
    let report = package_report_v2::generate(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/meaning.spx"),
        &PackageReportV2Options::default(),
    )
    .unwrap();
    let coordinate = Coordinate {
        package: "examples.meaning".to_owned(),
        version: "1.0.0".to_owned(),
    };
    let subject = package_lock_v2::create_subject(&coordinate, &report, &[], &[]).unwrap();
    let path = root.join("valid-subject");
    std::fs::write(&path, subject).unwrap();
    let output = command()
        .arg(&path)
        .arg("--require")
        .arg("examples.meaning:=1.0.0")
        .arg("--target")
        .arg("native64")
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert!(output.stdout.ends_with(b"\n"));
    assert_eq!(
        output.stdout.iter().filter(|byte| **byte == b'\n').count(),
        1
    );
    assert!(String::from_utf8(output.stdout)
        .unwrap()
        .contains("\"schema\":\"semaprax.offline-package-resolution-evidence.v1\""));
}

#[test]
fn relative_subject_is_resolved_from_one_captured_current_directory() {
    let root = TempDir::new("package-resolver-cli");
    let directory = root.join("relative-root");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("subject.json"), b"{}").unwrap();
    let output = minimally_shaped(std::path::Path::new("subject.json"))
        .current_dir(&directory)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("cannot open"));
    std::fs::remove_file(directory.join("subject.json")).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn stdout_write_failure_is_io_failure_even_after_resolution() {
    let root = TempDir::new("package-resolver-cli");
    let report = package_report_v2::generate(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/meaning.spx"),
        &PackageReportV2Options::default(),
    )
    .unwrap();
    let coordinate = Coordinate {
        package: "examples.meaning".to_owned(),
        version: "1.0.0".to_owned(),
    };
    let subject = package_lock_v2::create_subject(&coordinate, &report, &[], &[]).unwrap();
    let subject_path = root.join("stdout-failure-subject");
    let sink_path = root.join("readonly-stdout");
    std::fs::write(&subject_path, subject).unwrap();
    std::fs::write(&sink_path, b"frozen").unwrap();
    let sink = std::fs::File::open(&sink_path).unwrap();
    let output = command()
        .arg(&subject_path)
        .arg("--require")
        .arg("examples.meaning:=1.0.0")
        .arg("--target")
        .arg("native64")
        .stdout(Stdio::from(sink))
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout bytes: {}; stderr: {}",
        output.stdout.len(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("SPX-I215"));
    assert_eq!(std::fs::read(&sink_path).unwrap(), b"frozen");
    std::fs::remove_file(subject_path).unwrap();
    std::fs::remove_file(sink_path).unwrap();
}

#[test]
fn grouped_grammar_rejects_before_opening_any_subject() {
    let root = TempDir::new("package-resolver-cli");
    let absent = root.join("absent");
    for arguments in [
        vec![absent.display().to_string()],
        vec![
            absent.display().to_string(),
            "--target".into(),
            "native64".into(),
        ],
        vec![
            absent.display().to_string(),
            "--require".into(),
            "example.package:=1.0.0".into(),
            "--target".into(),
            "native64".into(),
            "--target".into(),
            "native64".into(),
        ],
        vec![
            absent.display().to_string(),
            "--require".into(),
            "example.package:=1.0.0".into(),
            "--target".into(),
            "native64".into(),
            "--max-bytes".into(),
            "4096".into(),
            "--allow-capability".into(),
            "late".into(),
        ],
        vec![
            absent.display().to_string(),
            "--require".into(),
            "example.package:=1.0.0".into(),
            "--target".into(),
            "native64".into(),
            "--unknown".into(),
        ],
        vec![
            absent.display().to_string(),
            "--require".into(),
            "example.package:=1.0.0".into(),
            "--target".into(),
            "native64".into(),
            "--require".into(),
            "later.package:=1.0.0".into(),
        ],
        vec![
            absent.display().to_string(),
            "--require".into(),
            "example.package:=1.0.0".into(),
            "--target".into(),
            "native64".into(),
            "--max-bytes".into(),
            "4096".into(),
            "--max-bytes".into(),
            "4096".into(),
        ],
    ] {
        let output = command().args(arguments).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("SPX-I215"));
    }

    let output = minimally_shaped(std::path::Path::new("@subjects.rsp"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("SPX-I215"));
}

#[test]
fn exact_group_cardinalities_are_enforced_before_open() {
    let root = TempDir::new("package-resolver-cli");
    let absent = root.join("cardinality-absent");
    let mut four = vec![absent.display().to_string()];
    for index in 0..4 {
        four.extend(["--require".into(), format!("package{index}:=1.0.0")]);
    }
    four.extend(["--target".into(), "native64".into()]);
    let output = command().args(&four).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("SPX-I215"));

    let mut five = vec![absent.display().to_string()];
    for index in 0..5 {
        five.extend(["--require".into(), format!("package{index}:=1.0.0")]);
    }
    five.extend(["--target".into(), "native64".into()]);
    let output = command().args(&five).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("SPX-I215"));

    for count in [256usize, 257] {
        let mut arguments = vec![
            absent.display().to_string(),
            "--require".into(),
            "example.package:=1.0.0".into(),
            "--target".into(),
            "native64".into(),
        ];
        for index in 0..count {
            arguments.extend(["--allow-capability".into(), format!("capability{index:03}")]);
        }
        let output = command().args(arguments).output().unwrap();
        assert_eq!(output.status.code(), Some(if count == 256 { 1 } else { 2 }));
        assert_eq!(
            String::from_utf8_lossy(&output.stderr).contains("SPX-I215"),
            count == 256
        );
    }
}

#[test]
fn malformed_ranges_targets_names_and_order_reject_before_open() {
    let root = TempDir::new("package-resolver-cli");
    let absent = root.join("grammar-absent");
    for (requirement, target) in [
        ("bad:name:=1.0.0", "native64"),
        ("example.package:1.0.0", "native64"),
        ("example.package:^0.0.4294967295", "native64"),
        ("example.package:=01.0.0", "native64"),
        ("example.package:=1.0.0", "unknown"),
    ] {
        let output = command()
            .arg(&absent)
            .arg("--require")
            .arg(requirement)
            .arg("--target")
            .arg(target)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(!String::from_utf8_lossy(&output.stderr).contains("SPX-I215"));
    }
}

#[test]
fn non_regular_and_invalid_utf8_inputs_fail_with_io_diagnostic() {
    let root = TempDir::new("package-resolver-cli");
    let directory = root.join("directory");
    std::fs::create_dir(&directory).unwrap();
    let output = minimally_shaped(&directory).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("SPX-I215"));
    std::fs::remove_dir(&directory).unwrap();

    let invalid = root.join("invalid-utf8");
    std::fs::write(&invalid, [0xff]).unwrap();
    let output = minimally_shaped(&invalid).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("SPX-PR501"));
    std::fs::remove_file(invalid).unwrap();
}

#[test]
fn declared_per_file_and_cumulative_bounds_reject_before_reads() {
    let root = TempDir::new("package-resolver-cli");
    const MAX_SUBJECT_BYTES: u64 = 17 * 1024 * 1024;
    let oversized = root.join("oversized");
    std::fs::File::create(&oversized)
        .unwrap()
        .set_len(MAX_SUBJECT_BYTES + 1)
        .unwrap();
    let output = minimally_shaped(&oversized).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("SPX-PR505"));
    std::fs::remove_file(oversized).unwrap();

    let paths = (0..8)
        .map(|index| {
            let path = root.join(format!("cumulative-{index}"));
            std::fs::File::create(&path)
                .unwrap()
                .set_len(MAX_SUBJECT_BYTES)
                .unwrap();
            path
        })
        .collect::<Vec<_>>();
    let output = command()
        .args(&paths)
        .arg("--require")
        .arg("example.package:=1.0.0")
        .arg("--target")
        .arg("native64")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("SPX-PR505"));
    for path in paths {
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn exact_per_file_and_cumulative_read_bounds_reach_content_validation() {
    let root = TempDir::new("package-resolver-cli");
    const MAX_SUBJECT_BYTES: u64 = 17 * 1024 * 1024;
    const CUMULATIVE_PART_BYTES: u64 = 16 * 1024 * 1024;
    let exact = root.join("exact-per-file");
    std::fs::File::create(&exact)
        .unwrap()
        .set_len(MAX_SUBJECT_BYTES)
        .unwrap();
    let output = minimally_shaped(&exact).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("SPX-PR505"));
    std::fs::remove_file(exact).unwrap();

    let paths = (0..8)
        .map(|index| {
            let path = root.join(format!("exact-cumulative-{index}"));
            std::fs::File::create(&path)
                .unwrap()
                .set_len(CUMULATIVE_PART_BYTES)
                .unwrap();
            path
        })
        .collect::<Vec<_>>();
    let output = command()
        .args(&paths)
        .arg("--require")
        .arg("example.package:=1.0.0")
        .arg("--target")
        .arg("native64")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("SPX-PR505"));
    for path in paths {
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn symlink_leaf_fails_closed() {
    let root = TempDir::new("package-resolver-cli");
    use std::os::unix::fs::symlink;

    let source = root.join("source");
    let alias = root.join("alias");
    std::fs::write(&source, b"{}").unwrap();
    symlink(&source, &alias).unwrap();
    let output = minimally_shaped(&alias).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("SPX-I215"));
    std::fs::remove_file(&alias).unwrap();

    std::fs::remove_file(source).unwrap();
}

#[test]
fn same_file_aliases_fail_closed() {
    let root = TempDir::new("package-resolver-cli");
    let source = root.join("hardlink-source");
    let alias = root.join("hardlink-alias");
    std::fs::write(&source, b"{}").unwrap();
    std::fs::hard_link(&source, &alias).unwrap();
    let output = command()
        .arg(&source)
        .arg(&alias)
        .arg("--require")
        .arg("example.package:=1.0.0")
        .arg("--target")
        .arg("native64")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("SPX-I215"));
    std::fs::remove_file(source).unwrap();
    std::fs::remove_file(alias).unwrap();
}

#[test]
fn zero_and_sixty_five_subjects_are_usage_failures() {
    let output = command()
        .arg("--require")
        .arg("example.package:=1.0.0")
        .arg("--target")
        .arg("native64")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));

    let arguments = (0..65)
        .map(|index| format!("missing-{index}"))
        .chain([
            "--require".to_owned(),
            "example.package:=1.0.0".to_owned(),
            "--target".to_owned(),
            "native64".to_owned(),
        ])
        .collect::<Vec<_>>();
    let output = command().args(arguments).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
}
