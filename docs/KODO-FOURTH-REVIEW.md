# Kōdo comparison with shared inputs and checked test outcomes

Status: Comparative review.

Audience: compiler and developer tooling contributors.

20 December 2026 · [Kōdo revision a39961b](https://github.com/rfunix/kodo/tree/a39961b478b0b7999ef19307e6844f2fc1f9c81a) · [Earlier toolchain review](KODO-FIRST-REVIEW.md) · [Native baseline](KODO-SECOND-REVIEW.md) · [Property baseline](KODO-THIRD-REVIEW.md)

**SEMAPRAX used 9.71% fewer cl100k_base tokens and 9.48% fewer
o200k_base tokens across 40 matched programs.** It used more tokens for
sort and merge. Both native toolchains met the output criteria on all
40 inputs. A separate property experiment found a false success in the
SEMAPRAX witness evaluator. A nested call could return a value to its
caller even when its own postcondition failed.

The upstream revision was unchanged on this pass. The open discussions on
[handoff](https://github.com/rfunix/kodo/issues/35), [resolver interfaces](https://github.com/rfunix/kodo/issues/41)
and [agent skills](https://github.com/rfunix/kodo/issues/57) raised a common
question for SEMAPRAX. What can another agent safely reuse? We tested three
things an agent might inherit from a previous invocation, namely a benchmark
result, a test status and a proposed edit.

## Which collection programs are shorter?

The [upstream runner](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/run.sh#L33-L68)
builds a solution, runs it and compares its output to the prompt. That
is a useful acceptance check. Comparing the complete original files
also charges each language for the number of examples in its entrypoint.

We separated the effect of constructing inputs from the cost of the
algorithms. In nine SEMAPRAX drivers, a single `vec_of<i64>` replaces
allocation followed by one `vec_push` per element. A scalar running
maximum provides an unchanged control. The [measurement code](../benchmarks/cross-language-v1/kodo/measure_drivers.py)
reconstructs the old and new entrypoints from the same first input and
checks the entire files. The earlier helper and direct-result contract
measurements still use their original Git snapshots.

| Ten complete example files | UTF-8 bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| SEMAPRAX before | 8,509 | 2,518 | 2,628 |
| SEMAPRAX typed constructors | 5,427 | 1,839 | 1,839 |
| Kōdo originals, different example counts | 8,803 | 2,476 | 2,471 |

The [controlled comparison](../benchmarks/cross-language-v1/kodo/local-matched.json)
uses one entrypoint per input and one requested output per program.
The generated drivers keep the reviewed functions, contracts, module
metadata and source formatting. Kōdo uses its original list construction
idiom. We count the full source again for every input, including a scalar
return or the length of the result for sort and merge. Each task total
therefore depends on the number of inputs. Both tokenizers use tiktoken
0.12.0 with recorded vocabulary identities.

| Task | Inputs | Kōdo cl100k | SEMAPRAX cl100k | Kōdo o200k | SEMAPRAX o200k |
| --- | ---: | ---: | ---: | ---: | ---: |
| v011 Sum | 4 | 607 | 586 | 607 | 586 |
| v012 Minimum | 4 | 783 | 658 | 783 | 658 |
| v013 Maximum | 4 | 783 | 658 | 783 | 658 |
| v014 Linear search | 4 | 720 | 647 | 716 | 647 |
| v015 Count positive | 4 | 643 | 593 | 639 | 593 |
| v016 Running maximum | 4 | 450 | 312 | 446 | 312 |
| v017 Safe get | 3 | 435 | 289 | 435 | 289 |
| v018 Binary search | 4 | 964 | 796 | 960 | 796 |
| v019 Bubble sort | 5 | 1,326 | 1,334 | 1,321 | 1,334 |
| v020 Merge sorted | 4 | 1,382 | 1,434 | 1,382 | 1,434 |
| **Total** | **40** | **8,093** | **7,307** | **8,072** | **7,307** |

Kōdo's [sort](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v019.ko)
expresses its length contract directly against the list argument.
[SEMAPRAX sort](../benchmarks/cross-language-v1/kodo/collections_spx/v019.spx)
moves the input and carries a checked length into the postcondition.
[Kōdo merge](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v020.ko)
appends to the output in place. [SEMAPRAX merge](../benchmarks/cross-language-v1/kodo/collections_spx/v020.spx)
borrows both inputs, preallocates the result and rebinds each typed push.
These are visible differences in the submitted implementations. The
experiment does not isolate a token cost for ownership or guarantee that
either solution is minimal. Other input lengths and task weights can
change the result. We measured source tokens only. Compiler speed, runtime
performance, agent retries and proof strength require separate evidence.

## When correct implementations disagree

The [native replay](../benchmarks/cross-language-v1/kodo/local-collection-pairs.json)
uses 20 original examples and 20 additional inputs, including negatives,
empty vectors where admitted, duplicates and unequal lengths. Ten Kōdo
programs and 65 SEMAPRAX programs expose every scalar, length and returned
element to a Python oracle. The matched cost experiment runs 40 additional
Kōdo programs and reuses the recorded SEMAPRAX executions after checking
the tools, source, status and output for each selected observation.

On 39 inputs the results agreed exactly. Searching `[1, 1, 1]` for `1`
returned index 1 in [Kōdo](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v018.ko#L7-L24)
and 0 in SEMAPRAX. The [task](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/tasks/v018-binary-search.json)
does not require the first occurrence. The comparator accepts an alternate
Kōdo answer only after checking the index and target. SEMAPRAX retains
its first-match requirement. The regression tests reject a wrong element,
out-of-bounds index, false absence and a different SEMAPRAX occurrence.
Neither output testing nor a length postcondition proves sortedness.

[Reproduction commands](../benchmarks/cross-language-v1/kodo/NATIVE.md#shared-collection-inputs)
require local trusted executables. These are local macOS observations.
The historical [file counts](../benchmarks/cross-language-v1/kodo/local-drivers.json)
and native receipts bind different experiments.

## When a passing caller hides a failing callee

Kōdo's [generated test main](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/test.rs#L658-L751)
runs compiled calls. The [command](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/test.rs#L1021-L1033)
forwards the child status. In the [repeated property run](../benchmarks/cross-language-v1/kodo/property_comparison/local.json)
the broken identity test again printed 14 assertion failures and exited 0.
The two languages sample different inputs. This example tests reporting,
and cannot establish a relative bug detection rate.

In SEMAPRAX the old witness evaluator could accept a callee's return value
without checking its postconditions. A caller could then satisfy its own
contract on a value the interpreter would never publish. The single-function
[witness evaluator](PROPERTY-WITNESS-V1.md#nested-call-postconditions)
now checks the callee's clauses in order after body success. A false clause
blocks the return, counts as a runtime failure and cannot shrink a caller
counterexample. The first nested failure retains its callee ID, clause
and original case. A failed reduction probe cannot rewrite that finding.
An interpreter check observed contract code 2 on the same false clause.
The legacy bulk v1 report keeps its earlier behavior. Use the witness path
when nested postconditions matter.

The [JUnit consumer](../benchmarks/cross-language-v1/kodo/property_comparison/README.md#junit-and-command-status)
compares XML with fresh JSON and strict exits. The valid case returned 0,
the broken case returned 3, and all five inconclusive controls returned 4.
They cover no contract, all inputs filtered, runtime failure, deferral and
nested failure. A stale receipt returned 1. The XML marks success as sampled
and carries the original observation. The full JSON remains the replay input.

| Exact output including LF | Valid cl100k / o200k | Broken cl100k / o200k |
| --- | ---: | ---: |
| Brief JSON | 23 / 23 | 33 / 36 |
| Full JSON | 164 / 166 | 204 / 212 |
| JUnit XML | 327 / 337 | 441 / 454 |

Use brief JSON for triage and JUnit for CI tools that import suites.
The [recorded costs](../benchmarks/cross-language-v1/kodo/property_comparison/local-junit.json)
include escaping and metadata. No hosted CI importer was tested.

## When an editor can use an answer

The [Kōdo LSP formatter](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/lib.rs#L366-L392)
can format editor text and returns a whole-document replacement. SEMAPRAX's
[VS Code provider](../editors/vscode/README.md) is narrower. It needs a saved
standalone file, workspace trust and a configured compiler. It asks for
`fmt --check --edits`, converts byte ranges to UTF-16 and verifies the
original and reconstructed canonical digests. The development host exercised
real formatting with Unicode and comments, supersession, delayed disk
replacement and no provider write. Project and unsaved buffers remain
unsupported.

Rust import navigation and fixes additionally compare the selected index
and saved file around the compiler request. A scripted compiler let the
development host change the index during a request. Unchanged hover and
quick fixes appeared, and both disappeared under drift. A transient change
restored between reads can still escape detection.

## Branch evidence

| OPT issues | Focused checks |
| --- | --- |
| [#1172](https://github.com/wavect/semaprax/issues/1172)–[#1174](https://github.com/wavect/semaprax/issues/1174) | Four Rust example tests, two Python consumer test groups and seven live XML replays |
| [#1175](https://github.com/wavect/semaprax/issues/1175)–[#1176](https://github.com/wavect/semaprax/issues/1176) | Four collection regressions, canonical and graph checks, interpreter vectors and 57 original native prompt observations across all twenty tasks |
| [#1177](https://github.com/wavect/semaprax/issues/1177) and [#1182](https://github.com/wavect/semaprax/issues/1182) | Six comparison tests, 40 shared native inputs and 40 matched program pairs |
| [#1178](https://github.com/wavect/semaprax/issues/1178)–[#1179](https://github.com/wavect/semaprax/issues/1179) | Fifteen property integration tests, fourteen widening tests and eleven legacy report byte comparisons |
| [#1180](https://github.com/wavect/semaprax/issues/1180)–[#1181](https://github.com/wavect/semaprax/issues/1181) | Thirty-five editor tests and two local VS Code host scenarios |

The [draft PR](https://github.com/wavect/semaprax/pull/1022) records the
branch work. These focused checks leave the full quality gate unrun.
