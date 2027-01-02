# Expression session v1

Status: opt-in protocol. Local focused regressions are described below.

Audience: tool authors and agents that evaluate several expressions against
one module.

The opt-in `semaprax.eval-session.v1` protocol passed its five focused
regressions on macOS with the development compiler.

`semaprax interpret --session-json` reads one JSON request per LF-terminated
line and flushes one JSON reply before it reads the next. It reads no file,
changes no source and grants no effect. Only the explicit operands of a
[Project session](#project-sessions) let it read a Project.

The session keeps source text, not values. Each request composes an ordinary
standalone module from the base module, the named values in order and the
requested expression, then parses, checks and interprets that module from the
start. A reply therefore cannot depend on an earlier evaluation, and the same
request at the same version gives the same bytes.

## Try a session

Run `semaprax interpret --session` for a scratch module, or use the same
`--project` and `--source` selection as the JSON command. Enter one expression
per line. For example, start in the [shop](../tests/projections/eval_session/shop)
with `--project tests/projections/eval_session/shop/semaprax.toml --source src/quote.spx`.

```text
let s = Figure::Box { width: 6, height: 7 }
total(s)
:type total(s)
:edit src/core.spx n * 10 => n * 100
total(s)
:undo
:export total(s)
:quit
```

The two evaluations give 421 and 4201. Undo restores 421. Use `:reset`
to start over or reload a Project. In a standalone session use
`:reset module scratch; fn main() -> i64 { 0 }` to supply a module, and
omit the path from `:edit`. Use JSON for multiline edits, paths with spaces,
or exact source bytes. Terminal output escapes control characters.

## Requests

Every request names the version it was written for in `at`. A new session has
version 0. Unknown fields are refused.

| Request | Effect |
| --- | --- |
| `{"op":"reset","at":0,"source":"module …"}` | Replace the module and drop every named value |
| `{"op":"let","at":1,"name":"p","expr":"Point { x: 6, y: 7 }"}` | Evaluate, then keep the name |
| `{"op":"eval","at":2,"expr":"p.x + p.y"}` | Evaluate without changing the session |
| `{"op":"module","at":2,"expr":"p.x + p.y"}` | Return the module that `eval` would run |
| `{"op":"type","at":2,"expr":"p.x"}` | Check and describe the expression without running it |
| `{"op":"export","at":2,"expr":"p.x"}` | Check, run and return the canonical module with its outcome |
| `{"op":"edit","at":2,"old":"x + 1","new":"x + 2"}` | Replace one unique substring in the base module |
| `{"op":"undo","at":3}` | Restore the previous definitions and source |

`let`, `eval`, `type`, `export` and `module` take an optional `type`, written as in a `let`
annotation. Use it where the language needs a declared type, as for `Some(1)`.

Each successful `reset`, `open`, `let`, `edit`, `edit_eval` or `undo` advances the version
by one. Rejected changes preserve it. A
request with another version is refused with `stale_version` and the reply
gives the current one.

## Replies

Every reply has `schema`, `request` (SHA-256 of the line without its LF),
`version` after the request, and `status`.

| `status` | Meaning |
| --- | --- |
| `ok` | The request succeeded |
| `failed` | The module ran and did not return. `outcome` is the interpreter's own outcome, such as a checked arithmetic failure or `fuel_exhausted` |
| `rejected` | The parser, checker or interpreter admission refused; see `diagnostics` |
| `refused` | The session refused; see `code` and `message` |

`type` is the checker's type of the value in source spelling. `value` is the
text that `interpret` gives for an `i64`, `i32`, `u8`, `usize`, `f32`, `f64`,
`char`, `bool` or `string`. For every other type `value` is null: the value was
computed, but the interpreter has no rendering for it. Read its fields or pass
it to a function instead. `steps` counts interpreter steps of the whole entry,
including the named values. `module` is the SHA-256 of the composed module.

Diagnostics are ordinary rows. Their positions refer to the composed module,
which has the label `session.spx`. Warnings about the base module appear again
in each reply.

Session codes are `stale_version`, `no_module`, `invalid_name`,
`invalid_fragment`, `effects_not_authorized`, `binding_limit`, `source_limit`,
`type_unavailable` and `response_limit`.

To replay a reply, save `source` from `module` and run
`semaprax interpret <file> --function session.eval`.

### Editing and inspecting

An edit requires one nonempty match, including overlapping matches.
A missing or ambiguous match gives `edit_mismatch`. The session rechecks
the new source and replays every retained definition before accepting it.
Only the eight most recent successful edits and bindings can be undone.
Undo never reuses a version. An empty history gives `nothing_to_undo`.
Reset and open clear that history.

Both `type` and `export` identify the expression in the canonical
`session.spx` by one-based line and column. The conservative
`dependencies` list names reachable functions by stable ID in declaration
order. It can include the entire linked module for protocol dispatch.
`binding: "definition"` means that no runtime object is retained. An export
can include a failed contract outcome. Run its source with
`semaprax interpret <file> --function session.eval`.

### Controlling long requests

Use `semaprax interpret --session-controlled` for asynchronous cancellation.
It takes the same optional Project operands. Add an unsigned `timeout_ms` to
a request to set a cooperative deadline. Zero skips the operation.
To cancel, send `{"op":"cancel","request":"sha256:…"}` using the exact
request-line digest, excluding LF. The reader matches only the oldest
unsettled request. A late or unmatched cancellation gives `not_running`.
A successful one replies with `cancelled` set to the digest. Replies stay
in input order, including the refused original request with code
`cancelled` or `timed_out`. Resume at the unchanged version.

The reader queues up to eight frames and may wait for space before
reading the next cancellation. The timer starts at execution. The
interpreter checks between steps. Parsing, checking and Project loading
can finish before a cancellation takes effect. The evaluator discards
an interrupted candidate. This is a cooperative time budget, with no
hard limit on wall time or compiler memory. The ordinary JSON mode
still reads one request at a time.

## Semantics to know

- Named values are computed again for every request. This is sound because the
  session is effect-free, and it costs their steps each time.
- Ownership is the language's own. `eval` may consume a named owned value and
  the next request has it again. A `let` that consumes an earlier owned name
  leaves that name unusable, with the usual `SPX-O101`.
- A name cannot be defined twice (`SPX-T209`). Use `reset` to start again.
- `session_eval`, `session_value` and the identity `session.eval` belong to
  the session.
- An expression cannot `return`, contain a `;` outside its own delimiters or
  close a delimiter it did not open.
- A module with a `permit`, or an expression whose short form would add one,
  such as `println`, never runs.

## Limits

| Bound | Value |
| --- | --- |
| Request line | 1 MiB |
| Composed module | 256 KiB |
| Named values | 64 |
| Steps for one evaluation | The `interpret` default |
| Owned text built by one evaluation | 1 MiB |
| Reply | 4 MiB |
| Requests in a session | 256 |
| Input and output of a session | 8 MiB and 16 MiB |

These bound protocol bytes and interpreter work, not compiler memory or time.
The session exits 0 at the end of input, whatever its replies were. An empty
session, a malformed line or an exhausted session limit ends it with exit 2;
earlier replies stay valid.

A standalone session has no import from other modules, Project, package or
file. Qualified constructors such as `Shape::Box { … }` work for types of the
base module. Nothing persists after the process ends.

## Project sessions

```sh
semaprax interpret --session-json --project <semaprax.toml> --source <listed-path>
```

Expressions use the selected source’s declarations and the aliases of its
`use` lines. Both operands are required
exactly once. `--source` is a path that the manifest lists under `sources`. The
process may read that Project and its declared dependencies. A Project edit must name an exact listed source with `path`, for example
`{"op":"edit","at":1,"path":"src/core.spx","old":"n * 10","new":"n * 100"}`.
Edits are private. Their combined source limit is 256 KiB per snapshot.
A successful edit or undo lists the changed paths in `edited`. Nothing
is written. The bound Project digest still describes the original files.

`open` takes the place of `reset`. Project JSON sessions also accept
`edit_eval`. Use it to keep a change only when the expression succeeds.
For example, after opening the shop fixture with `--source src/quote.spx`,
send this line to change a dependency and compute a new quote.

```json
{"op":"edit_eval","at":1,"path":"src/core.spx","old":"n * 10","new":"n * 100","expr":"total(Figure::Box { width: 6, height: 7 })"}
```

The reply includes the `eval` result (`4201`), `source_path` and `edited`.
An optional `type` works as in `eval`. The session holds one Project revision,
checks the edited Project, replays the retained definitions, then evaluates
the expression. A successful recheck of the held files is still required.
Success takes one history entry and advances the version once. Failure at
any stage, including a failed precondition, cancellation or a timeout, leaves
the edit, version and undo history unchanged. Separate `edit` and `eval`
requests let you keep an accepted edit even if the expression fails.

| Request | Effect |
| --- | --- |
| `{"op":"open","at":0}` | Check the Project, bind its revision and drop every named value |
| `{"op":"open","at":0,"project":"sha256:…"}` | The same, only if the Project has that revision |

Each reply also has `project`, the bound revision, or null before the first
`open`. The revision hashes the canonical manifest and each source path
and text, including dependencies, using length-prefixed SHA-256 inputs. Each request loads the Project again. If its revision is
not the bound one, the request is refused with `stale_project` and
`current_project` before anything is evaluated or kept. The files are held and
rechecked after the evaluation, so a change in the meantime gives a `rejected`
reply with the diagnostic of the loader. After either, send `open`.

- The Project must join as one program ([Project Program v1](PROJECT-PROGRAM-V1.md)).
  One with a `profile`, test packages, native law sources, interfaces or agents
  is refused.
- A declaration that the selected source does not import is unknown, also when
  another source declares it. Two sources may use one name for different things.
- The selected source may import functions that require a permit. The session
  grants none. The new function declares no effects and the resulting standalone
  module must have no permits. Direct and transitive effectful calls are rejected.
- If the Project declares protocols or session protocols, the whole Project is
  evaluated as one module, and an effect anywhere in it is refused.
- `module` returns one explicit module without imports: what the expression
  reaches, with names changed where two sources use the same one. `eval` runs
  exactly this module, and `module` and `steps` in its reply refer to it.
- `type` has the name from the declaring source, not the local alias.
- Diagnostics of the checker name the source and its own lines. In the selected
  source, lines after its end belong to the session entry. Warnings cover the
  whole Project. An `outcome` refers to the explicit module.

The two additional codes are `stale_project` and `unknown_source`. The latter
means the manifest does not list the path. All limits above apply. The composed source and the
explicit module each have the 256 KiB bound, and the Project keeps its own.
Every request checks the whole Project, so its time grows with the Project.

[The example](../tests/projections/eval_session/shop) imports a variant as
`Figure` and a helper, and has two functions named `scale`. Run the following
command from the repository root.

```sh
semaprax interpret --session-json \
  --project tests/projections/eval_session/shop/semaprax.toml \
  --source src/quote.spx < tests/projections/eval_session/shop/requests.jsonl
```

The third and fourth replies have the values `421` and `13`.

## Evidence

The [interactive edit comparison](../benchmarks/cross-language-v1/ailang/eval-session/README.md)
covers the terminal, controlled and Project interfaces. These sessions
run on the local host interpreter. They do not load browser projects,
run native binaries or execute providers.


`tests/projections/eval_session/project.rs` compares a Project session with a
module composed by hand and with a fresh process, and covers unimported names,
transitive effects, stale Projects and the selection. It prints the calls and
bytes of the example next to those of the module composed by hand. Locally,
the same five calls used 286 request bytes and 2,749 response bytes in the
Project session, versus 1,096 request bytes and 2,283 response bytes for
the hand-composed module. This comparison includes the module export and
excludes process arguments and local reads. It measures transport cost only.

`tests/projections/eval_session.rs` compares values, types and failures with a
fresh `interpret` process, and covers stale versions, effects, reset and
recovery. It prints the time and request bytes of repeated calls next to those
of fresh modules. Only byte reduction is a pass condition for performance.

In one local development build, 16 repeated `area(s)` requests sent 608 bytes
and averaged 6,129 microseconds per reply. Starting a new process for each
equivalent module used 11,280 source bytes and averaged 10,572 microseconds
per call. The session measurement excludes reset, binding and warm-up. Neither
byte count includes responses. Timings depend on the machine and workload.

```sh
cargo test --locked -p semaprax --test projections eval_session -- --nocapture --test-threads=1
```
