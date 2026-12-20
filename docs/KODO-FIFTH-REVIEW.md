# Kōdo comparison on contract coverage, test domains and repeated inputs

Status: Comparative review.

Audience: compiler and developer tooling contributors.

20 December 2026 · [Kōdo source](https://github.com/rfunix/kodo/tree/a39961b478b0b7999ef19307e6844f2fc1f9c81a) · [Earlier matched execution](KODO-FOURTH-REVIEW.md) · [Draft PR](https://github.com/wavect/semaprax/pull/1022)

The upstream HEAD remained `a39961b`. Three open discussions covered
[agent skills](https://github.com/rfunix/kodo/issues/57),
[resolver extensibility](https://github.com/rfunix/kodo/issues/41) and
[agent handoff](https://github.com/rfunix/kodo/issues/35). There were no
open PRs at inspection. This pass tests choices a second agent faces when
reusing a result. Which functions did a green check cover? Can a failing
input be reconstructed? How many tokens does it take to send one more case?

## Contract presence has two independent dimensions

Kōdo's [audit command](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/misc.rs#L438-L550)
type-checks a module, gathers confidence and contract data and evaluates
policy. Its [presence rule](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/audit.rs#L355-L369)
accepts a precondition or a postcondition for each function. A successful
presence check can therefore include a function that promises nothing
about its return. A function outside the relevant call tree can also fail
a module-wide audit. Both behaviors are consistent with that rule.

The [five paired runs](../benchmarks/cross-language-v1/kodo/policy_comparison/local.json)
used a contracted entrypoint calling identity. We ran Kōdo's runtime-mode
audit with `contracts=all_present` and three SEMAPRAX rules rooted at
`app.main`. Each SEMAPRAX result was rechecked with a 512-byte display budget.

| Identity function or extra declaration | Kōdo all present | SEMAPRAX any | SEMAPRAX ensures | SEMAPRAX nonliteral ensures |
| --- | --- | --- | --- | --- |
| No contract | Fail | Fail | Fail | Fail |
| Only `requires x >= 0` | Pass | Pass | Fail | Fail |
| Only `ensures true` | Pass | Pass | Pass | Fail |
| `ensures result == x` | Pass | Pass | Pass | Pass |
| Same identity check plus unreachable bare function | Fail | Pass | Pass | Pass |

A release reviewer may want the module-wide scope. The reachable scope
answers a narrower question about one change. A nonliteral expression can
still be a tautology. No presence rule proves the contract. Kōdo's static
verification and reviewer policies were outside this experiment.

### How to review a change

[Run the coverage tool](../scripts/graph_review/README.md#contract-coverage)
with `--before old.spx` and the current source, choosing a persistent root.
Each version is compiled independently. A breadth-first traversal records
the shortest call path to every reachable function, using stable IDs to
break ties. The result distinguishes disappearing IDs, changed call paths,
changes in declared effects and different checked clauses even when their
counts are unchanged. Only the current source decides success. Losing
reachability alone does not prove a function was deleted.

The previous reviewer stopped at v10/v15. Nine collection fixtures emit
[v81](TYPED-VEC-CONSTRUCTORS-V1.md). The reviewer now follows their typed
constructor expressions, including a divisor inside a vector item. It
compares call edges to the checked expression trees and records recognized
builtins separately. A missing edge, unsupported vector expression or
unrecognized external target stops the review. This subset covers the
ten current collection ports, including the scalar control.

### What the agent pays to read the result

| Five stdout responses, final LF included | cl100k_base | o200k_base |
| --- | ---: | ---: |
| Kōdo audit JSON | 1,301 | 1,301 |
| SEMAPRAX any, full | 2,138 | 2,168 |
| SEMAPRAX any, brief | 458 | 460 |
| SEMAPRAX nonliteral ensures, full | 2,169 | 2,199 |
| SEMAPRAX nonliteral ensures, brief | 519 | 521 |

Full SEMAPRAX responses carry source, compiler, graph, clause and review
identities. Kōdo includes confidence and reviewer metadata. A brief response
preserves the policy, counts, ordered violation paths that fit and a digest
of the full receipt. It always says how many findings were omitted. The
brief view reduced the `any` response cost by about 79% on these fixtures.
The consumer needs the full receipt for exact replay. See the
[measurement procedure](../benchmarks/cross-language-v1/kodo/policy_comparison/README.md).

## Give a property an explicit input domain

[Kōdo's generator](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_runtime/src/prop_ops.rs#L31-L77)
accepts inclusive bounds, swaps reversed endpoints and uses entropy for
seed zero. SEMAPRAX now accepts `--range x=0..1000` in its single-function
witness example. Reversed bounds are refused. Seed zero stays deterministic.
Both endpoints are tried before generated samples. This helps exercise
narrow preconditions that would otherwise filter most full-width integers.

In the [new paired execution](../benchmarks/cross-language-v1/kodo/property_comparison/local-targeted.json),
both tools used seed 42, limit 16 and the same bounds. The correct identity
control passed. Kōdo printed 14 failed assertions for the broken identity
and exited 0. SEMAPRAX found `identity(1000) = 999` on its second attempt
and reduced it to `identity(101) = 100` using ten probes. Its strict exit
was 3. Changing the range invalidated replay. Equal bounds and seeds do
not produce identical draws across generators. These cases measure reporting
and reproduction, without estimating relative detection rates.

Two more controls test the [targeted witness](PROPERTY-WITNESS-V1.md#opt-in-targeted-witnesses).

- **Diverse tuples.** The original boundary prefix aligned two Boolean
  arguments. Product mode enumerates off-diagonal inputs too. Three of
  four combinations returned strict exit 4 even with no observed failure.
  Bounds and checked multiplication limit the domain. The product is
  decoded one tuple at a time.
- **Coupled reduction.** Under `a == b` and `a > 5`, starting at `(10,10)`
  left coordinate-wise reduction stuck. Moving equal arguments together
  reached `(6,6)` while keeping both arguments in range. The reducer checks
  the first violated clause and rejects nested runtime failures. A finite
  probe budget cannot guarantee a global minimum.

The extra modes emit a separate full JSON receipt. The previous stream
remains available. Brief JSON and JUnit currently accept the original
witness mode only. [Reproduction steps](../benchmarks/cross-language-v1/kodo/property_comparison/TARGETED.md)
describe the real compiler invocations.

## Repeated collection inputs

The earlier [native experiment](KODO-FOURTH-REVIEW.md) recorded each
complete program independently. We reconstructed the 40 SEMAPRAX and
40 Kōdo single-observation sources and checked their byte hashes against
those executed records. No native timing or fresh collection execution
is inferred here.

The [same encoder](../benchmarks/cross-language-v1/kodo/DRIVER-DELTA.md)
serves both languages. A batch can send one exact base plus a replacement
range for each variant, falling back to an entire row when shorter. A
sender can separately select between whole raw and delta packets after
counting both under the chosen pinned tokenizer. The receiver checks the
expected ordered case IDs, base, batch digest, byte boundaries, expansion
limits and canonical encoding. The digest cannot establish authorship.

| Request pattern with decoder description | SEMAPRAX cl100k / o200k | Kōdo cl100k / o200k |
| --- | ---: | ---: |
| 40 independent raw packets | 17,585 / 17,594 | 18,466 / 18,456 |
| 40 independent delta packets | 19,446 / 19,458 | 20,325 / 20,316 |
| 10 same-task raw batches | 10,778 / 10,809 | 11,673 / 11,684 |
| 10 same-task delta batches | 5,511 / 5,543 | 5,925 / 5,948 |
| Bubble sort delta batch alone | 699 / 704 | 684 / 687 |
| Sorted merge delta batch alone | 768 / 770 | 814 / 816 |

Each request pays for its decoder description, wire framing and final LF.
Both tokenizers selected raw for every individual program and delta for
every batch. SEMAPRAX saved 48.9% and 48.7% against its own raw batches.
Kōdo also benefits from sharing repeated source. Kōdo still uses fewer
tokens for bubble sort. SEMAPRAX's merge batch now costs less to transmit,
although the independent full-source comparison still favors Kōdo for
merge. [Per-request measurements](../benchmarks/cross-language-v1/kodo/local-delta.json)
also report already-known decoder costs. A receiver must understand the
codec. Token counts exclude model prompts and reasoning.

## Editor scope and verification

Kōdo's [document and workspace symbols](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/symbols.rs#L12-L105)
and [hover provider](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/lib.rs#L219-L266)
work through its language server. The SEMAPRAX VS Code extension now uses
checked query results for the current saved document. Symbols use exact
name-token spans. Hover shows the compiler signature and stable ID at the
declaration. It never guesses a reference from matching text. A Project
query filters out other files. The provider rechecks the current source
and suppresses cancelled and stale work. Other project files can still
change during compilation, and unsaved buffers and call-site hover remain
outside this feature.

| OPT issues | Evidence on this branch |
| --- | --- |
| [#1183](https://github.com/wavect/semaprax/issues/1183), [#1184](https://github.com/wavect/semaprax/issues/1184) | 56 Node checks and a [VS Code host test](../editors/vscode/test/extension-host/outline.js) for standalone and Project results, UTF-16, cancellation and delayed disk drift |
| [#1185](https://github.com/wavect/semaprax/issues/1185), [#1186](https://github.com/wavect/semaprax/issues/1186), [#1187](https://github.com/wavect/semaprax/issues/1187), [#1194](https://github.com/wavect/semaprax/issues/1194) | 21 property integration tests, four example tests, two consumer tests and two paired runs with the same baseline digest |
| [#1188](https://github.com/wavect/semaprax/issues/1188), [#1189](https://github.com/wavect/semaprax/issues/1189), [#1195](https://github.com/wavect/semaprax/issues/1195) | Four codec tests and 80 exact program reconstructions, including decoder overhead |
| [#1190](https://github.com/wavect/semaprax/issues/1190), [#1191](https://github.com/wavect/semaprax/issues/1191), [#1192](https://github.com/wavect/semaprax/issues/1192), [#1193](https://github.com/wavect/semaprax/issues/1193), [#1196](https://github.com/wavect/semaprax/issues/1196) | 21 graph review tests, five live Kōdo controls and 15 SEMAPRAX policy decisions with verified brief replay |

These are local focused checks on macOS. The full gate was excluded.
No hosted CI, multi-host result or production compiler proof follows.
