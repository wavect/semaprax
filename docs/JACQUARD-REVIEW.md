# Jacquard on effect rows, grants and comparing two versions by what they do

Status: Comparative review.

Audience: language, compiler and agent tooling contributors.

23 December 2026 · [Source snapshot](https://github.com/FriendMachine/jacquard-lang/tree/cc754690be8820869bc491d5c47bc159e1b05445) · [Core 0.4.0](https://github.com/FriendMachine/jacquard-lang/releases/tag/jacquard-core-0.4.0) · [Aver review](AVER-REVIEW.md)

**Follow-up, 26 December 2026.** The [25 December survey](https://github.com/wavect/semaprax/issues/3079)
at `00c562822` used help only for input combinations and call expectations.
The earlier [#3016 report](https://github.com/wavect/semaprax/issues/3016) at
`c66cba81f` records manual comparisons of unchanged and reordered stdout
writes. It does not report a manual Project comparison. The observations
below retain the original 0.13.0 results.

Two versions of a thermostat step return the same kind of answer. One leaves
the heater on after a lost sensor reading. Jacquard's `review branches`
runs both under every modeled reading, pairs the executions and prints the
one where the calls differ. SEMAPRAX found the same kind of difference with
`--replay`, but only for the single input that had been recorded, and it
stopped at the first call that differed. `assurance-diff` reported `pass`
for that change, as its non-claims say it will.

This review read Jacquard at commit `cc75469` (tag `jacquard-core-0.4.0`,
18 December 2026): the README, the release notes, `docs/release/0.4/LIMITS.md`
and `CLAIMS.md`, `docs/behavior-review.md` and four pages of the agent guide
under `docs/skill/`. **Jacquard was read, not installed or run**; the
transcripts quoted from its walkthrough are its own, which it says its test
suite executes. The SEMAPRAX observations come from one local debug build,
`semaprax 0.13.0`, on two scratch files. No model was called.

## What Jacquard is

A small functional language with algebraic effects, written in OCaml, with an
interpreter and a compiler that emits C. Every signature carries an effect
row, such as `(text) ->{net} text`. A handler answers an effect; the runtime
installs a root handler for a world effect only when the command line grants
it. Definitions are identified by a hash of canonical structure, so
formatting and local renames do not change identity. The README calls it "a
research prototype, not a production language". Apache-2.0, 123 stars.

## Effect rows and grants

| Question | Jacquard 0.4.0 (as documented) | SEMAPRAX (observed or documented) | Verdict |
| --- | --- | --- | --- |
| Is the signature complete? | Rows are inferred and checked through higher-order functions, closures and polymorphic rows. A signature that omits a performed effect is rejected. | `uses` must list every effect performed or called; a missing one is `SPX-E102`. Rows are not polymorphic. | Jacquard ahead on expressiveness. |
| Can a program define an effect? | Yes: `multi effect Plant where { read : … }`, answered by a handler that may resume once, never, or many times. | No. Effects are a closed compiler vocabulary. | Jacquard ahead. This is what makes its exploration possible. |
| What does a grant cover? | `--allow` takes eight names. `--allow fs` "currently grants the whole filesystem"; authority is effect-level. The `net` handler is a deterministic stub; no real adapter ships. | [`--caps` with a policy](HOSTED-COMMAND-BUDGETS-V1.md) grants named operations with minimum and maximum counts, publication limits and allowed directories for file reads. The same policy runs on the interpreter, native and Wasm. | SEMAPRAX ahead on granularity and on real hosts. |
| What happens without a grant? | The effect refuses before it executes. | With stdin granted and stdout not, the run exited 2 with `outcome: budget_denied` and `effect: process.stdout.write`; nothing was published. | Equal in substance. |
| Is there a boundary beyond the language? | LIMITS says grants "do not isolate hostile native code" and are no substitute for an operating-system sandbox. | The same holds; the policy meters the language's operations. | Equal, and both say so. |
| Preview without acting | `--dry-run` forwards reads, audits writes and network actions. | `--policy-preview` printed declared, granted and permitted effects with limits and digests, and ran nothing. | Different: theirs executes with writes withheld, ours is static. |

## Comparing two versions

The paired SEMAPRAX program reads stdin once and appends it to stdout. Version
2 appends it a second time. Both return `true`.

| Step | Observed |
| --- | --- |
| `run v1.spx --caps … --policy pol.json --record r1.json` | Recorded `stdin_read`, then `stdout_write`. |
| `run v1.spx … --replay r1.json` | Matched; exit 0. |
| `run v2.spx … --replay r1.json` | `command replay differs at call 2: recorded end, program stdout_write`; exit 2. The JSON receipt gives `calls: 2`, `source_changed: true`. |
| `assurance-diff v1.spx v2.spx --profile report-only` | `ci_status: pass`, no contract change. |

So an ordered effect difference is detected today. What Jacquard adds, per
its [walkthrough](https://github.com/FriendMachine/jacquard-lang/blob/cc754690be8820869bc491d5c47bc159e1b05445/docs/skill/walkthrough.md):

- **Many conditions, not one recording.** A cases file models each effect
  answer as a finite list. Both versions run on every path; the report counts
  `agree`, `differ-decision` and `differ-effect`, and prints old and new call
  sequences for a witness.
- **Declared exceptions.** `--allow-insert new:heater-off@lost@2@read` accepts
  one intended difference at one condition. The review then exits 0 and
  reports which pairs used the exception.
- **Honest partial results.** A capped review exits 2 with `status:
  exhaustive-incomplete` and the share left unexplored.
- **Export.** A witness becomes a test file that replays the recorded choices.
- **Trace properties.** `trace.each-followed(trace, OpAnswered("read", "none"),
  OpCalled("heater-off"), …)` states an ordering rule over calls. Our tests
  compare the whole of stdout with `@expect_stdout`.

Its limits are stated: results cover the declared inputs, model and bounds;
"missing outcomes remain invisible"; an exported regression "cannot establish
the final state of a real service"; nothing checks that the model in the cases
file equals the model in the tests.

## Two things the paired run showed on our side

- The first attempt declared only the two permits the program uses. `run
  --policy` answered `SPX-F102 … (unsupported_callee): hosted command requires
  exactly the Language Command I/O v1 permits` and advised `--native`. The fix
  was to declare all four command permits, two of them unused.
- A denied run without `--json` prints `SEMAPRAX language command failed` and
  nothing else. The effect name is only in the JSON receipt.

Both have since changed (#3016): see
[Hosted Command Budgets v1](HOSTED-COMMAND-BUDGETS-V1.md#run-a-command-under-policy).

## Not comparable, and not verified

- Jacquard has no ownership, no static contracts and, by its own LIMITS, no
  soundness or compiler-correctness proof. SEMAPRAX has no handlers.
- Canonical hashes and persistent `@id`s solve the same problem differently;
  neither was tested here.
- Not verified: that `review branches` produces the quoted output, the 1,194
  test cases a third-party catalogue cites for release 0.3.0, and any native
  execution. The
  release notes make "no claim about human review time or cost savings".
- No MCP server was found in the file tree; a TextMate grammar is present.

## Gaps

These requests record the gaps seen in SEMAPRAX 0.13.0.

**26 December 2026, `00c562822` help and subsequent specification review.**
The following changes supersede the original requests below. No new tests
were run for these notes.

* Items 1 and 3. `test --against` compares the ordered effect calls of two
  versions over declared inputs. `--allow` scopes a reviewed difference to a
  case, position, operation and kind of change.
* Item 2. A test can give several answers for one input. The
  [test specification](PROJECT-TEST-CASES-V1.md) caps the combinations at
  64 runs per test and treats incomplete coverage as a failure.
* Item 4. The interpreter checks `@expect_called`, `@expect_not_called`,
  `@expect_call_count` and `@expect_followed_by`. The latter requires a later
  second call for each first call. This alone cannot express every condition
  about the result of the first call. Native and Wasm refuse call expectations
  with `SPX-F118`.
* Item 5. [`test --from-recording`](PROJECT-TEST-CASES-V1.md#a-test-from-a-recording)
  converts supported recordings to a declared-input case.

**Follow-up to item 4 ([#3169](https://github.com/wavect/semaprax/issues/3169)).**
Jacquard’s [walkthrough at the reviewed revision](https://github.com/FriendMachine/jacquard-lang/blob/cc754690be8820869bc491d5c47bc159e1b05445/docs/skill/walkthrough.md)
uses `OpAnswered` to condition a later call on a particular answer.
The [later inventory](../benchmarks/cross-language-v1/landscape/projects.tsv)
pins a separate [README snapshot](https://github.com/FriendMachine/jacquard-lang/blob/07add54c1eb7ad6a81a9c471009f12c427a6fc2c/README.md).

SEMAPRAX’s four interpreter [call expectations](PROJECT-TEST-CASES-V1.md#select-reads-by-their-answer)
can now select empty or nonempty answers from `stdin_read`, `file_read`
and `file_read_text`. For example,
`@expect_followed_by("stdin_read=empty", "stderr_write")` requires a
stdin read, then a later stderr write for every empty answer. A nonempty
answer alone needs no write. These filters expose neither arbitrary
answer values nor failure predicates. Native and Wasm still refuse call
expectations with `SPX-F118`.

1. **[OPT] Compare two versions over declared inputs and report every condition where their effect calls differ**
   `--replay` compares one recording and stops at the first differing call.
   Add a command that runs both sources on a list of declared inputs and pairs the ordered calls.
   Print counts of agreeing and differing conditions and one witness with both call sequences.

2. **[OPT] Let a test declare several answers for one effect and run every combination**
   `@given_stdin` and `@given_file` take one text each.
   Accept a finite list per input and run the case once per combination, naming the failing combination.
   Report a capped run as incomplete with a non-zero exit, never as a pass.

3. **[OPT] Declare an intended difference when comparing two versions**
   A reviewed change that adds one write must not fail the comparison forever.
   Accept exceptions scoped to an operation, a position and an input, and report which pairs used each.
   An unused exception is an error.

4. **[OPT] State ordering rules over effect calls in a test**
   `@expect_stdout` compares the whole output; nothing says "every read that fails is followed by a close".
   Add expectations over the recorded call list: called, not called, followed by, count.
   Reuse the call names of `semaprax.command-recording.v1`.

5. **[OPT] Turn a recording into a declared-input test case**
   A recording replays through `run --replay` only, outside `semaprax test`.
   Generate a `test_` case with the matching `@given_…` and `@expect_…` attributes from a recording.
   Refuse recordings that hold calls the attributes cannot express.

6. **[OPT] Report added and removed effect calls in assurance-diff**
   A body that gains a second `stdout_append` passes with `ci_status: pass`.
   Add a section listing, per function, effects and compiler-owned effect calls added or removed.
   Keep it informational under `report-only` and failing under a stricter profile.

7. **[OPT] Run a policy command that declares only the permits it uses, and name the denied effect on stderr**
   Two unused permits were required, and the refusal said `unsupported_callee` with advice to use `--native`.
   Accept a subset of the four command permits, or say which permits are missing.
   Print the denied effect and limit in the plain-text failure, as the JSON receipt does.

## Evidence and limits

Jacquard: files read at `cc75469` through the GitHub API and raw content; no
build, no run. SEMAPRAX: `check`, `run --caps --policy` with `--record`,
`--replay`, `--policy-preview` and `--json`, and `assurance-diff`, on two
scratch files outside the repository. No full gate, timing or agent trial is
claimed.
