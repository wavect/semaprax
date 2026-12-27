# Diagnostic Edits v1

Status: implemented for standalone source files with focused local CLI evidence.

Audience: coding agents, CLI users, editor authors, and compiler contributors.

`semaprax check <file> --json` attaches an exact edit to a diagnostic when one
fix is certain. `semaprax fix <file> --apply` applies those edits.

## The `fix` member

The member is additive and optional. It follows `help`, and a row without a
certain fix keeps its original bytes. Human output is unchanged.

```json
{"source_sha256":"sha256:…","candidate_sha256":"sha256:…","review":null,
 "edits":[{"start":81,"end":86,"replacement":"count"}]}
```

- `edits` use half-open UTF-8 byte offsets in the checked file, sorted and
  separated. Apply all of them, from last to first, to the bytes whose SHA-256
  is `source_sha256`. The result has the digest `candidate_sha256`.
- `review` is `null`, `"permit"` or `"identity"`. The last two need a decision.
- Fixes of different rows are independent proposals. After applying one, check
  again before using another.

## What is offered

| Diagnostic | Edit | Review |
| --- | --- | --- |
| `SPX-E102` missing effect | Add it to `uses` of the function, and of callers that then need it. | `permit` if the module lacks the permit |
| `SPX-E101` unpermitted effect | Add it to the module's `permit`. | `permit` |
| `SPX-T202`, `SPX-T203` misspelled value or function | Replace it with the only name one slip away. | none |
| `SPX-U101` assignment to an immutable `let` | Insert `mut`. | none |
| `SPX-P106` after `break` or `continue` | Insert `;`. | none |
| `SPX-P106` at a new-line `!` after a call | Insert `;` immediately after the call’s `)`. | none |
| `SPX-P106` between two decimal arguments of a direct function call | Insert `,` immediately after the first literal. | none |
| `SPX-P106` at one mismatched closer | Replace that byte with the expected closer. | none |
| `SPX-P124` agent without `@id` | Insert `@id("module.name")`. | none |
| `SPX-S103`, `SPX-S108` automatic identity | Insert `@id("module.name")`. | `identity` |
| Diagnostics of the [checked suggestions](CANONICAL-COMMENTS-V1.md#checked-repair-suggestions) | The same edit. | none |

For a missing separator, the diagnostic stays on `!`. Its related location
identifies the end of the preceding call. A fresh scan must find both tokens
consecutively at those exact spans on different lines. Intervening comments
and line endings stay in place. A macro spelling such as `name!(b)`, a
same-line `!` and the comparison `!=` get no separator edit.

For `add(1 2)`, the diagnostic stays on `2`. A fresh scan must find both
complete, unsigned, unsuffixed decimal literals. The edit preserves spaces,
comments and line endings. The repaired call must use the exact arity of an
ordinary nongeneric function declared in the file. A possible name binding,
a method, a record constructor or a larger argument expression gets no edit.
The inserted comma must pass the full check on its own.

A delimiter replacement stands alone. The parser and a fresh scan of the
source must agree on one mismatched pair in an otherwise balanced stream.
The replacement must pass checking with no errors and no further edits.
Effect sets and stable IDs get no delimiter edit.

A slip is one inserted, deleted, changed or swapped character. The new name has
at least three characters. Names that differ only in digits, and ties between
two near names, get no edit. When a local binding hides the suggested
function, the diagnostic explains the shadowing and offers no replacement.
A callback can have exactly the declared signature and still invoke a
different function.

The compiler checks every proposed fix. The diagnostic must disappear and
no new error may remain. For repairs other than a delimiter replacement or argument comma,
a newly exposed error can join the same fix if it has a certain edit.
Otherwise the row has no `fix`. This says nothing about whether the program
does what you intended.

Files over 256 KiB, directories, projects and `--lint` get no `fix`. One `check`
spends at most 32 candidate checks, so later rows of a file with many errors can
lack a fix until earlier ones are applied.

## Applying

```sh
semaprax fix app.spx --apply sha256:<source_sha256>
semaprax fix app.spx --apply sha256:<source_sha256> --accept permit
```

The command refuses a file whose bytes do not match the digest, derives the
edits again, and applies them one at a time with a new check after each. It
takes no edits from the caller. Before replacing the file it compares the bytes
again. This detects drift; it is not a lock.

A fix that needs review is skipped and listed unless `--accept` names its kind.
Extending `permit` gives the module authority, so read the effect first.

Output is one `semaprax.fix-apply.v1` JSON line: `status` (`applied` or
`unchanged`), both digests, the `applied` codes in order, `needs_review` rows
with `code` and `review`, and `remaining` error and warning counts. A delivered
report exits 0 even if errors remain. A stale digest or a failed read or write
exits 1, and malformed arguments exit 2.

[Installed fix plans](INSTALLED-FIX-PLAN-V1.md), lint plans and their schemas
are unchanged.

## Evidence

`tests/cli_check_routing_v1/diagnostic_edits.rs` rebuilds candidates from the
JSON alone, and covers application, held-back reviews, withheld edits, stale
bytes and the closed grammar:

```sh
cargo test --locked -p semaprax --test cli_check_routing_v1 -- diagnostic_edits
```
