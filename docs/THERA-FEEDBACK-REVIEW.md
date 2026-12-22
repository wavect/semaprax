# Thera IV · Repair costs, warnings and navigation

Status: Comparative review.

Audience: compiler and agent tooling contributors.

The [previous comparison](THERA-WORKFLOW-REVIEW.md) counted a successful
validation and tested a single rejected member. This time all six entry
points contain mistakes at once. How expensive is it to locate every
error, fix it and verify the corrections?

## One failed check and one successful recheck

**Brief feedback saved 101 of 711 `o200k_base` tokens per cycle
(14.2%).** This held for both the original programs and the six edits.
With `cl100k_base` the difference was 104 of 709 tokens (14.7%).
Source-bound JSON cost 94–97 more `o200k_base` tokens than Thera.
Its extra fields include the digest, diagnostic code, message, suggestion
and byte range.

| Six failures followed by six corrections | Sent, o200k | Received, o200k | Total, o200k | Total, cl100k | Total bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| SEMAPRAX brief, either set | 506 | 104 | 610 | 605 | 1,515 |
| Thera directory, either set | 588 | 123 | 711 | 709 | 2,105 |
| SEMAPRAX JSON, original | 504 | 301 | 805 | 800 | 2,160 |
| SEMAPRAX JSON, edited | 504 | 304 | 808 | 803 | 2,160 |

For example, the first answer was `1@76..87 SPX-T203 did you mean`
followed by the candidate `clip`. The interval covers the entire
misspelled call, including its arguments. The driver replaced only
the name. Thera identified `cliz` as undefined at line 3, column 12 of
`clip.thera`. Both tools located every injected error in one invocation.

The [recorded replies](../benchmarks/cross-language-v1/thera/feedback.json)
come from the local compilers. Each of the six [integer functions](THERA-REVIEW.md)
was checked twice in each language, once per set of call-site arguments.
For each set, the driver first replaced the last letter of the callee in
each entry point with `z`. It then restored the correct names. The
SEMAPRAX driver checked all six suggested names and applied the edits at
the original byte offsets. It required the result to equal the known
good bytes before checking again. The Thera driver checked the reported
filenames and missing names and restored the known good files. These are
scripted repairs. No model selected edits.

The cost model charges each tool twice for input. For SEMAPRAX it
encodes the literal command, LF and all six compact sketches as one
request each time. For Thera it encodes `thera check .` with LF and
each of the six compact files separately per attempt. It adds the
complete replies including the success confirmation. This measures a
client sending full new drafts. A client with a persistent checkout
can send a patch or just the command. No tool schema, shell escaping,
filesystem operations, SDK setup or model reasoning was charged.

### What the client can recover

Thera's [directory checker](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/main.thera#L365-L441)
reuses a session, visits files in sorted order, deduplicates messages
and separates warnings from errors in the summary. It checks files
and documentation, a wider operation than our independent sketches.
The explicit summary makes silent success distinguishable from no
work. SEMAPRAX keeps the small `ok N` success reply. The new
[review operation](EDITOR-SKETCH-V1.md#review-a-batch) also returns
one actionable failure per rejected member. The older `sketch-check`
stops on the first failure and remains useful when the client needs
only a verdict.

Use `--brief` with an immutable request held in memory. A consumer that
queues work or allows concurrent editing should pay for JSON and verify
the digest before using byte intervals. A range is unavailable for
synthetic text. A client should never interpret a failed request with
empty stdout as an empty list of diagnostics. This bounded all-or-nothing
response addresses a different need from Thera's proposal to
[stream workspace diagnostics](https://github.com/thera-lang/thera/issues/120).

## Warnings tested against the live frontend

The upstream [unused-variable pass](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/checker/checker.thera#L1794-L1822)
scans statements in reverse and tracks later spellings. Assignment
targets count as use. Parameters and underscore-prefixed locals are
exempt. A later use of the same spelling in a different scope can mask
an unused binding. This is a deliberately conservative policy.
We tested two open proposals for [discarded values](https://github.com/thera-lang/thera/issues/83)
and [underscore reads](https://github.com/thera-lang/thera/issues/84)
against both `check` and `lint`.

| Standalone function body, described by effect | Thera check | Thera lint | SEMAPRAX explicit lint |
| --- | --- | --- | --- |
| Discard `1 + 2` and return zero | Clean | 0 suggestions | `SPX-LINT001` |
| Bind `_hint` to 42 and return it | Clean | 0 suggestions | `SPX-LINT002` |
| Bind `_hint` to 42 and return zero | Clean | 0 suggestions | Clean |
| Bind `hint` to 42 and return zero | `unused-variable` | 0 suggestions | `SPX-LINT003` |
| Return `1 + 2` | Clean | 0 suggestions | Clean |

Thera catches unused ordinary locals by default and covers a broader
range of initializers. SEMAPRAX keeps [the rules](LINT-V1.md) opt-in.
Its discard advice excludes calls and arithmetic that can fail. The
underscore check follows resolved binding identities to direct reads.
The unused-local rule requires an immutable scalar literal and skips
ambiguous scopes. No diagnostic authorizes deleting a side effect.

A separate [scan of 34 repository examples](../benchmarks/cross-language-v1/thera/lint_examples.json)
verified every direct `examples/*.spx` file without a diagnostic. This
checks compatibility on existing examples. The positive probes above
establish detection on selected inputs. Nested projects were excluded
because checking their files as isolated programs loses manifest context.

## Navigation and import failures

Thera's [advertised LSP capabilities](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/server.thera#L916-L935)
include references. The open [hierarchy proposal](https://github.com/thera-lang/thera/issues/122)
suggests a useful question for review. Given one method, which functions
satisfy that obligation? Enumerating references by name cannot distinguish
unrelated protocols using the same method spelling.

- [Local hierarchy](EDITOR-HIERARCHY-V1.md) joins checked static
  conformance facts to the explicit IDs and spans of an unsaved module.
  Selecting a requirement filters out unrelated methods. Selecting a
  function works in reverse even if several protocols share it.
  Class queries return direct parents and children. The command makes
  no cross-project, runtime dispatch or LSP transport claim.
- The [owner qualification](https://github.com/thera-lang/thera/issues/117)
  and [lookup](https://github.com/thera-lang/thera/issues/118) discussions
  motivated using the provider module, declaration kind and explicit ID
  already held by the project graph. A unique owner can explain an
  incorrect module name. Repeating a target or alias identifies the
  earlier binding. No suggestion changes resolution.
- The [failed import discussion](https://github.com/thera-lang/thera/issues/110)
  concerns a secondary symbol error caused by a parse failure in another
  file. We found a related risk in our old hint. A matching module header
  could point to a broken or duplicate file. [Project hints](PROJECT-IMPORT-HINTS.md)
  now distinguish parse errors, mismatched identities and incomplete
  scans. Advice to add a source requires a unique parsed match in the
  bounded search. Only a new project check can validate that change.

## Scope and reproducibility

We checked [Thera at f2e29db](https://github.com/thera-lang/thera/tree/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592)
on 20 December 2026. The open PRs [224](https://github.com/thera-lang/thera/pull/224)
and [226](https://github.com/thera-lang/thera/pull/226) were dependency
updates. We used the same local Darwin arm64 runtime and self-compiled
frontend as the [first comparison](THERA-REVIEW.md), with the local
Rust 1.98 toolchain in place of upstream's 1.100 pin. The [reproduction guide](../benchmarks/cross-language-v1/thera/FEEDBACK.md)
explains how to repeat each observation.

The [execution replay](../benchmarks/cross-language-v1/thera/fourth.json)
checked the 12 paired cases and eight additional SEMAPRAX cases for
evaluation order, short-circuiting and contracts. The interpreter, native
C route and Wasm matched the expected outcomes. All three live receipts
reproduced byte for byte. Coverage ends at these local observations. Production machine-code
correctness remains unproven. Throughput and developer productivity
were outside this experiment.

## SEMAPRAX issues

- [#1868](https://github.com/wavect/semaprax/issues/1868) Query static protocols and their receiver types on unsaved source
- [#1869](https://github.com/wavect/semaprax/issues/1869) Connect requirements to their concrete implementing functions
- [#1870](https://github.com/wavect/semaprax/issues/1870) Navigate verified direct parent and child class relationships
- [#1871](https://github.com/wavect/semaprax/issues/1871) Bound hierarchy replies and reject unsupported or ambiguous selectors
- [#1872](https://github.com/wavect/semaprax/issues/1872) Identify incorrect provider, kind and unstable import targets
- [#1873](https://github.com/wavect/semaprax/issues/1873) Explain duplicate import bindings and name collisions
- [#1874](https://github.com/wavect/semaprax/issues/1874) Find the actual owner when an imported module name is wrong
- [#1875](https://github.com/wavect/semaprax/issues/1875) Stop recommending a broken or ambiguous unlisted provider
- [#1876](https://github.com/wavect/semaprax/issues/1876) Explain failed sketch checks with the actual compiler diagnostic
- [#1877](https://github.com/wavect/semaprax/issues/1877) Map draft diagnostics back through generated entry points and IDs
- [#1878](https://github.com/wavect/semaprax/issues/1878) Bind compact sketch reviews to exact input and enforce output limits
- [#1879](https://github.com/wavect/semaprax/issues/1879) Measure failed check and correction exchanges on both compilers
- [#1880](https://github.com/wavect/semaprax/issues/1880) Probe two proposed Thera warnings against live tools and controls
- [#1881](https://github.com/wavect/semaprax/issues/1881) Publish direct evidence for the fourth Thera implementation batch
- [#1882](https://github.com/wavect/semaprax/issues/1882) Offer explicit checked lint for one standalone program
- [#1883](https://github.com/wavect/semaprax/issues/1883) Warn only on provably inert discarded Copy expressions
- [#1884](https://github.com/wavect/semaprax/issues/1884) Identify actual reads of intentionally unused local bindings
- [#1885](https://github.com/wavect/semaprax/issues/1885) Exercise lint output bounds and scan the existing examples
- [#1886](https://github.com/wavect/semaprax/issues/1886) Offer concise error feedback alongside source-bound JSON for agent drafts
- [#1887](https://github.com/wavect/semaprax/issues/1887) Catch unused ordinary scalar locals without confusing deliberate discards
