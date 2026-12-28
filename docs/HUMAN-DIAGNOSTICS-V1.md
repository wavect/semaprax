# Human Diagnostic Locations v1

Status: implemented bounded diagnostic presentation; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
General diagnostic/repair and public-support requirements remain separate.

Audience: compiler users, editor authors, and compiler contributors.

This contract displays a diagnostic's existing source path in terminal output.
It changes neither diagnostic selection nor severity, code, message, help,
source span, exit status, or machine-readable JSON fields.

## Human rendering

A diagnostic with both a path and span renders its location after the message:

```text
error[SPX-P104]: expected `module` at src/main.spx:1:1
```

The location spelling is `path:line:column`. A path without a span renders as
`at path`. A span without a path retains the prior `at line:column` spelling,
and a diagnostic with neither retains its prior output. Help remains on the
following indented line.

The renderer escapes path control characters deterministically with Rust-style
escapes. A filename therefore cannot inject terminal control sequences or extra
diagnostic lines. Ordinary ASCII and Unicode path characters stay readable.

## Internal refusals of checked source

`SPX-H006` marks a refusal by a stage behind source verification. When checked
source reaches one while it is resolved, the diagnostic carries the file and
the closest position the refusing stage knows: the expression for loop bodies,
borrowed arguments, `str` names and string replacement, and otherwise the
function body. The common ones add help naming a form that compiles;
[the regressions](../tests/language/internal_refusals.rs) compile each form.
Codes, messages and admission do not change, except that a limit of loop
bodies carries `SPX-T252`, as every other loop refusal does. Forged HIR, module-wide checks and
exhausted compiler budgets may still have no position.

## Preservation and authority

Use the unchanged `Diagnostic::json()` interface for automation. Its `path`,
`location`, and `help` fields keep their existing values and null behavior.
`check <file> --json` may append one optional member,
[`fix`](DIAGNOSTIC-EDITS-V1.md), after them.
Human-readable locations only describe a path. Rendering one does not read or
navigate to it, grant filesystem authority, or authenticate current source bytes.

Executable evidence covers path plus span, path only, span only, absent
locations, help placement, control-character escaping, unchanged JSON, and an
actual `semaprax check` failure.

## Static refusal text representation

The source-authored Rust facade v3 migration stores diagnostic messages as
`Cow<'static, str>`. Fixed validation refusal literals borrow static bytes;
public dynamic constructors retain owned String conversion and paid capacity.
The full location/JSON/Display/Debug parity owners are in
`diagnostic::refusal_tests`; original diagnostic owners remain unchanged.
This storage change preserves this presentation contract and schema versions.
Rendering and report-vector allocation have separate owners and are not made
funded by zero-allocation fixed refusal messages. Qualification is pending.

## Terminal controls in diagnostic fields

Human `Diagnostic` display escapes Unicode control characters, directional
marks and overrides, isolates and Unicode line/paragraph separators with
Rust-style escapes. Code and path fields occupy a single line. Messages and
help retain authored line feeds. When a message repeats a path with a line
feed, the message also escapes line feeds. Ordinary Unicode remains readable.
The formatter uses the single-field renderer for direct drift paths and
unknown options. Structured diagnostics preserve the underlying fields.
Consumers must treat decoded JSON as data before printing it to a terminal.
This change covers the shared display and formatter, without making claims
about unrelated direct output or user program stdout.

## Rejected Unicode characters

When a non-ASCII scalar or ASCII control reaches the lexer's unknown
character case, `SPX-P001` now supplies code-point help. The diagnostic
retains its original character, location and code. The byte interval
contains that scalar and the one-based column counts Unicode scalars.
Identifiers use `[A-Za-z_][A-Za-z0-9_]*`. Unicode remains available in
character and string literals and comments. Choose an intentional name
and update its references together. Blind transliteration can produce a
collision. Selected formatting characters instead prompt inspection.
The dedicated leading UTF-8 BOM diagnostic keeps its removal advice.

These diagnostics apply to rejected input. The separate
[source character review](SOURCE-CONTROL-CHARACTERS.md) also inspects data
and comments in accepted programs. Neither operation rewrites the input.
See the [fifth review](RATTLE-FIFTH-REVIEW.md) for branch verification.

## Check and build status fields

Source check success, source build success (including native-callable
bundles) and the Project build success renderer pass displayed paths
through `terminal_field`. The same renderer protects unknown check and
build options and the unsupported build target. A usage hint can still
occupy its own line. Ordinary names display unchanged. An escaped path
is presentation only. The filesystem operand and JSON string keep their
actual characters. This scope excludes output from compiled programs.

[CLI tests](../tests/projections/diagnostic_pages.rs) use a real filename
with a tab, newline, directional override and ordinary Unicode, compare
JSON with the original name and check the emitted Wasm file without
running it. The Project success renderer has a separate unit test.
