# AILANG XXXV — what the compiler can check before execution

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

On 21 December 2026 we revisited [AILANG development](https://github.com/sunholo-data/ailang/tree/d63b0e52f0a12c4020d444128ce31aa1bbfa726b)
and used the pinned v1.3.0 executable for the [paired experiment](../benchmarks/cross-language-v1/ailang/model-bank/suite/paired/README.md).
The [previous comparison](AILANG-THIRTY-FOURTH-REVIEW.md) already tested
per-call limits in emitted native and Wasm programs. This pass examined
policy inspection, contract coverage and what models actually returned.

## Can an operator see the effective grant?

AILANG exposes [policy checking](https://github.com/sunholo-data/ailang/blob/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/cmd/ailang/policy_check.go).
A static inventory of SEMAPRAX effects could not tell an operator which
per-call limit a command would receive. For #2766 the [command preview](HOSTED-COMMAND-BUDGETS-V1.md)
shares admission with the live command. It identifies the source and policy
bytes, backend, grants, operation bounds, call scopes and publication rules.
An omitted grant has maximum zero. A granted operation without a ceiling has
a null maximum. The distinction matters when comparing configurations.

Preview never consumes stdin or includes argument values. It discards the
in-memory representation on compiled routes and launches no compiler or
runtime. A user must grant authority again on the live run. Eleven command
tests and the CLI help snapshot passed, including denial, malformed inputs,
redaction and source drift.

## Can an incomplete search hide a bug?

AILANG's [recursive depth option](https://github.com/sunholo-data/ailang/blob/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/cmd/ailang/verify.go#L25-L29)
defaults to two expansions. Counting frames alone tells us little about
which conclusions remain justified. For #2764 [bounded Copy variant verification](../scripts/graph_review/VERIFY-CONTRACTS.md#bounded-self-recursion-with-variant-signatures)
requires every admitted execution to stay within eight frames per function.
A reachable ninth invocation leaves the body incomplete. Mutual cycles
and recursive calls in contracts remain outside this profile.

For #2773 we reproduced a more subtle failure. Every positive Tick loops,
while Idle divides by zero. The initial checker returned exit 4 when Z3
selected a looping input. After the ordinary query finds a failing input,
the checker now tries to find one that avoids the cutoff. The same program
returns exit 3 with a replayed Idle division fault, while main remains
incomplete. The second query can change the witness only. It cannot
establish a proof. Nineteen verifier tests and 34 related checks passed.

For #2765 the [owned String checker](../scripts/graph_review/OWNED-VARIANTS.md)
visits every Boolean input tuple of a selected function and independently
replays it through the internal interpreter. A false length contract on a
branch unused by main is detected. Five tests passed. The compiler remains
responsible for ownership and cleanup. The checker has no backend authority.

Strict decoding exposed duplicate `ownership_mode` keys for explicit
matches (#2772). The [graph correction](OWNED-BYTE-VARIANT-ALGEBRA-V1.md)
distinguishes the scrutinee mode from `result_ownership_mode`. Live v22
owned and v32 borrowed graphs decoded without duplicate keys. Ordinary v16
output stayed byte-identical. Both proof examples replayed from fresh
receipts. All runtime guards remain in place.

## What did a smaller response save?

For #2767–#2771 and #2774–#2776 we scored 21 new Claude generations and eight
existing SPX answers. The [full record](../benchmarks/cross-language-v1/ailang/model-bank/suite/paired/results.json)
includes one refused response and its retry. Each of four tasks used three
public cases, five additional cases and 32 stress inputs. The AILANG
evaluator and strict bytecode VM agreed on all submitted answers and
deliberately wrong controls. The SPX route used the Project loader.

- AILANG passed eight raw files. All eight SPX files needed canonical
  formatting to pass. Supplying the declaration locally recovered seven
  first attempts and all eight after one retry. At 10,182 reported tokens
  including the retry, SPX used 90 more than full-file AILANG.
- Batching four expressions per request reduced SPX usage by 56.3% from
  that retry-inclusive expression run. Both languages passed eight of eight.
  The two SPX batches used 4,452 tokens versus 4,121 for AILANG. Answer sizes
  were 747 and 709 bytes respectively.
- Nine scorer tests passed. A second live run reproduced all 22,632 bytes.
  The expression assembler emitted a checked candidate for one answer and
  refused an ambiguous answer without writing a candidate.

These are two models on four small tasks. Tool overhead, thinking tokens,
formatter requirements and the supplied wrappers affect these totals.
The results cannot establish broad superiority, production machine-code
correctness or a general proof for recursive and owned programs. We checked
the CLI built directly with rustc from the branch sources. Full Cargo
integration, the Rust graph unit harness and the full gate were outside
this focused run.
