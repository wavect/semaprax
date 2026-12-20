# Check examples in Markdown

Status: Command reference.

Audience: SEMAPRAX developers and agent tooling authors.

The installed CLI checks complete SEMAPRAX modules in a guide. Run the
following command on this document to check all three examples.

```sh
semaprax check docs/DOC-EXAMPLES-V1.md --examples --run --json
```

Omit `--json` for a short per-example report. Omit `--run` to limit
the command to compilation. In that case the last example is marked
`deferred`, and the command exits 1 because its value remains unchecked.

## Three working examples

A plain fence checks that the module is valid and already canonical.
It never requests execution.

```semaprax
module demo;

@id("app.main")
fn main() -> i64
{
    42
}
```

A negative example teaches a particular failure. Here `vec_of` needs an
explicit element type. A different diagnostic or accidental success
fails the example.

<!-- expect: SPX-P220 -->
```semaprax
module bad.constructor;

@id("bad.main")
fn main() -> i64
{
    let values = vec_of(1);
    0
}
```

An expected return value requests an additional check when the caller
also supplies `--run`. Changing the marker to 41 will expose a wrong
claim even though the module still compiles.

<!-- returns: 42 -->
```semaprax
module demo;

@id("app.main")
fn main() -> i64
{
    6 * 7
}
```

## Input contract

Supply `semaprax check <file.md> --examples [--run] [--json]` in this
order. The file must be regular UTF-8 text with a lowercase `.md` extension,
at most 1 MiB. Use LF or CRLF and no embedded NUL or bare CR. A document
must contain 1 through 64 examples. Each example must contain nonblank
source and fit in 64 KiB, including its original line endings.

This is a line-oriented guide format. Write the opening delimiter at
column zero as exactly three backticks followed by `semaprax` and no
attributes. Close it with a line of at least three backticks. Use no
list, quote or other Markdown container prefix. A foreign code fence
of at least three backticks or tildes hides its contents until a matching
delimiter at least as wide. Use a longer foreign fence to show literal
examples without checking them. Indented code, HTML rendering, embedded
includes and full Markdown syntax are outside this model.

Write at most one marker on its own line at column zero, exactly as
shown. Only blank lines may separate the marker from the opening fence.
An unclosed fence, malformed marker, conflicting expectations or missing
examples refuses the whole document before execution. Use `expect` with
an exact compiler error code. Repeated errors with the same expected
code are allowed. Every error must match. A warning alone cannot witness
an expected failure. Unmarked and return examples require a clean check
and the exact canonical spelling after CRLF normalization. Use `returns`
with a canonical signed decimal `i64`. Leading zeroes, `+` and `-0` refuse.

## Execution and reports

Only a `returns` marker plus the caller's `--run` option can invoke the
[embedding interpreter](EMBEDDING-API-V2.md). The module must have a
zero-argument `i64` entry point and pass prepared interpreter admission.
Execution examples with module uses, permits, declared function effects or
yield clauses refuse. Each invocation gets 100,000 steps. No host provider,
target build, source-specified path or shell command is supplied. The CLI
reads the selected document into memory and never rewrites it.

Machine output is one `semaprax.doc-examples.v1` JSON object. The
`guide` SHA-256 digest binds the complete input snapshot. The `run` flag
records the caller's choice. Counts are `total`, `passed`, `failed` and
`deferred`. Each row in `examples` has a one-based `ordinal` and opening
fence `line`, `source` digest of the original fenced bytes excluding
delimiters, `expected`, `actual` and `result`. Integer return values are
decimal strings to keep the full range exact. Diagnostic observations
include the first 16 codes, total count and first location where available.
Marker matching considers every error. Runtime failures include the
normalized status. Fuel and call-depth exhaustion remain distinct.

Exit 0 means every requested check passed. Exit 1 emits the report with
failures or deferred values. Exit 2 indicates invalid arguments, an
unreadable guide or a structural refusal, with no partial report on stdout.
Stable checks use the `doc_examples_` filter in the
[CLI routing tests](../tests/cli_check_routing_v1.rs).
