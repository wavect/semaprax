# AILANG XXXI | Go regular expressions in the schema engine

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

On 21 December 2026 the new optional SEMAPRAX profile matched AILANG on
17 shared documents using eight schemas, then on 640 documents using one
repeated schema. The installed SEMAPRAX workflow was faster in both local
comparisons. It needs a separately installed engine and pattern tool.

## What the upstream implementation actually caches

[AILANG's schema code](https://github.com/sunholo-data/ailang/blob/5fade6d04ff42a0e2058635d2369507913cd11bf/std/jsonschema.ail)
calls the regex compiler when checking a schema and again when matching.
The [previous comparison](AILANG-THIRTIETH-REVIEW.md) left open whether
that repeats compilation. [The builtin](https://github.com/sunholo-data/ailang/blob/5fade6d04ff42a0e2058635d2369507913cd11bf/internal/builtins/regex.go#L36-L62)
answers the question. A mutex protects a process-wide map from pattern text
to the compiled expression or its error. The inspected cache has no eviction
step. Repeated calls reuse the result. Those semantics informed our separate
reuse experiment.

The [standard library](https://github.com/sunholo-data/ailang/blob/5fade6d04ff42a0e2058635d2369507913cd11bf/std/regex.ail)
also offers general-purpose replacement and capture operations. Our work
targets boolean schema matching. AILANG can take a decoded schema directly
in a language function. SEMAPRAX still needs a host to admit it.

## Portability choices

The [v7 profile](../scripts/json_schema/RE2.md) uses Go's
[standard parser and instruction compiler](https://pkg.go.dev/regexp/syntax)
at the host boundary. The optional helper converts the instruction graph to
a bounded deterministic automaton. It handles assertions before consuming
a scalar and again at end of input. The start instruction joins the active
instructions at each boundary, allowing unanchored search. A match that
already succeeded survives any remaining input.

- Matching executes in [SEMAPRAX](../scripts/json_schema/runtime.spx).
  The host and the engine check the row directory, complete scalar ranges
  and destination identifiers. Direct row lookup and binary search let a
  decoded scalar choose an edge without scanning all preceding states.
- The [host](../scripts/json_schema/re2_compiler.py) retains up to 256
  distinct successful tables during one invocation. A schema refusal ends
  the session. A second invocation must authenticate its own tool.
- A caller chooses the dialect explicitly. For example, Go's unflagged
  dot accepts a carriage return. The default dialect excludes it. Go
  Unicode folding accepts the Kelvin sign for case-insensitive K, while
  word boundaries classify the original scalar using ASCII rules. We
  tested both a sign surrounded by spaces or punctuation and one between
  ASCII letters.
- Both profiles bind the exact schema, data plan, validation engine and
  support sources. The additional executable digest participates in v7
  bindings even for schemas without patterns. Offline replay can reconstruct
  the table with the pinned helper and original request. The caller must
  trust the helper. A digest and structural checks cannot prove its semantics.

## Where the evidence applies

| Check | Result | Scope |
| --- | ---: | --- |
| [Go differential tests](../scripts/json_schema/re2/compile_test.go) | 13,248 comparisons matched | 46 expressions and 288 subjects each, including generated strings, simple folding, empty matches and long repeats. A separate Go decoder checks table structure. |
| [Pinned RE2 search fixtures](../benchmarks/cross-language-v1/ailang/schema-paired/re2-search.json) | 1,808 matched, 80 rejected by both | 552 distinct expressions and 1,888 input pairs through the real native SEMAPRAX engine and the Go search oracle |
| [JSON Schema replay](../benchmarks/cross-language-v1/ailang/schema-paired/re2-build.json) | 354 of 354 in each profile | Identical per-group validity and diagnostic words. The two profiles use the same selected cases. |
| [Closed backend cases](../scripts/json_schema/verify_runtime.py) | 13 cases on each of three routes | Four original, four annotation and five advanced pattern cases on the interpreter, native C and Core Wasm |

Go's [fixture runner](https://github.com/golang/go/blob/go1.26.12/src/regexp/exec_test.go)
distinguishes full and partial matches. We checked the partial search
verdict. The 80 rejected pairs use `\C`, a byte escape unsupported by
Go's regular expression language. They are reported separately from the
1,808 executions. The oracle also checks the recorded fixture expectation.
There were no disagreements for the admitted pairs. The pinned sample
does not exercise the entire language. Valid expressions can exceed the
256-byte input limit, the work budget or the 65,535-byte total plan limit.
Go with its own matching engine can accept expressions above those limits.

## Installed workflow timings

We used the merged [v1.3.0 preparation source](https://github.com/sunholo-data/ailang/pull/2866)
with the [v1.2.0 CLI](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0).
Both the CLI and the new helper used Go 1.26.12. The upstream module bytes
matched the earlier pin. The probe changes the module declaration, adds
the decoder import and appends the checked driver. Its AILANG output
contains verdicts and ordered instance paths and keywords. SEMAPRAX
receives base64-framed JSON and returns expanded NDJSON or session arrays.
These differences and startup costs are included in the observed workflows.

[Local samples](../benchmarks/cross-language-v1/ailang/schema-paired/re2-comparison.json)
are three fresh processes per cell on one Apple silicon Mac, serially run
under macOS sandbox-exec. The SEMAPRAX profile additionally grants read
access to the selected helper. Each process includes schema preparation.
All reported times are median milliseconds.

| Workload | AILANG default | AILANG strict bytecode | SEMAPRAX ordinary | SEMAPRAX prepared |
| --- | ---: | ---: | ---: | ---: |
| 17 documents, eight schemas | 240.4 | 243.0 | 105.0 | — |
| 128 frames of five task identifiers | 285.4 | 241.2 | 191.7 | 193.0 |

Both SEMAPRAX sessions reused the pattern. Their 1.3 ms difference on
the repeated workload is small relative to the sample. The prepared
protocol's benefit here was transfer size. The [four earlier workloads](../benchmarks/cross-language-v1/ailang/schema-paired/re2-baseline.json)
also passed on this engine with the default dialect.

The [installation record](../benchmarks/cross-language-v1/ailang/schema-paired/re2-build.json)
shows 8.97 seconds for the SEMAPRAX engine with an existing emitter and
compiler. The Go helper took 3.43 seconds with a fresh Go build cache
and 0.55 seconds with a populated one. Both yielded the same executable
digest. These one-time costs exceed the individual benchmark runs. The
prebuilt SEMAPRAX 0.11.0 CLI reported an unknown commit. This is local
evidence for the recorded tools and cases. General backend correctness,
hosted execution and other platforms remain unverified.

### Response and session token counts

For the 17-document request, the `o200k_base` tokenizer counted 548 request
tokens, 462 expanded response tokens and 136 compact response tokens.
The compact response saved **70.6%** of reply tokens, or **32.3%**
including the request. Replay reproduced the exact expanded bytes using
the retained request, source helpers and pinned compiler.

For the repeated workload, an ordinary request cost 155 tokens per frame
and a prepared frame cost 136. Setup cost 63 tokens and the ready response
43. Charging both to preparation gives a saving of 2,326 tokens over 128
frames. The per-document reports were identical. Counts assume preinstalled
tools and pins and compare SEMAPRAX formats only.

[Reproduce these checks](../benchmarks/cross-language-v1/ailang/schema-paired/README.md#go-pattern-profile).
Issues #2627–#2632 cover construction, execution, pinning and replay.
Issues #2633–#2638 cover paired runs, backend cases, documentation,
differential checks and reuse. No full quality gate ran.
