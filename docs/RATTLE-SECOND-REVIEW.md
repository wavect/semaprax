# Second Rattle review, 19 December 2026

Status: branch experiment record. Results apply only to the cases described here.

Audience: contributors, tool authors and reviewers.

**Make the next correct edit cheaper while keeping its evidence inspectable.**
On the 100-law trace, sending the changed proof details can cost more than
asking for everything again. An agent deciding *where* to work needs verdicts
first. An agent deciding *how* to fix a law needs the relevant assumptions,
the exact failed obligation and sometimes a concrete input. This review
separates those operations.

The [upstream main commit][up] was still the 17 December initial release,
with no GitHub releases or tags at review time. The changes since the
[first review](RATTLE-OPT-V1.md) are new evidence, public feedback and
SEMAPRAX experiments. Reports in upstream issues are hypotheses unless
independently checked. We inspected source and documentation. No Rattle
binary, matched model trial or cross-language benchmark ran in this review.

## Where Rattle sets a high bar

The [guide][guide] separates implementation, specification, proof and reusable
lemmas. Its Rust-like ownership model can be familiar to an author while AnTT
expresses promises that ordinary types cannot capture. The [threat model][trust]
spells out which inputs, tools and assumptions carry that assurance. A covered
verified executable has a stated theorem about behavior under the modeled
machine and environment. Termination has additional conditions. Resource
exhaustion can still abort a run.

The [backend][backend] documents different specialization budgets and fallback
generators sharing an ABI. A proved whole-program build and an unproved
development build answer different questions. This matters when comparing
latency. A faster build with a different assurance scope tells a reviewer
little about the cost of the same assurance. SEMAPRAX's
[scalar Wasm replay](../proofs/shifted-wasm/README.md) checks one exact payload
against a model. General source-to-executable refinement remains a substantial
gap. Keep executable, interpreter, solver, proof kernel and simulator
observations distinct in every report.

## Six changes with executable checks

| Question and evidence | Decision on this branch | Limit |
| --- | --- | --- |
| [#1023](https://github.com/wavect/semaprax/issues/1023) How much proof state must the client receive? AnTT separates [display budgets from goal records][report]. | Compare both complete status encodings, include deletions, and choose the shorter byte string. Reconstruct every tuple before accepting a token count. | A tuple omits detailed reasons. Fetch the expansion or detailed change page before diagnosing the cause. |
| [#1024](https://github.com/wavect/semaprax/issues/1024) Can a proof survive [context loss][context] and still reveal [late bindings][tail]? | A restart rechecks the pinned postcondition. A separate local consent switch permits checked model pages. Installed Z3 produced a 13-binding counterexample recovered in pages of 5, 5 and 3. Repair invalidated the old checkpoint. | No saved proof authority. Restart pays for verification and reconstructs just one snapshot. The evaluator's full-envelope limit still applies. |
| [#1025](https://github.com/wavect/semaprax/issues/1025) What happens on a long Unicode line? [AnTT conversion][positions] scans a prefix and [several handlers][server] build fresh indices. | Borrow one document and binary-search lines and 64-scalar checkpoints. Compare 8,192 round trips on 32,768 bytes against independent prefix counting. Vector capacity used 4,192 bytes on Linux. | Additional memory grows with lines and checkpoints. Reject split scalars, surrogate interiors and CRLF interiors. This measures bounded work, with no editor latency or speedup claim from [the community report][editor]. |
| [#1026](https://github.com/wavect/semaprax/issues/1026) Does a [reviewed contract][spec] mention its result? | Resolve place roots to the graph's result identity. Show typed inputs, effects, guards, exits and result indices. Separate missing exits from result-independent ones and warn on direct reflexive comparisons. | A reference alone says nothing about strength. A constant function may be correctly specified without an explicit relation to its inputs. |
| [#1027](https://github.com/wavect/semaprax/issues/1027) Can grouping silently change behavior? Rattle has a [grammar agreement proof][syntax], [reported surprises][parse] and a [proposed fix][fix]. | Use hand-derived outcomes before and after canonical formatting. Four pairs agree structurally and eight differ. Seven refusals repeat exactly. All 24 wrong expectations fail, including competing precondition and division failures. | A finite independent oracle can expose shared mistakes. It cannot prove grammar agreement. |
| [#1028](https://github.com/wavect/semaprax/issues/1028) Do different paths, source layout and actual behavior affect the same artifact? See [consumer concerns][repro] and [layout questions][layout]. | Build from separate roots and compare the entire executable and Wasm module. Independently check interpreter, native and Wasm outcomes. Record setup and repeat in reversed order. | One arm64 Mac, one compiler binary and one scalar workload. Process times include launch. No optimization ranking follows. |

### What the token saving buys

The [complete recount](../benchmarks/cross-language-v1/repair_context/README.md#complete-compact-verdicts-1023)
includes requests and responses for five edits per density and three selected
expansions. All routes start from the same held base. The previous report
also gives response-only counts, which use a different denominator.

| o200k tokens | Fresh summaries | Detailed changes | Compact verdicts | Saved vs fresh |
| --- | ---: | ---: | ---: | ---: |
| 1 affected law | 31,311 | 3,532 | 3,092 | 90.1% |
| 50 affected laws | 32,031 | 27,048 | 12,078 | 62.3% |
| 100 affected laws | 32,777 | 52,784 | 21,286 | 35.1% |

The compact view cost less at all six tested densities under both pinned
tokenizers. At full density four replies replaced the map. One edit left
the verdicts unchanged. The win combines dropping unneeded fields with
adaptive delivery. The experiment does not isolate a causal saving from
switching encodings alone. Byte selection also cannot guarantee the fewest
tokens for every tokenizer.

The [single-declaration review](../benchmarks/cross-language-v1/repair_context/contract-focus.json)
cost 125 cl100k or 127 o200k tokens for a five-function source costing 153.
Full docs cost 617 or 624, and the graph cost 7,522 or 7,737. These are
reply sizes only. The host still computes both projections. Choose source
when implementation detail matters. Prefer the compact view when deciding
which clause to inspect. Measure successful repairs per total input and
output token before changing a default.

### Why checking bytes and behavior separately matters

The [build experiment](../benchmarks/cross-language-v1/repair_context/build-roots.json)
returned 124 for 3x+1 at 41 and 125 for 3x+2. Both expressions failed at
the same precondition for -1. Moving the build or changing whitespace,
comments and redundant grouping preserved both artifacts. The arithmetic
change affected both successful artifacts. On the failing input, the
native binaries were identical while the Wasm modules differed. Thus a
matching executable hash can coexist with a different source contract,
and a different hash can coexist with the same observed outcome. Bind
receipts to the source, specification and tools as well as the artifact.

## Maturity decisions beyond these six issues

- **Authoring and proof search.** Preserve separately readable obligations
  and explicit assumptions. The first round's [search trial](../proofs/rattle-list/comparison.json)
  used fewer supplied steps at a higher kernel cost. Retain the manual path.
  Keep [independent specification examples](../benchmarks/cross-language-v1/contract_review/README.md)
  because even a fully proved weak conservation law can admit a no-op.
- **Incrementality and trust.** The [upstream audit][trust] identifies stale
  caches, edits during checking and misleading contracts. Bind reuse to the
  checked callee, assumptions and version. Keep [opaque caller reuse](MODULAR-PROOF-TASK-CACHE-V1.md#experimental-opaque-caller-reuse)
  conditional on fresh callee success. Read-only diagnostics never publish.
- **Ownership and resources.** Rattle's [borrow checker][borrow] first tries
  conservative flow and follows difficult loans more precisely. That suggests
  measuring how often the expensive path is needed. Its [backend stack notes][stack]
  also show why counting allocations alone is inadequate. The SEMAPRAX
  [list trial](../proofs/rattle-list/README.md) saved cons operations while
  losing one depth slot. Retain explicit stack, fuel and cleanup checks.
- **Effects, FFI and portability.** Rattle lists uniform effects, cross-language
  assurance, targets and liveness as [open questions][questions]. Keep
  [SEMAPRAX boundary review](../benchmarks/cross-language-v1/boundary_review/README.md)
  per entry and target. Show each foreign assumption, capability, refusal
  and observed cleanup separately. A tested wrapper cannot turn a foreign
  contract into a proved implementation. Neither a timing sample nor a
  scheduler model establishes liveness or constant-time execution.
- **Debugging and distribution.** Rattle's [seeded MIR interpreter][interpreter]
  provides a useful reproducible fault trace with explicit trust limits.
  Measure the [existing runtime localization question](https://github.com/wavect/semaprax/issues/732)
  before extending diagnostics. A [checker availability report][checker] and
  [community package manager announcement][packages] make independent installation
  and version pinning worth testing separately. Keep the existing consumer
  replay, exact tool digests and offline dependency controls.
- **Comparative claim.** Run the [paired tasks](../benchmarks/cross-language-v1/rattle/README.md)
  with matching assurance criteria, models, budgets and hidden tests before
  attributing language-level advantages. Log errors, retries and time to
  the first accepted result. A cheaper failed repair is still a failure.

## Evidence boundary

The [focused Linux run](https://github.com/wavect/semaprax/actions/runs/50532483531)
built the host and passed eight selected tests on `ebb984da7`. The
[transport contract](LAW-SET-V1.md#experimental-verdicts-restart-and-witness-pages)
describes the handles. The [local scripts](../benchmarks/cross-language-v1/repair_context/README.md)
record observations from a prebuilt SEMAPRAX 0.11.0 executable identified
by SHA-256. Its embedded commit was unavailable. No full gate ran. These
experiments leave public support and release status unchanged.

[context]: https://github.com/anthropics/rattle/issues/31
[tail]: https://github.com/anthropics/rattle/issues/161
[editor]: https://github.com/anthropics/rattle/issues/164
[spec]: https://github.com/anthropics/rattle/issues/24
[parse]: https://github.com/anthropics/rattle/issues/53
[fix]: https://github.com/anthropics/rattle/pull/233
[repro]: https://github.com/anthropics/rattle/issues/13
[layout]: https://github.com/anthropics/rattle/issues/112
[checker]: https://github.com/anthropics/rattle/issues/181
[packages]: https://github.com/anthropics/rattle/issues/240
[up]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/README.md
[guide]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/GUIDE.md
[trust]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md
[backend]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/README.md
[stack]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/README.md#stack
[questions]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/README.md#open-questions
[interpreter]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/interpreter/README.md
[syntax]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/syntax/README.md
[borrow]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/borrowck/README.md
[report]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-elab/src/report.rs#L29-L51
[positions]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-lsp/src/position.rs#L16-L78
[server]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-lsp/src/server.rs#L426-L551
