# Matched proof obligations v1

This first part of #3995 compares three
versions of the existing matched [`square.spx`](../square.spx) and
[`square.ail`](../square.ail) record program. Both inputs contain the same
bounded signed-integer square and the same precondition. Only the guarantee
changes. The runner constructs private copies and refuses changed fixture anchors.

| Case | Guarantee | Expected body result |
| --- | --- | --- |
| exact | result equals the square | proved |
| false | result is positive | refuted at zero |
| weak | result is nonnegative | proved, though it permits other results |

The SEMAPRAX record uniqueness check separately asks whether the exact and weak
guarantees determine a single result. It checks alternatives against the graph;
this is not an AILANG uniqueness measurement. A false SEMAPRAX contract is
accepted as a refutation only with an interpreter trace of the failing ensures.
AILANG counterexamples are reported without runtime replay and should not be
treated as checked witnesses. The control alters the proved body and requires a
fresh replayed refutation. It also checks exact receipt replay and refusal of
the original receipt after a contract or body edit.

The denominator is three paired authored function cases, with one contracted
function in each. It is not a count of internal solver queries. AILANG must
report one result for the selected function; a partial inventory is marked
incomplete. SEMAPRAX must report exactly the contracted function and exclude
only `app.main`, with no unproved template rows. Incomplete and unexpected
outcomes cannot become proof claims. A mismatch with an expected outcome is
recorded rather than silently counted as success.

## Local results

The [macOS arm64 sample](macos-arm64.json) covered three paired obligations.
Each row reports one process per tool in milliseconds and its leader's
kernel peak RSS in MiB. The SEMAPRAX development binary predates the
queued-request fix in the proof worker. All three invocations were fresh.

| Guarantee | SEMAPRAX | AILANG 1.10.0 | SEMAPRAX ms / MiB | AILANG ms / MiB |
| --- | --- | --- | ---: | ---: |
| Exact | Proved, unique | Verified | 568.8 / 375.4 | 59.3 / 35.5 |
| False | Refuted and replayed | Counterexample | 580.5 / 375.3 | 47.5 / 40.4 |
| Weak | Proved, ambiguous | Verified | 442.9 / 374.9 | 51.9 / 36.4 |

Both tools matched all three expected outcomes. SEMAPRAX accepted the
unchanged receipt and refused it after either a contract or body change.
AILANG was faster on all three observations. Build profiles, solver versions
and witness replay differ. The wrapper denied network access for AILANG.
The runner records its temporary-module warning only when the entire
diagnostic matches the generated path. Additional diagnostics make the
observation incomplete. The other categories in #3995 remain open.

## Run

Provision AILANG v1.10.0, a local `z3` on `PATH`, the SEMAPRAX compiler, and a
Python with the verifier's `z3-solver` dependency. Use absolute tool paths, an
empty scratch directory on the external SSD and a disposable, offline sandbox.
The runner itself does not enforce a network boundary. Run the lightweight
report-boundary checks separately, then the live comparison:

```sh
TMPDIR="$SSD_TMP" "$PYTHON" -I -B \
  benchmarks/cross-language-v1/ailang/proof-obligations-v1/test_compare.py

"$PYTHON" -I -B benchmarks/cross-language-v1/ailang/proof-obligations-v1/compare.py \
  --compiler "$SPX" --ailang "$AILANG" --python "$PYTHON" \
  --scratch "$EMPTY_SSD_DIR" --timeout 120 > "$SSD_TMP/proof-obligations.json"
```

The JSON has `authority: none`, fixture and executable digests, exact SEMAPRAX
tool inventories, the reported AILANG version and the hash and reported version
of `z3` found on `PATH`. That PATH identity does not prove which solver AILANG
actually loaded. The two toolchains can use different Z3 versions and their
reported numeric models are retained. The compiler source revision is not
inferred from its binary hash.

Each external check has a wall deadline and a four MiB bound per captured
stream. The SEMAPRAX solver also applies its own documented per-query time and
resource limits. Timings include process startup. Peak RSS includes a sampled
process-tree peak and the leader's kernel high-water mark; sampling can miss
short-lived children, and neither value is a hard memory cap. A timeout or
output-limit refusal is incomplete. One run is not a stable performance
comparison. Retain the output and toolchain provisioning separately.

## Outstanding scope

No results have been produced here. Matched variants, UTF-8, nested calls,
recursion, collections, generic instances, overflow and other failure paths,
and application-derived obligations remain to be added and measured. AILANG
counterexample replay, partial-helper-coverage hostile controls, a bounded-proof
and assumed-helper classification, and closure of any reproduced SEMAPRAX gaps
remain open. The weak guarantee illustrates an underspecified result; a proved
implementation alone does not show that the contract is unique. Nothing here
establishes a language-level winner or supports closing #3995.
