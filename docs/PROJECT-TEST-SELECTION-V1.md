# Discover and run named project tests

Status: Experimental command reference.

Audience: developers and agents selecting interpreter tests from a checked project.

Use `--list` to discover cases without running them. Use `--case` once for
each exact stable ID you want to run. Choose `--json` or `--lines`.
Use `--summary` for counts after execution.
The ordinary [whole-suite command](PROJECT-TEST-CASES-V1.md) still runs
the test module's `main` and all named cases.

## Try it

In a scratch copy of the [calculator project](../examples/calculator-project/semaprax.toml),
add this declaration to `src/tests.spx`.

```spx
@id("calculator.tests.sum")
fn test_sum() -> i64
{
    if add(1, 2) == 3 { 0 } else { 1 }
}
```

From that copy, ask for a compact inventory and pin the next request to
its revision. These examples use `jq` for JSON extraction.

```sh
inventory=$(semaprax test --list --json --brief)
revision=$(printf '%s\n' "$inventory" | jq -er .project_revision)
semaprax test --case calculator.tests.sum --if-revision "$revision" --json
```

A successful selection means only that every requested case returned
zero. Even selecting every named case leaves the suite's `main` out of
the scheduled roots. A selected function can still call another function
through the normal program call graph.

## How selection works

The compiler admits and authenticates a complete [manifest project](PROJECT-MANIFEST-V1.md).
It discovers functions declared in the manifest's test module, with a
`test_` prefix, no parameters, an `i64` return and an explicit `@id`.
The ordinary case selector owns the rule. A list includes skipped
`test_` functions with the first reason for their exclusion. An empty
inventory is a valid discovery result. Every [law](FILE-LAWS-V1.md) of the
Project's own sources is a case too, in the test module or elsewhere.
Listing uses no evaluation fuel and does not guarantee that each discovered closure fits the interpreter
profile.

For execution, pass up to 64 distinct `--case` options. Each ID must
occupy 1 through 128 bytes and match an eligible case exactly. Display
names, substrings and the suite entry do not select tests. All requested
IDs are checked before the first case runs. The compiler runs the selected
roots in stable identity order, independent of argument order. It retains
the existing profile checks, fresh per-case step allowance, normalized
failure status and [contract failure details](PROJECT-TEST-CASES-V1.md).

Project paths, including `--manifest-path`, work as for ordinary tests.
The only explicit target accepted is `--target interpreter`. The
[native test profiles](PROJECT-NATIVE-TEST-V1.md) have separate runtime
boundaries. Optional `--if-revision` accepts a `sha256:` prefix and 64
lowercase hex digits from a previous project result. A different project
revision prevents execution. The CLI holds the project inputs until the
final recheck and publishes no selection report on detected drift.

## Full report

The deterministic `semaprax.project-test-selection.v1` document has
`project_revision`, `module`, the test entry ID in `main`, and the number
of eligible cases in `available`. It always has `suite_executed: false`.

| Field | List | Selected run |
| --- | --- | --- |
| `mode` | `list` | `selected` |
| `cases` | Ordered `stable_id` and `name` rows; a law adds `kind` | Same case rows as the ordinary execution report, with fuel and outcome; a law has `kind` and `outcome` |
| `skipped` | Ineligible names and reasons | Absent |
| `selected` | Zero | Number of evaluated roots |
| `passed` | JSON null | Boolean for the selected roots |

The final member `payload_digest` binds the preceding JSON object with its
closing brace, excluding the terminal LF. Compute SHA-256 over the UTF-8
domain `semaprax.project-test-selection.payload.v1` followed by one NUL
byte, the payload byte length as a little-endian u64, then the payload
bytes. The standalone whole-suite envelope verifier rejects this schema.

## Compact report

Add `--brief` to obtain `semaprax.project-test-selection-brief.v1`.
The revision, mode, counts, suite flag, pass value and exit code stay
the same. `cases` becomes an ordered array of exact IDs. Listing reports
a count in `skipped`. Execution reports a `failures` array with zero-based
`index` into `cases` and `kind`. A nonzero return carries its decimal
`value`. A language failure carries `domain_id`, `code` and the contract
`phase` when available. Fuel and call depth have their own kinds. A failed
law has the kind `law_failed` and a `reason`.

`evidence` is the SHA-256 digest of the complete full report **including**
its final LF, with the `sha256:` prefix. To inspect details, rerun with
the same inputs, revision and limits, omit `--brief` and compare the
fresh full bytes to this digest. A rerun repeats execution. Neither
digest carries authority.

## One line per case

Use `semaprax test --list --lines` for one stable ID per line in sorted
order. An empty inventory produces no bytes. For a known case, use
`semaprax test --case calculator.tests.sum --lines`. An optional
`--if-revision` still checks the project before any selected case runs.

Each run prints `PASS <id>` for a zero return or `FAIL <id> <reason>`.
The reason is `returned <value>`, a contract phase, `language_failure <code>`,
`fuel_exhausted` or `call_depth_exceeded`; for a law it is the text that
`semaprax test` prints, with the counterexample. Each line ends with LF.
A selection error writes a diagnostic to stderr with no case lines.
Check the exit status even when stdout is empty.

This mode omits revisions, evidence digests, skipped declarations,
fuel counts and clause details. Use JSON for an audit or to obtain a
revision. Combining `--lines` with `--json` or `--brief` is a usage error.

## Compact law decisions

Run `semaprax test --case calculator.add.commutes --decisions` for one
verdict per selected ID. The same flag works with `--affected-by`. Ordinary
cases keep their `PASS` and `FAIL` lines. A law prints `PROVED`, `UNDECIDED`,
`REFUTED` or `NOT_EVALUATED` followed by its stable ID. A failed law also
prints its reason on that line. A proof covers returning inputs under the
[law decision rules](FILE-LAWS-V1.md#decisions). A passing sample alone
remains undecided. The flag changes neither exit status nor evaluation.

This mode uses the complete selection's byte limit and stable ordering. It
cannot be combined with discovery or another output mode. Where reachability
requires the whole suite, the command still reports the fallback on stderr
and prints the whole suite's ordinary decisions.

At `057a62a95`, the two-law fixture in
[`laws_are_listed_selected_and_followed_like_cases`](../tests/project/developer_loop/affected.rs)
selected `--case aff.tests.keeps --case aff.add.commutes`. Both runs exited
1 and reported the same ordered IDs, proof and counterexample. Counts
include the final newline on stdout, using `tiktoken` 0.14.0 with
`o200k_base`.

| Output | UTF-8 bytes | Tokens |
| --- | ---: | ---: |
| `--json` | 685 | 229 |
| `--decisions` | 108 | 36 |

The shorter format omits the revision, payload digest and sample counts.
These savings describe this pair of laws. A long counterexample takes
space in both formats.

## Bounds and diagnostics

`--max-steps` has a default of 10,000,000 and a range of
1 through 160,000,000 per case. `--max-bytes` defaults to 65,536 and
ranges from 2,048 through 16,777,216. Full report construction is
bounded for every output mode. The budget counts intermediate JSON
strings as well as the final envelope, so the serialized length alone
is a lower bound. Oversized results fail without truncation.

| Exit | Meaning |
| --- | --- |
| 0 | Listed successfully or every selected root returned zero |
| 1 | Selected test failure, or a diagnostic instead of a report |
| 2 | Invalid usage, including duplicate or excessive selectors and incompatible modes |

`SPX-F117` identifies stale revisions and unknown or ineligible IDs.
`SPX-F104` reports a byte budget refusal. Existing admission, drift,
interpreter and profile diagnostics remain in force. See the
[focused command tests](../tests/project/developer_loop/selection.rs)
for exact response and refusal examples.

## Summary counts

Use `semaprax test --summary` for one suite line including the main root,
named roots and skipped test-shaped helpers. A project with only a passing
main prints `suite 1 passed 0 failed 0 skipped`. Use `--case <stable-id>
--summary` for counts of selected roots only. A nonzero return, contract
failure or exhausted fuel counts as a failure and exits 1. Selected
summaries accept `--if-revision` and omit unrelated skipped helpers.
The full report remains available through JSON. Summary cannot be combined
with `--list`, `--json`, `--lines`, `--brief` or a native target.

## Run what a change can reach

```sh
semaprax test --affected-by calculator.add --summary
```

`--affected-by <stable-id>` (up to 64 times) runs the named cases and laws that can
reach any of the declarations. Reachability uses the call index of
`query --called-by` and impact over the linked test closure, and also follows
everything a function or type mentions: signature and value types, constants,
contracts, record invariants, function values and imports from other modules.
A field or case stands for its type; a type or interface includes its methods
and members.

Stderr says how many cases were left out. Stdout keeps the existing shapes:
`--lines` rows by default, `--summary`, or the `--json`
`semaprax.project-test-selection.v1` record. With no case to run, the record
has `selected` 0 and `passed` true.

The whole suite runs, with the ordinary `semaprax test` output, when cases
cannot stand for it: the suite `main` reaches a target without going through a
named case (including a module without cases), or the declaration kind is not
tracked, such as a protocol or implementation. An identity that no
declaration has is `SPX-F117` and names the nearest stable ID. The option does
not combine with `--case`, `--list`, `--lines`, `--brief`, `--coverage`,
`--fail-undecided` or a native target. The owning gate is `project::developer_loop::affected`.
