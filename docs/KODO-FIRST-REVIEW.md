# What SEMAPRAX can learn from Kōdo

Status: Comparative review.

Audience: compiler and developer tooling contributors.

20 December 2026 · [Follow-up native execution](KODO-SECOND-REVIEW.md) · [Source snapshot](https://github.com/rfunix/kodo/tree/a39961b478b0b7999ef19307e6844f2fc1f9c81a) · [Scalar fixtures and replay](../benchmarks/cross-language-v1/kodo/README.md) · [Review tool](../scripts/graph_review/README.md)

Kōdo makes review part of the programming loop. Authors state intent and
confidence, the compiler propagates those claims through calls, and editors
and agents can ask for missing contracts. The most useful idea for SEMAPRAX
is to show *why* a dependency deserves attention while the agent is editing.
A compact response must still let a second agent reproduce the evidence.

This review inspected the compiler, runtime interfaces, tools, benchmarks
and tests at `a39961b`. The discussion inventory contained 13 issues and
47 pull requests. Three issues were open and no PR was open at inspection.
The execution evidence below comes from SEMAPRAX. Kōdo sources and task
specifications were read from pinned Git objects. We did not build Kōdo,
measure its speed, call an LLM or run a head-to-head agent trial.

## The review loop

| Design question | What Kōdo does | SEMAPRAX decision |
| --- | --- | --- |
| Which dependency deserves review? | [Confidence propagation](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_types/src/confidence.rs#L33-L83) takes a minimum across calls. A missing annotation defaults to 1.0 and revisiting a cycle uses the declared value. | Show each reachable function once with its shortest static witness, direct calls, declared effects and actual clause counts. Zero contracts stays visible. Equal-length paths break ties by ID. |
| Who vouched for a change? | [PR #59](https://github.com/rfunix/kodo/pull/59) adds reviewer lists. [PR #60](https://github.com/rfunix/kodo/pull/60) fixes loading trust-only manifests. The [loader](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/manifest.rs#L98-L112) returns defaults on missing or malformed input. Names alone cannot authenticate a person. | Keep identity policy outside the packet. Bind source bytes, compiler bytes, graph bytes, semantic revision and requested root. Replay from the caller's live inputs and compare exact bytes. A match grants no approval. |
| What survives a handoff? | Kōdo's [certificate](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/certificate.rs#L15-L81) carries source, binary and certificate hashes alongside contract and confidence metadata. [Issue #35](https://github.com/rfunix/kodo/issues/35) explores agent-to-agent transport. | The brief commits to a complete review. Receivers select the compiler and root themselves. No commands, paths or reviewer claims are accepted from the packet. The digest covers the checker executable, not a generated application binary. |
| Where should an agent add a contract? | [MCP annotation](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_mcp/src/tools.rs#L531-L689) flags parameter divisors and indices. The [AI filter](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/ai_annotate.rs#L60-L109) filters text patterns and marks suggestions unverified. | Report direct i64 parameter divisors by expression and binding ID in bodies without preconditions. A guarded branch can still appear. A precondition may be unrelated. No edit is proposed, and no absence of findings proves safety. |
| Can a declared predicate be useless? | The [ordinary SMT path](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_contracts/src/lib.rs#L496-L517) dispatches on clause kind. The [solver](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_contracts/src/smt.rs#L253-L306) distinguishes standalone validity from verification with hypotheses. | Flag literal false admissions, true no-ops and restrictive false postconditions. Keep phase, ordinal and expression ID. Leave compound predicates unexamined. [SMT discharge](SMT-DISCHARGE-V1.md) remains separate. |

For a concrete example, `examples/effects.spx` reaches `clock.logical_tick`
from `app.main`. Both declare `clock.read`. The callee's postcondition
is a comparison. The reviewer identifies that clause as unexamined, with
no assertion that the clock runs or the postcondition holds. To reproduce
this result, use the [three review commands](../scripts/graph_review/README.md).
Only standalone module graphs v10 and v15 are accepted.

## Execution evidence

The [vericoding runner](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/run.sh#L33-L67)
builds each solution, runs it and checks output. Passing this path does not
by itself demonstrate a proof for every input. The separate
[general runner](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/run.sh#L40-L73)
can count a successful check followed by a failed build as a compile-only
pass. Keep those evidence classes separate.

Our corpus covers the first ten scalar tasks out of twenty. It leaves out
the ten list, search and sorting tasks. The interpreter matched
[24 prompt calls and 31 additional cases](../benchmarks/cross-language-v1/kodo/local-check.json).
Formatting, graph versions, stable algorithm IDs and the presence of the
requested clause phases were checked first. All
[16 invalid calls](../benchmarks/cross-language-v1/kodo/local-refusals.json)
produced the exact precondition status with empty stdout. A parse error or
an unrelated arithmetic failure would fail this check. These are local,
single-host samples with the [documented domain restrictions](../benchmarks/cross-language-v1/kodo/README.md).

### A counterexample missed by the supplied examples

The [integer square-root solution](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v010.ko)
checks non-negativity. For positive 24, starting at 12 and taking ten
integer Newton steps gives 5. The sequence reaches 4, then oscillates
between 4 and 5. At 1,000,000 it still gives 1,033 after ten steps.
Both results satisfy the sign check. These are [arithmetic simulations](../benchmarks/cross-language-v1/kodo/test_floor.py)
of the pinned recurrence, independent of Kōdo code generation.

The [SEMAPRAX port](../benchmarks/cross-language-v1/kodo/v010.spx) continues
decreasing while the estimate is above the floor. For result `r` and
nonnegative input `n` it checks `r == 0 || r <= n / r` and
`n / (r + 1) < r + 1`. The first disjunction avoids division by zero.
An earlier bound on `r` keeps the successor representable. Neither check
squares a value near the signed limit. Sixteen square-root inputs matched
Python's integer oracle, including `i64::MAX`. Replacing the result at
24 with 0, 3, 5 or the largest i64 caused the specific postcondition failure.
This distinguishes a meaningful check from a correct-looking example.

### Copy semantics under optimization

[Kōdo #56](https://github.com/rfunix/kodo/issues/56) led to
[PR #58](https://github.com/rfunix/kodo/pull/58), which checks the number
of definitions of both sides before propagating a copy. We transferred
the observable invariant into the existing [parity harness](../tests/interpreter_v1/copy_records.rs).
After a copy of 8 followed by source reassignment to 4, the encoded pair
must be 84. The five cases also cover bool, call results, mutation of the
destination and a repeated conditional copy. Interpreter, native C11
compiled with Clang O0 and O2, and Core Wasm executed these cases with
backend availability required. This coverage is separate from the
interpreter-only vericoding run. No production machine-code theorem follows.

## What actually costs fewer tokens

Kōdo's [measurement script](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/benchmarks/measure.py#L124-L145)
can approximate tokens when a tokenizer is unavailable. Our [measurement](../benchmarks/cross-language-v1/kodo/measure.py)
requires tiktoken 0.12.0 and two pinned local vocabularies. Each item
includes its final newline. The [receipt](../benchmarks/cross-language-v1/kodo/local-tokens.json)
contains exact bytes, hashes, per-task counts and compiler identity.

| Ten tasks combined | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Kōdo complete files | 4,908 | 1,461 | 1,451 |
| SEMAPRAX complete files | 2,978 | 1,143 | 1,143 |
| Kōdo algorithms | 2,193 | 658 | 658 |
| SEMAPRAX algorithms with persistent IDs | 2,239 | 857 | 857 |
| SEMAPRAX graphs | 236,247 | 64,491 | 66,118 |
| Full reviews | 9,377 | 3,451 | 3,538 |
| Named briefs | 3,993 | 1,397 | 1,425 |
| Packed briefs | 1,703 | 989 | 972 |
| Packed briefs plus one format key | 1,948 | 1,058 | 1,041 |

The complete-file advantage is sensitive to the harness. Kōdo includes
metadata and multiple print calls. SEMAPRAX returns a single value and
the host changes the entrypoint. Excluding those wrappers reverses the
ranking. On o200k_base, SEMAPRAX used fewer algorithm tokens only for GCD,
tied on clamp and used more for eight tasks. Iterative control flow,
persistent IDs and additional bounds all contribute to the measured text.
Shorter examples alone would conceal that cost.

For triage, the packed brief preserved both reachable functions per task
with zero omissions. The largest used 175 bytes. It preserves the same
facts as the named brief, omitting source and individual expression details.
The format key costs 69 tokens once. If every task starts a fresh context,
ten keys raise packed totals to 1,679 and 1,662. In that setting, start
with source for these tiny programs. These counts exclude model requests,
agent reasoning, retries and tool startup. They measure payload cost only.

## Compiler and ecosystem tradeoffs

**Editor feedback.** Kōdo already has [language-server publishing](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/lib.rs#L85-L94)
and [SARIF output](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/sarif.rs#L135-L231).
The former passes no document version on this path. The latter counts
Unicode scalars, clamps out-of-range offsets and includes suggestions in
the fixes array. A supplementary character takes two UTF-16 code units.
The [new example](../examples/diagnostic_sarif.rs) indexes one checked
snapshot, declares UTF-16, binds raw source SHA-256 and refuses split
scalars or CRLF interiors. Advice stays separate from executable fixes.
Run `cargo run --locked --example diagnostic_sarif -- examples/calculator.spx`.
This is opt-in, single-file tooling. It adds no LSP or installed CLI mode.

**Authoring and repairs.** [Kōdo's resolver](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_resolver/src/lib.rs#L62-L155)
dispatches registered intent names and keys. [Issue #41](https://github.com/rfunix/kodo/issues/41)
proposes plugin strategies, and [#57](https://github.com/rfunix/kodo/issues/57)
asks for agent skills. A closed strategy list makes the input contract
discoverable. SEMAPRAX already provides [scaffold descriptors](PROJECT-SCAFFOLD-V5.md),
[compiler-checked guidance](AGENT-QUICK-REFERENCE.md), [fix plans](INSTALLED-FIX-PLAN-V1.md)
and [persistent MCP](PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md). An agent should
inspect the descriptor and preview changes before granting write authority.
Kōdo's [annotation workflow](https://github.com/rfunix/kodo/pull/44) is more
direct than launching our external reviewer. The reviewer has no model,
plugin loader, automatic repair or MCP registration.

**Backends, ownership and concurrency.** Kōdo's [feature inventory](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/README.md#L208-L245)
describes Cranelift, optional LLVM, ownership modes, reference counting,
channels, green threads and shrinking tests. [PR #54](https://github.com/rfunix/kodo/pull/54)
illustrates a backend catching up with a library feature. SEMAPRAX's
[completion matrix](COMPLETION-MATRIX.md) separates admission from execution.
The relevant tests for extending coverage are the same evaluation order,
diagnostic, selected failure, cleanup sequence and published result on each
claimed backend. Scalar copy parity does not measure asynchronous scheduling,
physical resource settlement or library breadth.

**Dependencies.** Kōdo's [dependency resolver](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/dep_resolver.rs#L33-L90)
uses a Git URL and tag to find cached clones and records a resolved commit.
This is convenient for acquisition. SEMAPRAX's [declared local closure](PROJECT-DEPENDENCIES-V1.md)
puts acquisition outside checking. For this comparison the benchmark reads
objects at an explicit commit with Git replacements disabled. There is no
build-time upstream fetch. An offline verifier still depends on a trusted
compiler and local object store.

## Branch evidence and limits

| OPT issues | Focused evidence |
| --- | --- |
| [#1138](https://github.com/wavect/semaprax/issues/1138) | Four SARIF example tests. Checked emitted documents against [SARIF 2.1.0 JSON Schema](https://json.schemastore.org/sarif-2.1.0.json) for clean code, SPX-P105 and SPX-B147. |
| [#1139](https://github.com/wavect/semaprax/issues/1139) | Four tests under `interpreter_v1`, filter `copy_records::`, with `SEMAPRAX_REQUIRE_INTERPRETER_BACKEND_PARITY=1`. |
| [#1140](https://github.com/wavect/semaprax/issues/1140), [#1141](https://github.com/wavect/semaprax/issues/1141), [#1142](https://github.com/wavect/semaprax/issues/1142), [#1143](https://github.com/wavect/semaprax/issues/1143), [#1146](https://github.com/wavect/semaprax/issues/1146), [#1149](https://github.com/wavect/semaprax/issues/1149) | Fourteen review tests, including fresh replay, changed bytes, cycles, shortest paths, escaping and byte boundaries. |
| [#1144](https://github.com/wavect/semaprax/issues/1144), [#1145](https://github.com/wavect/semaprax/issues/1145), [#1147](https://github.com/wavect/semaprax/issues/1147), [#1148](https://github.com/wavect/semaprax/issues/1148) | Positive and refusal receipts, four focused tests, independent arithmetic oracle and two offline tokenizer counts. |

All evidence is local. No full gate, hosted qualification, public release,
production backend proof or comparative Kōdo execution is claimed.
