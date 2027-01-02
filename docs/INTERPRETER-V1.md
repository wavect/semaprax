# Reference Interpreter v1

Status: versioned bounded reference; the completion matrix owns product status.

Audience: language users, tool authors, and compiler contributors.

`semaprax interpret` runs one selected function from a verified single-file
module. It reads checked HIR and needs no native or Wasm toolchain. The
function must have an explicit ID, be monomorphic and effect-free, and use the
admitted scalar boundary. Functions it calls need no `@id`. This is a
deterministic, read-only development aid, not target execution, a debugger,
JIT/AOT compilation, hot reload, or source mutation. The
[completion matrix](COMPLETION-MATRIX.md) owns its product status.

Default `semaprax run <file>` selects the verified declaration named `main`
and forwards its persistent identity to pure, stdout, and source-command
execution. A renamed helper retaining `app.main` cannot replace that entry.
The source-run entry seam admits an automatically assigned identity for that
exact `main`; explicit `interpret --function` and retained-call admission keep
their explicit-identity requirement.

### Functions without `@id`

Default `run`, `interpret` and `interpret-strings` call functions written
without `@id`, with the result `run --native` gives. The evaluator uses the
revision's automatic identity only to find the callee; the envelope names the
selected entry and no callee. The callee still needs an admitted signature and
body.

An explicit identity is still required to select a function with `--function`,
and for every reachable function on routes that record, export or replay
identities: `--failure-site`, `--contract-trace`, Project execution, Project
test cases, Project command-line programs, public API evaluation, retained
calls and resumable evaluation. They refuse with `SPX-F102`
(`automatic_identity` for the selection, `unsupported_callee` for a callee)
and name the function and the `@id` to add.

## Command

```sh
semaprax interpret <file> --function name|stable-id [--arg literal]... [--max-bytes N]
```

- `--function` (exactly once) selects one function by display name or
  persistent stable ID; an unknown token fails closed (`SPX-F102`).
- `--arg` repeats once per parameter in declaration order. A literal is
  `true`/`false`, a canonical optionally negative decimal integer (optionally
  suffixed `i32` or `u8`, exactly the suffixes the language lexer admits),
  a floating-point literal in the language grammar (required fraction,
  optional exponent, optional `f32`/`f64` suffix, finite value only), or a
  `char` literal in the language's escape syntax (`\n`, `\r`, `\t`, `\0`,
  `\'`, `\\`, `\u{...}`). A literal binds only to the parameter type it
  canonically denotes — bare decimals are `i64`; non-canonical, out-of-range,
  or mismatched literals fail closed (`SPX-F103`).
  Signed integer input accepts `-0` and `-0i32`. The interpreter echoes
  these as `0` and `0i32`. Floating-point `-0.0` retains its sign bit.
- `--max-bytes` (default 64 KiB, bounds follow the Agent Context byte limits)
  bounds the whole envelope. Overflow fails closed with `SPX-F104`; output is
  never truncated.

To evaluate several expressions and named values against one module, use the
opt-in [expression session](EVAL-SESSION-V1.md). It can also use the
[imports of one Project source](EVAL-SESSION-V1.md#project-sessions).

## Explain a refused entry

An ordinary `SPX-F102` refusal names the first expression that the interpreter
does not admit. Use `--explain-admission` to see where that expression is, how
the entry reaches it, and which other expressions are refused.

```text
semaprax interpret <file|project> --function <name|stable-id> --explain-admission [--revision <revision>] [--max-bytes N] [--json]
```

This runs no program, tries no other backend and grants no effect. It takes no
`--arg`, because it decides about the entry and not about a call. Exit 0 means
`admitted`, 1 `blocked` or a diagnostic, and 2 a usage error. Without `--json`
the same facts are printed for a person.

The decision and `primary` come from the admission check of the ordinary route:
`interpret` for a file, and for a Project the calculation route of `run` on the
[joined program](PROJECT-PROGRAM-V1.md). That route also tries the internal
String profile, as `run` does. A function available only to a test module
cannot be selected on that route. Only after a refusal does the report check
the remaining reachable expressions.

The `semaprax.interpreter-admission.v1` JSON object has these fields.

- `authority` is `none`. `revision`, `route` (`interpret` or `run`) and `entry`
  say what was asked.
- `decision` is `admitted` or `blocked`. `profile` is `canonical` or
  `internal_strings` for an admitted entry, and null otherwise.
- `primary` has the `code`, `reason`, `message` and `help` of the ordinary
  refusal.
- `blockers` starts with the primary one; the others follow by path length.
  Each has its `reason`, the `function` that contains it, the revision-scoped
  `expression` ID and the `location` of that expression. `expression` is null
  where the signature of the entry is refused.
- `path` is one shortest call path from the entry, as declaration IDs. Each
  step after the first has the place of its `call`; a generic one also names
  its `instance`. At each function, callees are taken in the order of their
  IDs, which decides between equal lengths. A function value counts as a call
  of every function it can hold.
- `path_length` counts all steps. At most 32 are shown. `path_omitted` then
  gives the `count` that is left out `after` that many steps.
- `omitted` counts the blockers that did not fit in `--max-bytes`. Paths are
  shortened before the first blocker is left out. `decision` and `primary`
  never change with the limit.

Places have `file`, `line`, `column` and the byte interval `[start, end)`. In a
Project they name the source file of the module. A place is null for code that
the compiler added.

`--revision` binds the question to a graph revision, such as the one of an
earlier report. Another source is refused with `SPX-F106`, and a file that
changes during the command is refused too. `--max-bytes` has the limits of
`interpret`, includes the final LF and refuses with `SPX-F104` where not even
`primary` fits.

Limits:

- The body of a refused callee is not searched, which `unobserved` says. Repair
  the callee and ask again.
- Unreachable functions are not listed.
- Programs that `run` starts as commands because of their `permit`, retained
  calls and Project profiles have other admission checks. This report does not
  describe them.
- An admitted call can still fail or exhaust its budget.

The [focused regressions](../tests/interpreter_v1/admission_explanation.rs)
compare the report with the ordinary refusals. Their two-blocker application
needs two refused runs with the diagnostic alone and one report here.

## Locate a failed contract

Use `--failure-site` to find the exact clause and arguments for one
concrete scalar call. The interpreter retains the selected failure from
the same invocation that produced the normalized outcome.

```sh
semaprax interpret examples/meaning.spx --function math.add --arg -19 --arg 23 --failure-site > failure.json
semaprax interpret examples/meaning.spx --function math.add --arg -19 --arg 23 --failure-site --verify failure.json
```

Both commands exit 1 and print the same report. The first `requires`
expression in `math.add` is `left >= 0`. Its failing frame binds `left`
to `-19` and `right` to `23`. If a parent invoked `math.add` with those
values, the outer arguments and failing arguments would be listed
separately. This command works without generating a wrapper function.

```text
semaprax interpret <file> --function <stable-id> [--arg <literal>]... --failure-site [--max-steps N] [--max-bytes N] [--verify <receipt>]
```

Use an explicit persistent ID of at most 512 bytes and up to 256 scalar
arguments of at most 256 bytes each. Borrowed strings and byte slices are
excluded from this input route. The checked source snapshot and its final
recheck each admit up to 1 MiB. The step budget defaults to 1,000,000
and permits 1 through 160,000,000. The response budget includes the final
LF and defaults to 64 KiB, with limits of 2 KiB and 16 MiB. Oversized
reports are refused in full.

The single `semaprax.failure-site.v1` JSON line carries these fields.

- `authority` set to `none`, `revision` and `source` using the usual
  interpreter source digest domain.
- `function`, the selected ID, and `arguments`, ordered name, type and
  rendered value triples using the interpreter's scalar encodings.
- `max_bytes`, `max_steps`, `steps_used` and the ordinary `outcome`.
- `site`, either `null` or the selected failing frame. It names the
  actual `function`, `phase` (`requires` or `ensures`), zero-based
  `index` within that phase and revision-scoped expression ID `clause`.
  Its ordered `arguments` follow the [project frame value conventions](PROJECT-TEST-CASES-V1.md#contract-failure-detail).
  Owned and borrowed payloads remain summarized.
- Within `site`, `text` is the exact checked expression slice at the
  half-open UTF-8 byte interval `[start, end)`, including internal line
  breaks. The corresponding `range.start` and `range.end` contain
  zero-based `line` and UTF-16 `character` for editors. LF, CRLF and
  bare CR each count as one line break.

A return exits 0. A failed call, fuel exhaustion or call-depth limit
exits 1 with a report. Only contract failures have a site. Arithmetic
traps and capacity outcomes do not imply a failed clause. Verification
reads one bounded regular file, runs the same command afresh and compares
the entire LF-terminated report byte for byte before printing. Changed
source bytes, arguments, budgets or forged output invalidate replay.
Refusals exit 1 with no report. Invalid CLI options exit 2. A match
preserves the original return or failure status and grants no repair,
proof or publication authority. See the [focused regressions](../tests/interpreter_v1/failure_site.rs).

`semaprax run <file>` prints the same facts for people on standard error,
after its status line:

```text
  contract: requires x > 0 in trace.inner
  arguments: x = 0, valid = true
  source: trace.spx:4:34
```

Clause text and argument lists longer than 4096 bytes are cut, with the
number of omitted bytes. Standard output, exit codes and `run --json` do not
change. Runs with `--policy` or `--profile` keep only their status.

## Locate a run-time fault

Every other language failure ends `semaprax run` with the expression that
failed: an overflow, a division by zero, an index or slice bound, a text
offset, a refused conversion.

```text
  fault: v[i] in fault.at
  operands: index 7, length 3
  source: fault.spx:2:64
```

- `fault` is the expression as written, so `v[i]` and `total += i` keep their
  short form. It names the function that contains it. A fault in a generic
  instance is located in the template; one in a closure names the function
  the closure is written in.
- `operands` are the values the operation had already received. Nothing is
  evaluated again. They follow the rule of contract arguments: a scalar is
  shown, while text and data appear as kind and length. The line is absent
  when the evaluator did not keep the operands. Programs declaring a type
  named `Secret` or the stable identity `std.auth.secret` omit runtime fault
  operands throughout the evaluation because scalar projections can cross
  calls. The fault status and location remain available.
- When an HTTPS operation itself fails, the fault shows the operation name
  with `(<redacted>)` and no operands. The interpreter keeps the function and
  source position. This also covers literal URLs or request data inside the
  call. A separate failure evaluating an argument has its own diagnostic.
- When compiler-owned work inside a block failed, only the function is named.

Project `run` and `test` print the same lines, with the path of the module
that contains the expression. JSON envelopes and `--failure-site` (whose v1
`site` describes contract clauses) do not change, and neither do statuses.

Native code keeps only the kind of a failure. After such a failure,
`run --native` replays a program without `permit` in the interpreter, from the
text it compiled and within the default step budget, and prints the location
as found by that replay. The status of `run --native` is then 1, as on the
interpreter ([rule](TEXT-TOOLKIT-V1.md#exit-status-and-the-value-of-main)). Programs with
effects are never replayed: the program itself says, after the kind, that
`semaprax run <file>` with the same arguments and input reports the place, and
that this performs its effects again. Native Project tests and executables made
by `build` print the kind only.

A contract failure needs no replay for its clause: every native executable
prints the clause of the function or class method and the arguments. For a
program without `permit`, `run --native` adds the same `source:` line as
`run`, from the replay.
[Tests](../tests/interpreter_v1/runtime_faults.rs) cover the routes.

## Optional contract trace

```sh
semaprax interpret <file> --function <stable-id> --contract-trace [--max-bytes N]
```

This separate route selects a checked zero-argument `i64` function in the
legacy resolved evaluator. It takes no `--arg` values. The separate [internal strings trace](INTERPRETER-INTERNAL-STRINGS-V1.md#contract-trace)
uses a distinct schema. The ordinary trace bounds the source snapshot and its final recheck
at 1 MiB. The selector may occupy at most 512 bytes. The evaluator's existing
fuel, depth, failure selection and left-to-right rules still apply.

One JSON line uses `semaprax.contract-trace.v1` with the graph `revision`,
source digest `source` (same domain as ordinary interpret), requested
`function`, `outcome`, `events` and `dropped`. A return value here is a
JSON signed 64-bit integer. Use an integer-preserving reader. Each event
names the resolved function and expression ID (`clause`), phase (`requires`
or `ensures`) and outcome (`passed`, `failed` or `aborted`). Events follow
completion order. An interrupted evaluation inside a clause is aborted.
A clause that never began produces no event. A false clause remains the
selected contract failure.

The trace retains a prefix of at most 4,096 events. Each identifier is
limited to 512 bytes. A conservative escaped-byte budget reserves 4,096
bytes for framing. Smaller budgets can therefore return no events. The
`dropped` count includes every omitted event. Oversize final output,
including the LF, is refused. A successful return exits 0 even if events
were dropped. An observed execution failure exits 1. Use the
[verification audit](../scripts/verification_audit/README.md) with
`--strict --reached` to reject missing or truncated observations and replay
the report. This line is outside the ordinary interpretation envelope and
has no independent proof or commit authority.

## Step profile

```sh
semaprax run <file|project> --step-profile N
```

This counts interpreter steps per function, a deterministic measure of work
without timing noise. After the program's own output, stderr receives the total
and the `N` most expensive functions (1 through 1000):

```text
step profile: 1520 steps in 3 functions
      1400 steps       20 calls  app.inner
       110 steps        1 calls  app.main
omitted: 1 functions, 10 steps
```

A step counts for the function whose contract or body is evaluated, not for its
caller; argument evaluation counts for the caller. The counts add up to
`steps_used`. Rows are ordered by steps and then identity. Instances of one
generic function share a row, and a closure has its own. Stdout, the exit
status, `--json` output and `--max-steps` accounting are those of a run without
the option. A run that fails or exhausts its budget still prints the profile of
the steps it used; a program that never starts prints none. Steps are not time
on any backend. `--native`, `--caps` and `--profile` are refused.

## Call trace

```sh
semaprax run <file> --call-trace N
```

Use this to tell which of two helpers ran first or which invocation failed.
After the program finishes, the interpreter writes one JSON line to stderr
with the first `N` events (1 through 4096). This example adds line breaks for
readability.

```text
{"schema":"semaprax.call-trace.v1","source":"sha256:…",
 "limits":{"events":4096,"bytes":262144},
 "events":[
  {"event":"enter","call":1,"depth":0,"function":"app.main"},
  {"event":"enter","call":2,"depth":1,"function":"app.leaf"},
  {"event":"fail","call":2,"depth":1,"function":"app.leaf",
   "reason":"language_failure","domain_id":"semaprax.contract.v1","code":1},
  {"event":"fail","call":1,"depth":0,"function":"app.main",
   "reason":"language_failure","domain_id":"semaprax.contract.v1","code":1}],
 "omitted":0}
```

- `call` numbers the calls of the evaluation from 1 in order of entry, so two
  calls of one function differ. `depth` counts the calls around it.
- `enter` comes after the arguments and before `requires`. `return` comes after
  `ensures`. A call inside a contract clause is a call like any other.
- `fail` ends a call without a result. Its `reason` is `language_failure` with
  the status, `fuel_exhausted`, `call_depth_exceeded`, `cancelled`,
  `text_limit_exceeded` or `refused`. The first `fail` is the innermost call;
  its callers follow with the same reason. A call refused by the depth limit
  never started and has no event.
- `tail_call` is a [self tail call](SELF-TAIL-CALLS-V1.md). It restarts the
  running call with the same `call` and `depth`, and that call ends once.
- `source` is the digest of the evaluated text, in the domain of `interpret`.
  Program arguments and other inputs are not named, not even by a digest.

Events omit arguments, results, input values and messages. The order and
number of calls can still reveal information about sensitive inputs. Functions
without `@id` have an automatic identity, which holds only for that `source`.
Instances of one generic function share an identity. Identities are written in
ASCII with JSON escapes.

The report reserves 512 of its 262,144 bytes for the envelope. At the first
event that would exceed the remaining bytes or the event count, it stops
recording and counts that event and all later events in `omitted`. A truncated
trace can end in the middle of a call. The same source, inputs, options and host
answers give the same bytes.

Nothing runs for the trace alone, and no file is written. Stdout, the exit
status, `--json` output, `--max-steps` accounting and the first failure are those
of a run without the option. As with a step profile, every function runs from
its source, so the one difference of [scalar functions](#scalar-functions), a
machine stack that ends before 256 frames, applies. Provided text functions
therefore show as calls; `f64_shortest_text` and `string_to_f64`, whose charge is
fixed, show without the calls inside them. A program that never starts has no
trace. If a program leaves its last line on stderr open, a line feed precedes
the trace. Losing the optional report leaves the program's exit status intact
and never causes the interpreter to run the program again.

Only an interpreted run of one source file has this trace. Projects, `--native`,
`--caps`, `--policy`, `--profile` and `--step-profile` are refused with status 2,
and `test` and `interpret` do not know the option. It has no replay or export
and is no evidence about another backend.
[Tests](../tests/interpreter_v1/call_trace.rs) cover the route.

## Provided text functions

`string_split`, `string_lines`, `string_words`, `string_chars`, `string_count`,
`string_replace`, `string_join`, `string_ends_with`, `string_repeat`,
`string_pad_left`, `string_pad_right`, `string_trim_start`, `string_trim_end`,
`string_trim_chars`, `vec_index_of_string`, `vec_reverse_string`, `vec_sum_i64`
and `vec_sum_f64` are SEMAPRAX source that the compiler adds to a file. The
interpreter runs a call of one as a single operation and charges the steps and
the stage semantic work that the source would use.

The source stays the authority. A call that would fail, or that the remaining
step budget or stage work does not cover, runs the source from its first step,
so the status, its position and `steps_used` are those of the source. So does
every call while something watches single steps: a trace, a contract trace, a
call trace, a step profile, cancellation, or a materialization budget. Before the first use in
an evaluation, the operation and the source run on fixed arguments, uncounted;
if value, steps or work differ, that function keeps its source.

`f64_shortest_text`, the text of an `f64`, and `string_to_f64` have a fixed
charge instead. Their sources take up to several thousand steps for one long
number, and how many depends on its digits.

| Call | Steps |
| --- | --- |
| `f64_shortest_text(value)` | 100 |
| `string_to_f64(text)` | 100, and one for each byte of `text` |

These are the steps on every route, watched or not. The value is that of the
source: where a text budget or reported stage work counts what happens inside,
the source gives it, and its steps are left out. Everywhere else the operation
is compared with the source at its first use, and
[`check_f64_text.py`](../scripts/check_f64_text.py) compares both with Python on
millions of values. Neither takes call depth below its own frame. A file that
declares one of these functions itself runs, and pays for, what it declares.

`string_to_i64_radix`, the generic `vec_reverse<T>`, `vec_copied_i64` and its kind, and the other decimal,
statistics and mathematics functions always run their source.

## Scalar functions

A function whose parameters, result, bindings and calls are all `i64`, `i32`,
`u8`, `usize`, `char`, `f64` or `bool` runs in a second form: instructions over
registers, lowered once in an evaluation. It covers arithmetic, comparisons,
`&&`, `||`, `!`, `if`, `while`, `for` over a range, `break`, `continue`,
`return`, calls of such functions, `requires` and `ensures`, the bit operators
`&`, `|` and `^`, and checked conversions. A function with anything else keeps
the walk over its resolved source, and so do all functions that call it.

The form gives the value, `steps_used` and stage semantic work of the source. It
answers only calls that succeed. Where the source would fail, find a clause
false, or pass the step budget, the stage work or the call-depth limit, the form
gives up and the source runs from the first step of that call; such a function
has no effect, so nothing has to be undone. Every status, position and operand is
therefore that of the source. A trace, a contract trace, a call trace, a step profile,
cancellation, a `decreases` check, a decision of a test, or a metered command
keeps every function on its source.

One outcome can differ, and only in one direction. The form needs no machine
stack for calls. Where the source would end with `call_depth_exceeded` because
the machine stack ran out before 256 frames, the form can succeed. It never
refuses a call that the source admits. The 256-frame limit is the same.

### Scalar loops

A loop of any other function runs in the same form when everything that it
evaluates is one of these scalars. It may also read

- the length and the elements of a vector, `xs[i]`, and `for x in xs`;
- the cells and row lengths of a `Vec<Vec<T>>`;
- the scalar fields of the rows of a vector and of a record.

A loop that makes or changes a text, a map, a vector or a record, calls a
function that is not scalar, matches a variant or uses `?` keeps its source.
Loops inside it are tried by themselves.

The first eight iterations run from the source. Before the next test the form
takes the scalar variables of the loop, and it stores back those that it
assigns when the loop has ended. Until then it has changed nothing. An overflow,
an index out of range or a limit therefore makes the form give up, and the
source runs from that test with the status, position, operands and steps that it
always had. A `return` in the loop ends the form, which stores its variables;
then the source of the `return` runs, whatever it returns.

## Admission model

The separate opt-in [Internal String Interpreter v1](INTERPRETER-INTERNAL-STRINGS-V1.md)
adds `interpret-strings` with a distinct report identity. It does not change
this command's admission, output, or replay rules.

The selected function must have an explicit stable identity, be monomorphic,
declare no effects, take only by-value direct parameters of the admitted
scalar types and return one direct scalar value. It may also take `borrow str`
or `string`, written as a JSON string of at most 64 KiB, and return a `string`,
reported with type `string` as a JSON string. A callee that takes or returns a
`string` is still refused here. Mixed scalar signatures are admitted. The closure scan checks every reachable callee against the
internal admission rules, including the bounded carrier rules below. A callee
may have an [automatic identity](#functions-without-id).
Anything else fails the whole command closed (`SPX-F102`)
with exactly one closed reason: `automatic_identity`,
`generic_function`, `declared_effects`, `unsupported_parameter_mode`,
`unsupported_parameter_type`, `unsupported_result_type`, `generic_call`,
`import_call`, `record_construction`, `variant_construction`,
`record_update`, `record_projection`, `match_expression`,
`try_expression`, `place_projection`, `unsupported_callee`,
`unsupported_scalar_operation` (the backend-unlowerable shapes:
`f32`/`f64`/`u8` remainder and `char` arithmetic), or `unsafe_boundary`
(Unsafe Boundary Mechanics v1 statements are outside the admitted surface).

Inside that profile the interpreter evaluates the full admitted scalar
surface: `let` (including Explicit Mutation v1 `let mut`) and assignment
statements, blocks with proper scoping, `if`, lazy `&&`/`||`, unary negation
and logical not, every admitted binary operator with strict left-to-right
evaluation order and sticky first-failure selection, `i64`/`i32`/`u8`/
`char`/`f32`/`f64`/`bool` literals, requires/ensures contracts (evaluated in
order at entry and after body success respectively, with `result` bound for
ensures), checked arithmetic over `i64`/`i32`/`u8` reusing the compiler's
exact `runtime_status` normalization table, total IEEE-754 arithmetic for
floats, and calls to other admitted functions (including recursion).

### Bounded Copy record carriers

The interpreter admits local Copy records and classes built from admitted
scalars, fieldless variants and nested Copy carriers. It checks declaration
identities and type substitutions and bounds cycles, nesting and total field
work. Supported uses include construction, named field reads, direct scalar
field stores and immutable `with` updates. Internal calls can pass Copy
records under their own signature checks. The selected entry remains scalar.

A direct constructor of a flat record with one to eight scalar or `string`
fields can also project a field when the record owns text. This includes
`(2, "a").1`. The interpreter evaluates every initializer in order, moves the
selected value out of the fresh record and drops its siblings.

A field of a temporary Copy record can itself be a bounded Copy record.
For example, `pair_of(x).spread.low` evaluates the call once and reads
the two fields in order. The outer record must pass the bounded construction
check, be Copy and require no cleanup. Each projection checks the actual
field identity and its declared type. The temporary class rule stays flat.

Other temporary reads, including function and method results such as
`f(p).x`, require a flat Copy record or class, with or without `@id`.
The interpreter checks no generic parameters or arguments, one through eight direct scalar fields, and
by-value ownership of the base and result. The selected field identity
and type must match the declaration. Even one nested sibling excludes the
class from this temporary read profile (`SPX-F102`, `record_projection`).
The check is local to expression evaluation. Collection element
admission stays unchanged.

An [inheritance upcast](CLASS-INHERITANCE-V1.md#value-semantics-and-upcasts) runs
when the class is a Copy value. Inherited methods and `super` calls therefore run
with their contract clauses, in and outside loops. Any other upcast refuses with
`SPX-F102` (`record_projection`).

An update evaluates its base once and evaluates replacements from left to
right in source order. The first failure stops the update. Each replacement
must name a distinct declared field and match its substituted type. The
result keeps all other fields. Existing bindings retain their earlier
values even if a later statement mutates the base or result. Synthesized
[record invariant checks](RECORD-INVARIANTS-V1.md) also apply to updates
inside other clauses.

A pure internal call may return an owned `string` from a single record
parameter when that parameter already meets the interpreter's bounded record
admission and ownership rules. This includes Copy records and admitted owned
records containing String or sealed Option/Result leaves. The selected public
entry boundary is unchanged; String-only parameters and other String-returning
signatures remain in the explicit internal-strings profile. Contracts and
cleanup are evaluated in their normal order. The focused record replay test
passed locally for both Copy and owned inputs, a failed postcondition and
an unsupported direct String parameter.

A [flat byte record](OWNED-BYTE-RECORD-ALGEBRA-V1.md) uses the same
ownership checks with or without type arguments. An update consumes the
unique base, carries untouched buffers forward and releases displaced
buffers once. Replacing just a scalar also consumes the base. A
[covered field move](OWNED-BYTE-RECORD-ALGEBRA-V1.md#replacing-a-moved-buffer)
leaves an empty slot in the unique carrier until the update fills it.
For a [nested repair](NESTED-OWNED-RECORD-UPDATE-V1.md#replacing-a-partially-moved-subtree),
an empty slot may also represent a moved subtree. Only a direct replacement
of the containing outer field covers it. The interpreter still validates
the live siblings and requires complete incoming values. The
[update tests](../tests/language/owned_record_updates.rs) cover branch-selected
buffers and a failing scalar initializer after transfer. A record update
with a fixed byte array remains outside this profile (`SPX-F102`,
`record_update`).
The [Copy tests](../tests/interpreter_v1/copy_records.rs) compare field
values and first failures with native C11 and Core-Wasm. The
[invariant tests](../tests/language/record_invariants.rs) cover valid and
invalid updates.

### Local Copy-scalar variants

Local variants with only Copy-scalar payloads also admit construction and
by-value matching, including `Option<i64>`, `Option<bool>` and
`Result<i64, bool>`. `Option` and `Result` take each Copy scalar; a declared
generic variant takes `i64` and `bool`. A record may hold a Copy `Option` or
`Result`, or a declared variant whose payloads are Copy scalars or Copy records.
The `Option` that `byte_get`, `str_byte_at` or `string_to_i64` returns is an
ordinary value of its type wherever it goes. Payload types are substituted
from the authenticated declaration index; ordinary HIR replay checks exact
case/field inventories and ownership before evaluation. Named values can be
matched repeatedly in loops and reused afterwards without cleanup leaves.
`tests/language/owned_string_loops_v2.rs` compares this behavior with native
C11 and retains non-Copy scrutinee and hostile ownership refusals. The
selected boundary, envelope schema, and callee-signature profiles are unchanged.

The interpreter also admits a value-mode single-arm record match with a scalar
result when its scrutinee has an exact authored monomorphic flat Copy record
type. The record has one through eight fields, each `bool` or `Option<bool>`,
with at least one optional field. The arm names the record and binds its
fields as in `match p { Policy { primary, backup, admin } => admin, }`.
This admission is interpreter-only and does not widen other record patterns,
payload types or backend profiles.

### Copy `Result` and `Option` propagation

Postfix `?` runs for the Copy profile the verifier admits: `Result<T, E>`
into `Result<U, E>` and `Option<T>` into `Option<U>`, with only direct Copy
scalar payloads. The interpreter checks the carrier, case and field
identities and both concrete instances before evaluation.

The operand runs once, in its ordinary left-to-right position. `Ok` and
`Some` produce the payload. `Err` and `None` skip the rest of the function
body and become its result, rebuilt in the enclosing return type. Every
`ensures` clause then checks that result, exactly as after a normal
completion. A failed clause selects the contract status.

`?` may also occur in the value of an early `return`. A named operand stays
readable after `?`. A loop may call a function that
uses `?`, but `?` inside a `while` condition or body is still rejected with
`SPX-T252`. The verifier also rejects `?` in contracts, `?` next to a live
owner and other payload types (`SPX-T218`). An owned value may follow a `?`:
`let first = parse(n)?; let text = "a";` releases nothing on the early exit. The owned `Result<Bytes, E>`
profile is [specified separately](OWNED-BYTE-VARIANT-ALGEBRA-V1.md). Any
other resolved shape is refused with `SPX-F102` (`try_expression`).
[Property tests](PROPERTY-TESTS-V1.md) and [hygienic generation](HYGIENIC-GEN-V1.md)
keep their own scalar-only profiles, which exclude `?`.
[The regressions](../tests/language/copy_try_engines.rs) compare values,
early returns and failures with native C11 and Core Wasm.

## Outcome envelope

`interpreter::interpret` returns one canonical compact JSON envelope plus a
returned/not-returned flag. The CLI prints the envelope and exits `0` when
the outcome is a returned value, `1` when the outcome is a normalized failure
status or a capacity kind (the command did not return), and `2` for usage
errors. Diagnostics during generation also exit `1`.

Payload members in fixed order: `schema`, `source` (`path`, graph
`revision`, domain-separated source digest), `function` (`stable_id`,
`name`), `arguments` echo (`index`, `name`, `type`, canonical `value`
string), `limits` (`max_bytes`, `max_steps`), `fuel` (`steps_used`,
`budget`, `exhausted`), `outcome`, and fixed `nonclaims`. The outer wrapper
is `{"schema","digest","bytes","payload"}` where `digest` is the
domain-separated SHA-256 of the exact payload bytes
(`semaprax.interpret.payload.v1`) and `bytes` is their length.

Outcomes:

- `{"kind":"returned","type":"<scalar>","value":"<canonical>"}` for successful
  evaluation, where the type is one of `i64`, `i32`, `u8`, `char`, `f32`,
  `f64`, `bool` and the canonical value grammar is per type: decimal for
  `i64`, the suffixed decimal (`610i32`, `253u8`) for narrower integers,
  `true`/`false` for bool, the canonical char literal for char, and the exact
  big-endian IEEE-754 bit pattern as lowercase hex (eight digits for `f32`,
  sixteen for `f64`) for floats;
- `{"kind":"failed","status":{...}}` carrying the exact compiler-owned
  normalized status (`semaprax.status.v1`) selected by checked arithmetic or
  a false contract clause — the same statuses the native C11 and Core-Wasm
  backends report;
- `{"kind":"fuel_exhausted"}` when the step budget is consumed before the
  evaluation finishes; each expression node, statement, and contract clause
  consumes exactly one step (library default 1,000,000; `run` has
  160,000,000 and a case of `test` 10,000,000), exhaustion pins
  `steps_used == budget`, and exhausted evaluations are fail-closed capacity
  facts, never language statuses. For a person, `run` without `--json` repeats
  an effect-free evaluation with a larger budget (20,000,000 steps, or four
  times a given one of at least that, up to 160,000,000) and names the steps it needs. Runs
  with effects are not repeated and name only the budget;
- `{"kind":"call_depth_exceeded"}` at the fixed call-depth ceiling of 256
  SPX frames. A [self tail call](SELF-TAIL-CALLS-V1.md) reuses its frame, and a
  function with a [large frame](SELF-TAIL-CALLS-V1.md#functions-with-a-large-frame)
  counts as several. A call that could outgrow the evaluation stack has the same
  outcome kind. For a person, the first case reads `exceeded the 256-frame
  call-depth limit`, and the second `ran out of evaluation stack space at call
  depth N, before the 256-frame limit`. When a function is denied entry,
  the human diagnostic also names that function and its stable ID, followed
  by the declaration's line and column when available. These identify the
  callee, even through a wrapper. The diagnostic escapes control characters
  and truncates fields after 512 characters. It consumes the recorded site
  once, without replay. The v1 outcome carries no site. Native C and Core Wasm
  name the same declaration [on request](CALL-DEPTH-SITES-V1.md).

Evaluation runs on a thread with 512 MiB of reserved stack so that the depth
ceiling is reachable: 256 calls inside expressions of 100 levels fit even in an
unoptimized build. The reservation is address space; only pages a program
reaches use memory. On a host that refuses it, for example with a low `ulimit
-v`, the thread gets 64 MiB, and a call in deep expressions can run out of stack
space earlier. This changes nothing else about the output bytes. An embedder
that evaluates a program with effects does so on its own thread, and should give
that thread `interpreter::evaluation_stack_bytes()`.

## Replay verification

`interpreter::verify_envelope` independently recomputes the outer payload
digest over the exact serialized payload bytes, re-checks the declared byte
count, and replays every closed derivation inside the payload: exact member
sets for every object, argument/return value grammars per declared type,
fuel-budget bounds and the invariants `steps_used <= budget` and
"`exhausted` implies `steps_used == budget`", `fuel.budget ==
limits.max_steps`, the closed outcome-kind vocabulary, and exact
reconstruction of failed statuses from the closed compiler-owned v1 tables.
Every object must have unique decoded member names. For example, an
argument with both `value` and `\u0076alue` fails with `SPX-F106` even
when the two values agree and the payload digest matches. The deepest
containers are argument objects and failure statuses, four levels including
the envelope. Both argument echoes and returned integers must use the
emitted spelling, so integer negative zero fails replay. These checks
preserve the legacy reader's existing whitespace allowances.

The digest covers the exact payload bytes. Echo-only fields (paths,
display names, step counts) are not independently re-derived.
`verify_envelope_against_source` additionally binds the current source bytes
to the embedded source digest, failing closed (`SPX-F106`) on drift.
Neither check authenticates the producer or runs the function again.
Someone who can replace the payload and digest can still supply different
well-formed echoes.

All diagnostics use the previously unused `SPX-F1xx` family:
`SPX-F101` options, `SPX-F102` selection/admission, `SPX-F103` arguments,
`SPX-F104` budget exhaustion, `SPX-F105` fail-closed evaluation guards,
`SPX-F106` envelope consistency or replay failure.

`SPX-F105` is not the source-facing limit for owned-byte allocation sites.
The Portable Indexed Byte Data v1 verifier admits at most 16 `bytes_copy`
allocation-producing sites on an executable path and refuses a seventeenth
site with `SPX-T267` before this evaluator runs. The evaluator repeats that
same 16-site and 1,048,576-byte payload ceiling only as a post-verification
defense-in-depth guard for an impossible resolved-HIR state; it must not make
an ordinary authored source overage appear as an `SPX-F105` backend accident.
The source/HIR boundary fixtures are owned by the portable byte-data profile.

## Evidence

Executable evidence lives in `tests/interpreter_v1.rs` plus module tests in
`src/interpreter.rs`: a 28-row backend-parity corpus proving the interpreter,
native C11 at `-O0`/`-O2`, and Node/Wasm produce byte-identical result/status
transcripts (full scalar surface versus native; the whole-program
web-profile subset versus all three producers), pinned golden envelope and
fuel-exhausted envelope digests over `examples/meaning.spx`, determinism,
fuel-exhaustion accounting, the call-depth ceiling, every admission reason,
argument diagnostics, per-field tamper rejection including re-signed
forgeries, drift binding, and CLI exit-code contracts. Toolchain-dependent
parity legs skip when clang or Node is unavailable unless
`SEMAPRAX_REQUIRE_INTERPRETER_BACKEND_PARITY` is set.
`tests/language/interpreter_scalar_widen.rs` adds a 24-row widened-surface corpus
with the same producer contracts.

## Scalar admission widening (2026-08-23)

The admission profile is widened from direct `i64`/`bool` signatures to all
seven primitive scalar types — `i64`, `i32`, `u8`, `char`, `f32`, `f64`,
`bool` — for by-value parameters and results, including mixed signatures
(e.g. `fn f(a: i32, b: u8) -> f64`). This is an admission change only: the
engine already evaluated these types inside admitted bodies, its arithmetic,
statuses, fuel accounting, and evaluation order are unchanged, and the
envelope schema stays `semaprax.interpret.v1` with no structural member
added (the payload carries no admission-description field). Replay is
extended additively: previously accepted envelopes still verify byte-for-byte
under the same rules.

Canonical value renderings per type: integers echo as decimals, with narrower
integer widths always carrying their explicit suffix (`-7i32`, `255u8`) so
every rendering replays uniquely against one closed grammar; chars render in
the language's canonical escape syntax (`'a'`, `'\n'`, `'\u{2603}'`); floats
render as their exact big-endian IEEE-754 bit patterns (`f32` eight lowercase
hex digits, `f64` sixteen), which makes `-0.0`, infinities, and NaN payloads
directly observable without trusting any platform's decimal formatting.

Nonclaims of this widening: no records, variants, generics, effects,
or Option/Result returns are admitted; `--arg` binding stays exact (a bare
decimal canonically denotes only `i64`; narrower widths require their
suffix; float literals must carry the matching precision); engine arithmetic,
status normalization, and backends are untouched; and NaN-producing
arithmetic (e.g. `0.0 / 0.0`) remains outside the cross-backend bit-exactness
guarantee because hardware default-NaN generation and Wasm/V8 canonicalization
need not agree on sign or payload — such programs are evaluated with total
IEEE-754 comparison semantics everywhere, but their NaN bits are not pinned
across producers.

Nonclaims: no JIT/AOT/Cranelift or any machine-code emission, no incremental
persistence, no hot reload, no debugger mapping, no target execution, and
read-only evaluation only. See also
[EXPLICIT-MUTATION-V1.md](EXPLICIT-MUTATION-V1.md) for the mutation forms the
interpreter shares and [PROPERTY-TESTS-V1.md](PROPERTY-TESTS-V1.md) for the
AST-level analysis sibling.
