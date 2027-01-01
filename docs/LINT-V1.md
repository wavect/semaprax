# Standalone lint v1

Status: Command reference.

Audience: SEMAPRAX developers and agent tooling authors.

Run an explicit lint pass when reviewing a standalone module or a Project.

```sh
semaprax check example.spx --lint
semaprax check example.spx --lint --json
semaprax check example.spx --lint --fatal-warnings --json
semaprax check example.spx --lint --fix-plan --json
semaprax check my-project --lint --fatal-warnings
```

The pass runs ordinary source verification and HIR resolution first.
An error suppresses the advisory pass and the verified summary. The
ordinary `check` command, runtime behavior and project admission stay
unchanged. No program executes and no edits are applied.

Use the [checked review](#checked-review) for additional rules or
[preview a coordinated rename](LINT-RENAME-V1.md) for a read of an
underscore-prefixed local. Both are separate opt-in routes.

## Interpreting warnings

| Code | Finding | Review action |
| --- | --- | --- |
| `SPX-LINT001` | An intermediate Copy scalar expression statement discards an inert value. | Use the result or remove that statement. |
| `SPX-LINT002` | An authored local with a leading underscore has a direct read. | If the read is intentional, rename the binding and its uses. |
| `SPX-LINT003` | An immutable local initialized with a scalar literal has no references. | Use the binding or add a leading underscore for an intentional unused value. |
| `SPX-LINT010` | Text read from the environment reaches an output, directly or through functions of the file or Project. | Check whether the value may be shown. See [environment text](#environment-text-that-reaches-an-output). |
| `SPX-LINT011` | A loop copies the whole of one text in every pass. | Copy it once before the loop. See [repeated copies](#a-text-copied-in-every-pass). |
| `SPX-LINT012` | A contract clause holds for every value, so no result can falsify it. | State what the function requires or promises, or remove the clause. See [vacuous contracts](#contract-clauses-that-constrain-nothing). |
| `SPX-LINT013` | Unchecked input text becomes a path, a host, a URL, a command argument or the input of a command. | Check the text first. See [input text](#input-text-that-names-a-destination). |
| `SPX-LINT014` | A computed value is never read, or a call without effects is dropped. | Use the value, or start its name with an underscore. See [unread values](#a-value-that-nothing-reads). |
| `SPX-LINT015` | A `match` arm never matches, because the arms above it cover its values. | Remove, move or correct the arm. See [unreachable arms](#a-match-arm-that-never-matches). |
| `SPX-LINT016` | An `if` or `while` condition has only one possible value. | Compare with the intended value. See [constant conditions](#a-condition-with-one-possible-value). |
| `SPX-LINT017` | An `ensures` clause does not mention `result`, or no argument meets the `requires` clauses. | State the promise, or correct the bounds. See [empty contracts](#a-contract-that-says-nothing). |
| `SPX-LINT018` | Nothing in a loop changes its condition, a function calls itself with unchanged arguments, or a declared measure does not get smaller. | Change a value that is tested. See [endless repetition](#a-loop-or-recursion-without-progress). |
| `SPX-LINT019` | A function or a `permit` declares an effect that nothing needs. | Remove the effect from `uses` or `permit`. See [unneeded effects](#an-effect-that-nothing-needs). |
| `SPX-LINT020` | A `requires` clause of the called function refuses a literal argument. | Pass a value that meets the clause. See [refused arguments](#an-argument-that-a-contract-refuses). |
| `SPX-LINT021` | A value is replaced before it is read, both branches of an `if` are equal, or an `else if` repeats an earlier condition. | Correct one of the two places. See [lost and repeated code](#code-that-is-lost-or-repeated). |
| `SPX-LINT022` | The parser copied a text, because a name gives it away and is read again later. | Declare the parameter of the called function `borrow str`, or give the text away at its last use. See [String Plus v1](STRING-PLUS-V1.md#a-text-that-is-given-away-and-read-again). |
| `SPX-LINT023` | A name in a pattern, or a local in capitals, is the name of a constant and only binds. | Compare in a guard, or rename it. See [names of constants](#a-name-that-looks-like-a-constant). |
| `SPX-LINT024` | A `match` arm for `None` or `Err` returns `Ok` with an empty value, beside an arm that returns data. | Return the failure, or state why the default is meant. See [missing data](#missing-data-that-becomes-an-empty-success). |

The first rule checks parser-marked [scalar expression statements](SCALAR-EXPRESSION-STATEMENTS-V1.md)
in function bodies. It recognizes scalar literals and plain scalar variable
reads, plus one binary operation on two literal `i64` operands. Arithmetic
must produce a checked result. The admitted comparisons are equality,
inequality and ordering. The rule skips calls, control flow, indexing,
mutation, explicit bindings and block tails. It never recommends removing
a division by zero or an overflowing operation.

The second rule pairs authored let spans and variable references with
resolved binding identities. It reports the first direct read in source
order for each local, even when two disjoint blocks use the same name.
The bare `_` binding is exempt. Parameters, assignment targets and unread
locals are exempt, and so is every name of the form `_if1`: the parser gives such
names to the locals behind `println`, tuples, `for` and other constructs, and
`fmt` can write them out. Existing shadowing errors
still use their ordinary compiler diagnostics.

The third rule uses a conservative function-wide source census. It requires
an authored immutable let without a leading underscore, initialized by a
single scalar literal. Another declaration of that spelling anywhere in
the body excludes the name, even in a sibling block. Direct reads, calls
by name and assignment targets count as references. Calls as initializers
never qualify. Only scalar literals and variables, unary and binary
operations, direct calls, ordinary blocks, assignments, `if` and `while`
are in scope. An unsupported form such as a projection, pattern or
closure suppresses this rule for the entire containing function.

The rules 001 to 003 are conservative. They inspect bodies of top-level functions,
including nested blocks. The binding rule uses resolved ordinary functions
and available concrete instances. Uninstantiated templates, hidden
lowering operations, projections, implicit captures and separately scoped
closure bodies can escape this analysis. No findings is a statement about
these checks alone. A flagged use may be intentional. The language
does not assign special runtime meaning to the underscore prefix.

### Environment text that reaches an output

`SPX-LINT010` warns when text from `env_value_utf8` or `env_name_utf8` is written.
The warning says whether the text is a value or only a name, and names the read
with its line and column. It stands at the write or, when another function writes
an argument, at the call that passes the text:

```text
warning[SPX-LINT010]: environment value from `env_value_utf8` at 7:17 reaches standard output through `stdout_write`
warning[SPX-LINT010]: environment name from `env_name_utf8` at 9:16 reaches standard output through `log`, which leads to `stdout_write` at 20:5
```

| Followed | Outputs |
| --- | --- |
| `let`, assignment, `+`, `+=` and `string_concat`, `format`, text and byte views, slices, trimmed copies, byte copies and ranges, single bytes and characters, number conversions, record fields and variant payloads, `?`, the results of `if` and `match` | the data of `stdout_write`, `stdout_append`, `println`, `stderr_write`, `stderr_append`, `file_write_new`, `file_write_atomic`, `file_write_atomic_checked`, `net_send` and `https_post` |

An assignment replaces what a binding held. A length, a comparison, a search or
a condition on the value is no flow, and neither is `env_len()`. A path, host or
URL is a destination and stays unreported.

Each field of a record is followed alone: with `Entry { label: "id", value: secret }`,
writing `entry.label` is no finding. Setting a field replaces what it held.

Calls are followed in both directions, also through several functions, recursion
and concrete instances of generic functions. Each function has a summary: which
parameters its result contains, the first value and the first name it returns
from the environment, and which parameters it writes with which operation. In a
[Project](#projects-and-files-with-imports) calls to imported functions are
followed the same way, those of `std.env`, `std.io` and other dependencies
included. A position in another module is written with its path:

```text
warning[SPX-LINT010]: environment value from `env_value_utf8` at src/log.spx:29:17 reaches standard output through `stdout_append`
```

**Silence is no proof.** The rule does not see:

- a flow that ends inside a dependency, which its own Project has to check;
- vectors, maps, boxes, closures and calls through a function value;
- outputs in the bodies of class methods, native Rust imports;
- arithmetic on the value's bytes or numbers;
- what a condition reveals, such as writing `on` when the value equals `debug`;
- a URL, path or host, and the input of a started process: those are
  [destinations](#input-text-that-names-a-destination).

#### Accept an intended output

Put `@audit("reason")` before the statement that writes, or before the call that
passes the text to a function that writes:

```text
@audit("the prefix setting is public") println(prefix);
@audit("shown on request") let written = stdout_write(bytes);
```

The statement must be that one call, ended with `;`. The reason must not be empty
(`SPX-N103`). It covers only this call: other writes of the same text keep their
finding, and a reason inside a helper does not accept what its callers pass.

The finding then no longer counts, also for `--fatal-warnings`. `--review` and
`--fix-plan` list the reason under `accepted`, with `subject` null where the rule
sees no environment text at that call. A reason needs no permit and grants none:
checking and generated code are the same without it. `semaprax graph` lists it
under `audited_calls`. It is not an [`unsafe` boundary](UNSAFE-BOUNDARIES-V1.md),
which uses the same attribute in front of `unsafe { ... }`.

### Input text that names a destination

`SPX-LINT013` warns when text that came from outside the program chooses what
is opened, contacted or run, which is how injected text turns into an action:

```text
warning[SPX-LINT013]: text from `arg_utf8` at 7:17 reaches a file path through `file_remove`
warning[SPX-LINT013]: text from `file_read` at 9:15 reaches a URL through `fetch`, which leads to `https_get` at 20:5
```

| Sources | Destinations |
| --- | --- |
| `arg_utf8`, `env_value_utf8`, `env_name_utf8`, `stdin_read`, `stdin_stream_chunk`, `file_read`, `file_read_text`, `file_list`, `net_recv`, `https_get`, `https_get_redirect`, `https_get_public`, `https_post`, `process_run` | the path of every file operation; the host of `net_connect`, `net_tls_connect` and `net_listen`; the URL of `https_get`, `https_get_redirect`, `https_get_public` and `https_post`; the argument wire and the input of `process_run` |

The text is followed as for [environment text](#environment-text-that-reaches-an-output):
through `let`, joins, `format`, views, slices, copies, single bytes, record
fields, variant payloads, `?`, branches and calls, in a
[Project](#projects-and-files-with-imports) also across modules. A request body and the bytes sent to a peer are not
destinations. An accepted use takes the same
[`@audit("reason")`](#accept-an-intended-output).

#### What counts as a check

A check holds for the binding or record field it names, where the condition
proves it: in the branch it selects, or after a branch that leaves the function.
The other branch keeps the text unchecked, and so does the code after branches
that do not all check it.

- `==` or `!=` against a literal (`str"a"` for a `str`, `"a"` for a `string`),
  also combined with `!`, `&&` and `||`, and a `match` over text literals on the
  binding itself;
- membership: `set_has` or `map_has` with the text as the key;
- a parse: the `Some` arm of `match string_to_i64(text)`; the number itself is
  never reported;
- a predicate: a `bool` function of the module, without `return`, whose true
  result implies one of the above for a parameter, as in `if allowed(name)`.
  Nothing else makes a function a check, and no name or annotation does.

A length, a prefix, a suffix, a search or a character test does not count,
because the rest of the text stays free. A literal in the comparison is taken as
intended, whatever it contains.

A check also covers a view or copy of the same text, made before or inside the
branch, and the other way round: `string_as_str`, `str_as_bytes`,
`string_from_str`, `bytes_as_slice`, `bytes_copy` and a field read, as long as
the function never assigns either binding. A `match` on such a call, as in
`match string_from_str(name)`, therefore clears `name` in its literal arms. An
assigned binding, a slice, a join or a call of another function is another text.

**Silence is no proof.** The gaps of the environment rule apply here too:
vectors, maps, sets, boxes, closures and class methods end a flow, and so does a
flow that ends inside a dependency. The parameters of an exported function are
not sources.

For containers and closures `--lint` says how often that happened, counting the
places where environment or input text was put into one, also through a
function it was passed to:

```text
flows not followed into a vector, map, set, box or closure: 2
```

The JSON summary has the same number as `lint.unfollowed`. Both are absent when
it is zero. The line is not a warning and does not change the exit status; class
methods and dependencies are not counted.

### A text copied in every pass

A function such as `string_find` reads an owned `string`, so a `str` operand is
[copied first](STRING-PLUS-V1.md#views-in-the-text-functions). `SPX-LINT011`
warns when a loop repeats that copy for the same text. The program is correct,
but its time grows with the length of the text times the number of passes:

```text
warning[SPX-LINT011]: `string_find` copies all of `view` in every pass of the loop
```

It covers the first operand of `string_compare`, `string_contains`,
`string_find`, `string_len_chars`, `string_slice`, `string_starts_with`,
`string_to_i64` and `string_trim`, written as a view or as
`string_from_str(view)`, in a loop condition or body. A view that the loop
declares or assigns is a new text. Search needles, joined pieces, computed views
and `vec_str_at(names, i)` are not reported. For `string_as_str(owner)` the help
says to pass the `string` itself.

### Contract clauses that constrain nothing

`SPX-LINT012` warns about a `requires` or `ensures` clause of a top-level
function that is true whatever its names hold, such as
`ensures result > 0 || true`, `ensures result == result`,
`requires a < b || a >= b` or `ensures result >= 0usize`.

The rule reports only what it establishes from literals, plain names, `!`,
`&&`, `||` and comparisons, where evaluation cannot fail. It stays silent for a
clause with a call, arithmetic (which can overflow), a field or index access,
or a float compared with itself, so silence says nothing about the strength of
a contract. Generic functions and class methods are not read. A literal `true`
clause is the review rule `SPX-LINT009` instead. There is no edit and no way to
accept one finding.

### A value that nothing reads

`SPX-LINT014` warns when a program computes a value and then ignores it. Often a
check was called and its answer forgotten:

```text
warning[SPX-LINT014]: `valid` is never read, so the result of `in_stock` is ignored
warning[SPX-LINT014]: `parsed` is never read, so an error from `parse_order` goes unnoticed
warning[SPX-LINT014]: the result of `in_stock` is ignored and the call has no effect
```

| Reported | Condition |
| --- | --- |
| `let name = …;` that is never read or assigned | The initializer has no effect, or its type is `Result`. |
| `in_stock(order);` | The called function declares no effect. |

A name that starts with `_` states that only a failure matters, such as
`let _checked = parse_order(text);`. An unread literal is `SPX-LINT003`.

The rule stays silent when evaluation may matter in another way: a call with
`uses`, such as a written byte count, a moved owner such as a `Vec` or `string`,
an assignment, `?`, an exit, a method call or a call through a function value. It also stays silent
for a dropped call to a function that ends in an integer literal, because a
function without a result has that form. A name that occurs in two blocks counts
as read when either is read. Class methods are not read. There is no edit.

### A `match` arm that never matches

`SPX-LINT015` reports an arm of a `match` over `i64`, `i32`, `u8`, `usize`, `char`
or `bool` when the arms above it match all its values, or when no value satisfies
its guard. Literals, ranges, `|` and guards that compare the bound name with
literals count:

```text
match n { 0..=9 => 1, 5 => 2, _ => 3, }     // `5` is in `0..=9`
```

The required final arm is never reported, also when the arms above it already
name every value. An arm that is only partly covered, such as `9 | 10` here, is
not reported. A guard with a call or another name does not cover anything.
Repeated text and variant cases are compiler errors.

### A condition with one possible value

`SPX-LINT016` reports a condition of `if` or `while` that is always true or always
false, such as `n != 1 || n != 2`, `n > 10 && n < 5`, `a < a` or
`length >= 0usize`. It follows one name at a time through comparisons with
literals, `!`, `&&` and `||`. A literal `true` or `false` is not reported, so
`while true` and `loop` stay silent.

Silence is no proof: relations between two names (`a < b && b < a`), arithmetic,
the results of calls and constants, enclosing conditions and earlier branches are
not considered. A float compared with itself can differ (`NaN`).

### A contract that says nothing

`SPX-LINT017` reports an `ensures` clause that reads only scalar parameters. They
keep their value, so the clause says nothing about the result: write it about
`result` or as a `requires`. A clause that reads a borrowed or owned parameter, a
field or no name at all is not reported.

It also reports the first `requires` clause after which no argument is left, such
as `requires n > 5` followed by `requires n < 3`. A literal `false` is not
reported. A clause that holds for every value is `SPX-LINT012`.

### A loop or recursion without progress

`SPX-LINT018` reports a `while` whose condition reads only scalar names, when the
body assigns none of them. It also reports a call by which a function without
effects passes on exactly the parameters it received.

```text
while i < n { total += i; }                 // `i` never changes
fn f(n: i64) -> i64 { if n == 0 { 0 } else { 1 + f(n) } }
```

A loop stays silent when its body has `break`, `continue`, `return`, `?`, a method
call, a closure or a call with effects, or when its condition reads text or a
collection. A counter that moves away from its limit is not found.

A declared [`decreases` measure](PROPERTY-TESTS-V1.md#decreases-clauses) decides
instead. The rule compares the measure before and after, and reports a call or a
loop where it stays the same or grows by a fixed number:

```text
fn f(i: i64) -> i64 decreases i { if i == 0 { 0 } else { f(i + 0 * i + 1 - 1) } }
while i < n decreases i { i += 1; }         // write `decreases n - i`
```

It understands `+`, `-`, a multiplication by a number and integer conversions of
names. Any other difference, such as `f(i / 2)`, and an assignment under a
condition stay silent; `semaprax properties` compares the values of those.

Functions of one module that call each other are judged by the whole cycle. When
every function of a cycle declares a measure and every call of it changes the
measure by a fixed number, those numbers must add up to less than zero. The
finding stands at a call of the cycle that does not make the measure smaller:

```text
fn even(n: i64) -> i64 decreases n { if n <= 0 { 1 } else { odd(n) } }
fn odd(n: i64) -> i64 decreases n { if n <= 0 { 0 } else { even(n) } }
```

One call may keep the measure when another one of the cycle lowers it, as
`properties` accepts too: it compares a measure with that of the nearest
enclosing call of the same function. A cycle with a function without a measure,
or with a call that has another difference, stays silent. So does a cycle across
modules, and a module whose calls need more than 4096 search steps.

### An effect that nothing needs

`SPX-LINT019` reports an effect in `uses` that no operation and no call in the
function needs. It covers `clock.read` and the names that start with `process.`,
`fs.` or `network.`. A function that only hands the effect of its callee on is
reported together with that callee, `main` included. The rule also reports an entry
of `permit`, with any name, that no function of the file needs.

Silent in `uses`: functions that another module of the Project calls, functions with
`yields` and effects with other names. A file or Project with a `resource` type has
no finding of this rule. Silent in `permit`:

- An effect that `[capabilities]` of the Project lists. Several profiles accept only
  that exact list, and the templates of `semaprax new` write it in full.
- Every permit of a file that is checked alone below a `semaprax.toml`. Check the
  Project instead.

`--fix-plan` shortens every reported list together, because a caller must declare what
its callee declares. The review has one owner function for each row, so it leaves out
the findings in `permit`.

### An argument that a contract refuses

`SPX-LINT020` reports a literal argument that breaks a `requires` clause of the
called function on its own, such as `divide(4, 0)` with `requires right != 0`. The
program checks, but the call fails when it runs. Constants, arithmetic, floats and
clauses that relate two parameters are not considered, and neither is a call that a
literal condition skips, as in `true || divide(4, 0) == 1`.

### Code that is lost or repeated

`SPX-LINT021` reports three forms:

```text
total = price(a); total = price(b);         // the first value is never read
if ready { 1 } else { 1 }                   // equal branches
if n < 0 { 1 } else if n < 0 { 2 } else { 3 }  // the second test repeats the first
```

A replaced value is found when both writes are in the same block. A literal in a
`let mut`, a value with effects, a `break`, `continue` or `return` between the
writes and a function with a closure keep the rule silent. Equal arms of a `match`
are not reported.

### A name that looks like a constant

`SPX-LINT023` reports a name in a pattern, also of a contract clause, that is the
name of a function without parameters in the file or among its imports. An
imported constant is such a function. The name matches every value:

```text
match n { LIMIT => 1, _ => 0 }                      // always 1
match n { value if value == LIMIT() => 1, _ => 0 }  // compares
```

A parameter, local or loop variable is reported only when the name has no small
letters, so `let total = total();` is accepted. A field that binds its own name,
as in `Point { limit }`, is accepted too. The compiler itself refuses these uses
of a [constant of the same file](DECLARATION-SUGAR-V1.md#constants).

### Missing data that becomes an empty success

`SPX-LINT024` reports an arm for `None` or `Err` that returns `Ok` with an empty
value while another arm of the same `match` returns data. The caller then cannot
tell missing data from a value that is really empty:

```text
match own find_name(id) { Some(name) => Ok(name), None => Ok(""), }             // reported
match own find_name(id) { Some(name) => Ok(name), None => Err("no name"), }     // repaired
warning[SPX-LINT024]: `None` from `find_name` at 9:15 becomes `Ok` with an empty string, so a caller cannot tell missing data from an empty value
```

`if let Some(first) = find(id) { return Ok([first]); }` with `Ok([])` behind it is
reported too. The finding stands at the `Ok`, and the message names the read that the value
comes from. Empty are `""`, an empty list, a new map, `bytes_zeroed(0usize)` and a
record whose every field is empty, zero, `false` or `None`. The constructors are
known by their checked identities, so a variant of the program with cases named
`Ok` and `None` is not reported.

For [JSON fields](JSON-VALUE-V1.md#reading), the warning also points to
`Ok(json_object())` when the other branch returns the selected document.
This covers both `match own v.get("fields")` and a successful early return
from `if let`. A user function named `json_object` does not count. Return
`Err("missing")` if callers must distinguish absence from an empty object.

Silent are `Ok(0)`, `Ok(false)` and `Ok(None)`, a record with one field that is
not a default, an empty result outside such an arm, an arm with a guard, and a
`match` whose other arm returns only literals.

To accept an intended default, give a reason at the read, and match on the name:

```text
@audit("a user without a name is shown as blank") let name = find_name(id);
match own name { Some(text) => Ok(text), None => Ok(""), }
```

This is the [same attribute](#accept-an-intended-output) with the same rules: it
covers this call, `--review` and `--fix-plan` list it under `accepted`, and it
grants nothing. Where the call also passes environment or input text to an output
or a destination, the one reason covers both findings.

**Silence is no proof.** The rule does not see a default that is chosen before
`Ok`, such as `Ok(name.unwrap_or(""))`, a fallback from a called function, a
`let mut` value, `string_from_str(str"")`, an empty JSON value, an arm that first
tests a condition, or an arm that leaves with `return` in a function whose
`Result` holds a list or a map. It proposes no edit.

The rules 015 to 021 and 024 read neither generic functions nor class methods.
The rules 015 to 022 propose no edit and there is no way to accept one finding.

## Self calls that keep a frame

A recursion that makes progress can still run out of the 256 call frames.
`--frames` lists the direct self calls that do not
[reuse the frame of their caller](SELF-TAIL-CALLS-V1.md):

```sh
semaprax check example.spx --lint --frames
semaprax check my-project --lint --frames --json
```

```text
example.spx:4:32: advice[after_call]: `sum` keeps its frame here, because this call is not its whole result
```

This is a separate report. It contains no lint findings or compiler warnings,
and no other command shows its advice. Advice does not change the exit status.
Errors are reported as by `--lint`, with exit status 1. Nothing runs.

The classification is the one that the interpreter and the code generators use.
`after_call` means that the function qualifies and only this call does not.
Every other reason holds wherever the call stands:

| Reason | The function |
| --- | --- |
| `after_call` | qualifies, but does more work after this call, or uses it as an argument |
| `postcondition` | has an `ensures`, which runs after the call returns |
| `effects`, `yields` | declares effects or `yields` |
| `owned_value` | has an owned value to clean up |
| `signature` | has a parameter or result outside the Copy scalar profile |
| `expression` | uses another value or form outside the scalar profile |
| `generic` | is an instance of a generic function |

Where several reasons of a function apply, the first in the order
`generic`, `postcondition`, `effects`, `yields`, `owned_value`, `signature`,
`expression` is given. Removing it can uncover the next, or `after_call`.

**Actual depth depends on the input.** For example, in a tail position
`f(n - 1, f(0, acc))` can keep a frame for the inner call alone. If zero
is the base case, that call ends immediately. A large function can consume
[several frame units](SELF-TAIL-CALLS-V1.md#functions-with-a-large-frame).
[`SPX-LINT018`](#a-loop-or-recursion-without-progress) separately checks
for missing progress. The advice offers no automatic edits. Preserve the
contract and the order in which the program evaluates its arguments.

Calls through another function, through a function value, in the body of a
closure and in a generic function without instances are not listed.

With `--json` the report is one `semaprax.frame-advice.v1` object with
`frame_limit`, `total`, `shown`, `omitted` and `calls`. Each call has the stable
`function` identity, `name`, `path`, `location`, `reason`, `message` and `help`.
At most 64 calls are shown, sorted by path and place. A Project and a file with
imports are read [as below](#projects-and-files-with-imports).

## Repeated text prepends

```sh
semaprax check example.spx --lint --prepends
semaprax check examples/json-column --lint --prepends --json
```

A loop that assigns `text = piece + text` can copy all of the accumulated
text on every pass. A recursive call such as `build(n - 1, piece + text)`
has the same cost when it carries `text` in the corresponding parameter.
For a fixed prefix of *w* bytes added *n* times to an initially empty
string, copying the previous result each time costs *w × n × (n − 1) / 2*
bytes. If the pieces can be visited in reverse order, appending may avoid
those copies. Preserve the order of effects and failures.

The command checks source without executing it or applying edits. It
recognizes `+` and `string_concat` on resolved bindings. It follows joins,
block results and branches in the assigned or passed expression. A fresh
local declared inside the loop starts over on each pass. A possible reset
of the binding anywhere in the loop, including a nested loop, suppresses
the advice for that loop. A direct self call that may replace the parameter
also suppresses the advice for that parameter. Conditional resets can
therefore hide growth on another path.

The check cannot infer trip counts or actual prefix sizes. It skips empty
literal prefixes, left-hand appends, field updates, aliases through
intermediate bindings, mutual recursion and closure bodies. Bounded cases
can be intentional. See the [measurements and JSON column example](../benchmarks/cross-language-v1/ailang/prepends/README.md).

The JSON object `semaprax.prepend-advice.v1` identifies the checked
`revision` and lists up to 64 `sites` in path and source order. Each site
names the declaring `function`, the resolved `binding` and its source
`name`, the `path`, the `kind` (`loop` or `recursion`), the declaration
span `declared` and the join span `location`. The two spans give zero-based
byte offsets `start` and exclusive `end`, plus one-based `line` and
`column`. Count a generic site once across its checked instances. Both
output forms give `total`, `shown` and `omitted`. A site that cannot be
placed back into its original Project source counts as omitted.
Ordinary diagnostics take precedence, including `SPX-T209` for shadowing.

## In an editor

The [language server](LANGUAGE-SERVER-V1.md) shows the same warnings while you
type and offers the checked edits as quick fixes.

## Projects and files with imports

`semaprax check <project> --lint` accepts a directory or its `semaprax.toml`. The
Project must pass its ordinary check first. The rules 001 to 003, 010 to 012,
014 to 021 and 024 then read every source that the manifest lists, whether or not `main` reaches it.
A Project without a `profile` that `check` accepts as
[one joined program](PROJECT-PROGRAM-V1.md) is accepted here after the same
refusals, and no others. The analysis and every location then come from the one
checked program and the source bytes that it was joined from. Those inputs are
held and rechecked before anything is reported, so a source that changes
meanwhile is refused. Each finding names its own file, also in its message, and
stands once however many callbacks or types instantiate its function. An effect
that the entry module permits for a function of another module is needed.
Sources of dependencies are followed but not reported. At most 64 warnings are
shown for the whole Project, sorted by source path, each with the path of its
source. Ordinary compiler warnings are not part of this report.

The final row has the Project revision and the count for each source:

```json
{"status":"verified","path":"/work/demo/semaprax.toml","revision":"sha256:…","lint":{"schema":"semaprax.lint.v1","total":3,"shown":3,"omitted":0,"modules":[{"path":"src/app.spx","total":3},{"path":"src/log.spx","total":0}]}}
```

A file with imports is read through the nearest `semaprax.toml` above it that
lists the file, and only its own findings are reported. Without such a manifest it
is refused with `SPX-G172`, as by the ordinary check. `--fatal-warnings` and
`--json` work in both forms. `--review`, `--fix-plan`, `--fix-preview` and the
rename routes still take one standalone file: they refuse a Project, and a file
whose imports only a Project can resolve. The [editor](LANGUAGE-SERVER-V1.md) and `--sarif` use the
same joined check for eligible Projects. Both report findings at authored
locations and offer no edits to the synthetic program. Invalid imports
remain errors. A SARIF request naming one source limits the lint findings
to that source.

## Limits and output

Supply a regular source file of at most 1 MiB at the input metadata check.
Keep it stable for the duration of the invocation. The path is limited to
1,024 UTF-8 bytes. A directory without `semaprax.toml`, missing files, paths
beginning with a hyphen and unsupported argument combinations are refused.
Use the explicit order shown above. `--fatal-warnings`, `--fix-plan` and
`--fix-preview` are mutually exclusive. The advisory, fatal and planning
modes allow an optional final `--json` flag.

The advisory and fatal modes emit ordinary compiler diagnostics first,
then up to 64 lint warnings ordered by source byte range and code. The cap applies
only to the lint rules. Human diagnostics go to stderr with the
verified summary and warning counts on stdout. In JSON mode stdout
contains one JSON object per line. Each advisory uses the compiler's
existing diagnostic fields, including `code`, `severity`, `message`,
`path`, `location` and `help`. The final verified object carries
`status`, `path`, `revision` and a `lint` object. For example, the
following `lint` value indicates six additional findings.

```json
{"schema":"semaprax.lint.v1","total":70,"shown":64,"omitted":6}
```

By default, verified source with warnings exits 0. The optional
`--fatal-warnings` switch changes the exit code to 1 if any compiler
warning or lint finding exists, including omitted findings. Reports stay
byte-identical. The `verified` status records source verification. A clause
that a run of the body or a property sample refutes, and a division or an
overflow at which every run of `main` stops, is an `SPX-S114` warning there and under plain
`check` ([which clauses](CONTRACTS-AND-TESTS-FACTS-V1.md)); it is not counted in
`lint.total` and fails `--fatal-warnings`. Check the
exit code separately for the warning policy. The sample behind that warning
is best-effort, within 250,000 evaluation steps for a source and 1,000,000 for
a Project, shared among the functions that state an `ensures`. A joined
Project counts as one source. Sampling uses its checked program so an imported
helper can participate in a counterexample. Both `check` and `check --lint`
map the witness back to the file that states the clause. The sampler generates
callers for `Result` and `Option` from the checked joined program. A `decreases`
clause elsewhere in the project does not change how it builds those callers.
For a full verdict
where supported, use `check --contract-verdict`. Compilation failures still exit
1. Invalid arguments or input selection exit 2.

## SARIF output

```sh
semaprax check example.spx --sarif
semaprax check my-project --lint --sarif
```

`--sarif` writes one SARIF 2.1.0 document to standard output in place of the
text or `--json` rows, with the exit status of the same command without it.
`--lint` adds the lint findings, all of them, and `--fatal-warnings` works as
above. Each code is a rule; the rule carries a help text when all its results
share it, and each result has its own in `properties.help`. Regions count UTF-16
code units. A result carries a `fix` where a single file has a checked edit;
the fixes of a Project are not written.

The same input gives the same bytes. Paths of a Project are relative to its
root, an absolute path is cut to its file name, and no time or host is written.
Related locations are not written. A report over 16 MiB or 8192 results fails
with status 2.

## Preview a checked repair

Use `semaprax check example.spx --lint --fix-plan --json` to obtain a
`semaprax.lint-fix.v1` object. Copy its `source` digest into the preview
command. The following example uses `jq` to select only a ready plan.

```sh
digest=$(semaprax check example.spx --lint --fix-plan --json |
  jq -er 'select(.status == "ready") | .source') &&
  semaprax check example.spx --lint --fix-preview "$digest"
```

Preview emits the exact proposed UTF-8 module on stdout. Inspect it before
choosing whether to apply the change. Never redirect stdout over the input
file. Neither command modifies files or accepts externally supplied edits.

The planner reads one bounded source snapshot and runs normal parsing
and HIR analysis. Invalid modules produce ordinary compiler diagnostics and
exit 1 without a plan. The `source` field is SHA-256 over the original
bytes, including comments and line endings. The `revision` field records
the graph revision. Two source spellings may share a graph revision.
Preview checks the supplied source digest before analysis, regenerates
and validates the proposal, then rereads the file and checks the original
bytes before emitting the candidate. A stale input exits 1 with
`stale_source` and no candidate. Use the same compiler for both invocations.

Both `edits` and `manual` use the original UTF-8 byte coordinates. Each row
records the rule `code`, one-based `line` and zero-based half-open range
`start` through `end`. A replacement of `""` removes the whole range.
An insertion has equal start and end. Apply edits in one pass over the
original bytes in array order. Manual rows carry a review `reason`.

| Rule | Mechanical proposal | Manual review |
| --- | --- | --- |
| `SPX-LINT001` | Delete an isolated inert statement line including its semicolon, indentation and line ending. | `requires_isolated_line` for comments, shared lines or ambiguous delimiters. |
| `SPX-LINT002` | None. | `requires_rename` because the declaration and its reads need coordinated edits. |
| `SPX-LINT010` | None. | `requires_decision` because only the author knows whether the value may be shown. |
| `SPX-LINT012` | None. | `requires_decision` because only the author knows the intended promise. |
| `SPX-LINT014` | None. | `requires_decision` because the value may be missing where it was meant to be used. |
| `SPX-LINT019` | Remove the effects from `uses` and `permit`. | `comment_in_effects` for a comment in the list. `changes_run_result` where the permits decide whether `run` prints the value of `main` or returns it as the exit status. A refusal below, such as `candidate_verification`, where the shorter lists do not pass the check together. |
| `SPX-LINT015` to `SPX-LINT018`, `SPX-LINT020`, `SPX-LINT021`, `SPX-LINT024` | None. | `requires_decision` because only the author knows which value was meant. |
| `SPX-LINT003` | Insert one underscore before the name of the unused literal local. | `name_collision` if the new spelling occurs anywhere in the file, including comments. `reserved_name` protects generated discard names. |
| `SPX-LINT011` | None. | `requires_move` because the copy belongs before the loop. |
| `SPX-LINT013` | None. | `requires_decision` because only the author knows which texts are allowed. |

Every proposed batch must parse, verify and resolve again. Compiler
diagnostics must match by code, severity, path, text, help and shifted
byte range. The lint pass must reproduce exactly the remaining findings
at their shifted ranges. Deleting the sole read of a literal local can
expose a new unused warning, so this batch refuses with
`lint_findings_changed`. A lost existing warning also refuses. Rechecking
preserves the stated diagnostic guarantees. Review the intended behavior
of the program before accepting the changes.

| Plan status | Meaning | Plan exit |
| --- | --- | --- |
| `ready` | Checked edits and a `candidate` with source digest, graph revision and remaining lint count. Some findings may require manual review. | 0 |
| `manual` | All findings need review. | 0 |
| `clean` | No lint findings. Compiler warnings may still exist. | 0 |
| `refused` | The batch exceeds 64 findings, has overlapping edits, exceeds 1 MiB after editing, or fails revalidation. A `reason` identifies the refusal. | 1 |

Only `ready` includes edits or a non-null `candidate`. Preview exits 1
without source output for all other statuses. Malformed digests or
incompatible options exit 2.

The focused [CLI regression cases](../tests/cli_check_routing_v1.rs)
use the `lint_` filter.

## Checked review

```sh
semaprax check example.spx --lint --review --lines
semaprax check example.spx --lint --review --summary
semaprax check example.spx --lint --review --brief --json
semaprax check example.spx --lint --review --json
```

All four forms run the same checks over a stable standalone snapshot.
Use the exact flag order shown. Review includes rules 001–003, 010–012, 014–022 and 024
above and adds these advisory distinctions.

| Code | Finding |
| --- | --- |
| `SPX-LINT004` | Scalar parameter with no direct read in body or contracts. |
| `SPX-LINT005` | Scalar parameter read only in a contract. |
| `SPX-LINT006` | Authored mutable scalar local without a resolved assignment. |
| `SPX-LINT007` | Explicitly identified function with neither requires nor ensures. |
| `SPX-LINT008` | Explicitly identified function with requires alone. |
| `SPX-LINT009` | One literal true clause, including its phase. |

Rules 004–005 ignore underscore-prefixed parameters. A syntactic read
or assignment counts even on an unreachable branch. Usage analysis
covers scalar parameters and ordinary blocks, including nested branches
and while statements. Unsupported bodies such as closures, unresolved
templates and unsupported signatures skip 004–006 together. Contract
rules still apply. Rules 007–008 exempt main. Rule 009 cannot determine
whether another formula is a tautology or a sufficient specification.

The summary gives lint, ordinary compiler warning and incomplete function
counts. Lines adds one entry per finding in source order. In
`17@171 contract only spec`, 17 is the one-based line and 171 the
zero-based UTF-8 byte offset from the beginning of the file. Neither
text form binds evidence. Use JSON for automation across revisions.

Full `semaprax.lint-review.v1` JSON records source SHA-256, graph revision,
compiler warning count, per-rule counts, functions and findings. An implicit
ID or skipped usage analysis makes the function incomplete. Inspect
`persistent` and `skipped` for the reason. Completeness concerns only the
reviewed function inventory. Each finding has a code, function ID,
one-based line, half-open byte range and subject. The subject is the
binding name, clause kind, missing contract category or a digest of a
discarded expression's exact bytes. For rule 010 it names the read and the
write, such as `env_value_utf8 to stdout_write`; for rule 013 the source and the
destination operation, such as `arg_utf8 to file_remove`. The member `accepted` exists
only when the file [accepts an output](#accept-an-intended-output); each row names
the function, the reason and the call. To refuse new acceptances in a review, use
[`--no-new-accepted`](../scripts/verification_audit/LINT_DELTA.md). For rule 011
the subject is the name of the copied text. For rule 014 it is the unread name or
the called function. For the rules 015 to 018 and 021 it is the kind of finding: `arm`,
`true` or `false`, `requires` or `ensures`, `loop` or `recursion`, `replaced`,
`branches` or `condition`. For rule 019 it lists the effects, for rule 020 it is the
called function and for rule 022 the name. For rule 024 it is the case and the
value, such as `None as an empty string`. Repeated occurrences remain separate.

Brief `semaprax.lint-review-brief.v1` retains counts, coverage and source
digest. Its `evidence` hashes the full JSON including its final newline.
Both schemas carry no authority. Review refuses above 1 MiB of source,
1,024 functions, 256 findings or 1 MiB of full JSON, even for text.
A finding alone does not change the exit status. For a strict comparison
use [lint delta](../scripts/verification_audit/LINT_DELTA.md).
