# Project Test Cases and Runtime Failure Report v1

Status: implemented for the in-process project runner (`semaprax run` and
`semaprax test` over a `semaprax.toml` project). The gate is
`tests/project.rs::developer_loop` and `language::test_assertions` together with the unit tests in
`src/project/execution/tests.rs`. The completion matrix owns product status.

Audience: coding agents and people running project tests, tool authors
consuming the `semaprax.project-execution.v1` envelope, and compiler
contributors.

This reference defines two additions to the reference interpreter's project
runner: named cases in the manifest-declared test module, and contract-failure
details accompanying a language failure. The separate opt-in native route for
source-command Projects is defined by
[Project Native Tests v1](PROJECT-NATIVE-TEST-V1.md). This reference extends the
`run`/`test` contract in [Project Manifest v1](PROJECT-MANIFEST-V1.md)
without changing the envelope schema string, the normalized status object,
the entry closure, or the test module's `main`.

## Named test cases

A test module is a module listed under `tests` in `semaprax.toml`. Its `main`
is the test closure exactly as before: `semaprax test` evaluates it and it
passes only by returning `0`.

In addition, every function of that module that satisfies all of the following
is a *case* and is executed on its own:

- its display name starts with `test_` (`TEST_CASE_PREFIX`);
- it takes no parameters and returns `i64`. `fn test_<name>() { … }` returns
  `0` at its end.

An explicit `@id` is not needed. Without one the case has the automatic
identity `auto:<module>.<name>`, which `--list`, `--case` and the reports show;
it changes when the test is renamed. Attributes for
[declared inputs](#declared-inputs) need the `@id`.

A `test_`-prefixed function of any other shape, such as `fn test_helper(value:
i64) -> i64`, is an ordinary function and is not a case. Functions in other modules are never cases, regardless of name. Cases use
stable-identity order, matching the linked program's function index.

Each case runs after `main`, on its own fixed 64 MiB stack, with the whole
`--max-steps` budget; the envelope's top-level `fuel` still describes `main`
alone. Every case is admitted under the same interpreter profile and closure
scan as `main`; a case whose closure is outside the profile fails the command
with the same selection diagnostics `main` would produce.

The command passes when `main` and every case return `0`
(`ProjectExecution::command_succeeded`).

```semaprax
module calculator.tests;

@id("calculator.tests.main")
fn main() -> i64
{
    0
}

@id("calculator.tests.test_add")
fn test_add() -> i64
{
    if 19 + 23 == 42 { 0 } else { 1 }
}
```

`semaprax test` also samples every [`law`](FILE-LAWS-V1.md) of the Project or the
file. `--list`, `--case` and `--affected-by` treat a law as a case; the counts of
the ordinary report do not include it.

## Assertions

In a function of the exact shape `fn test_<name>() -> i64`, two statements end
the test when they fail. A test without a declared result, `fn test_<name>()
{ … }`, has that shape too and returns `0` at its end.

| Written as the second assertion | Same as |
| --- | --- |
| `assert(condition);` | `if !condition { return 2; }` |
| `assert_eq(a, b);` | `if a != b { return 2; }` |

- The returned value is the assertion's position in the function, counted from
  1 in source order. Later assertions do not run. A passing test still returns
  `0`, so results, envelopes and engines keep their rules.
- The parser rewrites them, and `fmt` prints the explicit `if`. A Project runs
  only canonical source, so run `semaprax fmt <project>` before `semaprax test`,
  as for any other shorthand. `assert_eq` accepts what `!=` accepts.
- Inside a loop an assertion is a `return` from that loop, and Projects admit it
  as they admit [every other exit](LEXICAL-STRUCTURED-EXITS-V1.md#exits-in-a-project-module).
- Elsewhere they are refused with `SPX-P106`. An ordinary function has no result
  that means failure to its caller. Use `requires` for what a caller owes and
  `ensures` for what the function promises. `main` and helpers with parameters
  are ordinary functions here.
- A message argument, `assert!` and an assertion used as a value are refused.
- One function takes at most 63 assertions outside loops, the existing bound on
  early returns (`SPX-P207`). Split longer tests.
- A file that declares or imports `assert` or `assert_eq` keeps its own function.

## Declared inputs

A test of a function that reads files, the environment, stdin, arguments or the clock
declares the answers itself. Attributes between the test's `@id` and its `fn`
give the inputs and state the expected output:

```semaprax
module greet.tests;

permit { fs.read, fs.write, process.args.read }

@id("greet.copy")
fn copy_greeting() -> bool
    uses { fs.read, fs.write, process.args.read }
{
    let from = "greeting.txt";
    let text = file_read_text(string_as_str(from));
    let bytes = str_as_bytes(string_as_str(text));
    let name = "out";
    let path = str_as_bytes(string_as_str(name));
    let written = file_write_new(path, byte_len(path), bytes, byte_len(bytes));
    args_len() == 1usize && written == 5usize
}

@id("greet.tests.test_copy")
@given_file("greeting.txt", "hello")
@given_args("--quiet")
@expect_file("out", "hello")
fn test_copy() -> i64
    uses { fs.read, fs.write, process.args.read }
{
    if copy_greeting() { 0 } else { 1 }
}

@id("app.main")
fn main() -> i64
{
    0
}
```

| Attribute | Meaning | Needs in `uses` |
| --- | --- | --- |
| `@given_file("path", "text", …)` | the file at this path; once per path | `fs.read` or `fs.write` |
| `@given_env("NAME", "value", …)` | one environment variable; once per name | `process.environment.read` |
| `@given_stdin("text", …)` | all of stdin | `process.stdin.read` |
| `@given_args("a", "b")` | the arguments; may be empty; each repetition is one more answer | `process.args.read` |
| `@given_clock("1700000000123")` | one fixed Unix time in milliseconds per single-file test | `clock.read` |
| `@expect_stdout("text")` | the whole of stdout | `process.stdout.write` |
| `@expect_stderr("text")` | the whole of stderr | `process.stderr.write` |
| `@expect_file("path", "text")` | the test wrote this file with this text | `fs.write` |
| `@expect_called("call")` | the test made this call | the call's effect |
| `@expect_not_called("call")` | the test did not make this call | the call's effect |
| `@expect_followed_by("first", "second")` | the first operation and path occurred, and each matching first call had a later matching second call | both effects |
| `@expect_call_count("call", "2")` | the test made this call so many times | the call's effect |

Design and rules:

- They are attributes, so there is no new keyword, and `fmt` keeps them. They
  take string literals only. Outside `semaprax test` they do nothing.
- Only a [case](#named-test-cases) can carry them. A wrong place, an unknown
  shape, a repeated path or name, or an effect missing from `uses` is
  `SPX-P131` at `check` time.
- **They grant nothing.** The test still names each effect in `uses`, under the
  module's `permit`. The runner has no provider for the real files,
  environment, stdin or arguments: the interpreter reads a map in memory, and
  the generated C holds the text as constants and calls no function that opens
  a file or reads the environment. The Wasm module holds it as data segments and
  imports no function for files, environment, stdin or arguments. A path is
  never looked up on disk.
- **Nothing is read silently.** A test that uses arguments, stdin or the
  environment without declaring it is `SPX-P131`. A read of another file fails
  the test: ``read the undeclared file "b.txt"; add `@given_file("b.txt", "…")` to
  the test``. The environment is read by position, so a declared environment
  has exactly the listed variables, sorted by name, and a missing one is absent.
- **Writes are kept in memory.** A later read sees them. Output or a file
  without an `@expect_…` is allowed, and `--json` shows it. Expectations are
  compared after the test returned `0`. `file_write_new` fails for a declared
  file and `file_write_atomic` replaces it; neither needs a directory.
- Paths, sizes and counts keep the limits of
  [Filesystem I/O v1](FILESYSTEM-IO-V1.md) and the command inputs: 64
  file operations and 1 MiB reserved in total (`file_read_text` reserves
  nothing), 64 KiB a file, 16 arguments, and 64 KiB of arguments, stdin
  and environment together. A test declares at most 64 files.
- `file_stat`, `file_list`, the other file operations, network, processes and
  streamed stdin have no declared answers. A program that contains one is
  refused with `SPX-F118`; test its other functions from another file.

`semaprax test <file.spx>` runs every case of one file. In a Project, once one
function of the test module declares inputs, `main` and all its cases run on
declared inputs only, so none of them needs, or gets, real access. Both accept
`--target native` and `--target wasm`, which compile one program for each test.
The [clock](#a-given-clock) requires a single file and the interpreter or native
target. Wasm tests run in Node, found on `PATH`, without the
caller's environment; the native time limits apply to them. `--target wasm` runs
a Project's tests the same way when none declares inputs; a test there that needs
arguments, stdin or the environment is then `SPX-P131`. Every collection works
there, also `Box` and vectors whose elements own memory. On every engine a list
holds at most 8,192 items and a run at most 4,096 boxes at once; the test fails by
status past either. The Project's profile still decides which effects its modules may
permit; a `source-command.v1` Project needs no native target for such a test.
Projects with `--case`, `--affected-by`, `--coverage` or `--list`, and the
larger source-command profiles, answer `SPX-F118`.

Without `--max-steps`, a run on declared inputs has 10,000,000 steps and 200 more
for each byte of the arguments, standard input, the environment and each file it
reads, up to 50,000,000
([Steps and input](TEXT-TOOLKIT-V1.md#steps-and-input)). Boundary answers and the
comparison of two versions have the same budget. `--max-steps N` is exactly `N`.

### Several answers

An input with more than one text has several answers, and the test runs once for
each combination:

```semaprax
module size.tests;

permit { process.args.read, process.stdin.read }

@id("size.tests.test_input")
@given_stdin("", "a", "a longer line")
@given_args()
@given_args("--quiet")
fn test_input() -> i64
    uses { process.args.read, process.stdin.read }
{
    let input = stdin_read();
    if byte_len(bytes_as_slice(input)) <= 13usize && args_len() <= 1usize { 0 } else { 1 }
}

@id("app.main")
fn main() -> i64
{
    0
}
```

This test has six runs. The expectations hold for every one. The order is that
of the attributes, and the last one changes first. A failure names the answers
of its run as attributes that repeat it alone:

```text
failed size.tests.test_input: returned 1
  given: @given_stdin("a longer line") @given_args("--quiet")
```

A test has at most 64 runs. One with more combinations runs the first 64, is
reported as `incomplete`, and the command exits with status 1 even when these
pass. The same answer twice is `SPX-P131`, and the size limits hold for the
largest answers together. `--json` has one row in `tests` for each run, with
the chosen answers in `given`; `incomplete` lists each such test with `ran` and
`combinations`. `--summary` counts the runs left out as skipped.

### Expected calls

An operation name matches every call of that operation. For a file operation,
add a space and a path to select only that file. For example, `"file_read_text"`
matches any path and `"file_read_text in/a.txt"` matches only `in/a.txt`.

The operations are `args_len`, `arg_utf8`,
`stdin_read`, `env_len`, `env_name_utf8`, `env_value_utf8`, `file_read`,
`file_read_text`, `file_write_new`, `file_write_atomic`, `stdout_write`,
`stderr_write` and `clock_read`. As in a [recording](HOSTED-COMMAND-BUDGETS-V1.md#record-and-replay-a-run),
`stdout_append` and `println` are `stdout_write` calls, one for each write, and
`stderr_append` and `eprintln` are `stderr_write` calls.

All four call expectations accept `clock_read` in a single-file interpreter
test with `clock.read` and [a fixed time](#a-given-clock). For example,
`@expect_call_count("clock_read", "1")` distinguishes reading once from
reading once per item, even though the time stays fixed.
`@expect_followed_by("clock_read", "stdout_write")` requires a later write
after every read. A skipped branch makes no call. The trace lists only
`clock_read`, without the time. A path or answer qualifier is `SPX-P131`.
An expectation never supplies a time or enables the host clock.

```semaprax
module order.tests;

permit { fs.read, process.stdout.write }

@id("order.tests.test_reads_before_writing")
@given_file("a.txt", "one")
@given_file("b.txt", "two")
@expect_followed_by("file_read_text a.txt", "file_read_text b.txt")
@expect_followed_by("file_read_text", "stdout_write")
@expect_call_count("stdout_write", "1")
fn test_reads_before_writing() -> i64
    uses { fs.read, process.stdout.write }
{
    let first = "a.txt";
    let second = "b.txt";
    let one: string = file_read_text(string_as_str(first));
    let two: string = file_read_text(string_as_str(second));
    let both = string_concat(one, two);
    let count = stdout_write(str_as_bytes(string_as_str(both)));
    0
}

@id("app.main")
fn main() -> i64
{
    0
}
```

### Select reads by their answer

For `stdin_read`, `file_read` and `file_read_text`, append `=empty` or
`=nonempty` to the operation name to select answers with zero bytes or at
least one byte. Put any file path after the qualifier, separated by one
space. An unknown qualifier or one on another operation is `SPX-P131`.
Unqualified names continue to match both kinds of answer.

| Expectation | What it checks |
| --- | --- |
| `@expect_called("stdin_read=empty")` | At least one read returned empty stdin. |
| `@expect_not_called("file_read=nonempty in/a.txt")` | No read of that file returned any bytes. This also passes if the test never read that file. |
| `@expect_call_count("file_read_text=empty", "2")` | Exactly two text reads returned empty answers, across all paths. |
| `@expect_followed_by("file_read_text=empty a.txt", "file_read=nonempty b.txt")` | The test read `a.txt` as text. Every empty answer had a later nonempty byte read of `b.txt`. |

For `@expect_followed_by`, the first operation must occur at the specified
path, if any. In the last example, skipping the read of `a.txt` fails.
Reading only nonempty text from it passes without a read of `b.txt`.
If several answers match the first selector, one matching second call
after the last of them suffices. Without a first answer filter, every
first call needs a later match.

The interpreter checks these expectations after the test returns `0`.
A failure lists the calls, for example
`` `stdin_read` was not called; the calls were args_len ``.
In `--json`, the `calls` list shows the actual answer qualifier only for
read operations and paths queried with an answer filter. For example,
asking about `"file_read_text=empty a.txt"` can show
`"file_read_text=nonempty a.txt"`, while a read of `b.txt` remains
`"file_read_text b.txt"` unless separately selected. The list exposes no
returned bytes.

Only the interpreter keeps the calls. Both `--target native` and
`--target wasm` refuse call expectations with `SPX-F118`. A test that
expects calls fails when it makes more than 4,096 of them or passes more
than 2 MiB to them, because the rest is not kept.

### Boundary answers

```sh
semaprax test app.spx --boundary-answers
```

This runs each test of the file, or of a Project, on answers its author may not have thought of
(#3014). A run changes one declared input and keeps the first given answer of
each other one:

| Answer | File | Stdin | Arguments | Environment variable |
| --- | --- | --- | --- | --- |
| `empty` | No bytes | No bytes | No argument | An empty value |
| `largest` | 65,536 bytes | What the others leave of their shared 65,536 bytes | 16 equal shares of that rest | That rest |
| `missing` | No such file | | | No such variable |
| `invalid_utf8` | The given text and the byte `0xff` | The same | The same, in the first argument | |

The largest answer repeats the given text and fills the rest with `a`. Files hold
at most 1 MiB together, so a file next to many others may be smaller.

```text
boundary returned app.test_size, file in.txt empty (0 bytes): returned 1
boundary refused app.test_size, file in.txt missing (0 bytes): failed with `semaprax.filesystem.v1` status 2
boundary failed app.test_size, stdin largest (65536 bytes): exceeded its step budget
boundary answers: 1 returned, 1 refused, 1 failed
```

The expected output and the result `0` belong to the given answers, so these runs
do not pass or fail the test. Each has its own ending:

- `returned`: the test returned, with any value;
- `refused`: a file operation ended the run by its status, or the
  `invalid_utf8` answer was refused where it is read as text;
- `failed`: anything else, such as a contract, an index out of range, arithmetic,
  a read of an undeclared file, or `--max-steps`.

The exit status is 1 when a run `failed` or no input has boundary variants,
and 2 for a wrong option. A fixed clock keeps its declared value while the
runner varies other inputs. It has no boundary variants of its own. A run
that returned may still have a wrong value. The report shows the value
without judging it. `--json` prints
`semaprax.boundary-answers.v1` with `passed`, the three counts and `runs`; each
has `stable_id`, `input`, `answer`, `bytes`, `ending`, `outcome` and `detail`.

The tests' own answers are not run; use `semaprax test` for them. These runs use
the interpreter. `--target native`, `--case`, `--coverage` and `--summary` do not
go with the option.

### A test from a recording

`semaprax test <file.spx> --from-recording <recording.json> [--name test_<name>]`
prints a test that repeats a
[recorded run](HOSTED-COMMAND-BUDGETS-V1.md#record-and-replay-a-run) of a
function in that file, to append to the file. The name is `test_recorded` when
none is given. It declares the arguments, stdin, clock and files that the run
read, expects its output, and checks its result. It changes no file.

The command first runs the test, and prints nothing when it does not pass, so a
program that changed since the recording is reported with the difference. It
also exits with status 1 if a run did not return, a read failed, a file
changed between reads or the bytes were invalid UTF-8. A recording contains
the data the run read, and so does the test.

For an entry that uses `clock.read`, conversion requires a recorded grant
and at least one `clock_read` answer. Every answer must contain the same
[in-range time](#a-given-clock). The case has one `@given_clock`. The
converter checks the number of clock reads when it runs the case and
refuses a truncated trace. It never substitutes zero or the current time
for a missing answer. A clock answer for an entry without that effect
is also refused. The generated case fixes the time without asserting a
call count on future test runs. Use [command replay](HOSTED-COMMAND-BUDGETS-V1.md#record-and-replay-a-run)
to compare the full call order.

`--json` prints one object: `schema` is `semaprax.declared-input-tests.v1`,
with `target`, `passed`, and `tests`; each test has `stable_id`, `name`,
`passed`, `outcome` (`returned`, `undeclared_read`, `language_failure`,
`fuel_exhausted`, `call_depth_exceeded` or `stopped`), `result`, `failure`,
`stdout`, `stderr` and the written `files`.

[`--case-timeout-ms N`](TEST-CASE-TIMEOUT-V1.md) gives each interpreted test
and law a wall-time limit.

The attributes are part of the test's text wherever the compiler shows it. `fmt`
keeps them and their order. The semantic graph lists
them in source order under `test_inputs`, with `"authority":"none"`: `tests`
has one `function` identity with its `attributes`, each an `attribute` name and
its `values`. A module without them keeps its graph bytes. Checked HIR does not
carry them, because they change no meaning outside `semaprax test`, and so the
Project graph, which is built from it, does not list them. `semaprax doc` shows
them in the signature and as the `Test inputs` fact.

### A given clock

In a single file, put `@given_clock` after the test's explicit `@id` to fix
the time returned by [`clock_read()`](TEXT-TOOLKIT-V1.md#read-the-clock).

```semaprax
module clock.tests;

permit { clock.read }

@id("clock.tests.fixed")
@given_clock("1700000000123")
fn test_fixed() -> i64
    uses { clock.read }
{
    let first = clock_read();
    if first == 1700000000123 && clock_read() == first { 0 } else { 1 }
}

@id("clock.main")
fn main() -> i64
{
    0
}
```

The argument is one string of ASCII decimal digits after string decoding,
without a sign, whitespace or leading zeros except for `"0"`. It denotes
milliseconds since 1970-01-01T00:00:00Z in `0..=253402300799999`. Duplicate,
malformed or out-of-range answers are `SPX-P131`. The test must still name
`clock.read` in `uses` and the module must permit it. The attribute grants
no authority.

The interpreter and native tests return the same time for every read in
the test, including its callees and all combinations of other answers.
Other tests choose their own times. Neither engine samples the host clock.
A comparison requires equal inputs and an `--as-test` witness keeps the
chosen time. A [converted recording](#a-test-from-a-recording) can supply
that time too.

A Rust runner can instead supply one time for all clock-using cases with
`declared_inputs::tests_at`. Combining that input with `@given_clock`, even
at the same time, is `SPX-P131`. A test using `clock.read` with neither
input is also `SPX-P131`. A clock read in the Wasm test program remains
`SPX-F118`. Project test runners do not accept `@given_clock`.
[Pass the time as data](TEXT-TOOLKIT-V1.md#time-in-a-project) there. For
the host’s own checks, a [file allowlist](HOSTED-COMMAND-BUDGETS-V1.md)
narrows real reads and `--record` captures them for replay.

### Compare two versions

```sh
semaprax test before.spx --against after.spx
semaprax test old-project --against .
```

This runs each test of the first version in both versions, on its declared inputs, and
compares the effect calls in the order they are made, then the test's result
(#3016). Tests are paired by `@id`. A test can call the function of interest, or
`main`, and needs no expected value: `@expect_…` attributes and the pass rule are
not judged here.

```text
differs app.test_ann:
  before, call 3: stdout_write("Ann")
  after, call 3: returned 0
  if intended: --allow 'app.test_ann:3:stdout_write:removed'
agrees app.test_empty: 3 calls
1 of 2 cases agree
```

A call is its operation, named as in a
[recording](HOSTED-COMMAND-BUDGETS-V1.md), and its operands: the bytes written,
the path and the limit of a read, the index of an argument.
`file_read_text` has its own name and no limit. The report shows the
first call that differs in each test. Later calls of that test are not judged.

`--allow <case-id>:<position>:<operation>:<change>` accepts one intended
difference in one test and may be repeated, at most 256 times:

| Change | Meaning | Position, from 1 |
| --- | --- | --- |
| `changed` | Both versions make the call, with other operands. For another result, the operation is `result`. | In the first version |
| `added` | Only the second version makes the call. | In the second version |
| `removed` | Only the first version makes the call. | In the first version |

After an accepted difference the comparison continues, so a moved call needs one
`added` and one `removed`. An exception that accepted nothing is an error, unless
its test did not agree.

A test whose inputs have several answers is compared once for each combination.
Its runs are named `<case-id>#1`, `<case-id>#2` and so on, also in `--allow`, and
the report shows their answers.

An authored identity can itself contain `#`. If `app.test_ann#1` names both a
single test with that identity and the first run of `app.test_ann`, the
selector is ambiguous. Both `--allow` and `--as-test` reject it with status 2
before comparing runs. An unambiguous identity keeps its literal spelling.
Without either option, inspect `stable_id` and `run` separately in `--json`.
Each exception can accept at most one difference.

A test is `incomplete` when the second file lacks it or declares other inputs, or
when a run exceeds `--max-steps`, reads an undeclared file or makes more than
4,096 calls, and when it has more than 64 combinations. The exit status is 0 only when every test agrees and every
exception was used; otherwise 1, and 2 for a wrong option. A test or an
answer that is only in the second file is listed and does not fail the run.

`--json` prints one object on one line, with the same exit status:

```text
schema            "semaprax.effect-comparison.v1"
passed            true exactly when the exit status is 0
counts            { agrees, differs, incomplete }: numbers of cases
cases             one entry for each run, in the order of the first version
only_after        identities of tests with inputs only in the second version
unused_exceptions the `--allow` texts that accepted nothing
```

Every case has `stable_id` and `status`; one of several runs adds its number `run`
and its answers `given`. The other fields depend on `status`:

| `status` | Fields |
| --- | --- |
| `agrees` | `calls`, the number in the first version, and `allowed`, the differences that exceptions accepted |
| `differs` | `before` and `after`, each `{ position, operation, call }`, and `allow`, the exceptions to pass if the difference is intended |
| `incomplete` | `reason`, a sentence for a person |

`operation` is `result` when that version had no call left; `call` is a shortened
text for a person. A source that does not check prints its diagnostics
instead of this object, and a wrong option prints text on stderr.

Two Projects are named by their directory or `semaprax.toml`. The `main` and the
cases of the test module are compared, and the calls of the functions they reach
in any module; `@given_…` attributes are not required. Compare two commits of
one Project through a second checkout, such as `git worktree add ../base main`.
A file and a Project cannot be compared.

The comparison uses the interpreter.
Agreement covers the declared inputs only. A file operation counts as a call also
when it is refused, such as one with an invalid path.

### Keep a witness as a test

```sh
semaprax test before.spx --against after.spx --as-test app.test_ann
semaprax test before.spx --against after.spx --as-test 'app.test_ann#2' --name test_order
```

This prints a test that repeats one differing run on its declared inputs and
states one thing that the first version did and the second does not: the result,
the output, a written file, the order of two calls (`@expect_followed_by`) or
their number. `#2` names the second run of a test whose inputs have several
answers. The new test calls the old one, so append it to a file that has both.

The command runs the new test first: it must pass in the first version and fail
in the second. Otherwise nothing is printed and the status is 1, also when the
versions agree in this run, when the first version did not return, and when they
differ only in what no attribute names, such as the limit of a read. No file is
changed. The option works on two source files; `--allow` and `--json` do not go
with it.

### Keep a change inside its scope

```sh
semaprax test before.spx --against after.spx --only app.greet,app.test_ann
semaprax test old-project --against . --only-file scope.txt --json
```

With `--only`, the two versions are not run. Their declarations are compared, and
the command fails when a declaration that the scope does not list differs
(#3024). `--only` takes stable IDs separated by commas, `--only-file` a file of
stable IDs separated by commas, spaces or line ends; both may be repeated, up to
4,096 IDs. `--allow` and `--max-steps` do not go with them.

```text
in scope: changed app.greet at after.spx:11
outside scope: changed app.main at after.spx:5
outside scope: added app.helper at after.spx:24
2 of 3 differing declarations are outside the scope
```

A declaration is everything from its attributes to its closing `}` or `;`, named
by its `@id`. Members of a record or class belong to their declaration. It is
`changed` when its tokens differ, `added` when only the second version has it and
`removed` when only the first has it; a removed declaration is located in the
first version, every other one in the second.

| Difference | Counts |
| --- | --- |
| Comments, blank lines, line breaks, indentation | no |
| A body, a contract, a signature, an attribute | yes |
| A new name for a declaration that keeps its `@id`, in the declaration and where others name it | no |
| Moving a declaration within its file or to another module file | no |
| `module`, `permit` and `use` lines, as `module:<module name>` | yes |
| A `main` without `@id`, as `main:<module name>` | yes |

A name stands for an `@id` when exactly one function, record, class, variant, law
or constant of that version declares it. The local name of an import stands for
the `@id` it imports. The comparison reads tokens, not types:
two spellings of one meaning, such as `(a)` for `a`, differ. Format both versions
with `semaprax fmt` first.

The exit status is 0 when no declaration outside the scope differs, 1 otherwise,
and 2 for a wrong option. A listed ID that neither version declares is reported
and does not fail the run. `--json` prints one object on one line:

```text
schema   "semaprax.edit-scope.v1"
passed   true exactly when the exit status is 0
only     the stable IDs of the scope, sorted
changes  one entry for each differing declaration, sorted by stable ID
outside  the number of entries that are not in the scope
unknown  listed IDs that neither version declares
```

Every entry of `changes` has `stable_id`, `change` (`changed`, `added` or
`removed`), `in_scope`, `path`, `line`, and `before` and `after`: the
`sha256:` fingerprint of the declaration in that version, or `null` where it is
absent. The fingerprints are comparable only within one report. Both versions
must check; a source that does not prints its diagnostics instead.

## Human report

`semaprax test` prints exactly one of:

- `project tests passed` when `main` returns `0` and there are no cases;
- `project tests passed (N named cases)` when `main` and all `N` cases pass;
- otherwise, on stderr with exit status `1`, one `failed <stable-id>: <outcome>`
  line for `main` if it failed and then for each failing case, a summary
  `project tests failed: <failed> of <total> in <test-module>` where `total`
  counts `main` plus every case, and a `help:` line.

`<outcome>` is `returned <value>`, `language status <status-json>`, `step
budget exhausted`, or `call-depth bound exceeded`. When the outcome is a
contract failure with retained detail, two indented lines follow the `failed`
line (see below). When one condition ended a test with a nonzero result, the
report shows it with its position and the values of its deciding comparison:

```text
failed calculator.tests.test_add: returned 2
  condition: add(2, 2) != 5 was true at src/tests.spx:6:39
  values: left = 4, right = 5
failed calculator.tests.test_name: returned 7
  condition: name != "Eve" was true at src/tests.spx:14:5
  values: left = "Ada", right = "Eve"
```

A condition with several parts adds the deciding one, as in `in a < b`. A
condition that ends in a call has no `values` line. A result computed from
several conditions, such as a sum of failure bits, names none. Text is escaped
and cut after 256 bytes, and other data shows its kind. The help line reads `a test passes by returning 0; a nonzero
return is the failing check's code or count` and, when the module has no
cases, continues `` , so give each check its own `fn test_<name>() -> i64` in
the test module to have it reported by name ``.

An ordinary interpreted Project test that exceeds call depth keeps its
`call-depth bound exceeded` failure line. When the interpreter recorded a
denied entry, the human report adds a line such as
`  refused call to fn count @id("core.count") at src/core.spx:3:1`.
This identifies the denied declaration. Its location can differ from the
wrapper or test that called it. The test module's `main` and each named case
capture their own site before the next evaluation. No case is rerun.

The path comes only from the held Project revision, looked up by the full
identity and checked against the retained source span. Without that mapping
or usable coordinates, the line gives only the function and identity.
The interpreter escapes fields and limits each to 512 characters before
escaping. It skips source lookup for identities longer than 512 bytes.
No site is reconstructed from saved JSON. Summaries, envelopes and step
charges are unchanged. This behavior applies to ordinary interpreter tests
and makes no claim about native, Web or declared-input adapters.

`semaprax run` puts one plain sentence first for a failed run, `error: <what
failed>` with ` at <file>:<line>:<column>` where the place is retained, and
keeps its lines `project execution failed with language status
<status-json>`, `project execution exhausted its step budget of <n>; <what it
needs>`, and `project execution exceeded the 256-frame call-depth limit`; the
contract-failure lines follow the first of them when detail is retained.

For compiler-owned arithmetic failures, both human commands append the
[single-file explanation](../src/cli_driver/source_execution.rs) after
the status object. For example, `semaprax.arithmetic.v1` code 4 appends
` (division by zero)`. Contract detail lines and machine-readable
`--json` envelopes retain their existing formats.

## Coverage

`semaprax test --coverage` runs the same suite, prints the ordinary result and
then what the tests did not reach:

```text
coverage: 3 of 4 functions called; 5 of 7 branches run in them
src/core.spx:12:4 demo.unused: never called
src/core.spx:21:12 demo.clamp: else branch not run
```

Functions are those of every declared source except the test module. A
function that never ran is one row, and its branches are not counted. In a
function that ran, the branches are both sides of each `if` (`omitted else`
when none is written), match arms, loop bodies and closure bodies. Loops and
other forms that normalize to these appear as what they normalize to. The
instances of a generic function share its rows. Short-circuit operands, `?`
and contract clauses are not counted.

Rows are ordered by path, line and column. `--max-bytes N` bounds the coverage
text (default 4096); when rows do not fit, the last line gives their number.
The record is made by the reference interpreter and changes no result, step
count or exit status. Without the option, output is unchanged. It combines
with `--summary`, `--max-steps` and `--max-bytes`; `--json`, case selection
and native targets are refused.

## Contract-failure detail

When evaluation ends in a violated `requires` or `ensures` clause, the
interpreter records at the failing frame:

- the stable identity of the function whose clause failed;
- the phase, `requires` or `ensures`;
- the clause text: the clause expression's span in the declaring file's
  retained source, trimmed; when that slice is unavailable, spans several
  lines, or exceeds 4096 bytes, the clause's revision-scoped expression
  identity is reported instead;
- the call's parameters in declaration order, each with its name, its
  name-independent type key (`i64`, `bool`, `u8`, ...), and its value. Scalars
  render as source literals with their width suffix (`-7`, `3i32`, `255u8`,
  `true`, `'a'`); owned or borrowed data renders as its kind and length
  (`<string 3 bytes>`), never its bytes.

The detail is data for reports. It never changes the normalized status, which
remains the `semaprax.status.v1` object every backend agrees on, nor cleanup,
result publication, or exit status.

To [rerun an individual case](PROJECT-TEST-SELECTION-V1.md), use the exact
ID from `test --list --json`. For a standalone reproduction, the interpreter
can report [the selected clause and argument values](INTERPRETER-V1.md#locate-a-failed-contract).

The human form is two lines indented by two spaces:

```text
  contract: requires right != 0 in calculator.divide
  arguments: left = 1, right = 0
```

`arguments: none` names a zero-parameter function.

Any other language failure, such as an overflow or an index out of bounds,
prints the [failing expression, its operands and its
position](INTERPRETER-V1.md#locate-a-run-time-fault) instead. The envelope does
not carry them.

## Envelope additions

The `semaprax.project-execution.v1` envelope is unchanged for the entry role
except inside a `language_failure` outcome. Both additions are covered by the
payload digest and by `project::verify_execution_envelope`.

A `language_failure` outcome may carry a `failure` member after `status`:

```json
{"kind":"language_failure","status":{...},"failure":{"function":"calculator.divide","phase":"requires","clause":"right != 0","arguments":[{"name":"left","type":"i64","value":"1"},{"name":"right","type":"i64","value":"0"}]}}
```

Verification requires `failure` to have exactly those keys, a `phase` equal to
the status's contract code, every text field nonempty and at most 4096 bytes,
and each argument to have exactly `name`, `type`, and `value`.

A test-role envelope always carries `cases` after `outcome`, an array that is
empty when the module declares no case:

```json
"cases":[{"stable_id":"calculator.tests.test_add","name":"test_add","fuel":{"steps_used":13,"max_steps":1000000},"outcome":{"kind":"returned","type":"i64","value":"0"}}]
```

Each element has exactly `stable_id`, `name`, `fuel`, and `outcome`; `name`
starts with `test_`; `fuel.max_steps` equals the envelope's `limits.max_steps`
and `steps_used` does not exceed it; `outcome` uses the same closed vocabulary
as the top-level outcome, including `failure`. An entry-role envelope must not
carry `cases`; a test-role envelope must. The envelope's key order, nonclaims
list, and digest domain are unchanged, so a consumer that reads fields by name
keeps working, while one that pins whole test-envelope bytes observes the new
`cases` member.

## Nonclaims

- The deciding condition appears only in the human report of the interpreter
  route. `--json`, selected cases and `test --target native` do not carry it.
- No filesystem discovery. The envelope's `no_test_discovery` nonclaim holds:
  cases are selected by name inside the linked program of the manifest-declared
  test module; no file, directory, or module outside `sources` and `tests` is
  consulted.
- No isolation between cases beyond a fresh evaluator and step budget; cases
  share nothing at runtime because the language has no mutable globals.
- Arithmetic failures (division by zero, overflow) carry no frame detail; only
  contract clauses do.
- The native path (`semaprax run file.spx --native`, `build --target native`)
  reports contract failures with the same repair facts as the interpreter:
  canonical clause text, persistent function identity, and parameters in
  declaration order with their observed values. Its normalized status and
  exit 70 contract are unchanged.
- The prepared daemon interpreter and its Source Trace
  ([Prepared Project Interpreter v1](PROJECT-PREPARED-INTERPRETER-V1.md))
  retain the detail internally but render neither `failure` nor `cases`; their
  wire bytes are unchanged.
- A `test_` function of a non-admitted shape is not a case. The human report
  of `semaprax test` prints one stderr line per such function, `` note: `<name>`
  is not a test case: <rule>; … ``, naming the first rule it misses (parameters,
  or a non-`i64` result); the JSON envelope is
  unchanged and no compiler diagnostic is emitted.

## Adjacent scalar examples

Keep small input and expected-result pairs next to a pure function. In a
standalone file each marker belongs to the function immediately above it.
An explicit function identity keeps the selector valid across a rename.

```semaprax
module demo;

@id("demo.increment")
fn increment(x: i64) -> i64
{
    x + 1
}
// example: (2) => 3
// example: (-1) => 0

@id("demo.main")
fn main() -> i64
{
    0
}
```

```sh
semaprax check demo.spx
semaprax test demo.spx --json
semaprax test demo.spx --case demo.increment.example2 --json
semaprax graph --examples demo.spx
```

Use at most 32 own-line markers per file. Only whitespace may separate
them from the closing brace or the preceding marker. Supply canonical
decimal `i64` or `true` and `false` literals matching the by-value scalar
signature. The function must be monomorphic, effect-free and explicitly
identified. Use ASCII letters, digits, dot, underscore and hyphen in the
identity, with no leading hyphen. The ID including the one-based suffix
`.exampleN` must fit in 128 bytes. Invalid markers report `SPX-P131`.
Reordering the markers changes their ordinals.

The checker type-checks temporary comparison functions without evaluating
them. The test runner executes those functions through the ordinary declared
test engine. It reports one row per executed example with the selector,
function ID, inputs and expected result. The test result is the comparison
status, zero for equality. Language failures also fail the example. Select
one or more exact IDs on the interpreter with `--case` and `--json` or
`--summary`. Selection excludes unrelated tests and laws. Counts describe
observed cases only. They establish neither branch coverage nor a proof.

The `semaprax.graph-examples.v1` document contains the original module
graph, the exact source digest and ordered example metadata. Production
execution and ordinary graphs use the original program. No test helper
enters the exported interface or grants capabilities. Project test modules
retain their separate named-case rules.

The [three-case fixture](../scripts/test-adjacent-examples.py) adds 71 bytes
and 29 tokens as comments. Equivalent named case declarations cost 287 bytes
and 100 tokens. The separate test module including imports and its entry
costs 466 bytes and 147 tokens. These counts exclude shared implementation
code, project configuration and prompts. Both o200k_base and cl100k_base
gave the same counts with tiktoken 0.12.0. Use the
[offline counter](../scripts/count-adjacent-examples.py) with cached tables.
