# Sending four validation tasks without losing the last newline

Use [prepare.py](prepare.py) when the model responds with one JSON object.
The keys are `residue`, `interval`, `quotient` and `compose`. These are four
independent validation projects. They share a candidate identity, so do
not combine their source files into one project.

## Check a response

From this directory, set `SPX` to an absolute, trusted compiler path and
`SCRATCH` to a private absolute directory. The first example takes a
complete response from the [file bank](file-spx.json). The second
takes an [expression response](expr-spx-1.json).

```sh
jq -jr '.rows[0].answer' file-spx.json |
  python3 -I -B prepare.py --compiler "$SPX" --scratch "$SCRATCH"

jq -jr '.rows[0].answer' expr-spx-1.json |
  python3 -I -B prepare.py --compiler "$SPX" --scratch "$SCRATCH" --mode expressions
```

* `raw` preserves every decoded byte. A missing final LF can fail project
  admission with `SPX-G170`.
* `format-preview` checks the declaration and token restrictions first,
  then formats a private copy and checks the result.
* `expressions` supplies the fixed signature and helper, formats the
  expression in context and applies the same checks.

The reader accepts at most 65,536 bytes of UTF-8 JSON. Each decoded file
can contain 8,192 bytes and each expression 4,096. Duplicate, missing or
extra keys invalidate the request. The declaration prefix is fixed. The
body admits only the task's vocabulary and must pass the compiler.
Each candidate must also pass the three public examples. On refusal the
command exits 2 with no bundle on stdout. On success it emits one
`semaprax.validation-bundle.v1` object with mode, input and compiler
SHA-256 digests and `files[task].source` and `files[task].sha256`.
The caller owns any later publication. Public examples alone cannot
establish correctness.

## What changed in the model trial

The [earlier run](../README.md) asked for separate plain files. This run
used four-task JSON prompts with literal templates for
[SEMAPRAX](file-spx.txt) and [AILANG](file-ailang.txt). The string
escape `\n` survives outer whitespace trimming. The task grouping,
instructions and samples also changed, so the trial cannot isolate the
effect of the newline. Both languages passed 8/8 complete files as decoded
and 8/8 after separate formatting. The raw AILANG lane checks execution
under its own admission rules. It does not impose SEMAPRAX formatting.

The [expression prompts](expr-spx.txt) and [AILANG counterparts](expr-ailang.txt)
supply only the problem and expression conventions. Both languages scored
8/8 per round with local declarations and formatting. Round one ran
SEMAPRAX first. Round two ran AILANG first.

| Request | Haiku | Sonnet | Total input | Total output | Total tokens | Answer bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SEMAPRAX files | 4,056 | 2,637 | 2,793 | 3,900 | 6,693 | 2,005 |
| AILANG files | 3,593 | 2,004 | 2,463 | 3,134 | 5,597 | 1,522 |
| SEMAPRAX expressions 1 | 2,834 | 1,598 | 1,963 | 2,469 | 4,432 | 762 |
| AILANG expressions 1 | 2,868 | 1,557 | 1,943 | 2,482 | 4,425 | 731 |
| SEMAPRAX expressions 2 | 2,422 | 1,765 | 1,963 | 2,224 | 4,187 | 776 |
| AILANG expressions 2 | 3,077 | 1,631 | 1,943 | 2,765 | 4,708 | 739 |

Haiku and Sonnet columns count input plus output. In the two expression
rounds Haiku used 689 fewer tokens with SEMAPRAX. Sonnet used 175 more.
The combined difference was 514 fewer (5.6% of AILANG's 9,133). AILANG
answers were shorter in bytes in every row pair. Thinking, input cache
accounting and the CLI wrapper contribute to the token totals. The trial
is too small to rank languages.

## Replay without a model

[Collection settings](collection.json) record the Claude Code version,
model aliases, system prompt and order. The six banks keep all 12 one-turn
responses with resolved IDs and usage. The scorer records the digest of
each prompt and bank. It checks each candidate on the [parent trial's](../README.md)
three public, five held-out and 32 additional inputs. AILANG must pass in
the evaluator and strict bytecode VM. SEMAPRAX uses the Project adapter.
Each reference must pass all phases and each deliberately wrong control
must pass public examples and fail both later phases. The scorer can reuse
identical executions within one run. Timing is outside the comparison.

Use the parent trial's pinned AILANG v1.3.0 binary, macOS sandbox and
compiler for exact [receipt](results.json) verification. Run separately.

```sh
python3 -I -B replay.py --compiler "$SPX" --ailang "$AILANG" \
  --scratch "$SCRATCH" --verify results.json
SEMAPRAX_AUDIT_SCRATCH="$SCRATCH" SPX="$SPX" python3 -I -B test_prepare.py
python3 -I -B test_replay.py
```

Omit `--verify` for a fresh local receipt on another compatible toolchain.
A mismatch refuses the comparison without printing a replacement score.
