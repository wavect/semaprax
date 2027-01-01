# AILANG comparisons

[Review, observations and limits](../../../docs/AILANG-REVIEW.md)

[Application gaps, 1 January 2027](application-gaps.md) ranks the remaining
verification, local agent and independent consumer work.

[Bounded expansion and ordered aggregation](collections/README.md)
compare two SEMAPRAX approaches to list prefixes and duplicate keys,
including callback order, memory and capacity checks.

The [rounding example](rounding.md) compares a real-number proof with
the machine result when adding one to 2⁵³.

The [manifest contract](manifest_names.md) checks whether every name
in a bounded list has the required prefix and records the first failure.

The [application timings](warm/README.md) separate first launch and repeated
work for Unicode text, record validation and list aggregation.

The [collection pipeline](pipeline/README.md) compares `std/list` with
a separately packaged SEMAPRAX provider and consumer-supplied callbacks.

The [SPX validation bank](model-bank/README.md) scores saved model outputs
on the structured input task with public and hidden projects.

The [calendar](calendar/README.md) runs matched programs, guarded failures
and contract checks. The [diagnostic trial](diagnostics/README.md) checks
valid and invalid sources, including response costs for a full multi-error
module. The [discovery trial](discovery/README.md) records real example
queries before and after the guide change. Each directory has its own focused
commands, controls and saved observations.

The [second review](../../../docs/AILANG-SECOND-REVIEW.md) adds four trials.

| Trial | Question |
| --- | --- |
| [Contract changes](contracts/README.md) | Can an existing caller lose a guarantee after verification passes? |
| [Branch mutation](mutation/README.md) | Which assertion catches the surviving branch change? |
| [Operation budgets](budgets/README.md) | What happens when a minimum stands alone? |
| [Grouped diagnostics](diagnostics/README.md#repeated-return-mismatches) | When is grouping worth a second request? |

The [third review](../../../docs/AILANG-THIRD-REVIEW.md) follows the agent through a repair or execution.

| Trial | Question |
| --- | --- |
| [Checked repairs](repairs/README.md) | What happens if an error remains after several edits? |
| [Hosted budgets](hosted/README.md) | What gets charged and which output reaches the caller? |
| [Condition controls](conditions/README.md) | Can each execution path distinguish a reached failure from a skipped one? |
| [Dependency review](../../../scripts/project_dependency_review/README.md) | Can implementation bytes change under a fixed range? |

The [fourth review](../../../docs/AILANG-FOURTH-REVIEW.md) measures [matched repairs](repairs/README.md).
The [fifth review](../../../docs/AILANG-FIFTH-REVIEW.md) adds paired
[comment-preserving formatter trials](formatting/README.md) and
[teaching context measurements](teaching/README.md).

The [sixth review](../../../docs/AILANG-SIXTH-REVIEW.md) measures
[width, depth and batched checks](nesting/README.md) and
[raw and reversible source costs](compact-context/README.md).

The [seventh review](../../../docs/AILANG-SEVENTH-REVIEW.md) compares
[declaration diagnostics](declarations/README.md) and
[check sessions and runnable source costs](sessions/README.md).

The [eighth review](../../../docs/AILANG-EIGHTH-REVIEW.md) extends
[executable comparisons](sessions/README.md) to all twelve cases and adds
[matched startup checks](startup/README.md) and a
[client for sequences of edits](edits/README.md).

The [ninth review](../../../docs/AILANG-NINTH-REVIEW.md) compares
[rename and repair sequences](rename/README.md) with a locally held base
and [foreign syntax diagnostics](dialect/README.md).

The [tenth review](../../../docs/AILANG-TENTH-REVIEW.md) compares
[initial transfers](transfer/README.md), [interactive response times](feedback/README.md)
and [filesystem declarations](fs_policy/README.md).

The [eleventh review](../../../docs/AILANG-ELEVENTH-REVIEW.md) measures
[complete warm editor sessions](editor/README.md), including two AILANG
save variants, full SEMAPRAX replacements and ranged changes.

The [twelfth review](../../../docs/AILANG-TWELFTH-REVIEW.md) compares
[declaration coverage and repeated queries](outline/README.md) and repeats
the 32-state study alongside the previous SEMAPRAX server.

The [thirteenth review](../../../docs/AILANG-THIRTEENTH-REVIEW.md)
compares [navigation after a rename](navigation/README.md) with a clean
server on identical final bytes. It also measures semantic highlighting,
compact call context and the cost of starting the editor.

The [fourteenth review](../../../docs/AILANG-FOURTEENTH-REVIEW.md)
compares navigation across two modules after saved and unsaved edits.
The [module experiments](modules/README.md) include source bindings, full
transport charges, compact context costs and a paired startup control.

The [fifteenth review](../../../docs/AILANG-FIFTEENTH-REVIEW.md)
compares prepare-rename, versioned workspace edits and semantic tokens.
[Refactoring experiments](refactor/README.md) include packed rename plans
and replay against independently constructed candidates.

The [sixteenth review](../../../docs/AILANG-SIXTEENTH-REVIEW.md)
compares [signature help, parameter hints and completion](assistance/README.md)
and counts both sides of single and batched argument queries.

[Review XVII](../../../docs/AILANG-SEVENTEENTH-REVIEW.md) checks v1.2.0
on [integer layouts](integers/README.md) and [batched comment repairs](repairs/README.md#release-120).
Use the release-specific setup for those captures.

[Review XVIII](../../../docs/AILANG-EIGHTEENTH-REVIEW.md) probes
[released JSON behavior](json/README.md), replays the numeric documents
on [three local SEMAPRAX routes](../../../examples/json-integer/README.md)
and measures the [schema error map](../../../scripts/json_schema/README.md).

[Review XIX](../../../docs/AILANG-NINETEENTH-REVIEW.md) compares
[released regex decisions](regex/README.md) with generated validators,
replays [149 external schema tests](schema-suite/README.md) and measures
[larger validators](../../../scripts/json_schema/EXTENDED.md).

[Review XX](../../../docs/AILANG-TWENTIETH-REVIEW.md) measures
[derived JSON equality](equality/README.md) on the released executable.
It checks the same pairs against the
[structural validator](../../../scripts/json_schema/STRUCTURAL.md)
and [301 more external instances](structural-suite/README.md).

## Local setup

Use Python 3.11 or later with trusted, explicitly provisioned local tools.
The token measurements need `tiktoken==0.12.0` and both recorded
vocabularies already available in `TIKTOKEN_CACHE_DIR`. Keep `TMPDIR` and
the private `SSD_TMP` scratch directory on an executable SSD. Use absolute
paths. On this host the processes ran one at a time with memory and swap
monitoring. External language trials ran with network access denied, private
home and scratch directories, and writes restricted to scratch. Reproduce
these limits using your platform's sandbox before running any outside code.
The scripts themselves do not establish an OS sandbox.

The [shared tokenizer loader](../../../scripts/token_measurement.py) trusts
the installed Python environment, including tiktoken's encoding definitions,
and the operator's choice of a stable local cache directory. Each load
reads a bounded regular file, checks its pinned length and SHA-256, and
builds the encoding from that snapshot. The loader supplies those bytes to
the package's constructor through a private in-memory rank reader. It skips
the registry and cache repair path, including DNS and HTTP. Missing, changed
or corrupt assets cause refusal. A caller retaining a loaded encoding keeps
using its snapshot. The loader provides no filesystem lock or continuing
attestation of the cache.

With the two cached assets and the pinned environment, run the focused
offline checks from the repository root.

```sh
TIKTOKEN_CACHE_DIR="$CACHE" python3 -IB scripts/test-token-offline.py
```

| Variable | Local input |
| --- | --- |
| `SPX` | SEMAPRAX executable compiled from this branch |
| `AILANG_SOURCE` | [Development checkout](https://github.com/sunholo-data/ailang/tree/9fad89efdb6eb53162d8a55c8551a0a13762613b) with the pinned calendar task |
| `AILANG` | [v1.1.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0), commit `154bc3aa5df701f331cfe7da7e44038e5060b26a` |
| `NODE` | Local Node with Core Wasm support |
| `Z3` | Local Z3 executable named `z3`. Also include its directory on `PATH` for the diagnostics trial. |

For the observed darwin/arm64 release the archive `darwin.arm64.ailang.tar.gz`
matched GitHub's published SHA-256
`c8596325eecbcce7bc874a9e3ab4ac37e88dd763961f3f15135d8cc3b5ddc532`.
The unpacked executable's SHA-256 appears in each report. Digests identify
observed bytes. They do not prove build provenance. Nothing here changes
SEMAPRAX build dependencies, its existing comparison adapter scope or
the language support matrix. Whole receipts can vary with paths, solver
witnesses, native artifact bytes and timing fields. Recompute the checked
outcomes before drawing conclusions on another host.
