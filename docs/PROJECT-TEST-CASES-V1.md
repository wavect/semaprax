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
- it takes no parameters and returns `i64`;
- it carries an explicit `@id`.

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

A test of a function that reads files, the environment, stdin or arguments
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
| `@given_file("path", "text")` | the file at this path; once per path | `fs.read` or `fs.write` |
| `@given_env("NAME", "value")` | one environment variable; once per name | `process.environment.read` |
| `@given_stdin("text")` | all of stdin | `process.stdin.read` |
| `@given_args("a", "b")` | the arguments; may be empty | `process.args.read` |
| `@expect_stdout("text")` | the whole of stdout | `process.stdout.write` |
| `@expect_stderr("text")` | the whole of stderr | `process.stderr.write` |
| `@expect_file("path", "text")` | the test wrote this file with this text | `fs.write` |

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
`--target native` and `--target wasm`, which compile one program for each test,
and give equal results. Wasm tests run in Node, found on `PATH`, without the
caller's environment; the native time limits apply to them. `--target wasm` runs
a Project's tests the same way when none declares inputs; a test there that needs
arguments, stdin or the environment is then `SPX-P131`. A program
with a `Box`, a `Vec` whose elements own memory, `vec_sort_by`, `vec_unique_by` or
`vec_update_field` is refused there with `SPX-F118`; run its tests on another
engine. On every engine a run holds at most 64 vectors at once, and a list at most
8,192 items; the test fails by status past either. The Project's profile still decides which effects its modules may
permit; a `source-command.v1` Project needs no native target for such a test.
Projects with `--case`, `--affected-by`, `--coverage` or `--list`, and the
larger source-command profiles, answer `SPX-F118`.

`--json` prints one object: `schema` is `semaprax.declared-input-tests.v1`,
with `target`, `passed`, and `tests`; each test has `stable_id`, `name`,
`passed`, `outcome` (`returned`, `undeclared_read`, `language_failure`,
`fuel_exhausted`, `call_depth_exceeded` or `stopped`), `result`, `failure`,
`stdout`, `stderr` and the written `files`.

The attributes are part of the test's text wherever the compiler shows it. `fmt`
keeps them and their order. The semantic graph lists
them in source order under `test_inputs`, with `"authority":"none"`: `tests`
has one `function` identity with its `attributes`, each an `attribute` name and
its `values`. A module without them keeps its graph bytes. Checked HIR does not
carry them, because they change no meaning outside `semaprax test`, and so the
Project graph, which is built from it, does not list them. `semaprax doc` shows
them in the signature and as the `Test inputs` fact.

### A given clock

No attribute declares a time yet, so a test that uses
[`clock.read`](TEXT-TOOLKIT-V1.md#read-the-clock) is `SPX-P131`. A Rust runner
supplies one fixed time with `declared_inputs::tests_at`: every test that uses
`clock.read` then reads that number on both engines, and never the real clock.
`--target wasm` refuses a program in which any function reads the clock, with
`SPX-F118`. Projects do not admit `clock.read`;
[pass the time in](TEXT-TOOLKIT-V1.md#time-in-a-project) instead. For the host's own checks, a
[file allowlist](HOSTED-COMMAND-BUDGETS-V1.md) narrows real reads, and
`--record` replays them.

### Compare two versions

```sh
semaprax test before.spx --against after.spx
```

This runs each test of the first file in both files, on its declared inputs, and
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
the path and limit of a read, the index of an argument. The report shows the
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

A test is `incomplete` when the second file lacks it or declares other inputs, or
when a run exceeds `--max-steps`, reads an undeclared file or makes more than
4,096 calls. The exit status is 0 only when every test agrees and every
exception was used; otherwise 1, and 2 for a wrong option. A test that is only in
the second file is listed and does not fail the run.

`--json` prints `semaprax.effect-comparison.v1` with `passed`, `cases`,
`only_after` and `unused_exceptions`. Each case has `stable_id`, `status`
(`agrees`, `differs` or `incomplete`) and `calls` and `allowed`, or `before`,
`after` and `allow`, or `reason`.

The comparison uses the interpreter and takes two single files, not Projects.
Agreement covers the declared inputs only. A file operation refused before it
reaches the declared files, such as one with an invalid path, shows only in the
result.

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

`semaprax run` keeps its lines `project execution failed with language status
<status-json>`, `project execution exhausted its step budget`, and `project
execution exceeded the 256-frame call-depth limit`; the contract-failure lines follow the
first of them when detail is retained.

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
  a non-`i64` result, or a missing explicit `@id`); the JSON envelope is
  unchanged and no compiler diagnostic is emitted.
