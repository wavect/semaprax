# Repair-context experiments (#1004)

Two opt-in, local, offline adapters over an explicitly named `semaprax`
executable. They make no provider or network access, edit no source, and add
no capability. Tokens are counted with local cached tiktoken
`cl100k_base`/`o200k_base`, pinned to the vocabulary fingerprints in
[`local-token-measurements.json`](../../compact-semantic-projection-v2/local-token-measurements.json).
Local counts are not billed usage.

[Checked direct-call repairs](CALL-REPAIRS.md) compares complete file and
editor exchanges for 1, 6 and 16 misspellings, with a second accounting
for files already held by the client.

## `request_select.py`: JSON or model-text by measured request tokens

For one selected view (`graph`, `context`, `task-context`), it runs
`compact … --encoding model-text`. It then runs the compiler's `--replay` of
that exact wire to obtain the selected JSON, and reruns the producer to refuse
any change to the source or revision. Both alternatives therefore share
profile, root, source revision, selection and omissions. The tool frames the
complete request (`json-string`, a JSON message with escaping, or `raw`)
including model-text decoding instructions, then counts it. Plain JSON wins
ties.

- `--encoding json|model-text` (default `json`) is preserved. A supplied request cap is enforced even for an explicit encoding. Only `auto` selects.
- An unknown tokenizer is refused. An unavailable or fingerprint-mismatched tokenizer, or input over `--scoring-max-bytes`, prefers JSON among safe fits with a `fallback_*` reason. Fit is then judged on the UTF-8 byte upper bound.
- `--max-request-tokens` refuses when no admitted choice fits. `--peer-accepts` admits only `json` and `model-text/2`. v1 `text` and `binary` are never sent.
- Cost diagnostics on stdout contain only counts, reason, profile, tokenizer identity and overhead (compiler phase seconds, scoring seconds, max RSS). They never contain source, root, revision or paths. Compiler children run with CPU and address-space rlimits (`RLIMIT_AS` is not enforced on macOS) and bounded output.

```sh
python3 benchmarks/cross-language-v1/repair_context/request_select.py select \
  --semaprax target/debug/semaprax --profile task-context \
  --input examples/banking_ledger.spx --selection ledger.apply \
  --encoding auto --tokenizer o200k_base --output /tmp/request.json
python3 benchmarks/cross-language-v1/repair_context/request_select.py replay-saved \
  --semaprax target/debug/semaprax > /tmp/selection-replay.json
```

`replay-saved` replays the six saved views on both tokenizers and both frames.
It reports whether live bytes still match the saved hashes, live and saved
payload counts, and whether the selected request is the cheapest. It exits 1
if it is not. That property holds by construction. The useful output is the
measured counts and overhead.

## `example_help.py`: one compiler-checked example per diagnostic

[`examples.json`](examples.json) holds seed candidates for the LogLens classes:
operand type `SPX-T208`, loan conflict `SPX-H006`, loop mutation `SPX-U101` and
string access `SPX-T263`. A `requires` law failure is a second domain. It matches the runtime contract status. **None is
qualified until `qualify` runs on the real compiler.**

- `qualify` rejects a fix that drops a `requires`/`ensures`/`invariant` line or adds a `permit`/`uses` line. Otherwise the `before` source must fail with exactly `expected_code` (`check --json`, or `run` for law entries). The `after` source must `check` clean and `run` with `after_run_exit` in the same profile and target. `help diagnostic <code>` is attempted with a code-list fallback. Selection replays the chosen example and checks the full saved row. The record binds compiler version, commit, executable hash and the `agent skill` digest. Statuses: `qualified`, `not_reproduced` (with the observed code), `needs_pinning`, `fix_rejected`, `fix_run_mismatch`, `fix_drops_law`, `fix_widens_authority`, `profile_unsupported_by_adapter`.
- `select` checks the caller's source and keeps the primary diagnostic verbatim (code, message, path, span, help). It joins the diagnostic on code, profile, target, stage and optional `--fact key=value`. Outcomes:
  - `example`: exactly one match, returned with a stable `help_id`.
  - `ambiguous`: at most three discriminating questions.
  - `no_compatible_example`: routes only.
  - `route_only`: the catalog or compiler changed since qualification.
  - `no_failure`: the source has no failure.

  `--seen-help-id` with `--seen-revision` equal to the current source hash suppresses an unchanged example. If the incremental example exceeds `--budget` (default 400) under either tokenizer, it is omitted with a reason.

```sh
python3 benchmarks/cross-language-v1/repair_context/example_help.py qualify \
  --semaprax target/debug/semaprax --output /tmp/qualification.json
python3 benchmarks/cross-language-v1/repair_context/example_help.py select \
  --semaprax target/debug/semaprax --qualification /tmp/qualification.json \
  --source path/to/failing.spx --profile source --target interpreter
```

## Tests and limits

```sh
python3 -m unittest discover -s benchmarks/cross-language-v1/repair_context -v
```

Tests use `fixtures/fake_semaprax.py`, a static stand-in that proves nothing
about the real compiler, together with the real pinned tokenizers. Tests that
need the tokenizers are skipped if the assets are not cached.

Limits:

- Only single-file `source` profile examples are qualified. Project profiles get routes only.
- Facts are caller-supplied. They are not derived from compiler type or ownership output.
- The selector is an external adapter, not wired into the compiler's request builder or `workspace/compact-projection`.
- The local trial below covers only constrained repair choices. Defaults are unchanged.

## Local qualification

The [six live replays](local-selection.json) cover 24 combinations of view,
frame and tokenizer. Three views favored ordinary JSON and three favored
model-text in each pairing. Only the banking ledger graph still matched the
historical bytes in both formats. The selector used freshly replayed bytes for
every comparison. These six inputs are a qualification set, not a held-out
repair trial. The local suite also covers a multilingual and escaping fixture,
peer incompatibility, and a hard token cap on explicit requests.

## Scoring budget

The local request builder scores both alternatives in one offline worker
with an eight-second CPU limit, twelve-second wall deadline and 512 MiB
sampled RSS ceiling. Linux also applies an address-space limit. On macOS
the resident limit is sampled, so transient peaks can exceed it. Requests
over 16 MiB per alternative skip scoring. A worker refusal discards all
partial scores. Only an admitted representation that fits the conservative
byte bound can be returned when a token limit was supplied.

The saved replay cross-checks each worker result with a separate in-process
count. Median worker time was 316 ms across 24 choices, maximum 470 ms.
Peak RSS was 162840576 bytes in the replay parent and 118013952 bytes for
the largest child, measured separately. Startup and loading the pinned
vocabulary are included in each worker time. Avoid repeated selection on
a latency-sensitive path until the cost of retaining a worker is measured.

## Held-out repair choices

[Raw responses scored by task](local-repairs.json) retain the single-letter
choices or null for any invalid response. We froze five new tasks, a shuffle
seed and a one-attempt limit in 456f5c2c9. Preflight corrected the interpreter
oracle to require the exact output followed by the printed zero result and a
newline. All 20 reviewed options were checked before calling the model. Only
one per task passed. No generated code ran. The tasks cover integer widths,
mutation, a live loan, stdout conversion and a failed precondition. The same
compiler, installed skill digest and source profile apply to every arm.

| Guidance | Accepted / requests | Invalid | Repeated error | Total input | Total output |
| --- | ---: | ---: | ---: | ---: | ---: |
| short | 0 / 5 | 5 | 0 | 1315 | 37 |
| topic | 1 / 5 | 3 | 1 | 1945 | 25 |
| example | 0 / 5 | 5 | 0 | 2400 | 37 |

Only topic lookup has a defined cost per accepted fix (1945 input and 25
output tokens as reported by Ollama). No extra lookups were allowed. No
examples were omitted at the ordinary budget. Five incompatible targets
received no examples and five one-token budgets suppressed all examples.
The high invalid count under the eight-token answer cap makes the result
inconclusive. Keep short help as the default. The experiment says nothing
about unrestricted repairs, other models or the cost of a Project repair.

Run `python3 repair_trial.py --compiler /absolute/path/to/semaprax` with
the pinned tokenizer assets for preflight. Pass `--execute-local` only with
the pinned qwen2.5:0.5b digest installed on an idle local Ollama server.
The client has no model download path. The sampled local process group and
Ollama peak was 1,148,144 KiB with zero swap.

## Authenticated proof-goal changes

The [Linux replay](https://github.com/wavect/semaprax/actions/runs/50528997501)
ran three guarded proof tests and four strict comparison tests, and compiled
the opt-in NDJSON host. It captured 30 edits on a real 100-law calculator
Project. The [compressed raw trace](fixtures/strict-law-trace.log.gz)
holds exact library replies. The [counts](law-tokens.json) include requests,
replies and expansion calls under both pinned tiktoken 0.12.0 vocabularies.

Each trace begins with the same held all-passing inventory. The helper is
edited to introduce a forbidden dependency, edited again while it remains
broken, repaired, broken, then repaired. Between 1 and 100 rules depend on
that edge. The ordinary client reads two 50-row summary pages each time.
The delta client reads every changed page. Both expand the same affected
law on each of the three failed edits. Both reconstruct the same 100
satisfaction decisions at every step. Two of five edits restore full
acceptance per trace. These are scripted repairs. No model chose the edits.

| Affected laws | cl100k full / delta replies | o200k full / delta replies | o200k full / delta incl. requests |
| ---: | ---: | ---: | ---: |
| 1 | 31453 / 2820 | 30510 / 2838 | 31311 / 3532 |
| 2 | 31424 / 3297 | 30474 / 3303 | 31275 / 4020 |
| 10 | 31579 / 7207 | 30629 / 7200 | 31430 / 7906 |
| 25 | 31805 / 14444 | 30855 / 14363 | 31656 / 15070 |
| 50 | 32190 / 26546 | 31230 / 26353 | 32031 / 27048 |
| 100 | 32929 / 52007 | 31976 / 51677 | 32777 / 52784 |

Both tokenizers exceeded 50% reply savings through 25 affected laws in
the measured set. At 50 the delta still saved tokens. At 100 it cost
57.94% on cl100k and 61.61% on o200k extra relative to sending summaries. The
crossover lies between those sampled densities. Do not select deltas
automatically. Request counts use compact NDJSON models of the corresponding
library calls, including both handles on every delta request. The comparison
starts after authenticated capture in both arms. It excludes host setup,
capture, provider framing and any internal solver work. Each view retains
the full strict verdict even if a failure is on a different page.

From this directory use an isolated scratch directory and the offline
tokenizer cache. The test invocation below is optional for regeneration.

```sh
gzip -dc fixtures/strict-law-trace.log.gz > "$TMPDIR/strict-trace.log"
python3 law_trace.py "$TMPDIR/strict-trace.log" > "$TMPDIR/strict-recount.json"
cmp law-tokens.json "$TMPDIR/strict-recount.json"
SEMAPRAX_PRINT_DELTA_TRACE=1 cargo test --offline --locked -p semaprax --test workspace strict_delta_five_edit_trace -- --ignored --nocapture --test-threads=1
```

### Review one result constraint (#1026)

From this directory, supply an absolute compiler path and the SHA-256 of
the exact source bytes held by the reviewer, including the `sha256:` prefix.

```sh
python3 contract_focus.py --semaprax "$SPX" module.spx --id example.shift \
    --expected-sha256 "$EXPECTED" --max-bytes 4096
COUNT_FOCUS=1 python3 test_contract_focus.py
```

The opt-in tool uses the checked doc v1 and graph v10 projections of the same
temporary copy, requires matching revisions, and rechecks the input. It accepts
one persistent function with i64 or bool parameters and return. The 1 MiB source
cap, 16 MiB projection limit and 256–65536 byte response cap fail closed. The
result indices are zero-based. Guards are caller obligations. An exit predicate
can omit the result, mention it vacuously, or constrain it only on a few paths.
The tool detects direct reflexive comparisons and makes no general strength,
execution or proof judgment. Bodies stay out of the response.

[Local counts](contract-focus.json) cover only the returned bytes for the
five-function fixture, without prompt or transport. The host still reads two
whole projections. Both tokenizers use the pins in common.py. On smaller files,
reading source may be cheaper.

### Grammar decisions (#1027)

Run `python3 grammar_edges.py --semaprax "$SPX"` for the
[finite corpus](grammar-edges.json). Twelve pairs cover grouped and
ungrouped arithmetic, lazy evaluation, branch boundaries, comments and
quoted delimiters. Every operand spelling has a hand-derived result or
first failure. Reformat twice and require identical canonical bytes after
the second pass, identical checked graph values and identical execution.
Compare whole node arrays within each pair. Reject one deliberately wrong
expectation for every spelling. Seven malformed or mistyped inputs must
repeat their exact JSON diagnostic, including the expected stable code.
This probes the interpreter and shared frontend. It cannot establish
agreement for every grammar production or every backend.

### Whole artifacts and behavior (#1028)

`python3 build_roots.py --semaprax "$SPX" --node "$(command -v node)"`
uses a local compiler, clang and Node. [Observed output](build-roots.json)
records tool hashes, build time, first process time and ten successful
process samples per spelling and lane in alternating forward and reverse
order. A process observation includes host launch, file access and capture.
The first observation does not imply cold filesystem caches. Do not rank
backends by these times. The closed Wasm runner is used only for the small,
non-overflowing arithmetic and the explicit precondition failure.

The second directory changes the absolute input and output paths. The
layout case adds a comment, line breaks and redundant parentheses. The
control changes both the implementation and contract from 3x+1 to 3x+2.
All three lanes returned 124 or 125 as appropriate, and rejected -1 at the
first guard. A null expected value denotes this checked rejection. The
interpreter identifies contract status 1, the native program exits 70
and names the failing guard, and the Wasm host observes contract code 1.

On this arm64 Mac, both whole artifacts were identical across directories
and layout. The successful control changed both. On the failing input, the
two native executables for the original and the control were identical
and the Wasm bytes differed. Execution stops before the changed arithmetic.
Never identify a specification by executable hash alone. There is no
cross-host reproducibility or compiler correctness conclusion from this run.
Unexpected failures or unsupported imports stop the script without a report.

### Complete compact verdicts (#1023)

The [hosted replay](https://github.com/wavect/semaprax/actions/runs/50532483531)
emitted 30 exact replies from the library under
`SEMAPRAX_PRINT_UPDATE_TRACE=1`. The manual workflow emits the compressed
lines as `UPDATE_B64`. Decode the concatenated base64 payload into
`fixtures/strict-update.log.gz`. The earlier detailed trace supplies matching
ordinary views, old deltas and expansions. The recount rejects handle, policy,
revision, order, count and verdict drift. It reconstructs the original
inventory from the verified return to baseline at edit five, then applies
each patch or replacement and compares all 100 tuples with fresh summaries.
These architecture laws have no installed attempt, so the fourth tuple
element is null. Run `python3 test_update_trace.py` for hostile controls
and `python3 update_trace.py` with the two cached tokenizers for the
[totals and direction breakdown](update-tokens.json).

Each cell includes framed requests, replies and three selected expansions
over five edits. The base is already held, so initial capture and tool
setup are excluded. The test uses synthetic requests for the library
methods, with the same compact framing as the prior comparison. A detailed
delta carries reasons and semantic change kinds, which cost more. The
compact map suffices for tracking status and choosing what to open.

| Affected laws | cl100k ordinary | Detailed | Compact | o200k ordinary | Detailed | Compact |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 32244 | 3511 | 3075 | 31311 | 3532 | 3092 |
| 2 | 32215 | 4011 | 3277 | 31275 | 4020 | 3282 |
| 10 | 32370 | 7903 | 4761 | 31430 | 7906 | 4756 |
| 25 | 32596 | 15151 | 7611 | 31656 | 15070 | 7526 |
| 50 | 32981 | 27241 | 12271 | 32031 | 27048 | 12078 |
| 100 | 33720 | 53106 | 21671 | 32777 | 52784 | 21286 |

All four dense status transitions selected replacement. The fifth dense
observation, an edit with no verdict change, used a patch. The other
25 observations also used patches. Selection minimizes complete response
bytes between two compact forms. It does not optimize the tokenizer or
prove a model will finish a repair in fewer turns.

### Per-density cost comparison (#1033)

Run `python3 law_cost.py` with the same cached tokenizers as the recount.
Run `python3 test_law_cost.py` for arithmetic and corrupt-input controls.
Both compressed fixture streams are pinned by the SHA-256 of their decoded
bytes. The report requires the complete existing measurement file to match
a fresh recount. Every route is compared on the same recorded workloads.

For a positive increase d on baseline b, flag the cell if both
`d * 10000 >= b * basis_points` and `d >= minimum`. The defaults are 1,000
basis points (10%), 100 tokens or one call. Adjust with `--basis-points`,
`--min-tokens` and `--min-calls`. From zero, any positive increase meeting
the absolute floor qualifies. An unchanged value never qualifies. All
arithmetic is integer. One test exercises 11,000 to 12,100 with a 1,000-unit
floor. Tests include adjacent values and magnitudes above float precision.

[Observed report](law-cost.json) compares two tokenizers, six edit densities
and four measures per route pair. Total o200k work decreased from 190,480
tokens for ordinary summaries to 110,360 for the detailed delta, yet at
100 affected laws the latter regressed on sent, received and combined
tokens under both encodings. Compact updates totaled 52,020 o200k tokens.
Neither comparison of compact updates triggered a threshold. A call count
measures transport, not kernel or solver work. Each density has five edits.
No production frequency distribution is assumed. The tool exits 0 for a
valid report, including an inspect decision, and 2 for invalid input.
It confers no release authority.

### Formatter edit costs (#1030)

Run `python3 formatter_cost.py --semaprax "$SPX"` with the branch CLI and
both cached tokenizers. The script generates six cases in a temporary
directory and verifies their canonical input using the compiler. For
each drifted source it checks read-only behavior, both source hashes, byte
boundaries, unchanged surrounding text and the independently reconstructed
result or explicit omission. Run `python3 test_formatter_cost.py` for
bad pins, invalid offsets, corrupt payloads, and 4096/4097-byte controls.

The [local response counts](formatter-cost.json) use a narrower setup.
Canonical text came from the same existing 0.11.0 compiler identified in
[the contract review](contract-focus.json). A standalone Rust harness
compiled the branch's `src/cli/fmt/preview.rs` with its exact digest and
line-number helpers. Two passes gave identical outputs. This isolates
the encoder from CLI dispatch. A [separate Linux run](https://github.com/wavect/semaprax/actions/runs/50535837823)
then reproduced every recorded source, canonical and reply digest with the
live CLI. Append `--verify-bytes` to repeat that check without a tokenizer.
This does not measure end-to-end CLI runtime.
All paths are `demo.spx`. The cost of the request, process and retries is
excluded. Compare the complete canonical source with the complete JSON reply.

| Helpers | Whole o200k | One local edit | Edits at both ends |
| ---: | ---: | ---: | ---: |
| 1 | 58 | 145 | 213 |
| 16 | 568 | 148 | 826 |
| 128 | 4376 | 157 | Omitted, 161 tokens of metadata |

Five usable edits reconstructed exactly. The last row's scattered edit
exceeded the cap. A client must obtain the omitted content through another
route. For tiny files and distant changes, the full text can be cheaper.

### Distant formatter edits (#1036)

Run `python3 edits_cost.py --semaprax "$SPX"` on the same six workloads.
The compiler checks canonical source first. Each read-only response must
repeat byte for byte and reconstruct the exact canonical file. The
[observations](edits-cost.json) use the helper count and edit pattern as
keys into [the original trial](formatter-cost.json). Each response is
counted with both pinned vocabularies, including its terminating newline.

`--capture` skips tokenization and emits only validated synthetic responses,
each prefixed with `EDITS_TRACE `. Strip this prefix to obtain one JSON
string per line. `python3 edits_cost.py --trace edits-trace.jsonl` recounts
the [captured replies](edits-trace.jsonl) without executing the compiler.
The trace reader checks the digest fields against the original trial.
Only the live run checks the actual input, replay and read-only behavior.
Run `python3 -m unittest test_edits_cost` for negative controls.

### Variant execution (#1037)

`python3 variant_cases.py --semaprax "$SPX"` requires Clang and Node with
`--disable-wasm-trap-handler`. It reuses the restricted Core Wasm runner
and checks ordinary native process results. The aggregate Wasm selector
for a false precondition is 9. The scalar replay's raw code 1 would give
the wrong expectation here. The [release results](variant-linux.json) and
[branch results](variant-branch-linux.json) identify the exact tools. Hashes identify each run's artifacts, with no
requirement that executables from different toolchains match. See the
[fourth review](../../../docs/RATTLE-FOURTH-REVIEW.md) for expectations,
negative controls and scope.

### Project inventories and Unicode spellings (#1040–#1042)

Run `python3 -m unittest test_batch_replay` for refusal controls, then
`python3 batch_cost.py --semaprax "$SPX"` to regenerate the
[Project response measurements](batch-cost.json) with cached tokenizers.
The comparison uses identical synthetic files under two roots with
one or all files changed. The Linux trial used `--scratch /tmp/opt-project`
in an isolated temporary filesystem. This option creates a new directory
and retains the fixtures. It refuses to reuse an existing directory.
Without it, the tool uses a fresh temporary directory and removes it
afterward. The old response contains absolute paths, so counts and hashes
of that response vary if the path changes. The [consumer](batch_replay.py) accepts the
client's exact manifest, ordered sources and response bytes. It does no
filesystem selection and returns no partial reconstruction. Only the
compiler supplies the reference formatted bytes. The [wire contract](../../../docs/CANONICAL-COMMENTS-V1.md#project-batch-preview)
defines the inventory and the client obligations.

Run `python3 scalar_spellings.py --semaprax "$SPX"` for the separate
[character replay](scalar-spellings.json). This requires Clang and Node
with inline Wasm bounds checks. Both the raw and escaped forms execute
before formatting. The [fifth review](../../../docs/RATTLE-FIFTH-REVIEW.md)
records the observations and their limits.

### Diagnostic retrieval

From this directory, point `SPX` at the branch compiler and run these
focused checks individually.

```sh
python3 -m unittest test_diagnostic_cost
python3 diagnostic_cost.py --semaprax "$SPX" --verify-bytes
python3 diagnostic_cost.py --semaprax "$SPX"
```

The last command needs the two cached, pinned tokenizers described above.
It regenerates the [trial](diagnostic-cost.json) with local compiler
identity. The file argument is always `many.spx` inside a fresh directory.
The reader compares [check pages](../../../docs/DIAGNOSTIC-WRITER-V1.md#single-source-check-pages)
with the unfiltered diagnostic stream and separately verifies the footer,
digest and process status. It also walks the repeated code across page
boundaries and asks for an absent code on verified and malformed input.

Each metric counts complete stdout responses including LF, tokenized
independently per call. `first` counts only the first page. `complete`
walks until `next` is null. `selected` assumes the caller knows the late
code. `discovery_then_selected` charges a first page and a fresh selection,
even when the first response already contained the answer. These are
alternative reads of the same file. Calls exclude the reference and
validation probes. Input prompts, process overhead, latency, model quality
and billing are outside the measurement.

### Project target decisions

From this directory use the standalone CLI and run each check separately.

```sh
python3 -m unittest test_target_cost
python3 target_cost.py --semaprax "$SPX" --verify-bytes
python3 target_cost.py --semaprax "$SPX"
```

The last command needs both pinned tokenizer caches. The [reader](target_cost.py)
copies three calculator sources into a fresh root and writes one of four
canonical manifests at a time. It validates [matrix decisions](../../../docs/PACKAGE-MANIFEST-V1.md#read-only-target-query)
against the ordinary checked revision and an independent mapping for the
five public names. It verifies deterministic repeated responses and exact
input preservation. One inventory, each focused call and all five individual
calls are counted separately. Refusals include their decision rows. The
ordinary check and extra validation calls are excluded from the scenarios.
Each stdout response is tokenized with its own framing and final LF.
The [recorded observations](target-cost.json) include executable and
tokenizer identities. No tool startup, request prompt, latency, billing or
actual artifact builds are included in these counts.

### Postfix compiler and trace costs

Start with the [checked walkthrough](../../../proofs/postfix/README.md).
For the Linux measurements use a fresh temporary directory, the pinned
SEMAPRAX v0.10.1 executable, Node, Clang and Python with tiktoken 0.12.0
and both vocabularies cached. From the repository root, run one script at a time.

```sh
(
  set -eu
  demo=$(mktemp -d)
  trap 'rm -rf -- "$demo"' EXIT
  tools=benchmarks/cross-language-v1/repair_context
  python3 -B "$tools/postfix_grammar.py" --semaprax "$SPX" > "$demo/grammar.json"
  python3 -B "$tools/postfix_cost.py" --semaprax "$SPX" > "$demo/linux.json"
  python3 -B "$tools/postfix_evidence.py" "$demo/grammar.json" "$demo/linux.json"
)
```

The grammar check compares the actual translator with a separate evaluator
without running generated programs. The cost check executes only nine known
examples after structural validation. It records exact response sizes and
checks reconstruction before crediting compact delivery. The final script
compares reproducible fields with the two published Linux records. See the
[eighth review](../../../docs/RATTLE-EIGHTH-REVIEW.md) for the token counts
and the host-dependent fingerprints excluded from this comparison.
