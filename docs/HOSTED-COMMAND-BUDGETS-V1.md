# Hosted command operation budgets v1

Status: API reference.

Audience: operators running SEMAPRAX commands and developers embedding them.

The hosted interpreter accepts per-invocation and per-call operation limits.
Native and Core Wasm line commands support [invocation limits](#compiled-invocation-limits)
and [per-call frames](#compiled-per-call-frames). The [CLI](#run-a-command-under-policy)
selects these APIs with explicit grants and a policy. Default CLI and
Project wrappers retain their existing behavior.
A budget grants no capability. Command inputs and output transcripts remain
explicit, and the existing profile, admission, fuel, capacity, ownership,
failure and settlement rules remain in force.

## Run a command under policy

The [source fixture](../tests/fixtures/command-policy/echo.spx) declares
the four [command permits](BOUNDED-LANGUAGE-COMMAND-IO-V1.md). Its
`line.run` entry reads stdin once and appends the input twice. The
[policy](../tests/fixtures/command-policy/echo.json) requires at least one
read and exactly two writes. From the repository root, run each command
separately. The first prints `abcabc`. The second prints a content-free
summary with `used.stdin` equal to 1 and `used.stdout` equal to 2.

```sh
fixture=tests/fixtures/command-policy
set -- run "$fixture/echo.spx" --caps process.stdin.read,process.stdout.write --policy "$fixture/echo.json"
printf abc | semaprax "$@"
printf abc | semaprax "$@" --json
printf abc | semaprax "$@" --native
printf abc | semaprax "$@" --wasm
```

The module may permit any part of the four command permits, so it can declare
only those it uses, on every engine. A grant beyond them gives it nothing. A
module with another permit is refused, and the refusal names the permit.

A denied run exits 2, releases no output and prints the reason:

```text
SEMAPRAX language command failed
  denied process.stdout.write: limit 1, used 1
```

The second line names the effect and its limit, a minimum that was not met, or
the publication limit, and never a path or data. A compiled program reports no
reason itself. After it fails, the interpreter runs the same inputs once more,
without releasing anything, to find it. The first line stands alone when the
interpreter finds no denial, for example after a language failure.

The two options must appear together on `run` for one source file.
They select an explicit persistent `() -> bool` entry in place of
ordinary source execution. They cannot select a project, another
execution profile, `--max-bytes`, or any environment, process-launch or
network provider. [File reads](#limit-file-reads-to-named-directories) need
their own grant and allowlist. The read-only capability manifest
remains an inventory. It cannot grant an operation.

Use `--caps none` for no grants or a comma-separated list without spaces
or repeats. The table gives the entire allowlist and the corresponding
policy field. An omitted grant sets the operation maximum to zero.
An attempted operation on a denied channel fails before it can consume
semantic input or stage output, including a zero-length write.

| Grant | Field | Metered operation |
| --- | --- | --- |
| `process.args.read` | `args` | Count arguments or look up one argument |
| `process.stdin.read` | `stdin` | Read the command input |
| `process.stdout.write` | `stdout` | Write or append output |
| `process.stderr.write` | `stderr` | Write or append error output |
| `fs.read` | [`files`](#limit-file-reads-to-named-directories) | Read one file below an allowed directory |
| `clock.read` | [`clock`](#grant-a-clock) | None; the host supplies one time |
| `fs.stat` | [`stat`](#inspect-directories-and-create-one-file) | Inspect one entry |
| `fs.list` | [`list`](#inspect-directories-and-create-one-file) | List one directory |
| `fs.write` | [`write`](#inspect-directories-and-create-one-file) | Create one new file |

Pass application arguments after `--`. The host refuses supplied arguments
without a positive argument allowance. It disconnects stdin when stdin
is ungranted or its invocation maximum is zero. Otherwise the adapter
snapshots stdin through EOF before execution, even when a branch skips
the read. The language input bounds remain 16 arguments and 65,536 bytes
for their combined UTF-8 bytes plus binary stdin. Run trusted source with
a trusted local toolchain. The limits govern language operations. External
compilation, the runtime host, physical writes and elapsed time remain
outside the meter.

### Preview a policy without running the command

Add `--policy-preview` before the argument separator. For example, inspect the
echo command with its usual grants and the Wasm backend.

```sh
fixture=tests/fixtures/command-policy
semaprax run "$fixture/echo.spx" --caps process.stdin.read,process.stdout.write --policy "$fixture/echo.json" --wasm --policy-preview
```

Preview requires a regular source file and the same explicit `--caps` and
`--policy` pair as execution. It verifies and resolves the source, checks
argument grants and bounds, and applies the selected backend's entry and
scope checks. For native and Wasm it generates the selected representation
in memory and discards it. It never evaluates the program, reads stdin,
opens a command provider, writes an artifact, runs a C compiler or starts
a child process. The ordinary backend option restrictions still apply.

On success the CLI exits 0 and prints one deterministic
`semaprax.command-policy-preview.v1` JSON object, even without `--json`.
It leaves out argument values, input contents, paths, transcripts and
runtime counts. Admission failures use ordinary diagnostics.

- `source_digest` and `policy_digest` are `sha256:` followed by lowercase
  hexadecimal SHA-256 of the exact source and policy bytes parsed, including
  whitespace. Changing either file calls for a fresh preview.
- `entry` names the selected persistent ID. `permits` lists module permits,
  `declared` lists the entry's declared effects, and `granted` lists the
  requested grants in the channel order above. The echo example declares
  stdin and stdout even though its module permits all four channels.
- `invocation` and each `calls[].limits` show all four effective operation
  intervals as `min` and `max`. The maximum is zero for omitted grants
  and null for an unlimited grant. Calls are ordered by `function` ID.
  `publication` shows `allow_stdout`, `allow_stderr` and the optional
  `stdout`, `stderr` and `total` byte ceilings. Null means no additional
  ceiling from the policy.
- `backend` is `interpreter`, `native` or `wasm`. `interpreter_max_steps`
  gives the fuel for execution or a compiled run's hosted cross-check.
  It is null for a compiled run without call scopes, which uses the
  interpreter only to explain a failure.

The report has `authority` equal to `none`. Every live run admits its own
inputs afresh. A successful preview makes no claim about tool availability,
the size of unread stdin, actual operation counts or settlement. For example,
a declared channel can be ungranted when no positive bound requires it.
Trying to use that channel during execution still fails.

### Protect input before output

Add an optional [flow policy](COMMAND-FLOW-V1.md) to require a reviewed
release before a command sends protected input to an output channel.
The check runs before input acquisition and applies to preview as well.

### Limit file reads to named directories

Grant `fs.read` and name the directories in a root `files` object. The grant
and the object require each other, and all three fields are mandatory.

```json
{
  "schema": "semaprax.command-policy.v1",
  "entry": "line.run",
  "files": { "directories": ["config", "data/in"], "max_reads": 4, "max_bytes": 4096 }
}
```

`semaprax run cat.spx --caps process.args.read,process.stdout.write,fs.read
--policy policy.json -- data/in/a.txt` then lets the program call `file_read`
on files at any depth below those directories. Its module may permit
`fs.read` and any of the four command effects.

- `directories` lists up to 64 distinct paths below the working directory.
  They follow the [provider path grammar](FILESYSTEM-IO-V1.md#path-and-payload-bounds):
  relative, with no empty, `.` or `..` component. An empty list allows nothing.
- `max_reads` counts reads that the policy did not refuse, including one of a
  missing file. The profile ceiling is 64.
- `max_bytes` counts the bytes returned. The profile ceiling is 1,048,576. One
  `file_read` returns at most 65,536 bytes and one `file_read_text` at most
  1,048,576.

A program path selects a directory by whole components, so `data` never
matches `data-private/x`. The host opens each allowed directory once, before
it acquires any input, and keeps the handle. It resolves the rest of a path
from that handle one component at a time and never follows a symbolic link.
There is no separate check that a swapped link could outrun, and renaming an
allowed directory does not redirect it.

These reads are refused, and always in the same way: a path outside every
allowed directory, an absolute path, one with an empty, `.` or `..` component,
one with a symbolic link anywhere below the allowed directory (even a link that
stays inside), and one that names a directory or another special file. The
command exits 2 with one failure message and releases no output, as for
any denied channel. `--json` reports `budget_denied` with a `failure` whose
`effect` is `fs.read` and whose `kind` is `scope`, `maximum` for the read count
or `maximum_bytes`. It never names the path, and the host never looks at a
file outside the allowlist, so a refusal cannot tell whether one exists. A
missing file below an allowed directory is an ordinary language failure. The
receipt adds `used.files` and `used.file_bytes`, and a preview adds `files`
with the directory count and both limits.

The policy admits `file_read`, `file_read_text` and the Text Toolkit's
`file_status`, which uses the read provider and returns a status code.
The `fs.read` grant never admits `file_stat`, `file_list` or a write, which
need [grants of their own](#inspect-directories-and-create-one-file). `calls`
cannot limit files per function.
The allowlist decides by name: a hard link or a mount below an allowed
directory belongs to that directory. Keep untrusted writers out of it.

The host needs directory-relative opens that do not follow links. They exist on
Unix hosts. On any other host, such as Windows, every run with `fs.read` is
refused on every engine rather than checked by pathname.

#### File reads on native and Wasm

`--native` and `--wasm` accept the same `files` object for a command of the
[Filesystem I/O v1](FILESYSTEM-IO-V1.md) profile. The compiled program never
opens a file. Its host sends each `file_read` over a private pipe to the CLI,
which answers from the held directories and keeps both counts. Allowed paths,
limits, refusals and their messages are therefore those of the interpreter,
without a second run on it. After a refusal the run exits 2, whatever the
program reports. A language failure such as a missing file also prints its
`semaprax.filesystem.v1` status.

The profile is narrower than the interpreter's. These are refused before any
directory is opened:

- a module that permits anything besides `fs.read`, so a compiled command cannot
  combine file reads with arguments, stdin, output or a clock. Its exit status
  is its only result;
- program arguments, a nonempty `calls` list, and a positive `min`;
- `file_read_text` and `file_status`, which have no callback in this profile.

Recording, replay and `--json` remain on the interpreter. The Wasm host supplies
only the scalar, byte-buffer and read imports. A module that needs another
import, such as a string operation of the host, fails without a result. The
generated program is trusted to use only its pipes: this is no sandbox for
arbitrary native code. The
[compiled regressions](../tests/useful_data/command_policy_compiled_files.rs)
compare the engines at each limit, try links and other escapes, and replace an
allowed directory after it is held. The gate requires both Clang and Node; it
does not silently skip a compiled engine. Run it with both installed:
`cargo test --locked --test useful_data command_policy_compiled_files::`.
The broker closes its input after the final result before waiting for child
output EOF. Without `--deadline-ms` a run has no wall-time guarantee; use the
supervisor when an unresponsive compiled guest must be cancelled.

The hosted Rust route is `execute_language_command_with_access` with a
`FileReadAllowlist`. The [file regressions](../tests/useful_data/command_policy_files.rs)
try each escape, including a component that is swapped while reads run.

### Inspect directories and create one file

`fs.stat`, `fs.list` and `fs.write` are separate grants. Each needs the policy
object of its name and has its own directories and budgets. No grant implies
another, and none of these three reads file contents.

```json
{
  "schema": "semaprax.command-policy.v1",
  "entry": "line.run",
  "stat": { "directories": ["data"], "max_calls": 8 },
  "list": { "directories": ["data"], "max_calls": 2, "max_bytes": 4096 },
  "write": { "directories": ["out"], "max_calls": 1, "max_bytes": 65536 }
}
```

| Grant | Operation | Module permit | Limits |
| --- | --- | --- | --- |
| `fs.stat` | `file_stat` | `fs.read` | At most 64 calls |
| `fs.list` | `file_list` | `fs.read` | At most 64 calls and 1,048,576 returned bytes, 65,536 per call |
| `fs.write` | `file_write_new` | `fs.write` | At most one call and 65,536 bytes |

All fields are mandatory. Directories follow the rules of
[file reads](#limit-file-reads-to-named-directories): the host opens each one
before it acquires input, holds it, and never follows a link below it. A
listing or stat may name a granted directory itself. A listing holds the names
of one directory in byte order, each followed by a zero byte, and never
descends. It includes the names of links, which every operation then refuses.
All file operations of a run also share the evaluator's ceilings of 64
operations and 1,048,576 requested bytes.

**A write is staged.** `file_write_new` checks the destination and keeps the
bytes in memory. The host creates the file only after the command returned
`true` or `false`, met its minima and passed the publication policy. Any
failure or refusal before that creates nothing. The bytes go to a temporary
file in the same directory, and a hard link then adds the final name. The name
therefore never shows partial contents and never replaces anything. The
program cannot see its own staged file.

- A destination that exists when the program writes is an ordinary language
  failure.
- If the destination or its directory changes before publication, the other
  file stays as it is. The run exits 2, releases no output and reports the
  outcome `write_failed` with the kind `conflict`. Any other publication error
  has the kind `publication`.
- `file_write_atomic`, `file_write_atomic_checked`, `file_create_dir` and
  `file_remove` are refused with the kind `unsupported`.

Other refusals have the outcome `budget_denied`. The `failure` names the grant
as its `effect`, with the kind `ungranted`, `scope`, `maximum` or
`maximum_bytes`, and never a path. The receipt adds `used.stat`, `used.list`,
`used.list_bytes`, `used.write`, `used.write_bytes` and `published_files`,
which is 1 only when the file exists under its name. A preview adds the limits
and the number of directories of each object.

Limits of this support:

- Only the interpreter has it. `--native`, `--wasm`, recording and replay
  refuse these grants. `--deadline-ms` refuses `fs.write`, because it could
  stop a worker between publication and its report.
- Hosts without directory-relative opens, such as Windows, refuse every live
  run. A filesystem without hard links, such as exFAT, fails publication.
- The new file has mode 0600 and is not synced, so this is no durability
  claim. A crash can leave a `.semaprax-atomic-*` file, which other processes
  can also see during publication. The held roots, their ancestors and granted
  directories must remain trusted and protected from concurrent modification by
  outside authors throughout the run; these checks do not isolate same-user path
  replacement during publication. Output delivery can still fail after the
  file exists. On a network filesystem, an error can follow a successful link.
- A write grant reveals whether its destination exists. A listing of more than
  1,024 entries is refused, as `maximum_bytes` when less than the requested
  byte count was left.
- A [flow policy](COMMAND-FLOW-V1.md) treats metadata and names as `fs.read`
  input and the write as an `fs.write` sink. Its `confine` mode supports none
  of these operations and refuses them.

The hosted Rust route is the `updates` field of `HostedCommandAccess` with a
`FileUpdates`, which cannot be combined with a journal. Run the
[update regressions](../tests/useful_data/command_policy_updates.rs) with
`cargo test --locked --test useful_data command_policy_updates_`.

### Grant a clock

Grant `clock.read` to supply [`clock_read()`](TEXT-TOOLKIT-V1.md#read-the-clock)
with one time per run. Its module may permit `clock.read` and any of the four
command effects. Without the grant the module is refused before it runs. The
host samples its own clock unless the policy fixes the time:

```json
{
  "schema": "semaprax.command-policy.v1",
  "entry": "line.run",
  "clock": { "fixed_ms": 1700000000123 }
}
```

The `clock` object is optional and requires the grant. `fixed_ms` is in
`0..=253402300799999`. The interpreter, `--native` and `--wasm` receive the
same value, as does the interpreter check of a compiled run. Reads are not
counted, since repeated reads give nothing new. A preview adds
`clock.fixed_ms`, which is null for the host's clock. The hosted Rust route is
the `clock_ms` field of `HostedCommandAccess`. The
[clock regressions](../tests/useful_data/command_policy_clock.rs) compare the
backends.

### Record and replay a run

`--record <new-file>` writes everything the run took from its host.
`--replay <file>` runs the program again without that host.

```sh
semaprax run cat.spx --caps process.args.read,process.stdout.write,fs.read --policy policy.json --record run.json -- data/in/a.txt
semaprax run cat.spx --caps process.args.read,process.stdout.write,fs.read --policy policy.json --replay run.json
```

> **A recording contains data.** It holds the arguments, all of stdin, the
> contents of every file the program read and the output it staged, even when
> the policy withheld that output. The policy itself is present only as a
> digest. Treat the file like the data it came from.

On success or failure of the program, the first command leaves one JSON object
of schema `semaprax.command-recording.v1`:

| Field | Contents |
| --- | --- |
| `source_digest`, `policy_digest` | `sha256:` digests as in a preview |
| `granted` | The granted effects |
| `max_steps` | The interpreter fuel |
| `arguments`, `stdin` | The input snapshot |
| `calls` | Every admitted operation in order, with its operands |
| `result` | The `semaprax.command-run.v1` receipt, including the counts |

Each call is an object with one key: `args_len`, `arg_utf8`, `stdin_read`,
`stdout_write`, `stderr_write`, `clock_read` or `file_read`. A `clock_read`
holds the time as `ms`, which a replay supplies again. A `file_read` holds its path,
the most bytes the policy left for it, and either the bytes or the
[filesystem status](FILESYSTEM-IO-V1.md) of the read. Stdin, paths, contents
and output are lowercase hexadecimal, since they need not be UTF-8. Equal
inputs give equal recordings, without a host name and with no time but the one
that the program read.

The host creates the file before it reads any input. It refuses a name that
exists, including a symbolic link, and lets only the owner read or write the
file. A run that is not admitted leaves no file. A recording holds at most
4,096 calls with 2 MiB of paths, contents and output, and its file at most
8 MiB. A run beyond that is refused, releases nothing and leaves no file.

A replay takes arguments, stdin and fuel from the recording, so it accepts
neither application arguments nor `--max-steps`. It does not read stdin and
opens no allowed directory. It requires the same grants and the same policy
bytes, applies every limit again, and answers a file read only from the
recording. The recording is untrusted input: unknown fields, invalid paths and
excess sizes are refused. It is not signed, so it proves nothing about the
original run.

The source may differ, which makes a recording a regression test. The replay
stops at the first call whose name or operands differ. It also fails when the
program ends before the last recorded call or with another result. It then
exits 2 and releases no output. Stderr names the position, counted from zero,
and the two operations, never their data. With `--json` the receipt has the
outcome `replay_differs`. Every replay receipt has a `replay` object with the
number of matched `calls`, `source_changed`, and a `difference` that is null or
gives `call`, `recorded` and `actual`. A null name stands for the end of that
side. Step counts are recorded but not compared.

[`semaprax test <file.spx> --from-recording <file>`](PROJECT-TEST-CASES-V1.md#a-test-from-a-recording)
prints a recorded run as a test on declared inputs. For a clock-using
entry, conversion requires the recorded `clock.read` grant and one or more
identical, bounded times. Each `clock_read` answer is an object containing
only the integer `ms`. The generated test has one fixed `@given_clock`.
Conversion checks the read count and result without sampling a clock. The
recording supplies test data and cannot authorize any host operation.

Both flags use the interpreter. They refuse `--native`, `--wasm` and
`--policy-preview`. Recording needs owner-only file creation and is refused
outside Unix hosts. The [replay regressions](../tests/useful_data/command_policy_replay.rs)
cover differences at each position, repeated failures and damaged files.

### Compare denied operations

Use `--record-denials <new-file>` and `--replay-denials <file>` together for
`semaprax.command-recording.v2`. These interpreter flags have the same limits,
grants and input rules as the v1 pair above. They accept only v2. The v1
flags and `test --from-recording` accept only v1. A run takes at most one
record or replay flag.

A v1 replay compares admitted calls and the public result. Two programs
that end in a refused `file_read` and `file_read_text` can therefore match
if both saw the same `fs.read` scope refusal before the provider ran.
Version 2 also requires a `terminal` field. For example, a refusal after
three admitted operations can have this witness:

```json
{"kind":"denied","call":3,"operation":"file_read"}
```

The position counts journal entries **before** the attempt, starting at
zero. A provider answer can itself cause a denial, so that entry may already
occupy the indicated position. The operation is one of `args_len`, `arg_utf8`,
`stdin_read`, `stdout_write`, `stdout_append`, `stderr_write`, `stderr_append`,
`file_read`, `file_read_text`, `file_status`, `file_stat` or `file_list`.
The last two always give a scope refusal under this policy. Naming an
operation grants nothing. The existing `result.failure` supplies the effect and reason. A
minimum checked at return or a publication limit denies no individual call.
As on success, its witness is `{"kind":"none"}`.

Version 2 covers terminal denials only. A refused provider read through
`file_status` can return a code and let the program continue before the
host withholds its output. If another journaled call follows the refusal,
or a later failure replaces it in the public receipt, `--record-denials`
refuses with `terminal denial evidence unavailable`, releases no output
and leaves no recording. The v1 flags retain their existing behavior.

The first operation denial is retained. A different operation or position
fails replay with `replay_differs` and no released output. Missing or
malformed witnesses are refused. A matching denial still exits 2.
The witness includes no operand, length, digest or finer scope reason.
Two paths refused before the provider with the same operation, position
and public result can still match. **The recording remains private.**
Arguments, input, staged output and journaled paths (including a provider
read that triggered a denial) remain in the file. The recording is unsigned.
A match compares observations and confers no authority or proof of origin.

### Policy file

Supply a regular JSON file up to 65,536 bytes. Only `schema` and `entry`
are required. The following example permits at most two stdout operations
and requires each invocation of an existing `line.helper` to perform
exactly one. The fixture above has no helper. Its own policy omits
`calls`.

```json
{
  "schema": "semaprax.command-policy.v1",
  "entry": "line.run",
  "invocation": { "stdin": { "min": 1 }, "stdout": { "max": 2 } },
  "calls": [
    { "function": "line.helper", "limits": { "stdout": { "min": 1, "max": 1 } } }
  ],
  "publication": { "stdout": 64, "stderr": 0, "total": 64 }
}
```

An invocation or call limit has optional unsigned 64-bit `min` and `max`
counts. A missing minimum is zero. A missing maximum leaves a granted
operation unlimited. Positive bounds on ungranted effects, inverted
intervals, nulls, unknown or duplicate fields, duplicate function IDs
and more than 256 call scopes are refused. Publication fields are optional
nonnegative byte ceilings representable as host `usize`. They can only
further restrict release after successful settlement.

#### Limit one generic instance

A generic function has no single body to limit, so naming it is refused. Name
an instance by its canonical ID, for example
`semaprax.function-instance.v1:9:line.pick:1:5:usize` for `pick<usize>` with
the ID `line.pick`. `semaprax graph` lists the instances of a program, and the
refusal for the generic function names one. Generic functions are effect-free,
and arguments are charged to the caller. A maximum on an instance therefore
always holds and a positive minimum always fails. All three engines agree.

The default interpreter accepts independent `--max-steps N` and `--json`.
Without `--max-steps` the budget is 1,000,000 steps. Unlike a run without a
policy, it does not [grow with the input](TEXT-TOOLKIT-V1.md#steps-and-input),
and no field of a policy sets it.
The latter suppresses both application transcripts and emits one
`semaprax.command-run.v1` object after evaluation, including the entry ID,
settled outcome, step count, charged invocation counts, budget failure
if present, and eligible output lengths. It omits argument values, input,
output contents and call traces. Its `authority` is `none`. Option and
admission errors use ordinary CLI diagnostics.

Use `--native` with a local C toolchain or `--wasm` with Node to select
the compiled Line Command I/O profile. Both enforce invocation and
publication limits in generated code. The Node host instantiates the
emitted Core Wasm with a fixed set of command imports and receives the
snapshot over a private pipe. Both compiled modes reject `--json` and
`--max-steps`. A compiler refusal stops that invocation.

With nonempty `calls`, the CLI first evaluates the checked command with
all frames in the hosted interpreter, using its default fuel and the same
immutable input snapshot. A denial stops the run before native compilation
or Wasm execution. On success the CLI runs the selected artifact and compares
its boolean result and both staged byte streams with the interpreter.
A mismatch discards both streams. The artifact independently enforces the
same operation limits on its own call tree. Each function selected for a
compiled frame must return a scalar. An unsupported selection refuses the
run before the input snapshot.
Omitting `calls` or passing an empty list skips this extra evaluation.

After admission, exit 0 means true and exit 1 means false. Both return
their eligible transcripts in ordinary mode. A runtime denial exits 2
and discards both staged transcripts. A fixed failure message may appear
on stderr. The [CLI regressions](../tests/useful_data/command_policy_cli.rs)
exercise minimum-only frames, empty writes, nested limits, redaction,
denial, publication limits and ordinary execution.

## Limit the whole command

Unix hosts support this option in every CLI. Windows supports it in
`semaprax-full` only, under [the Windows rules](#windows-job-containment).
Everything else refuses it before the policy is read.

A supervisor can set one wall-clock deadline for a policy run. For example,
the following gives the echo command five seconds from worker startup
through the final budget checks and collection of both output streams.

```sh
fixture=tests/fixtures/command-policy
printf abc | semaprax run "$fixture/echo.spx" \
  --caps process.stdin.read,process.stdout.write --policy "$fixture/echo.json" \
  --deadline-ms 5000
```

Choose a canonical decimal integer from 1 through 300000. The switch
requires both policy arguments. It works with the interpreter, `--native`
or `--wasm`. Preview, recording and replay are separate modes. Keep the
grant list, operation limits, byte limits and any interpreter fuel limit.
The deadline grants no additional authority.

The Unix CLI starts one fresh copy of the trusted executable in a new
process group. The worker receives only PATH and TMPDIR from the
environment, plus a scratch ledger key for a native run. It reads the
policy and source, takes the usual input snapshot and applies the
ordinary limits across nested calls. Waiting for input, preflight,
compilation, the program and the Node adapter consume the same monotonic time
allowance. Operating-system process creation is synchronous and may itself
return after that allowance. The language clock cannot change it. The supervisor buffers each pipe up to 256 KiB
including diagnostics. The smaller language publication limits still
apply. It releases a completed result only after both pipes close and
the worker exits. Excess output or abnormal termination fails closed.

Expiry discards both streams and signals the process group once while the
leader remains unreaped. One 250 ms shutdown allowance covers pipe closure
and reaping; the supervisor exits 2 even if termination remains unconfirmed.
The selected failure is not replaced by a later teardown timeout. In text mode stderr reports `command policy deadline
exceeded`. With interpreter `--json`, stdout carries only this receipt
for the example limit.

```json
{"schema":"semaprax.command-deadline.v1","status":"deadline_exceeded","deadline_ms":5000}
```

Use a trusted executable, compiler, host tools and private scratch parent.
The tools must remain in the process group. This mechanism cannot contain
a detached process, reverse a read or interrupt a blocked kernel operation.
If termination is unconfirmed, text output says so and the JSON deadline
receipt adds `"termination":"unconfirmed"`. A blocked kernel operation or a
descendant retaining a pipe can outlive that allowance. The supervisor does
not send a late signal after reaping and does not remove unreconciled worker
scratch. Settled output delivery can take additional time.
For a supervised native run the parent creates an identity-held private TMPDIR
for that worker, with a bounded ledger of the scratch the worker creates. The
worker also receives a fresh ledger key in its environment and does not pass it
to the compiler or program. After cancellation, the supervisor removes recorded
artifacts that are unchanged, but only once the worker is reaped, both pipes are
closed and the process group is gone. This cleanup uses what is left of the same
250 ms allowance. It keeps whatever it could not verify in time, an unfinished compiler output,
any changed or unexpected file and all scratch of an unconfirmed worker.
Retention adds `"scratch":"retained_unconfirmed"` to a deadline JSON receipt, or
a fixed path-free text warning, and does not replace the selected failure. See
[supervised ownership](NATIVE-SCRATCH-V1.md#supervised-ownership-and-cancellation)
for the exact rules and limits.
The [scratch regressions](../tests/useful_data/command_policy_scratch.rs)
interrupt compilation and execution through the CLI.
The [focused regression](../scripts/test-command-deadline.py) exercises
nested grants, publication denial, blocked input, a loop after a buffered
write and a stalled Wasm host with a child.

### Windows job containment

The [focused Windows run](https://github.com/wavect/semaprax/actions/runs/53096130527/job/164418435300)
at `21893ad951` passed eight platform tests, both frontend builds and four
applicable command regressions on Windows Server 2025 (#3959, #4009).
Two Unix-only cases were skipped. The unpublished full toolchain exercised
job containment. The public CLI refused deadlines before reading inputs.

Deadlines, grants, budgets, pipe limits, receipts and exit codes follow the
rules above. Windows uses the following process controls.

- The worker is created inside a job object, so no process runs before
  containment. Compilers, programs and Node join the same job and cannot
  break away. The job also ends if the supervisor itself is killed.
- After a result, too, the supervisor ends whatever remains in the job and
  publishes only once the job is empty. A descendant that keeps an output pipe
  open delays the result until the deadline, as on Unix.
- The worker receives PATH, SystemRoot, TEMP and TMP. A native run adds the
  Visual Studio and Windows SDK location variables that Clang reads, and
  replaces TEMP and TMP with a private directory.
- There is no scratch ledger. An interrupted native run keeps its scratch and
  reports `retained_unconfirmed`, and only an already empty private directory
  is removed.
- Process creation and resume are synchronous operating-system calls. A blocked
  call cannot be preempted by this deadline, so total wall time can exceed it;
  the worker is created suspended and is not deliberately resumed after expiry.
- The private toolchain supervisor must be single-threaded while it creates the
  worker: another thread must not spawn a process while inheritable handles exist.
- A process that an outside service starts on request, such as through WMI or
  the task scheduler, is not a member of the job. The job is a lifetime
  boundary for trusted tools, not a sandbox.

The published `semaprax` CLI refuses the option on Windows, because job objects
need the unpublished audited platform crate. The
[job regressions](../crates/semaprax-native-rust-interop-platform-sys/src/supervised_command/job/tests.rs)
cover settlement, the output limit and a descendant of a live or exited
worker. The focused regression above runs there with `SPX` set to
`semaprax-full.exe`, and adds a stalled compiler and Node host with a child.

## Hosted Rust API

Call `hosted_interpreter::execute_language_command_budgeted` with the checked
`ResolvedProgram`, selected stable entry ID, `HostedCommandInput`, fuel and a
`HostedCommandBudget`. The existing unbudgeted API retains its old behavior.
The budget has one invocation-wide `CommandEffectLimits` and an optional map
from admitted function IDs to per-call limits. An ID is the persistent ID of a
function or the ID of [one generic instance](#limit-one-generic-instance).
Limits independently cover `arguments_read`, `stdin_read`, `stdout_write` and
`stderr_write`. Every limit has a minimum (default zero) and optional maximum
(`None` means unlimited, `Some(0)` denies the first operation). Minimum greater
than maximum, unknown/non-admitted function IDs, more than 256 function limits
or an event limit above 256 are refused before execution.

Each relevant semantic operation is charged once. `args_len` and `arg_utf8`
charge argument reads. `stdin_read` charges stdin reads. `stdout_write` and
`stdout_append` charge stdout writes. `stderr_write` and `stderr_append` charge
stderr writes. Empty writes still count. Arguments are evaluated and checked
first. The limit is checked before consuming input or staging output. A
permitted operation is charged even if its own later check fails. The meter
counts semantic operation entries. Byte volumes, syscalls, physical I/O, CPU and
allocations fall outside this meter. Existing transcript byte bounds and interpreter fuel are separate.

An invocation frame starts with zero counts. Each call to a configured function
pushes a fresh nested frame and pops it on all normal or failed returns. Each
operation is checked against every active frame, innermost first, before any
counter changes. A denial increments none. Successful charges increment all
active frames, so unannotated callees count against their ancestors and
repeated calls receive fresh configured function frames. Argument evaluation
belongs to the caller, before the callee frame. The function frame covers its
preconditions, body, postconditions and settlement. Minima are checked in
stable effect order only after normal return from their own frame. An earlier
language, fuel, depth or guard failure is never replaced by a minimum failure.
The invocation minimum is checked after the selected command returns, before
publication. Both `true` and `false` are normal command returns.

Maximum denial, minimum failure and counter overflow yield a structured
`BudgetFailure` identifying the effect, scope, limit and already charged
count. The enclosing existing command outcome is a guard failure, and both
staged output transcripts are cleared. Normal completion preserves the
existing success-only publication behavior. Each separate API invocation
starts with fresh counters. Policy does not grant filesystem, network or
process authority.

`HostedBudgetedCommandResult` identifies the entry and whether the command
returned, carries the ordinary settled command result, and attaches a typed
`HostedBudgetObservation` to this caller-held invocation. The observation
contains the selected policy, invocation counts (the `used` array in argument, stdin, stdout, stderr order), failure and a bounded prefix
of redacted operation-charge events. Each event contains only its effect,
invocation-wide charged count and denial bit. It contains no input arguments,
input or output bytes. `max_events` defaults to zero. `dropped_events` and
`events_truncated` explicitly indicate omissions. Neither truncated events nor
the observation are a proof, authority, durable receipt, source digest or
cross-process replay claim. The caller retains the checked program and result.

Focused verification belongs to the existing useful-data harness.

```sh
cargo test --locked --test useful_data hosted_budget_
```

Run only focused checks in a private SSD target directory. The tests cover
allowed/denied boundaries, each counter and minimum, nested frame isolation and
bubbling, failure precedence, cleared transcripts, explicit truncation and
redaction, invalid configuration, and legacy behavior. These are local
interpreter observations. They do not establish native or Wasm parity.

## Hosted transcript publication policy

The opt-in `execute_language_command_with_publication_policy` accepts the
ordinary hosted budget and an explicit `HostedPublicationPolicy`. Each output
channel can be denied independently. Optional per-channel and combined byte
ceilings bound the staged transcripts eligible for release. Empty denied
channels are allowed. Equality with a ceiling succeeds. Both `true` and `false`
are normal returns. A denial clears both transcripts, marks the command
incomplete, and returns a content-free `HostedPublicationFailure`. Checks
are ordered stdout denial, stderr denial, stdout limit and stderr limit.
The checked sum must then fit the combined ceiling. An earlier command or budget failure takes
precedence. The policy runs after evaluation and budget minima, so it does not
limit staging memory or execution work. It classifies channels. It cannot
identify secrets or track information flow. Default CLI behavior stays
unchanged. The focused `hosted_publication_policy_` regression covers both
Boolean outcomes, an empty argument and the UTF-8 length of a four-byte scalar.

## Bounded hosted command batch

The opt-in Rust `execute_language_command_batch` receives one checked program,
one explicit stable command ID, a nonempty ordered slice of at most 64
`HostedCommandInput` values, per-item effect limits and publication policy,
and `HostedBatchLimits`. It validates the program, command and every input
before executing any item. Each item retains the ordinary argv-plus-stdin
limit; the combined inputs may occupy at most 1 MiB. The checked admission is
borrowed only for this batch. Each item receives fresh argument, stdin,
transcript and operation-meter state; failure of one item does not affect the
next. Inputs remain caller-supplied and add no ambient authority.

The caller supplies per-item fuel, aggregate semantic steps and aggregate
released transcript bytes. Total fuel is at most 64 times the ordinary
per-invocation ceiling; total released bytes are at most 64 times 65,536.
Before each item, its fuel is the smaller of its per-item limit and remaining
total. When no total fuel remains, that and all later items are `NotRun`.
An item which exceeds the aggregate output limit returns `OutputLimit`, with
both its transcripts cleared; later items are `NotRun`. Equality is admitted.
An earlier ordinary or per-item publication failure retains its own outcome.
The result records ordered item outcomes, used steps and released bytes.
Neither a per-item nor an aggregate limit measures admission, input copying,
memory, physical time or physical I/O. This is an interpreter-only API, not
compiled backend batch support. The three `hosted_batch_` regressions cover
admission, fresh state, publication failures and exact aggregate boundaries.

### Storage retained by failed commands (#3162)

A failed hosted evaluation drops both staged transcript buffers. This includes
an unmet minimum at return and a maximum that denies a later write. An access
denial also drops both buffers when it overrides an otherwise normal return,
for example after a denied `file_status` followed by successful writes. Releasing
the storage preserves the selected outcome, operation counts and steps. It
does not change which bytes qualify for publication.

The [capacity probe](../tests/useful_data/hosted_retention.rs) runs
[echo](../tests/fixtures/command-policy/echo.spx) on 64 inputs of 16,384 bytes
each. Each item reads once and writes twice, then misses a minimum of three
stdout writes. At `e998ea3ae` the local library released zero bytes but the
returned vectors retained **2,097,152 bytes** of capacity. At `5b0b90a43` the
same probe measured **zero bytes**. It sums `Vec<u8>::capacity()` by reference
because cloning an empty vector can discard its allocation. This measures
neither peak memory nor resident process size.

To compare libraries, use the same probe checkout for both. In the repository
root, set `scratch` to a writable directory, `rlib` to the SEMAPRAX library file
and `deps` to its matching dependency directory. Use the compiler that built
that library.

```sh
cat > "$scratch/retention.rs" <<EOF
#[path = "$PWD/tests/useful_data/hosted_retention.rs"]
mod retention;
fn main() { println!("retained={}", retention::failed_batch_capacity()); }
EOF
rustc --edition=2021 "$scratch/retention.rs" -L "dependency=$deps" \
  --extern "semaprax=$rlib" -o "$scratch/retention"
"$scratch/retention"
```

## Compiled invocation limits

Two opt-in Rust library routes now compile the four `CommandEffectLimits`
into a selected Line Command I/O v1 artifact. Pass a checked resolved
program, the explicit command ID, and a reference to the limits.

| API | Observable refusal |
| --- | --- |
| `codegen::emit_hir_c_with_line_command_budget` | The semantic runner records `semaprax.command-budget.v1` with an adapter status. The process adapter returns 2 with its ordinary fixed error message. |
| `wasm::emit_line_command_budget` | The raw wrapper sets the ordinary data status to −1 and exports `__spx_command_budget_status_v1`. The host checks status before using results. |

Both retain the existing permit, type, cleanup and command admission
checks. A minimum above its maximum fails emission. The C runner owns its
counters in command state. The Wasm wrapper resets four private i64 globals
and the exported diagnostic marker on every entry. The module requires the
existing trusted non-reentrant host. All guards execute after argument
evaluation and before the operation. Zero-length writes count. A failed
command never publishes its staged transcripts. Only a successful command
can trigger the minimum checks. Diagnostics use the following stable codes.

| Operation | Maximum reached before another operation | Minimum missed on return |
| --- | ---: | ---: |
| Argument access | 1 | 5 |
| Stdin read | 2 | 6 |
| Stdout write or append | 3 | 7 |
| Stderr write or append | 4 | 8 |

These entry points accept only invocation limits. For a nested policy
use the [frame emitters](#compiled-per-call-frames). Host-side argument construction, OS-level input
snapshotting, allocation costs and physical writes are outside the counts.
Ordinary CLI builds and default Project wrappers retain the previous ABI.

The focused `line_command_io_native::` test group compares two input lengths,
one of which skips a second append. Nine policies exercise all channels,
minimum-only, combined, denied, unsigned endpoint and fresh invocation
behavior. The native test checks staged output against the hosted API at
`-O0` and `-O2`. Node invokes each Wasm instance four times and checks
provider counts, result, failure markers, release of owned input and cleared
memory on failure. Both Clang and Node are needed to reproduce these runs.

## Compiled per-call frames

`codegen::emit_hir_c_with_line_command_frames` and
`wasm::emit_line_command_frames` take a checked program, entry ID,
`&HostedCommandBudget` and `&HostedPublicationPolicy`. They enforce limits
inside the generated code. No interpreter, policy file or host counter is
required at execution time. The ordinary target runtime and command imports
are still required. An empty function map with zero event capacity preserves
the invocation-only policy artifact.

The shared admission check requires admitted function or instance IDs and
valid ranges. Each configured function must return a scalar. A minimum
failure after cleanup can therefore suppress the pending result without
taking ownership of a returned value. Calls to unconfigured helpers still
charge every enclosing frame. Compiled profiles require `max_events = 0`.
No event log or frame identity is exported.

Native C links a frame to its parent for the duration of a call. A charge
checks the invocation and all active maxima before incrementing any count.
The common exit unlinks the frame and checks its minimum only on success.
Core Wasm stores entry counts and prior ceilings in function locals. Each
maximum tightens an absolute ceiling by at most the remaining allowance,
so adding a large maximum cannot wrap. A single unsigned comparison against
that ceiling checks all active maxima. The shared epilogue restores the prior
ceilings. Minimums use the difference from the saved entry count.

[Standalone tests](../tests/useful_data/command_frames.rs) compile and
execute both artifacts without CLI preflight. They cover empty writes,
two sibling calls, parent limits, child limits and invocation denial. The
Wasm test also requires the specific budget marker before host rejection.

## Compiled publication policy

Pass an additional `&HostedPublicationPolicy` after `&CommandEffectLimits` to
`codegen::emit_hir_c_with_line_command_policy` or
`wasm::emit_line_command_policy`. Both encode the explicit policy into the
artifact. The existing `_budget` routes continue to select operation limits
alone. The new routes validate the same entry and limits and retain the same
failure channel, including diagnostic codes 1–8 above.

Publication runs after ordinary success and the minimum checks. The first
applicable rule wins. Any denial withholds **both** channels. The host can
distinguish the following reasons.

| Code | Hosted failure | When it applies |
| ---: | --- | --- |
| 9 | `StdoutDenied` | Nonempty stdout on a denied channel |
| 10 | `StderrDenied` | Nonempty stderr on a denied channel |
| 11 | `StdoutLimit` | Stdout bytes exceed the selected maximum |
| 12 | `StderrLimit` | Stderr bytes exceed the selected maximum |
| 13 | `TotalLimit` | Combined bytes exceed the selected maximum |

The existing staging bounds keep the combined size representable. C guards
the subtraction for the remaining capacity. Core Wasm widens both lengths
before adding them and compares unsigned values. The native semantic result
retains the domain and code. Its process adapter exposes only the generic
failure message and exit 2. A Wasm denial sets the marker and discards the
staged byte regions. Read status before consuming either length. The
non-reentrant host is trusted throughout the invocation. A host that reads
its own linear memory during execution could see intermediate data.

The `line_command_io_native::` integration tests exercise 12 publication
policies on two inputs, including earlier operation failures and maximum
unsigned ceilings. They check the ordinary Clang adapter at `-O0` and `-O2`,
inspect the semantic status through its runner hook, and invoke each Node
instance four times. No extra capability is granted by a successful release.
