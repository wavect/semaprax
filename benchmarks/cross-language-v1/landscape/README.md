# Which agent languages should we compare?

The [inventory](projects.tsv) identifies 83 other projects. It gives each
one a first task to try and connects 14 projects to earlier SEMAPRAX
studies. The most useful distinctions so far are whether a tool can
validate a repair before writing it, how much information has to travel
both ways, what it costs to update an index, and what a successful proof
or replay actually rules out.

The [open issue and PR review](OPEN-WORK.md) follows a failed repair from
contract coverage through diagnosis and the cost of the next attempt.

## Population and evidence

The [Agent Languages catalogue](https://agentlanguages.dev/) at
[1256e750a](https://github.com/aallan/agentlanguages/tree/1256e750a2f9be12309afb5d1595fb08ac9b389e/src/content/languages)
has 75 entries including SEMAPRAX. We retained the other 74 and added
AiLangCore, Almide, Bend2, Convo-Lang, Fire, Jac, Karn, Kōdo and Thera.
The unit is the project. For example, sunholo-data/ailang and
AiLangCore/AiLang have different owners, languages and studies.
The catalogue can miss projects and includes work at different stages.

* **listed** retains the upstream identity. **source** pins 77 README
  snapshots and one repository tree (B-IR lacked that README path).
  The Canlang and QQ links retain the original slug alongside the resolved
  repository. Five external home pages lack a Git revision. The Prove
  site was unavailable for this review.
* **task** is our proposed comparison even if an adapter does not exist.
  **prior** names a starting study under [docs](../../../docs), or
  [AGENT-HANDOFF.md](../AGENT-HANDOFF.md) for Tacit. A dash means no study
  linked here. Historical studies retain their own revisions and methods.
* This inventory executed no competitor binaries. The pinned descriptions
  below motivate experiments. An unsupported task, an unavailable project
  and a measured failure are three separate outcomes. Only compare costs
  after checking identical inputs, results, safety obligations and failure
  behaviour. Report the exact revisions, flags, targets and raw observations.

## Feature coverage

**repair (10)**. [Lom](https://github.com/lom-lang/lom/blob/ff8104708b79fcd813f8c789836b6276a28e51bc/README.md#L24-L50) demonstrates adding an import
and checking the result. Give the agent one missing function with a unique
provider. Repeat with two providers, an alias conflict and a provider changed
after inspection. Count checked fixes delivered without writing any files.
At `87ec4ab7a`, [project help](../../../src/project/source_hint.rs)
supplied a use line while [diagnostic edits](../../../docs/DIAGNOSTIC-EDITS-V1.md)
excluded projects. [#3138](https://github.com/wavect/semaprax/issues/3138)
tracks the gap. [Edict](https://github.com/Sowiedu/Edict/blob/041eb68a705280a3202a7184d7a68b2b924e03f3/README.md#L149-L157) motivates a separate test for
patching by identity, including a [stale revision](../../../tests/workspace/universal_semantic_transaction_v2_cli.rs).
For [Separan](https://github.com/mocchii2/Separan/blob/abf3600e9785ddba2d60224218961d9a5949ff4c/README.md#L133-L174), try a mismatched closer and score
whether the diagnostic locates both ends and identifies the expected token.

**data (8)**. Parse a nested JSON document, change one selected member and
round-trip the result. Check malformed input, missing keys and wrong kinds
separately. Verify the formatted program still checks and compare scalar
types as well as output bytes. The [JSON cases](../../../tests/language/printing_web/json_values.rs)
exercise the SEMAPRAX side of [#3075](https://github.com/wavect/semaprax/issues/3075).
Do not count string substitution as parsing.

## Token use

**wire (14)**. [Karn](https://github.com/karn-lang/karn/blob/847bf821622c8b15cbfd8a8b106712f849333a1c/README.md#L33) labels its token reduction an estimate.
[Calor](https://github.com/juanmicrosoft/calor/blob/d13f7bc523970c939134af0d93c5dc665c826149/README.md#L76-L82) spends tokens to expose semantic information.
Keep identities, obligations and grants in the task and charge for any side
files needed to restore them. Follow a correct solution with a wrong body
and count instructions, tool calls, replies, retries and final source
separately. Across [two saved batches](../AGENT-HANDOFF.md#sending-source-back-to-an-agent)
the scalar packet reduced JSON payloads from 747 to 481 o200k_base tokens.
That profile excludes effects and contracts. The
[whole-file study](#repairing-an-effectful-program-3202) includes both
and counts a failed submission and retry.

**sites (7)**. Request the first and last call, a declaration and a comment
in buffers with 1, 16 and 128 calls. Preserve duplicates and misses.
On [these Kōdo study fixtures](../kodo/site_cost/README.md#four-positions-in-one-unsaved-buffer-3134),
SEMAPRAX at `87ec4ab7a` used 2,047 o200k_base tokens across three batched
CLI exchanges versus 6,991 for single lookups. Listing all sites was
cheaper on the smallest input. A persistent editor can also amortize
source transmission. Charge its initialization once and report how many
queries reuse the same snapshot.

## Execution and memory

**memory (5)**. [LLMLang](https://github.com/paulprogrammer/llmlang/blob/9710ed9857b9a29841fb807fd2279a3fa50973c3/README.md#L80-L95) describes columnar data.
Scan one field of wide records, then update the first sorted key and check
the remaining ranks. Measure throughput, peak live bytes and allocation
counts separately. [NanoLang](https://github.com/jordanhubbard/nanolang/blob/ca3ba9cd304295185bd93e69be74e4b54dd90df7/README.md#L214-L223) suggests repeating with
acyclic text growth and release, tracking tail latency and driver choice.
For the update portion, the [native map comparison](../ailangcore/SCALE.md)
reduced directory adjustments on descending inserts from 10,293,520 to
49,744. The complete 100,000-key program took a local median of 15.77 ms
at `a93e4f6f4` and 9.80 ms at `87ec4ab7a`. Neither experiment measures
column scans or pauses. A [follow-up on sorted rows](../ailangcore/SCANS-AND-DEPTH.md#reading-one-field-from-a-sorted-map-3190)
compares whole-value iteration with direct field reads by key. It reports
scan allocations, peak live allocation bytes and throughput separately.

**numeric (3)**. [ilo](https://github.com/ilo-lang/ilo/blob/d5a62a9f336525cb21f3a93213ba897b8d5d5515/README.md#L279-L294) distinguishes ahead-of-time,
JIT and VM recursion costs. Use the same recursive sum, depth and checked
signed limits. Verify the last safe value and the first overflow first.
Report compilation, cold process, warm calls and recursion limit separately.
The [execution study](../../../docs/AILANGCORE-EXECUTION-REVIEW.md)
provides the earlier timing conventions. Timing a new process per call
cannot establish warm throughput. The [seeded sum](../ailangcore/SCANS-AND-DEPTH.md#signed-sum-near-the-depth-boundary-3189)
checks depth against overflow and same-instance recovery. A separate
[Web timing study](../ailangcore/SCANS-AND-DEPTH.md#timing-the-direct-web-export-3200)
measures a successful call near the limit in fresh and reused Node processes.

## Assurance

**contract (16)**. [Quod](https://github.com/quod-lang/quodlang/blob/48e75d6b2e67441f62aa016e3a03c71168b8d2ee/README.md#L21-L26) asks whether a contract
determines a result. On inputs 0 through 10, a body returning x satisfies
both `result == x + 0` and `result >= x + 0`. Only the second permits 0
and 1 for the same input 0. Check body validity, feasibility and uniqueness
independently. The [order preview](../../../scripts/graph_review/test_strength_preview.py)
at `87ec4ab7a` leaves the arithmetic case unknown
([#3139](https://github.com/wavect/semaprax/issues/3139)).
[Thermite](https://github.com/Corvidae-Coding-Projects/Thermite/blob/84d276e76ed02509ea58812efc15861d58580a42/README.md#L40-L43) and [Vow](https://github.com/vow-lang/vow/blob/a9f4a90822bdb2d1cda266eb0ef91037b42e6d25/README.md#L31-L33) suggest a second
control. An invariant i < 5 can survive a sum to 3 and fail at 5. Separate
[identifying the failing step](../../../tests/language/printing_web/loop_invariants.rs)
from proving the invariant for all admitted inputs.

**grant (12)**. [X07](https://github.com/x07lang/x07/blob/aba71f21a7528db129318e7556a3dca9061ee0c6/README.md#L31-L39) distinguishes fuel, memory and
output budgets. Use [echo](../../../tests/fixtures/command-policy/echo.spx)
at the exact output limit and one byte over. Record the status, bytes
released and operations charged. Measure resident memory independently.
A [command limit](../../../docs/HOSTED-COMMAND-BUDGETS-V1.md) on published
bytes alone cannot establish a bound on memory.

**replay (8)**. [Boruna](https://github.com/escapeboy/boruna/blob/4477c6dd21ec18f724c20626160c725fd4d0d589/README.md#L20-L29) motivates comparing denied
operations too. On SEMAPRAX `87ec4ab7a`, replacing an out-of-scope
`file_read` by `file_read_text` kept the same scope denial after three
recorded calls. [v1 replay](../../../tests/useful_data/command_policy_replay.rs)
reported a source change and no call difference. It checks admitted calls
and the public failure. [#3140](https://github.com/wavect/semaprax/issues/3140)
tracks more precise operation evidence without new operand disclosure.
Also try removing three output operations with two waivers whose display
labels collide. [Effect comparison](../../../tests/project_cli_v1/effect_comparison.rs)
now rejects the ambiguous selector (#3136). Neither check authenticates a
recording or gives permission to read the host.

## Repairing an effectful program (#3202)

The [driver](text_exchange.py) sends a complete JSON file map or an
[exact text packet](../../../docs/SOURCE-PACKET-V1.md#exact-text-with-contracts-and-effects-3202).
The task is to implement `receipt.fee` while keeping the other bytes
fixed. Both routes preserve the stable identities, preconditions,
postconditions, stdout permit and explicit effect declaration.
The driver checks every CLI expansion against the original bytes before it
executes each distinct submission once. The codec itself cannot
execute source.

| Arithmetic functions | Raw bytes | Packet bytes | Raw cl100k | Packet cl100k | Raw o200k | Packet o200k |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1,866 | 2,029 | 620 | 779 | 620 | 783 |
| 16 | 10,212 | 7,135 | 3,996 | 3,555 | 3,996 | 3,559 |

The first submission computes `x - 1`. Both runs failed with
`semaprax.contract.v1` code 2 in `receipt.fee` before publishing output.
The correction `x + 1` printed 4 and 19 respectively. Each of the two
tasks starts a fresh exchange. The [record](text-exchange.json) counts
seven compact UTF-8 JSON messages separately and sums their costs.

| Message | Raw o200k, 1 / 16 functions | Packet o200k, 1 / 16 functions |
| --- | ---: | ---: |
| Task and instructions | 40 / 40 | 253 / 253 |
| Initial file | 111 / 955 | 99 / 793 |
| First run request | 118 / 962 | 105 / 799 |
| Full failure reply | 112 / 112 | 112 / 112 |
| Corrected request | 118 / 962 | 105 / 799 |
| Success reply | 7 / 7 | 7 / 7 |
| Final file | 114 / 958 | 102 / 796 |

Plain JSON wins for the small program. The packet saves 437 o200k
tokens for the longer one after paying for all 32 codes in the
instructions. A tool with a resident source file can instead send a
small edit. This experiment assumes whole-file exchanges. It omits
provider framing and local codec calls inside each endpoint. The
submissions are scripted. No model or competing compiler was measured.

The CLI and test harness at `17a313be9` were linked directly with the
existing local `libsemaprax-10bb93093e5f86eb.rlib` after the memory
guard stopped two Cargo builds. The executable digest identifies that
combination. This is focused evidence for the CLI transport. A complete
rebuild at that revision remains unverified.

To reproduce, cache both pinned vocabularies for tiktoken 0.12.0 and set
`SPX` and `SCRATCH` to absolute paths. Use Python 3.11 or later.

```sh
python3 -IB benchmarks/cross-language-v1/landscape/text_exchange.py \
  --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/text-exchange.json"
```

## Echo publication and resident memory (#3199)

At compiler revision `95ff47da4`, the [hosted interpreter probe](echo_probe.rs)
ran `line.run` from the [echo fixture](../../../tests/fixtures/command-policy/echo.spx)
on binary input beginning with NUL. Each call charged one stdin read,
two stdout writes and 24 of 50,000 steps. No argument reads or stderr
writes were charged. Only the stdout publication limit varied within
each pair. There were no operation, stderr or combined output limits.

| Input bytes | Stdout limit | Outcome | Released stdout bytes | Median peak RSS in bytes |
| ---: | ---: | --- | ---: | ---: |
| 32 | 64 | `ReturnedBool(true)` | 64 | 29,556,736 |
| 32 | 63 | `StdoutLimit` | 0 | 29,540,352 |
| 16,384 | 32,768 | `ReturnedBool(true)` | 32,768 | 29,687,808 |
| 16,384 | 32,767 | `StdoutLimit` | 0 | 29,671,424 |

The [driver](echo_cost.py) checked both copies byte for byte. One byte
over budget, the host withheld the entire output. The probe checked that
both returned buffers had zero capacity on refusal. That check says
nothing about memory already used to produce the output.

The [record](echo-cost.json) gives five fresh children per case with
alternating pair order on arm64 macOS 26.5.1. Each `wait4` peak covers
the whole child, including parsing, validation, execution and reporting.
The samples overlap within each pair. The stdout cap provides no bound
on resident memory, and these observations cannot isolate transcript
allocation or establish a memory saving. No X07 program ran.

To reproduce from the repository root on macOS or Linux, set `SCRATCH`
to a private absolute directory. Use the absolute debug dependencies
directory `DEPS` and matching `libsemaprax-*.rlib` path `RLIB` from the
chosen build. The recorded run used Python 3.15.2. The driver converts
Linux peak RSS from KiB to bytes.

```sh
t=benchmarks/cross-language-v1/landscape
export TMPDIR="$SCRATCH"
rustc --edition 2021 -L "dependency=$DEPS" --extern "semaprax=$RLIB" "$t/echo_probe.rs" -o "$SCRATCH/echo_probe"
python3 -IB "$t/echo_cost.py" --probe "$SCRATCH/echo_probe" --scratch "$SCRATCH" > "$SCRATCH/echo-cost.json"
```

## Offline audit

Run `python3 -IB audit.py` here to check table bytes, catalogue identities,
repository pins, task coverage and prior paths. With a local tar.gz of the
pinned catalogue add `--archive /path/to/languages.tar.gz` to compare all
identity fields directly. The audit reads front matter without extracting
files. It cannot attest to the accuracy of upstream claims.

Catalogue identity data adapted from Alasdair Allan and contributors,
[Agent Languages](https://github.com/aallan/agentlanguages/tree/1256e750a2f9be12309afb5d1595fb08ac9b389e),
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). We retained names,
slugs and project links, omitted SEMAPRAX and added projects, pinned sources,
proposed tasks and prior studies. No endorsement is implied.
