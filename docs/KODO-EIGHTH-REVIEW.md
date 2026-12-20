# Kōdo review 8 | What can an agent safely infer from one response?

Status: Comparative review.

Audience: compiler and developer tooling contributors.

[Upstream snapshot](https://github.com/rfunix/kodo/tree/a39961b478b0b7999ef19307e6844f2fc1f9c81a) · [Earlier review](KODO-SEVENTH-REVIEW.md) · [Draft PR](https://github.com/wavect/semaprax/pull/1022)

The upstream revision remained `a39961b`. The [open issues](https://github.com/rfunix/kodo/issues)
still concerned [skills](https://github.com/rfunix/kodo/issues/57),
[intent plugins](https://github.com/rfunix/kodo/issues/41) and
[agent communication](https://github.com/rfunix/kodo/issues/35). There were
no open pull requests at inspection. We looked at what an agent integrating
these tools can actually rely on when editing a function, running a test
or choosing an implementation. The results changed three decisions.

## Select the function by identity before editing

Kōdo's [definition and reference handlers](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/goto.rs#L12-L65)
consult the type checker's indexes using the word at the cursor. Its
[rename helper](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/rename.rs#L64-L84)
collects occurrences of that word. This distinction matters when a function
and a parameter share a spelling. The goal for SEMAPRAX was to show the
caller exactly which occurrences a rename would change.

The [new operations](EDITOR-CALL-SITES-V1.md) bind a verified callee and
caller ID to each lexer token. In the CRLF test, the compiler selected the
declaration and four calls, two of them in a postcondition. It left the ID
string, comment, parameter and local value intact. The rename preview had to
match the existing semantic patch preflight and the hash of the reconstructed
candidate. The extension host also changed the document while a second
compiler process was preparing rename edits. The provider discarded the stale
answer and left the saved file untouched. See the [editor checks](../editors/vscode/test/extension-host/call-sites.js).
This covers standalone direct calls in the documented profile. Kōdo's LSP
serves a broader editor interface. Project-wide refactoring and dynamic
dispatch remain outside these new providers. OPT #1232–1236.

An agent that needs one definition and its use count can now ask
`editor-buffer at OFFSET`. The extension still needs the entire index to
validate all rename edits. These [measurements](../benchmarks/cross-language-v1/kodo/site_cost/local.json)
include the full JSON response, digest and newline. The last call was selected
each time. OPT #1237.

| Calls | Index bytes | Lookup bytes | Index tokens, o200k | Lookup tokens, o200k | Lookup tokens, cl100k |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 368 | 322 | 125 | 111 | 110 |
| 16 | 1,373 | 323 | 392 | 108 | 107 |
| 128 | 9,065 | 326 | 2,594 | 108 | 108 |

At 128 calls, one answer saved 95.8% of the index's o200k tokens. With one
call the saving was 11.2%. Sending the source repeatedly still costs input
bytes and verification time. An agent asking many questions about the same
snapshot can amortize the full index. This comparison concerns two SEMAPRAX
responses. It makes no claim about model accuracy, latency or Kōdo LSP cost.
[Reproduce the response measurements](../benchmarks/cross-language-v1/kodo/site_cost/README.md).

## Check which behavior an assertion can distinguish

Kōdo's [test generator](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/generate_tests.rs#L130-L176)
provides test scaffolding and leaves parts of the oracle to the author.
We supplied actual assertions in both languages and changed one branch at a
time. The function returns 10 at zero and 20 elsewhere. The weak suite checks
zero. The stronger suite adds one check at 1. In SEMAPRAX the runner first
requires a passing baseline and compares checked graphs to isolate a body
change at `demo.choose`. It rechecks assertion interfaces and executes every
supplied eligible root. Each Kōdo program uses ordinary `assert_eq` tests.

| Program | Zero only, both languages | Zero and one, both languages |
| --- | --- | --- |
| Baseline | 1 passed | 2 passed |
| Return 11 at zero | 1 failed | 1 failed, 1 passed |
| Return 21 elsewhere | 1 passed | 1 failed, 1 passed |

All six `kodoc test` invocations exited 0, including the three runs with failed
assertions. The [command implementation](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/test.rs#L1020-L1040)
reads the generated test binary's status. The observation here is specific to
these six runs and this tool build. The comparison verifies the named rows,
counts, failure operands and exit together. A process-only check would have
missed every failure. Both languages detected the same changes when given
the same assertions. The SEMAPRAX improvement is the repeatable record of
which changes survived and why a candidate was refused.

The [runner](../scripts/graph_review/MUTATION.md) separates invalid inputs,
runtime errors and inconclusive outcomes. A contract failure can come from
a callee. A surviving mutation can be equivalent under all supplied inputs.
The [two SEMAPRAX runs](../benchmarks/cross-language-v1/kodo/mutation_comparison/local.json)
agreed across the standalone and [paired experiment](../benchmarks/cross-language-v1/kodo/mutation_comparison/local-paired.json).
[Reproduction](../benchmarks/cross-language-v1/kodo/mutation_comparison/README.md) · OPT #1229–1231 and #1238.

## Separate process startup from work size

The previous comparison checked individual outputs. Here each native process
computes a rolling checksum over varying inputs. We tested 30 binaries using
one warmup and 30 measured launches each, for 930 checked observations.
Two extra binaries changed GCD to return one more. Both changed the 250-input
checksum from 988,530 to the independently predicted 897,918. The recorded
runner uses blocking wait with an alarm deadline. An earlier polling wait
clustered short runs around its backoff intervals and was discarded.

The table reports process wall time in milliseconds on one arm64 Mac running
macOS 26.5.1. The last column is the median and middle 50% of 30 measurements
at the largest size, with inclusive quartiles. Zero-work times are separate
observations. The rows use each compiler's default native settings and retain
the fixture contracts.

| Workload | Implementation | No work, median | Largest count | Median [Q1, Q3] |
| --- | --- | ---: | ---: | ---: |
| GCD | SEMAPRAX | 2.045 | 250,000 | 7.545 [7.369, 7.753] |
| GCD | Kōdo upstream | 2.905 | 250,000 | 18.528 [18.418, 18.639] |
| Fibonacci | SEMAPRAX iterative | 1.993 | 250,000 | 2.778 [2.660, 2.877] |
| Fibonacci | Kōdo hand-written iterative | 2.891 | 250,000 | 8.074 [7.917, 8.514] |
| Fibonacci | SEMAPRAX iterative | 1.980 | 2,500 | 1.944 [1.860, 2.019] |
| Fibonacci | Kōdo upstream recursive | 2.883 | 2,500 | 12.966 [12.886, 13.128] |
| Integer square root | SEMAPRAX original | 1.816 | 250,000 | 8.681 [8.638, 8.741] |
| Integer square root | SEMAPRAX short | 1.769 | 250,000 | 12.959 [11.755, 13.017] |

[Upstream Fibonacci](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v007.ko#L7-L17)
recurses. The iterative control removes that algorithm mismatch.
[Upstream GCD](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v008.ko#L7-L18)
uses quotient, multiplication and subtraction where SEMAPRAX uses remainder.
The no-work rows show why subtracting two medians can give a misleading
per-call estimate. At 2,500 inputs the iterative SEMAPRAX median was even
slightly below its zero-work observation. Process startup, runtime libraries,
code generation, contract checks and scheduling can all affect these times.
The disassembly audit captured eight listings and retained prefix evidence,
truncated for the three Kōdo binaries. It cannot prove elimination or
retention of every intended call. These results establish neither portable
speed superiority nor production machine-code correctness.
[Commands and limits](../benchmarks/cross-language-v1/kodo/batched_native/README.md) ·
[All samples](../benchmarks/cross-language-v1/kodo/batched_native/local.json) · OPT #1225–1228.

## Why the shortest source lost time

The [upstream fixed-step function](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v010.ko#L7-L23)
missed exact floors in the earlier review. We excluded it from this timing
comparison. Among SEMAPRAX variants, removing the unconditional steps made
the source shorter but left a division in both the loop condition and the
update. The [third variant](../benchmarks/cross-language-v1/kodo/batched_native/quotient.spx)
computes `q = n / value` once per estimate. While `value > q` it averages
those two values and refreshes `q`. The zero case still bypasses division.
The stable ID, precondition and exact-floor postcondition are unchanged.

We timed all three again in one separate run. All six possible orders were
used equally often. Compare rows within this run. The two tokenizers
agreed on the source counts.

| SEMAPRAX source | Tokens | Zero work, ms | 250,000 inputs, median ms [Q1, Q3] |
| --- | ---: | ---: | ---: |
| Original | 183 | 2.162 | 9.066 [8.999, 9.175] |
| Shortest | 147 | 2.127 | 13.365 [13.274, 13.445] |
| Carried quotient | 157 | 2.107 | 8.892 [8.793, 8.985] |

Ten more tokens than the shortest version recovered the measured regression.
The small difference from the original warrants replication. Prefer the
carried quotient for this example when both size and throughput matter.
The interpreter, native executable and Core Wasm agreed on 18 valid inputs
including the largest signed 64-bit integer and rejected both negative
probes on each backend. The [follow-up data](../benchmarks/cross-language-v1/kodo/batched_native/local-quotient.json)
preserve all 186 additional process observations, source costs, boundary
results and tool hashes. This is a benchmark fixture. Production compiler
optimizations and backend proofs are unchanged. OPT #1239.

The [later review](OPT-FOLLOW-THROUGH.md#comparing-the-same-work) completed
all eight disassemblies and ran fixed property inputs in both languages.
It also [measured response size](OPT-FOLLOW-THROUGH.md#where-an-agent-can-spend-fewer-tokens)
at the editor definition provider.
