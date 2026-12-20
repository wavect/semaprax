# What can an agent verify about a compiler it just wrote?

Status: experiment record covering translation from postfix expressions to checked source.

Audience: compiler contributors, tool authors and reviewers.

19 December 2026 · [Walkthrough](../proofs/postfix/README.md) · [Measured responses](../proofs/postfix/linux-observations.json) · [Grammar record](../proofs/postfix/grammar-observations.json)

An agent translating an expression needs to know which input was accepted,
which instruction first diverged, and whether a second reader can reproduce
the result cheaply. This review tests those questions with an original
[compiler written in SEMAPRAX](../proofs/postfix/compiler.spx). The strongest
remaining gap is a proof connecting actual emitted bytes to the model.

## What changed upstream

Rattle main remained at [3237c1496](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56).
The snapshot listed 141 open issues and 111 open pull requests. I compared
the listings with the [seventh review](RATTLE-SEVENTH-REVIEW.md) and read the
compiler example alongside selected issue reports and proposals. These are
community reports and proposals. Open status gives no assurance of acceptance
or reproduction.

- [Issue 258](https://github.com/anthropics/rattle/issues/258) raises the
  difficulty of building a compiler without giving a failing program or
  command. Rattle already ships [exprc][exprc]. A useful response is an
  executable example where a reader can identify the first failed step.
- [Apple PR 3](https://github.com/anthropics/rattle/pull/3) now qualifies its
  proof claims. Its description points out missing constraints on memory
  changes and the gap between a Mach-O record and parsed bytes. An execution
  on a device and a theorem over such a record answer different questions.
  Here the observed executable hashes, input language, model and unchecked
  boundaries have separate descriptions.
- [Issue 154](https://github.com/anthropics/rattle/issues/154) describes a
  consumer that plants defects to judge evidence. A value-only test misses
  swapping the two references in `55-`. Testing the exact ordered dependencies
  catches it. [Issue 214](https://github.com/anthropics/rattle/issues/214)
  reinforces the need to identify the checker and the scope of each claim.
- [Issue 31](https://github.com/anthropics/rattle/issues/31) describes losing
  exact proof context during summarization. [Issue 64](https://github.com/anthropics/rattle/issues/64)
  argues for structured diagnostic output. A reader can retrieve one operation
  with its dependencies, or reconstruct a full trace offline after a restart.
  The two operations have different costs and fidelity.
- [Issue 85](https://github.com/anthropics/rattle/issues/85) and [PR 114](https://github.com/anthropics/rattle/pull/114)
  illustrate how different arguments may denote the same effective environment.
  For a source map, whitespace changes offsets even when the value is identical.
  This experiment binds the exact input and output and treats a changed
  spelling as a different pair.

## Where the Rattle theorem starts and ends

The [reader][parser] splits whitespace-delimited signed constants and named
operations, pops the right operand before the left and requires a single
result. [Evaluation][eval] uses wrapping words and includes bitwise operations.
The [library contract][library] relates a parsed expression to executable
bytes whose behavior prints the signed decimal result and a newline.

The [logical functions][twins] give both the interpreter and compiler one
specification. Each needs its own connection to that specification. As the
[proof breakdown][passes] explains, one pass establishes the value in a
register. A second pass takes code with that property and produces the
executable. Instruction encoding is checked against the machine model.
The [process specification][process] assumes a valid host and launch,
permission for writes and exit, an open output descriptor and successful
writes. The [driver][driver] reads input and publishes the file. The
[trust discussion][trust] places functional parsing and driver behavior
outside the theorem.

The SEMAPRAX experiment deliberately uses a smaller language with exact
signed arithmetic. Only single digits, addition, subtraction, multiplication
and negation are admitted. It emits canonical source that the ordinary
toolchain checks. It adds finite evidence at the parser and CLI boundary,
three execution observations per selected program and an inexpensive way to
inspect a translation. Rattle's example reaches substantially further in its
proof about executable behavior. No Rattle binary or matched model workload
was run in this review.

## Which checks would detect a bad translation?

| OPT issues | Evidence on this branch | Limit |
| --- | --- | --- |
| [1055][1055] and [1056][1056] | The translator appends one binding per accepted token. An independent Python stack and exact module reader check every operand, name, return and byte. Swaps with equal values, extra code and stale references are rejected. | Both implementations could share a mistaken design assumption. |
| [1062][1062] | The pinned corpus contains 1,971 unique inputs. The native translator agreed on 356 successes and 1,615 refusals with exit 2, empty stdout and exact stderr. | Exhaustive only through length four on `27+-*~`, supplemented by all 300 one-digit binary combinations, nonzero single ASCII bytes and boundary cases. Sets overlap. |
| [1057][1057] | Nine independently validated modules preserved canonical formatting and graph bytes. Interpreter, native and Core Wasm returned the expected values on all 27 executions. Fourteen separate refusal and usage controls passed. | Only these nine checked cases were executed. There was no execution of arbitrary grammar outputs. |
| [1058][1058] and [1063][1063] | Lean proves expression evaluation, arithmetic bounds, packed-index equations and agreement of the temporary store with stack evaluation. | The logical state and packed representation are modeled separately. The source parser, actual serializer, toolchain and machine behavior remain outside the theorems. |
| [1059][1059] | A trace identifies the first inconsistent instruction when one exists. Retrieval preserves exact byte offsets, operand order and original ordinals. | For malformed framing there may be no corresponding instruction. A digest only detects substitution relative to a trusted prior value. |
| [1060][1060] and [1064][1064] | Two pinned vocabularies count full responses. Decoding the compact recipe must reproduce source, generated program and full trace bytes before counting. | The recipient needs a compatible local reader. It shares code with the validator. |
| [1061][1061] | The [walkthrough](../proofs/postfix/walkthrough.sh) checks both formatting and acceptance, as suggested by [Rattle issue 7](https://github.com/anthropics/rattle/issues/7). CI compares new results with the published records. | Native linkage, Node and Clang fingerprints are retained for diagnosis but can vary across hosted images. |

The operation limit matters. A tree with `n` leaves needs at least `2n - 1`
instructions. At 31 instructions it has at most 16 leaves. Every subtree
has magnitude at most `9^16 = 1,853,020,188,851,841`, inside signed i64.
The translator keeps up to eight temporary identifiers in base 32, newest
first. The packed value stays below `2^40`. Separate depth distinguishes a
zero identifier from an empty stack. A binary operation uses the second
identifier as the left operand, drops two identifiers and pushes the next
fresh one. This order matters even when addition masks a mistake.

## What is worth sending to an agent?

Each cell gives cl100k_base / o200k_base tokens from tiktoken 0.12.0. The
focused column selects the third instruction or the last if earlier and
includes its transitive dependencies. The final instruction depends on all
instructions here. Its separate counts and the raw byte lengths are in the
[record](../proofs/postfix/linux-observations.json).

| Case | Generated source | Graph | Full trace | Focused | Recipe |
| --- | ---: | ---: | ---: | ---: | ---: |
| sample | 79/79 | 2880/2968 | 129/129 | 97/97 | 68/68 |
| subtract | 49/49 | 1745/1796 | 94/94 | 94/94 | 57/57 |
| negative | 49/49 | 1746/1798 | 94/94 | 94/94 | 60/60 |
| balanced | 87/87 | 2983/3073 | 139/139 | 96/96 | 60/60 |
| zero | 30/30 | 1132/1164 | 72/72 | 72/72 | 55/55 |
| depth | 163/163 | 5449/5615 | 222/222 | 75/75 | 63/63 |
| multiplication | 315/315 | 10396/10714 | 418/418 | 89/89 | 80/80 |
| token_limit | 360/360 | 16611/17154 | 389/390 | 95/96 | 61/62 |
| whitespace | 30/30 | 1126/1158 | 69/69 | 69/69 | 54/54 |
| **Sum** | **1162/1162** | **44068/45440** | **1626/1627** | **781/782** | **558/559** |

On all nine cases the full trace is longer than generated source. For local
replay the recipe cuts aggregate trace delivery by about 66% under either
tokenizer. Four small examples still favor generated source if the reader
just wants the program. For the long multiplication, an agent that cannot
run a decoder can inspect the first product for 89 tokens. That subset omits
later computations. A full graph also answers questions absent from any
trace. The numbers cover response payloads only. They exclude installation,
request tokens, model turns and local reconstruction time. They establish
neither model success rates nor comparative Rattle token costs.

## Reproduction and limits

The [first replay](https://github.com/wavect/semaprax/actions/runs/50546815604)
exposed the trace overhead. The [extended check](https://github.com/wavect/semaprax/actions/runs/50547150104)
passed grammar replay but failed the first binding proof. Explicit missing
operand cases fixed it. The [recorded run](https://github.com/wavect/semaprax/actions/runs/50547286196)
at `02c7b526f` supplied both JSON records. The [walkthrough and drift checks](https://github.com/wavect/semaprax/actions/runs/50547762288)
at `62fd8fe2e` passed all 16 Python tests, repeated the bounded replays and
checked the three Lean files. The reported theorem dependencies were confined
to `propext` and `Quot.sound`.

The [workflow](../.github/workflows/opt-postfix.yml) uses Linux x86-64
SEMAPRAX v0.10.1 at `d3fa1dab7` and Lean 4.34.0. Provisioning needs network
access. The isolated compiler, corpus, measurement and Lean processes run
with private networking, 1,400 MiB memory limits and swap disabled. The
release compiler was used to build the new translator. No branch compiler
rebuild, full gate, production support or product matrix upgrade is claimed.

The next proof obligation is a refinement from the packed stack and emitted
text to the reference store, including byte offsets, final stack cardinality
and refusal. A separate machine theorem would still need target semantics,
observable I/O and explicit host assumptions. Additional token experiments
should include the cost of installing or explaining the decoder and compare
successful repairs on matched tasks.

[exprc]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/README.md
[parser]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/cli/src/parse.rt#L9-L84
[eval]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/src/expr.rt#L34-L69
[library]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/src/lib.rt#L25-L36
[twins]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/specs/Twins.antt#L15-L36
[passes]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/README.md#L104-L130
[process]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/specs/Process.antt#L96-L111
[driver]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/cli/src/main.rt#L18-L36
[trust]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/README.md#L131-L134
[1055]: https://github.com/wavect/semaprax/issues/1055
[1056]: https://github.com/wavect/semaprax/issues/1056
[1057]: https://github.com/wavect/semaprax/issues/1057
[1058]: https://github.com/wavect/semaprax/issues/1058
[1059]: https://github.com/wavect/semaprax/issues/1059
[1060]: https://github.com/wavect/semaprax/issues/1060
[1061]: https://github.com/wavect/semaprax/issues/1061
[1062]: https://github.com/wavect/semaprax/issues/1062
[1063]: https://github.com/wavect/semaprax/issues/1063
[1064]: https://github.com/wavect/semaprax/issues/1064
