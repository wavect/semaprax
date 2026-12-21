# Which warnings should block a change?

Status: Comparative review.

Audience: compiler authors, agents reviewing patches and maintainers choosing lint policy.

21 December 2026 · [Prior study](INTENT-INTERACTIONS-REVIEW.md) · [Reproduction](../benchmarks/cross-language-v1/intent/LINTING.md) · [Exact responses](../benchmarks/cross-language-v1/intent/linting.json)

A single warning survived a change from `_hint` to `_other` in our
regression control. The total stayed at one, but the original finding
disappeared and a new one took its place. A count threshold would accept
the change. SEMAPRAX now catches it by pairing findings within each
persistent function, while a comment-only shift passes.

## What Intent checks

This fifth study uses [Intent c8933f0](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md), still the
upstream head when checked. The [open issue](https://github.com/lhaig/intent/issues/1)
covered a directory listing. The [pull request list](https://github.com/lhaig/intent/pulls)
had no open proposal to evaluate. We used the code and tests as the
behavioral reference. Both [contract integrity](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0047-contract-integrity.md)
and the [agent interface](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0049-agent-interface.md)
describe research proposals. A design goal alone cannot establish that
a command implements it.

[Intent's lint command](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/cmd/intentc/main.go#L876-L929) reads and parses
a module, then visits its syntax tree. This lets users ask for style advice
independently of type checking. Its [rules](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/linter/linter.go#L40-L225)
reach naming, entity invariants, traits, methods, enums and intent declarations.
That breadth remains valuable. This experiment targets top-level functions,
where there are direct counterparts in both languages.

We compared [five Intent functions](../benchmarks/cross-language-v1/intent/lint.intent)
with [five SEMAPRAX functions](../benchmarks/cross-language-v1/intent/lint.spx).
The ordinary checks accepted both. We left SEMAPRAX's default three lint
rules unchanged. They reported zero warnings here. The optional checked
review produced seven findings across six additional rules.

| Case | Intent lint | SEMAPRAX checked review |
| --- | --- | --- |
| `bare` has no contracts | Missing contracts | Missing contracts |
| `lower` has only a precondition | Silent | Missing postcondition |
| `spec` is read only by a precondition | Unused parameter | Contract-only parameter |
| `dead` is never read | Unused parameter | Unused parameter |
| `promise` ensures literal true | Silent | Identifies the clause and phase |
| `stuck` never changes | Mutable without reassignment | Same |
| Two branches declare `flag`, only one mutates it | Silent | Points to the second declaration |
| Entry function lacks contracts | Silent | Silent |

The [parameter check](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/linter/linter.go#L51-L75)
draws from [names in body statements](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/linter/linter.go#L338-L408).
A parameter used to constrain callers still matters to the API. Removing
it based on body usage alone can change the contract. The [mutation check](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/linter/linter.go#L285-L298)
collects assigned names and examines declarations in its immediate statement
list. In the paired control both local declarations are nested. The result
alone cannot isolate how much each implementation choice contributes.

SEMAPRAX joins source locations with resolved bindings, tracks assignments
by identity and separates body reads from contract reads. This is a
syntactic use check. An unreachable assignment still counts. The
[contract check in Intent](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/linter/linter.go#L171-L177)
asks whether either kind of clause exists. A precondition can constrain
the domain while leaving the result wholly unspecified. The extra review
rules identify that distinction and flag literal true. They cannot establish
that an arbitrary postcondition is useful.

An undeclared name is a useful negative control. Intent lint returned
`No lint warnings.` with exit 0. Intent check rejected `missing` with exit 1.
SEMAPRAX review emitted `SPX-T202` and exited 1 without a lint inventory.
Tools consuming either compiler should check the exit code before trusting
a clean result.

We also built [Intent's self-hosted linter](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/selfhost/linter/lint_main.intent)
with its Rust target and invoked it through `intentc lint --self-hosted`.
Its output, stream and status exactly matched the Go implementation for
both inputs. The [stage-two strategy](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0050-self-hosted-linter-strategy.md)
makes reproducibility across implementations an explicit goal. Our two
controls do not establish parity on Intent's entire grammar.

## What should an agent read first?

The compact listing preserves a line and exact starting byte for each
warning. In the example below, both parameter warnings are on the same
source line. The offsets make the distinction unambiguous.

```text
7 lint 0 compiler 0 incomplete
4@38 no contracts
10@86 no ensures
17@171 contract only spec
17@182 unused parameter dead
19@246 ensures true
21@265 never reassigned stuck
29@437 never reassigned flag
```

| Response | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Intent lint, either implementation | 326 | 90 | 90 |
| SEMAPRAX default lint | 128 | 56 | 56 |
| Checked summary | 31 | 9 | 9 |
| Checked lines | 200 | 57 | 57 |
| Checked brief with digest | 414 | 182 | 181 |
| Full review | 1,383 | 467 | 464 |
| Lines then full review | 1,583 | 524 | 521 |
| Brief then full review | 1,797 | 649 | 645 |
| Successful strict delta, brief | 304 | 105 | 104 |
| Successful strict delta, full | 2,055 | 869 | 860 |
| Delta brief then full | 2,359 | 974 | 964 |

On this fixture `--lines` used 33 fewer tokens than Intent lint in
both vocabularies. Intent repeats filenames and uses prose. SEMAPRAX
assumes the caller knows the one input file and uses short categories.
The inventories differ. The measurements describe what the user receives
on these programs, without grading quality by warning count. The JSON
brief costs more than either text listing because it preserves evidence
bindings. Request full JSON directly when the next step requires ranges,
IDs or an audit. With o200k, lines first saves tokens on average only if
fewer than about 88% of requests need the full report afterwards.

## From advice to a verified preview

For an immutable `_hint` read twice, the original fix planner requested
manual review. The [rename plan](LINT-RENAME-V1.md) located one declaration
and two direct reads. It removed precisely three underscores in memory,
checked the candidate and confirmed the expected remaining findings.
The preview returned 86 bytes of source. Comment-only drift invalidated
the old digest, and an existing `hint` kept the proposal manual. The
compiler never published a file. The plan and preview together cost
309 o200k or 306 cl100k tokens.

The [revision comparison](../scripts/verification_audit/LINT_DELTA.md)
then checked the preview against the original. Strict mode accepted one
removal and no additions. It retained the same finding across a comment
shift, rejected the equal-count replacement and refused to pass an
inventory that lost its explicit ID. Equal occurrences are paired in
source order within a function, rule and subject. This preserves counts
but cannot distinguish identical findings exchanging places. Unsupported
usage and dropped functions prevent a clean strict verdict.

These observations apply to the pinned local builds and standalone inputs.
They measure returned bytes and tokens. They do not measure throughput,
model accuracy, total session cost, arbitrary program equivalence or
production backend correctness. The [checked review](LINT-V1.md#checked-review)
lists the supported body shapes and limits.

## OPT issues

- [#2115](https://github.com/wavect/semaprax/issues/2115) Compare two lint reviews by persistent function identity
- [#2116](https://github.com/wavect/semaprax/issues/2116) Coordinate underscore-local renames with every resolved use
- [#2117](https://github.com/wavect/semaprax/issues/2117) Make lint debt counts multiplicity aware
- [#2118](https://github.com/wavect/semaprax/issues/2118) Identify unused scalar parameters in checked source
- [#2119](https://github.com/wavect/semaprax/issues/2119) Prevent captures and unsafe renames in lint proposals
- [#2120](https://github.com/wavect/semaprax/issues/2120) Distinguish missing postconditions from input-only contracts
- [#2121](https://github.com/wavect/semaprax/issues/2121) Fail strict review on fresh warnings or lost coverage
- [#2122](https://github.com/wavect/semaprax/issues/2122) Compare Intent lint behavior on matched contract and usage cases
- [#2123](https://github.com/wavect/semaprax/issues/2123) Distinguish specification-only parameters from dead inputs
- [#2124](https://github.com/wavect/semaprax/issues/2124) Recheck coordinated renames against original diagnostic evidence
- [#2125](https://github.com/wavect/semaprax/issues/2125) Expose literal true promises without calling them useful coverage
- [#2126](https://github.com/wavect/semaprax/issues/2126) Make compact change reviews replayable and source bound
- [#2127](https://github.com/wavect/semaprax/issues/2127) Measure lint output costs and review recovery with two tokenizers
- [#2128](https://github.com/wavect/semaprax/issues/2128) Report never-reassigned mutable scalar locals by binding
- [#2129](https://github.com/wavect/semaprax/issues/2129) Bind rename preview to the original source bytes
- [#2130](https://github.com/wavect/semaprax/issues/2130) Unify existing lint and new findings in a bounded review document
- [#2131](https://github.com/wavect/semaprax/issues/2131) Prove rename review is inert on rejected and hostile inputs
- [#2132](https://github.com/wavect/semaprax/issues/2132) Exercise lint comparisons on real revisions and hostile evidence
- [#2133](https://github.com/wavect/semaprax/issues/2133) Offer count-only and compact projections for lint agents
- [#2134](https://github.com/wavect/semaprax/issues/2134) Demonstrate a safe repair followed by a zero-regression lint comparison
- [#2135](https://github.com/wavect/semaprax/issues/2135) Bind the lint CLI help and refusal contracts
- [#2136](https://github.com/wavect/semaprax/issues/2136) Make unsupported usage analyses visible to callers
- [#2137](https://github.com/wavect/semaprax/issues/2137) Publish the fifth Intent study with reproducible local evidence
- [#2138](https://github.com/wavect/semaprax/issues/2138) Exercise scope and contract usage with real compiler regressions
- [#2139](https://github.com/wavect/semaprax/issues/2139) List actionable lint findings within Intent’s measured response budget
