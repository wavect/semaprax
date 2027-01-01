# Expression session v1

Status: opt-in protocol. Local focused regressions are described below.

Audience: tool authors and agents that evaluate several expressions against
one module.

The opt-in `semaprax.eval-session.v1` protocol passed its five focused
regressions on macOS with the development compiler.

`semaprax interpret --session-json` reads one JSON request per LF-terminated
line and flushes one JSON reply before it reads the next. It reads no file,
changes no source and grants no effect.

The session keeps source text, not values. Each request composes an ordinary
standalone module from the base module, the named values in order and the
requested expression, then parses, checks and interprets that module from the
start. A reply therefore cannot depend on an earlier evaluation, and the same
request at the same version gives the same bytes.

## Requests

Every request names the version it was written for in `at`. A new session has
version 0. Unknown fields are refused.

| Request | Effect |
| --- | --- |
| `{"op":"reset","at":0,"source":"module …"}` | Replace the module and drop every named value |
| `{"op":"let","at":1,"name":"p","expr":"Point { x: 6, y: 7 }"}` | Evaluate, then keep the name |
| `{"op":"eval","at":2,"expr":"p.x + p.y"}` | Evaluate without changing the session |
| `{"op":"module","at":2,"expr":"p.x + p.y"}` | Return the module that `eval` would run |

`let`, `eval` and `module` take an optional `type`, written as in a `let`
annotation. Use it where the language needs a declared type, as for `Some(1)`.

A successful `reset` or `let` adds one to the version. Nothing else does. A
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

There is no import from other modules, Project, package or file. Qualified
constructors such as `Shape::Box { … }` work for types of the base module.
Nothing persists after the process ends.

## Evidence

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
