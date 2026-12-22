# Vera XIII · Seven previews and the machine instructions behind a recursive call

Status: Comparative review.

Audience: compiler and agent tooling contributors.

On this Darwin arm64 host, the resident SEMAPRAX compiler completed all
seven previews in **116 ms with repeats and 167 ms with distinct edits**.
Vera 0.2.11 took 326 ms and 325 ms respectively. Vera finished first when
we included the time to initialize a session. Choose the resident path
for a session that will accept more work after setup.

## What was measured

The [earlier result](VERA-ALTERNATIVES-REVIEW.md) was 2.14–3.24 seconds
for a batch and about 0.29 seconds for Vera. We pinned the same source
digests, order and decisions for both seven-edit sequences. A new run
compared these paths on the same host. The SEMAPRAX baseline and resident
path used the same stripped private executable linked against a fresh
development build of the compiler library. Vera used its released Python
verification session and speculative edit API.

| Seven edits | Ordinary batch | Resident batch | Vera | Resident reduction vs Vera |
| --- | ---: | ---: | ---: | ---: |
| With repeats | 1,950 ms | 116 ms | 326 ms | 64.4% |
| All distinct | 2,918 ms | 167 ms | 325 ms | 48.6% |

| Seven edits | Resident setup | Vera setup | Resident total | Vera total |
| --- | ---: | ---: | ---: | ---: |
| With repeats | 349 ms | 43 ms | 472 ms | 369 ms |
| All distinct | 329 ms | 42 ms | 497 ms | 367 ms |

Each cell is the median of three fresh sessions with rotated order.
The total is the median of the individual sums including teardown.
The host Python process was already running. Preview timing covers the
whole sequence including packet creation and serialized responses.
Initialization includes baseline checks and compiler startup. We timed
neither package installation nor the independent replay used to validate
each answer. The [raw observations](../benchmarks/cross-language-v1/vera/resident-session.json)
include nanoseconds and instrumented work counts. Three samples on one
host do not establish population percentiles, editor latency or release
build performance. We stopped optional optimized library builds under
memory pressure. All reported measurements use the development library.

## Where the time went

Most time in the previous route was spent waiting for compiler processes.
Every new graph, the interpreter and the contract trace paid startup costs.
The [new route](../scripts/graph_review/BATCH.md#run-one-compiler-from-baseline-through-replay-of-a-witness)
starts one process for the baseline and keeps it for the batch. It
preserves the original compiler's checked graph and interpreter calls.
The scope retains 72,493,304 bytes of large tool files in this run.
Fresh byte comparisons read about 300 MB and 415 MB respectively during
the two preview intervals. The inventory is capped at 256 MiB, with
ordinary digest checks outside that budget. File timestamps alone cannot
authenticate a tool. This is a deliberate memory cost for a trusted local
session. No worker survives the scope.

Each SEMAPRAX session first proved nine functions with 36 solver calls.
The seven previews required two fresh body proofs, six solver calls,
eleven contract comparisons and one witness replay on both paths.
The worker produced four or seven new graphs including a wrapper, one
interpretation and one contract trace. The [CLI cross-check](../benchmarks/cross-language-v1/vera/resident-cli.json)
also checked each baseline, giving 17 status and output comparisons
against the ordinary CLI built from the same library. All agreed.
This isolates transport differences. A bug inside the shared library
could still affect both executables.

The [trial](../benchmarks/cross-language-v1/vera/README.md#rotating-preview-sessions)
required full byte equality to a separately generated cold SEMAPRAX report
at every position, including repeats. It compared each Vera reply with an
independent recheck. Both tools caught the broken body. SEMAPRAX also
rejected weakening the promise, while Vera accepted the edited program
against its new contract. This difference is why the timing comparison
describes two workflows with different outputs.

## What Lean checked in the production binary

The [native study](../proofs/darwin-countdown/README.md) runs separately
from the preview timing. It uses the ordinary CLI's `build --target native`
on six source programs. The [v2 receipt](../proofs/darwin-countdown/study-v2.json)
binds the linked image, text section, helper address, extracted instruction
words, Lean input and output, and execution result for each one.

- [Transfer](../proofs/darwin-countdown/Transfer.lean) checks ten words
  from helper offsets `0xb4` through `0xd8`. For an admitted positive
  signed argument it proves the recursive target, return address, saved
  argument, decrement, incremented depth, child output pointer and context.
- [Return paths](../proofs/darwin-countdown/Return.lean) check 17 locations,
  sharing one with transfer. The base case and a successful child restore
  depth and publish zero. A failed child restores depth, keeps the
  nonzero status and leaves caller output unchanged.
- The [generated theorem](../proofs/darwin-countdown/transfer.py) checks
  equality with the literal words from the image and composes both paths
  with the countdown frame relation under the stated child ABI contract.
  Controls change the decrement, call target, zero test, depth restoration,
  status test, result test and output store. Short blocks also refuse.

This adds kernel-checked execution at **26 distinct instruction locations**
in one helper. The proof starts at specified machine states and ends before
the shared stack-guard epilogue. It depends on a reviewed A64 subset,
valid separated memory, correct extraction and the recursive callee's
postcondition. Python and Z3 check the wider frame and call paths under
runtime assumptions. Lean does not prove the entire machine execution,
the C toolchain, the loader, or correctness for arbitrary SEMAPRAX programs.
The [prior study](PRODUCTION-COUNTDOWN-REVIEW.md) explains the wider checks.

## Implementation record

| Work | OPT issues |
| --- | --- |
| Exact tool reads and isolation | [#1770](https://github.com/wavect/semaprax/issues/1770), [#1771](https://github.com/wavect/semaprax/issues/1771), [#1772](https://github.com/wavect/semaprax/issues/1772) |
| Independent oracles, timing and equivalent work | [#1773](https://github.com/wavect/semaprax/issues/1773), [#1774](https://github.com/wavect/semaprax/issues/1774), [#1775](https://github.com/wavect/semaprax/issues/1775) |
| Linked transfer and hostile controls | [#1776](https://github.com/wavect/semaprax/issues/1776), [#1777](https://github.com/wavect/semaprax/issues/1777), [#1778](https://github.com/wavect/semaprax/issues/1778), [#1779](https://github.com/wavect/semaprax/issues/1779) |
| Reproduction and evidence | [#1780](https://github.com/wavect/semaprax/issues/1780) |
| Worker, protocol and CLI comparison | [#1781](https://github.com/wavect/semaprax/issues/1781), [#1782](https://github.com/wavect/semaprax/issues/1782), [#1783](https://github.com/wavect/semaprax/issues/1783), [#1784](https://github.com/wavect/semaprax/issues/1784) |
| Fresh native replay | [#1785](https://github.com/wavect/semaprax/issues/1785) |
| Single startup and total cost | [#1786](https://github.com/wavect/semaprax/issues/1786), [#1787](https://github.com/wavect/semaprax/issues/1787) |
| Return paths and composition | [#1788](https://github.com/wavect/semaprax/issues/1788), [#1789](https://github.com/wavect/semaprax/issues/1789) |
| Offline builder, invalid requests and batch CLI | [#1790](https://github.com/wavect/semaprax/issues/1790), [#1791](https://github.com/wavect/semaprax/issues/1791), [#1792](https://github.com/wavect/semaprax/issues/1792) |
