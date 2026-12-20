# Thera and SEMAPRAX on small agent tasks

Status: Comparative review.

Audience: compiler and agent tooling contributors.

Thera used fewer canonical source tokens on all six programs. The new
SEMAPRAX **creation-only draft** reduced the total from 430 to 354 tokens,
including the header. Each draft expanded to the same checked source and
explicit persistent identities as the original. Thera took 366 tokens.
One loop still cost more in the draft. These are local input sizes.
The [reproduction guide](../benchmarks/cross-language-v1/thera/README.md)
links the raw observations, exact fixtures and offline checker.

## What was measured

I reviewed [Thera f2e29db](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/README.md), built its Rust VM, used the
checked-in bytecode to compile the current front end, then asked that
front end to compile itself. All three bytecode files matched. Thera
ran on its bytecode interpreter. SEMAPRAX used the optimized executable
from the [previous study](VERA-PARALLEL-REVIEW.md), identified by its
digest. The host was Darwin arm64. Thera's runtime build used the
available Rust 1.98.0 and a scratch workspace with default release
settings. The upstream pin is 1.100.0. No result here compares speed.

Each [pair](../benchmarks/cross-language-v1/thera/cases) implements the
same integer function, calls it from main and produces a decimal line
on the normal executable path. The SEMAPRAX entry returns the value to
the native wrapper. Thera prints it and returns exit code zero.
For each pair one call-site literal then changes and must produce a
different independently specified answer. Both formatters checked each
version. SEMAPRAX also checked the revision and persistent main in a
fresh graph before interpretation and native and Wasm builds.

| Function | Original → edited result | Thera | SEMAPRAX source | SEMAPRAX draft |
| --- | ---: | ---: | ---: | ---: |
| Clip to upper bound | 21 → 11 | 54 | 62 | 50 |
| Factorial | 720 → 120 | 55 | 64 | 51 |
| Greatest common divisor | 12 → 7 | 60 | 70 | 57 |
| Sum of squares | 285 → 140 | 72 | 92 | 79 |
| Guard division by zero | 0 → 1 | 64 | 73 | 60 |
| Threshold bucket | 2 → 3 | 61 | 69 | 57 |
| **Total per version** | | **366** | **430** | **354** |

The table shows `o200k_base` tokens. Original and edited versions cost
the same here. `cl100k_base` gave the same totals. Both canonical sets
used 1,089 bytes each. The drafts used 855 bytes. The two languages
differ in formatting, integer model, output conventions and explicit IDs.
In particular, the SEMAPRAX loop carries an explicit continuation value.
The [draft generator](../benchmarks/cross-language-v1/thera/drafts.py)
keeps the canonical function text and spacing. It replaces only the module
and ID lines with a module name and an ID prefix. All 12 expansions were
byte-identical to their canonical targets. This saved 17.7% relative
to our canonical source and 3.3% relative to full Thera source on this
sample. A comparable Thera scaffold could change that ranking. Use
[the creation tool](../scripts/graph_review/NEW_MODULE.md) for a fresh
namespace. Preserve the emitted IDs when editing or renaming later.

### Why these counts matter

Thera's [productivity study](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/docs/agent-productivity-results.md)
reports 108 model runs across six creation tasks after guided preparation.
Thera and Go passed all 36 runs each, Python passed 34. Even after
adjusting for preparation, the reported generated-token overhead relative
to Go ranged from 20% to 52% by model. The six task clusters and frozen
SDK limit generalization. That work includes tool use, lookups, retries
and reasoning. Our experiment measures complete program text only. It
does not replicate any of those agent runs, estimate billing or measure
edit effort. The paired edits exercise sensitivity to a changed input.
Each edited case depends on one of the six base tasks.

## Two runtime findings

**Argument order.** The pinned [expected failure](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/tests/lang/functions/arg_eval_order.thera)
writes `y` before `x`. The actual run printed `x` followed by `y`.
[Argument resolution](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/codegen/codegen.thera#L2506-L2558)
groups arguments by parameter before emission. [Upstream #163](https://github.com/thera-lang/thera/issues/163)
explains why this is observable. A correct lowering must preserve written
evaluation order even if final ABI slots have a different order.

SEMAPRAX has positional calls. The closest named analogue here is a
record literal. The [order probes](../benchmarks/cross-language-v1/thera/corpus.py)
append digits to a mutable counter as each expression runs and return
a combination of the captured values. Written fields `x,y` returned 112
and `y,x` returned 2102. The graph preserved that exact order. The
corresponding positional calls returned 112 and 221. Two additional
calls put failing preconditions and postconditions in opposite orders.
Only the first phase won. Skipped right operands of `&&` and `||`
returned 4 and 9 without triggering the invalid call.

All 20 SEMAPRAX cases matched the expected result on each of the
three engines. The [comparison](../benchmarks/cross-language-v1/thera/observed.json)
keeps interpreter receipt hashes and native and Wasm artifact hashes.
Two full local replays matched byte for byte. Agreement alone is
insufficient. The [negative controls](../benchmarks/cross-language-v1/thera/test_compare.py)
also reject three engines returning the same wrong answer. This is
concrete differential testing. The [existing Lean proof](../proofs/darwin-countdown/README.md)
covers a separate countdown family on a particular linked layout.

**Empty tests.** A file named `empty_test.thera` containing only a
helper produced `Ran 0 tests for 1 test file; 0 failures.` and exited
zero. The [runner](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/runner.thera#L89-L184) distinguishes
missing files from a discovered file containing zero test functions.
This matters to agents that stop on a successful exit. Thera already
[checks example source](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/doc_check.thera), while
[the runtime oracle proposal](https://github.com/thera-lang/thera/issues/184)
discusses isolation and determinism costs.

The new [guide oracle](../scripts/guide_examples/ORACLE.md) instead
requires an explicit nonempty selection, pins the embedded guide and
each block, checks independently expected values and refuses partial
replay. Ten selected examples ran, including recursion, buffers and a
UTF-8 length example. They use the interpreter only. The separate
`app.data` record-update example failed interpreter admission with
`SPX-F102` in an exploratory run. It is outside this ten-case set.

## What changes in an agent's workflow

| Task | Thera evidence | SEMAPRAX change and boundary |
| --- | --- | --- |
| Locate an API | [Map.has](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/sdk/std/core/map.thera#L49) versus [Set.contains](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/sdk/std/core/set.thera#L37) led to [#210](https://github.com/thera-lang/thera/issues/210) and a [request for a short primer](https://github.com/thera-lang/thera/issues/214). | [Intent search](../scripts/surface_audit/LIBRARY_SEARCH.md) indexes 886 catalog entries. `strings has` finds `std.text.contains`. `Map.has` stays empty. Target, profile and effect filters constrain answers. Each continuation binds the catalog and query. |
| Debug an interrupted repair | Thera [attaches mechanical edits](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/diagnostic.thera#L22-L50) and [applies fixes in rounds](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/fix/fix.thera#L226-L251). [#211](https://github.com/thera-lang/thera/issues/211) and [#212](https://github.com/thera-lang/thera/issues/212) describe cascades. | [Repair histories](../scripts/graph_review/REPAIR_CHAIN.md) follow individual occurrences through up to 16 UTF-8 snapshots, including repeated codes. The tool reconstructs proposed edits independently, checks exact preview bytes and rechecks the candidate. A valid preview leaves the supplied invalid buffer rejected. Ambiguous changes remain marked touched. |
| Pick tests within a budget | Thera discovers neighboring test files and supplies white-box access. The [session](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/session.thera#L96-L132) uses public signatures to limit invalidation after edits. | [Filesystem test planning](../scripts/graph_review/FS-TEST-PLAN.md) traverses the actual graph under explicit per-root allowances. It excludes over-policy roots and maximizes distinct reachable operation sites across at most 16 candidates. Witnesses explain policy, budget and reachability omissions. Static reachability supplies no execution evidence. |
| Keep context small | [Thera's scale analysis](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/docs/scale.md) treats discovery, context size, iteration latency and inconsistent idioms as separate concerns. | Across [nine search recipes](../scripts/surface_audit/library-search.json), `get` used 1,196 bytes versus 7,296 over four substring pages. Exact help for the three known IDs used just 480 bytes. The filesystem plan used 377 bytes in compact form versus 2,118 in full. Those figures measure different response shapes. |

## Other engineering tradeoffs

- **Authoring and maintenance.** Thera's self-hosted toolchain shares
  parser and checker infrastructure between CLI and editor. The
  [overlay invalidation rule](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/session.thera#L96-L150)
  keeps importer checks for clean surface-preserving edits. A parse
  error triggers broader invalidation. In SEMAPRAX a stable signature
  alone cannot justify reusing runtime results after a body change.
  The new tools recheck source and compiler identities. They keep the
  [resident preview](VERA-PARALLEL-REVIEW.md) measurements separate.
- **Diagnostics and coordinates.** Thera [converts code-point columns
  to UTF-16](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/positions.thera#L1-L37) for editor clients.
  SEMAPRAX repair history uses half-open UTF-8 byte ranges and preserves
  only spans outside every equally short single replacement. Treat an
  editor coordinate as a different unit. A repeated code alone cannot
  establish which occurrence survived.
- **Runtime and portability.** Thera's [interpreter](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/runtime/src/interp/mod.rs#L1406)
  and [versioned bytecode](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/runtime/src/codec.rs#L315-L340) separate
  compilation and execution. Self-hosting and a compact bootstrap are
  advantages for distributing tooling. Its [JIT work](https://github.com/thera-lang/thera/issues/96)
  remains open. This comparison checks SEMAPRAX interpreter, native and
  Wasm outcomes. It provides no cold-start, GC, throughput, binary-size
  or cross-host ranking.
- **Concurrency and authority.** Thera already has cooperative fibers,
  channels and direct [filesystem](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/sdk/std/fs/fs.thera#L183) and
  [process](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/sdk/std/process/process.thera#L199) operations. Its
  [scheduler](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/runtime/src/interp/mod.rs#L518-L540) wakes general
  blocked fibers together and handles socket waiters separately.
  [Cancellation](https://github.com/thera-lang/thera/issues/94) and
  [channel waiter lists](https://github.com/thera-lang/thera/issues/91)
  remain separate work. The SEMAPRAX planner grants no capabilities,
  spawns no user tasks and makes no concurrency parity claim.
- **Library maturity.** A better search cannot replace missing APIs.
  Thera's CLI, networking, containers, testing and idioms guide remain
  useful reference points. The pinned SEMAPRAX catalog had no match
  for `stdin` in this experiment. A miss is a statement about that
  catalog and query only. The open upstream PRs inspected were
  [#224](https://github.com/thera-lang/thera/pull/224) and
  [#226](https://github.com/thera-lang/thera/pull/226), both dependency
  updates. The language issues and executable tests were more useful
  for this comparison.

## Work on the branch

All tools above are opt-in. The installed language and compiler surfaces
are unchanged. The issue groups link to the acceptance criteria.

- Repair history · [#1819](https://github.com/wavect/semaprax/issues/1819), [#1820](https://github.com/wavect/semaprax/issues/1820), [#1821](https://github.com/wavect/semaprax/issues/1821)
- Library discovery · [#1822](https://github.com/wavect/semaprax/issues/1822), [#1823](https://github.com/wavect/semaprax/issues/1823), [#1824](https://github.com/wavect/semaprax/issues/1824)
- Test planning · [#1825](https://github.com/wavect/semaprax/issues/1825), [#1826](https://github.com/wavect/semaprax/issues/1826), [#1827](https://github.com/wavect/semaprax/issues/1827)
- Execution and comparison · [#1828](https://github.com/wavect/semaprax/issues/1828), [#1829](https://github.com/wavect/semaprax/issues/1829), [#1830](https://github.com/wavect/semaprax/issues/1830)
- New-module creation · [#1831](https://github.com/wavect/semaprax/issues/1831)
- Guide examples · [#1832](https://github.com/wavect/semaprax/issues/1832), [#1833](https://github.com/wavect/semaprax/issues/1833)
