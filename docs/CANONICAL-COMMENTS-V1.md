# Canonical comments v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

Audience: language users, coding agents, and compiler contributors.

## Purpose

The syntax tree formerly omitted comments, so `semaprax fmt` deleted every
`//` comment. This version preserves comments by position without changing the
tree: the lexer records a position, and the formatter attaches and prints it
with its item.

## What is preserved

Every `//` comment of a file that parses is printed exactly once, with its text
after `//` kept verbatim except for trailing whitespace. Formatting is
idempotent: formatting a formatted file changes nothing, so a canonical file
with comments passes `fmt --check`. A file without comments formats to exactly
the bytes it formatted to before this version.

## Where a comment goes

The formatter's items are module uses, declarations, record and class fields,
variant cases, resource lifecycles, class methods, block statements, and the
tail expression of every block. Items nest: a function's body is a sequence of
items inside the function; a `while` or `unsafe` body inside a statement.

1. A comment before the `module` line stays at the top of the file.
2. A comment on its own line before an item is printed above that item, above
   its `@id` attribute, indented to the item's depth.
3. A comment on the line directly after the previous item, or trailing a token
   on the same line, belongs to that previous item and is printed on its own
   line right after it. The blank line canonical formatting places between
   declarations therefore never separates a comment from the item it followed,
   and a same-line comment moves to the next line once, then stays.
4. A comment inside an item but outside its body, such as one inside a
   signature, a contract line, or a single-line expression, is printed above
   the item.
5. A comment after the last item of a block that is not on the line directly
   after that item is printed before the block's closing brace. One after the
   last declaration of the file is printed at the end of the file.
6. The branches of an `if` are blocks of items when the `if` is a statement, the
   whole value of a `let` or assignment, or the tail of a block. Rules 2, 3 and 5
   apply inside each branch. See [comments in branches](#comments-in-branches).

### Comments in branches

An `if` with a comment in a branch takes lines of its own, and the comment stays
in that branch:

```text
let x = if ready {
    1
} else {
    // fallback when offline
    0
};
```

Only such an `if` and the ones around it open. An `if` without a comment inside
keeps its one-line canonical text, also when it stands in a branch that opened.

- A comment between two branches, such as one between `}` and `else`, leads the
  next branch.
- A comment between the last `}` and the `;` follows the statement.
- A comment in the condition, before the first `{`, is printed above the item
  (rule 4).
- A value `else if` is printed as `else { if … }`, as without comments. A
  statement chain keeps `else if`.

Rule 4 still applies to an `if` inside a larger expression, such as an operand or
an argument, and to the arms of a `match`. It also applies when a branch is a
`tasks` scope, when the parser expands a statement in the branch into several
whose positions overlap, and to an `if` nested in 64 or more branches.
`src/format/comments.rs` places these comments and
`src/format/block_statement/branches.rs` prints the opened `if`.

Because canonical formatting orders declarations by kind rather than by source
position, a comment travels with the declaration it leads or trails, not with
its line number.

## Routes that preserve comments

`fmt`, for one file or for every source of a project directory or manifest,
restores comments as described above.

The single-file semantic patch routes (`patch`, `patch-with-evidence`, and
`patch-with-evidence-v2`) publish the patched file through the same
projection: the candidate text is the source with the patch's exact edits
applied, parsed with its comments, and rendered canonically, so every comment
of the file survives and the comment above a renamed declaration stays above
it. The graph revision and the candidate revision are computed from the syntax
tree as before and do not see comments; the evidence source digest binds the
exact source bytes, which already included the comments. A patched file is
canonical, so `fmt --check` accepts it.

Diagnostic Repair preview and Semantic Patch v3 use the same projection after
inserting the explicit identity. They attach comments at the post-insertion
offsets and check their ordered text again after formatting. The preview
candidate source digest covers these exact formatted bytes. See
[Diagnostic Repair v1](DIAGNOSTIC-REPAIR-V1.md#breaking-identity-rebase-proof).

## Non-claims

Whether workspace-level transactions (`workspace-apply`, candidate and
generation publication) preserve comments is not claimed by this version. An
operation of `change preview` is refused when it would lose a comment outside
the text it replaces. A Project candidate keeps the comments of every
source it rewrites, in their canonical position. A comment inside replaced or
removed text goes with that text. Semantic Patch v3 identity assignment renders its
candidate without comments. The semantic graph, HIR, diagnostics, and every
backend ignore comments;
`graph` output is byte-identical with or without them. Comments are not
documentation attached to declarations, are not part of a declaration's
identity, and are not visible to `context`. Block comments (`/* */`) are not
part of the language.

## Evidence

Unit cases in `src/format/comments.rs` pin the exact placement of header,
leading, trailing, in-signature, block-end, field, method, and loop-body
comments and the idempotence and comment-free-identity properties.
`tests/projections/fmt_comments.rs` exercises the CLI: `fmt` rewrites a
commented file to the pinned bytes, `fmt --check` accepts the result, a second
`fmt` changes nothing, `graph` of the commented and comment-free files is
byte-identical, and `fmt <dir>` formats every manifest source in manifest
order, names each drifting file under `--check`, and writes nothing when one
file does not parse. `tests/projections/fmt_branch_comments.rs` pins comments in
both branches of bindings, assignments, tails, nested `if`s and statement chains,
with the same graph and result before and after. `tests/semantic/patch.rs` pins that a rename patch keeps
every comment of a commented file, keeps the renamed function's leading
comment above it, returns the comment-free revision, and leaves a file `fmt
--check` accepts. The examples and documentation gates keep the comment-free
canonical form unchanged.

## Private cold-admission comparison (#835)

The source-authored cold workspace route can consume the exact same commented
writer into a borrowed byte-comparison sink. Checked offset and total length,
sticky mismatch and successful writes preserve the complete placement and
formatter traversal even after the first mismatch; length/bounded refusal is
selected before noncanonical-source reporting. The complete original String
formatter remains unchanged and independently executable. This removes only
the temporary final comparison output backing. Placement, traversal and other
formatter scratch remain, and no reservation discount, whole-app saving or
executable qualification is claimed by this private implementation note.

## Read-only edit preview

Append `--json` to a formatter check to get a machine-readable edit plan.

```sh
semaprax fmt app.spx --check --json
semaprax fmt . --check --json
semaprax fmt --manifest semaprax.toml --check --json
```

The check parses every selected file before emitting a result. It never writes
a file. A successful parse emits one `semaprax.fmt-check.v1` JSON line on
stdout. `checked` counts all files, `canonical` is true exactly when `changes`
is empty, and changed sources appear in manifest order. The manifest-only
form canonicalizes its table layout. Source checks retain comments.

Each row contains the path, one-based first differing line, SHA-256 digests
of exact source and canonical bytes, half-open byte offsets `start` and
`end`, and `replacement_bytes`. The two digests have a `sha256:` prefix.
The edit trims the common Unicode scalar prefix and non-overlapping suffix.
Preserve the bytes outside that range. The edit can span multiple separated
differences. An empty replacement string deletes the range. If replacement
text exceeds `max_replacement_bytes` (4096 UTF-8 bytes), the row has
`omitted` set to `replacement_too_large` and no `replacement`. This is a
per-file text limit. JSON escaping, paths and other files add bytes.

A client must match `source_sha256` before using the offsets, require the
replacement, and verify `canonical_sha256` after reconstructing the file.
Discard a stale edit. A digest conveys no write permission or guarantee that
the path still contains those bytes. The command returns 0 for clean input,
1 for drift or read/parse failure, and 2 for usage errors. Read and parse
failures produce the usual JSON diagnostic lines in place of a partial
preview. Usage errors stay on stderr. A lone `--json` never enables writes.

### Bounded multi-edit preview

This opt-in branch extension has separate [focused evidence](RATTLE-FOURTH-REVIEW.md).

Use `semaprax fmt app.spx --check --edits`, `semaprax fmt . --check --edits`
or `semaprax fmt --manifest semaprax.toml --check --edits`. The final option
selects `semaprax.fmt-edits.v1` instead of `--json`. Supplying both, repeating
the option or omitting `--check` is a usage error. Selection, read-only
behavior, error handling, exit status, ordering, line and digest fields
follow the single-range contract above.

For each changed file the formatter compares two candidate rows.

- `range` trims one common prefix and suffix over the complete file.
- `lines` pairs LF-inclusive lines by position when both inputs have the same
  number of lines. It trims each differing pair independently. A final LF
  contributes no extra empty line. There is no search for matching blocks.

Each row carries `mode`, `edits` and `replacement_bytes`. Each edit is
`[start,end,text]` in original UTF-8 bytes with an exclusive end. Ranges
are ordered and nonoverlapping. Equal offsets insert text and empty text
deletes bytes. The envelope's `max_edits` (64) and `max_replacement_bytes`
(4096, summed across insertions before JSON escaping) apply per changed
file. Of the admitted candidates, the shorter serialized JSON row wins,
with `range` winning ties. This minimizes bytes between those two options
only. A row with no admitted candidate has `omitted` set to
`edit_budget_exceeded` and omits the three candidate fields. No partial
edit list is emitted.

Before using a response, require every needed row and check the original
source digest. Copy unchanged segments and replacements in order or apply
edits from last to first. Verify each complete canonical digest before
using the reconstructed files. The response grants no write authority.
The [six-case replay](RATTLE-FOURTH-REVIEW.md) measures the entire reply.

### Project batch preview

`semaprax fmt <dir>|semaprax.toml --check --batch` selects the opt-in
`semaprax.fmt-batch.v1` response. This is a separate branch extension with
[focused evidence](RATTLE-FIFTH-REVIEW.md). It requires a Project source
selection and `--check`. The final flag cannot be combined with `--json`,
`--edits` or the manifest-layout option `--manifest`. It never writes.
The command uses the same Project source loader, link checks, parse errors
and exit statuses as the other formatter previews. A valid preview checks
formatting, without establishing that the Project links or type-checks.

A single JSON line contains `schema`, `checked` (number of selected files),
`source_sha256`, `canonical_sha256` and `changes`. No absolute root or path
is included in this success response. The two hashes bind **every** source
in manifest order, including unchanged files. The manifest determines the
relative names. For each inventory compute SHA-256 over these concatenated
bytes in order.

1. ASCII `semaprax.fmt-batch.v1` and a single zero byte.
2. The exact manifest framed as an unsigned 64-bit big-endian byte length
   followed by those bytes.
3. The file count as an unsigned 64-bit big-endian integer.
4. Each file in order using the same length framing as the manifest.

Use original bytes for the first digest and canonical UTF-8 bytes for the
second. Both use the same unmodified manifest. Encode each digest as
`sha256:` followed by 64 lowercase hex digits.

Each row is `[index,edits]` with a zero-based manifest source index.
Indices strictly increase. Each nonempty edit list contains ordered
`[start,end,text]` triples in original byte coordinates, with the same
half-open and UTF-8 rules as `--edits`. An empty `changes` array means
all sources are canonical. Process files in order with **64 edits and
4096 inserted UTF-8 bytes shared across the entire Project**. At each
file choose the shorter serialized edit vector among the range and
paired-line candidates that fit the remaining limits, preferring the
range on a tie. The selection is greedy. It does not revisit prior choices.
If a changed file has no remaining candidate, omit `changes` entirely and
emit `"omitted":"edit_budget_exceeded"`. Both inventory hashes remain.
No prefix of the changes is usable. JSON overhead is outside the insertion
limit. Repeated paths in diagnostics are outside this response contract.

A client must already have the exact manifest and all ordered source bytes.
Require the correct count, schema and original inventory digest. Refuse an
omission, malformed, duplicated or unordered entries, overlapping ranges,
invalid scalar boundaries and budget violations. Reconstruct in memory and
verify the complete canonical inventory digest before returning any result.
[Independent consumer](../benchmarks/cross-language-v1/repair_context/batch_replay.py)
demonstrates this with a 64 KiB wire read limit. The hashes detect drift.
They grant no write permission and cannot establish compiler origin or
provide an atomic snapshot of a changing directory.

## Staging boundaries

The shared CLI writer uses a short, exclusively created sibling and only
attempts cleanup after successful creation. On Unix existing files must
be regular, singly linked and free of special mode bits. A different staged
owner or group refuses replacement. The writer copies ordinary mode bits.
The formatter screens changed project sources for type, link count and
special bits before the first write. The writer inspects the target again
before rename. Other users of this writer include lock and resolution files.

This is single-file replacement in a trusted working directory. There is
no cross-file commit, lock against concurrent changes, crash-durability
guarantee for the parent directory, or preservation contract for ACLs,
extended attributes or timestamps. Later I/O or metadata failures can leave
earlier files formatted. Unix metadata checks do not apply on Windows.

### Unsaved standalone editor buffers

[Create a checked module](EDITOR-CREATE-V1.md) specifies the separate
`create` operation. Its input is a draft with a namespace header and
its output is canonical source. [Entry expressions and batches](EDITOR-SKETCH-V1.md)
cover `sketch`, `sketch-batch` and `sketch-check`. The operations below use existing source.

[Checked standalone call sites](EDITOR-CALL-SITES-V1.md) specifies the
`symbols`, `at` and `rename` projections and their narrower input bounds.

`semaprax editor-buffer format-edits` reads one UTF-8 source snapshot from
stdin, with a 16 MiB limit. It does not open a source path or write a file.
Successful responses are `semaprax.editor-buffer.v1` JSON objects carrying
`operation`, the raw-byte `source_sha256`, and a `projection` with the
ordinary `semaprax.fmt-edits.v1` fields. The projection uses the inert path
`editor.spx`. Both clean and noncanonical successful projections exit zero.
Malformed, non-UTF-8, oversized or unparseable input exits nonzero without a
partial projection. An invalid operation exits two. Project inputs and
implicit dependency acquisition are outside this route.

`semaprax editor-buffer query` uses the same envelope and byte binding. Its
`projection` is an ordinary `semaprax.query.v1` result after source verification.
The inert label is never opened, and the digest binds bytes rather than a
filesystem path. It does not interpret a Project manifest or accept imports
from an ambient checkout.

`semaprax editor-buffer local-references OFFSET` uses that envelope for
[checked standalone value declarations and uses](EDITOR-LOCAL-RENAME.md#read-only-local-navigation).
The byte offset selects a parameter or immutable local by resolved identity.

`semaprax editor-buffer check` shares the same stdin and digest envelope.
Its `projection` has `status` (`valid` or `rejected`) and `diagnostics`.
Each diagnostic has a stable `code`, `severity` (`error` or `warning`),
`message` and zero-based half-open UTF-8 byte offsets `start` and `end`.
The checker includes warnings. A source is rejected exactly when at least
one diagnostic is an error. Syntax errors also produce a rejected report.
The command uses the standalone checker with no index or Project authority.

Exit 0 means the entire report was delivered, including for rejected text.
An invalid UTF-8 input, invalid source span, foreign diagnostic path,
unlocated diagnostic or oversized report is a protocol failure (exit 1).
No partial list is returned. The limit is 8,192 rows and 16 MiB including
the envelope, with a conservative preflight allowance for JSON escaping.
Bad usage exits 2. A consumer must check the operation, source hash, status,
severity and byte boundaries against the current buffer before publishing.

### Bounded diagnostic pages

`semaprax editor-buffer explain OFFSET MAX_BYTES` accepts the same UTF-8
stdin snapshot as `check`. Both arguments are unsigned decimal integers.
`MAX_BYTES` is in 1 through 16,777,216 and includes the entire serialized
`semaprax.editor-buffer.v1` response and final newline. Start at offset 0.
The operation is `explain` and the projection contains the following fields.

- `status`, `errors`, `warnings` and `total` describe the complete check.
  A warning-only page can belong to a rejected source.
- `offset` is the first diagnostic's zero-based ordinal in compiler order.
  `next` is the offset to request next, or null when done. Only a source
  with no diagnostics returns an empty page, at offset 0.
- `diagnostics` retains the complete `check` fields for each selected row.
  `help` is the compiler's advice or null. `from` and `to` are pairs
  `[line, column]` at the two byte boundaries. Lines and UTF-16 columns are
  zero-based. LF starts a new line. A CR before LF counts as one code unit.
- `excerpt` contains `start`, `end` and `text`. These are absolute half-open
  UTF-8 byte offsets and the corresponding slice of the submitted source.
  It begins up to 48 bytes before the diagnostic start and ends up to 80
  bytes after that start, adjusted inward to scalar boundaries. Long spans
  may extend beyond the excerpt. Treat the excerpt as private source data.
- An optional `dialect` object identifies a lexically confirmed foreign `data`
  declaration or `switch`/`case` expression at a matching parser error. Its
  `start` and `end` are original byte offsets for the foreign token and `help`
  describes an admitted construct. It is advisory and supplies no edit. The
  original diagnostic code, message, span, and help remain unchanged. Other
  shapes, including tokens inside comments or strings, receive no such object.
- An optional `context` identifies an unambiguous standalone local call or
  record field associated with an argument type (`SPX-T205`), arity
  (`SPX-T204`), or record-field type (`SPX-T215`) diagnostic. Spans are
  original UTF-8 byte ranges; argument ordinals start at one. Arity context
  lists parameter spans, missing ordinals and excess argument spans, never
  guessed values. Field context names explicit declaration identities. It is
  omitted for imports, generic or ambiguous targets, shadowed names, unsupported
  syntax or resource bounds; absence is not evidence that no declaration exists.

The operation rechecks the supplied snapshot on every call. Keep the same
compiler and compare the raw source hash on each page. Restart if either
changes. Invalid arguments exit 2. Invalid offsets, unrepresentable
diagnostics and budgets too small for a complete next row or empty envelope
exit 1 without a partial response. The `check` limits apply, including
the conservative escape allowance extended to the help text. As for `check`,
exit 0 reports successful delivery. Always read `status` before accepting
the input. This route has no authority to edit a file.

### Grouped diagnostics

`semaprax editor-buffer triage MAX_BYTES` accepts the `check` input and
limits. The decimal budget is 1 through 16,777,216 bytes, including the
envelope and final LF. Whole-input `status`, `total`, `errors` and
`warnings` have the same meaning as in `explain`. Each distinct
(severity, code) contributes one group. `group_count` counts all groups
and `omitted_groups` counts groups beyond the longest prefix that fits.

The compiler puts errors first, then warnings, retaining first occurrence
order within each severity. Each element of `groups` contains `count`,
the unmodified `first` row from `check` and its zero-based `offset`.
Use `explain OFFSET MAX_BYTES` with identical source bytes and compiler to
retrieve the corresponding context. Different messages and independent
causes can share a code. Grouping does not establish a common fix.

Only a clean check may return zero groups. Invalid arguments exit 2.
Insufficient space for the envelope and first group, or an unrepresentable
check, exits 1 with empty stdout. Exit 0 means the projection was delivered,
including when `status` is `rejected`.

### Checked repair suggestions

`semaprax editor-buffer suggest MAX_BYTES` accepts an unsaved UTF-8 module
of at most 262,144 bytes. Use the same decimal wire budget as `triage`.
The envelope SHA-256 binds all original stdin bytes. The projection's
`status` describes the **original** check. `outcome` distinguishes the
following cases.

| Outcome | Meaning |
| --- | --- |
| `unchanged` | Already valid. `warnings` counts any remaining warnings. |
| `checked` | Originally rejected. The complete candidate now passes the ordinary module check. |
| `unsupported` | At least one error has no admitted edit. |
| `limit` | A further round or edit would exceed the search bound. |
| `unrepresentable` | Edits cannot be combined within the source bounds. |

Only `checked` returns nonempty `edits`, a `candidate_sha256`,
`candidate_warnings` and a `rounds` count. Each edit is an array
`[start, end, replacement, diagnostic_code]`. Spans are half-open UTF-8
byte offsets in **the original input**. They are sorted and separated.
Apply in reverse order to an exact private copy, then check its digest.
Every other outcome has an empty list. No prefix is offered if the budget
is too small, if a later error has no rule or if the candidate is invalid.

The closed rules use the compiler's diagnostics and corresponding source
spans. They admit whole-line `#` prose with horizontal whitespace and no
declaration punctuation (`SPX-P001`), an extra `=` before a function body
(`SPX-P106`), a [missing semicolon after a call](DIAGNOSTIC-EDITS-V1.md#what-is-offered)
before a new-line negation (`SPX-P106`), the redundant default `i64` suffix
(`SPX-P003`), decimal
literals at `i32`, `u8` and `usize` typed bindings (`SPX-T232`) or
record and variant fields (`SPX-T215`). For an unknown direct call
(`SPX-T203`), the verifier must suggest one unambiguous spelling of a
local, ordinary function with no declared effects. The edit changes
only the name. The [file spelling rules](DIAGNOSTIC-EDITS-V1.md#what-is-offered)
also apply, including exclusions for short targets and digit-only changes.
The editor excludes `main`, qualified calls, generic targets and effects
even if the caller has the permit. Every call in a batch must pass the
combined recheck, including argument types and arity.

String `+` needs no repair since
[String Plus v1](STRING-PLUS-V1.md). Message guards disambiguate diagnostics with
several meanings. After a diagnosed whole-line marker, additional matching
markers may be batched only when the lexer confirms every replacement is an
own-line comment. If that confirmation fails, discovery falls back to the
diagnosed marker. An unknown shape fails closed. Candidate checking
includes literal ranges and all later diagnostics; successful checks retain
warnings from the same verifier pass. The search admits
at most 12 edit rounds, 128 edits total and 4,096 bytes per diagnosed
span. Each round uses the `check` limits. A later proposal touching
previously generated text is refused.

`semaprax editor-buffer preview SOURCE_SHA256 CANDIDATE_SHA256` takes
the same **original** buffer. Pass both full `sha256:` digests with 64
lowercase hex digits. It regenerates the batch and requires both matches.
The projection contains `source`, the complete checked candidate text,
`candidate_sha256`, `status` (`valid`) and `warnings`. The envelope still
binds the submitted buffer. No external edits, paths, command arguments
or permissions can be supplied through a suggestion. Invalid argument
syntax exits 2. Stale digests, absent preview, unrepresentable checks,
invalid source encoding and insufficient output space exit 1 without
partial stdout. A delivered report exits 0. Review the intended behavior
and existing tests before adopting a proposal. Neither command modifies
files, changes [installed fix plans](INSTALLED-FIX-PLAN-V1.md), or proves
program intent.

### Whole-line marker runs

`semaprax editor-buffer suggest-markers MAX_BYTES` accepts the same UTF-8
stdin, report ceiling and envelope as `suggest`. Both input and candidate
must fit in 262,144 bytes. This operation only handles whole-line prose.
The first error must identify an eligible `#` under `SPX-P001`. In one
pass, collect every line starting with optional ASCII spaces or tabs,
`#`, a space or tab and nonblank prose. Reject declaration punctuation
as above. Replace each selected byte with `//`, confirm every replacement
is an own-line comment using the lexer and run the complete buffer check.
Any failed confirmation or remaining error withholds the entire plan.

A checked projection has `status: "rejected"` for the submitted source,
`outcome: "checked"`, `candidate_sha256`, `candidate_warnings`, `count`
and `runs`. Each run is `[start, stride, length]` in original UTF-8 bytes.
Expand edit i in a run at `start + i * stride` for i from zero through length minus
one. The first two unused offsets set the positive stride. Include every
successive offset at that stride before starting another run. Only a
final unpaired offset uses length one and stride zero. The sum of lengths
equals `count`. For example, offsets 4, 12, 20 and 33 yield
`[[4,8,3],[33,0,1]]`. Apply edits from the end or copy original spans in
order. Always compare the candidate digest before use.

A valid original returns `valid`, `unchanged`, `warnings` and empty `runs`.
Rejected inputs without a plan have `status: "rejected"` and empty
`runs`. The outcome is `unsupported` for unsupported edits or
`unrepresentable` for candidate overflow. No marker count limit applies
beyond the byte bounds. General `suggest` retains its 128-edit limit.

`semaprax editor-buffer preview-markers SOURCE_SHA256 CANDIDATE_SHA256`
regenerates this plan from the original stdin. It follows the same digest
syntax, failure exits, output and read-only rules as `preview`. Insufficient
report budget refuses the entire response. See the [executable cases](../tests/projections/editor_buffer/markers.rs).

### Explicit source formatting

`semaprax fmt --explicit <file.spx> [--check [--json|--edits]]` keeps
compiler-provided functions in the source, even for a standalone file.
Use it for ordinary SEMAPRAX modules under the nested examples gate.

```sh
semaprax fmt --explicit examples/webapp/workboard.spx --check
```

The formatter preserves comments, uses the nearest Project's record
context when applicable and reads the result back before staging a write.
A library module needs no `main`. The usual `--check` reports inspect the
expanded text without writing. Omit `--check` to apply it. Ordinary
[`fmt` shortening](TEXT-TOOLKIT-V1.md) and `--compact` are unchanged.

### Readable layout

`semaprax fmt --readable <file>|<dir>|semaprax.toml` breaks the long lines of
the canonical text for people who review or edit it. The default formatter,
the canonical bytes and `--compact` are unchanged.

```sh
semaprax fmt --readable examples/indexed-updates --print
```

| Form | Effect |
| --- | --- |
| no option | Writes the readable layout to the selected files. |
| `--check`, then `--json`, `--edits` or `--batch` | Compares the files with the readable layout and never writes. |
| `--print` | Prints the text and never writes. Each Project source follows a `// ==== <path> ====` line. |
| `--print --json` | Prints one `semaprax.fmt-readable.v1` document and never writes. |

A Project admits its canonical text only, so an ordinary `check` refuses a
readable source with `SPX-G170`. Use the [readable check](#check-the-readable-layout)
while editing. Run `semaprax fmt <input>` afterwards to return to the canonical
text. Commit that text.

The target width is 100 Unicode scalar values. A line that fits keeps its
canonical bytes. A longer line is broken by these rules.

1. Operators of the loosest level outside every delimiter each start a line,
   one step deeper. A tighter level breaks only where its operand is still
   too long, one step deeper again. Loop clauses break before `invariant` and
   `decreases`.
2. The bodies of a long `if`, `else`, `while`, `for`, `match` and `unsafe` take
   lines of their own. The `{` starts a line when its header was broken at an
   operator.
3. In a broken block each statement takes a line. In a broken list each
   argument, parameter, field or match arm takes a line. A list of numbers is
   filled to the width instead.

Some lines stay longer than the target. A single token, such as a string
literal, is never divided. Neither are a comment, type arguments, a qualified
name, an import, or one token alone in parentheses such as `@id("…")`.
Delimiters nested more than 48 levels deep stay on one line.

Only blanks between two tokens of one line change. The command compares every
token and comment with the canonical text, then formats the result again and
requires the canonical bytes. Precedence, evaluation order, literals,
identities and the semantic graph therefore stay the same. For a file outside a
Project, whose short spelling can follow its source, the complete texts must
be equal and the readable layout must be reproduced. A failed comparison is
`SPX-P106` and writes nothing. A parse failure in one Project source also
stops the command before any output or write.

The JSON document has `schema`, `target_width`, `checked` and `sources` in
manifest order. Each source has `path` (relative to the Project, or as given
for one file), `source_sha256`, `canonical_sha256`, `readable_sha256`,
`max_width`, `over_target` (the number of lines over the target) and `text`.
In the `--check` reports the fields named `canonical` and `canonical_sha256`
describe the readable target, as they describe the compact one below.

Cases in `src/cli/fmt/readable.rs` and `tests/projections/fmt_readable.rs` pin
the layout, the return to canonical bytes and the unchanged graph.

#### Check the readable layout

`semaprax check --readable [<dir>|semaprax.toml|--manifest-path path] [--json]`
checks a whole Project whose saved sources are in this layout. It writes no
file and creates no generation.

```sh
semaprax check --readable path/to/project --json
```

The command holds the saved files as an ordinary check does and rechecks them
at the end. It formats each of the Project's own sources in memory, then
requires the readable layout of that canonical text to equal the saved bytes.
Any other text is `SPX-G170` at the first difference, including a canonical
source with a line that the layout would break. Law sources have their own
grammar and are taken as they are.

The canonical texts then pass the ordinary loader, with the same identities,
effects and dependency policy. A successful check prints the same lines as a
check of a canonical copy, so its revision is that of the canonical Project.
Builds, publication, managed edits and every other command still require the
canonical text.

Each diagnostic has its usual code, message and help. Its path, line, column
and byte offsets, and those of related locations, are in the saved text. So are
places that a message or help spells as `line 3, column 5` or `at 3:5` outside
backticks. Offsets count UTF-8 bytes and columns count Unicode scalar values.
Every run reads the files again. Positions from before an edit do not apply
after it. The option takes a Project only and does not combine with other
`check` modes.

### Compact formatter profile

`semaprax fmt --compact <file.spx> [--check [--json|--edits]]` opts a
standalone file into a dense canonical layout. The default formatter and
project layout are unchanged. The compiler checks the original program,
formats it with comments, runs the compact view checks below and ensures
a final LF. It requires the result to expand through the ordinary formatter
to the same canonical bytes before offering edits or staging a write.
This keeps literal content, comments and persistent IDs and makes another
compact pass byte-identical. Both input and result are limited to 1 MiB,
with at most 8,192 whitespace changes from the ordinary canonical layout.
The check modes never write. Running ordinary `fmt` expands the layout.

### Compact source views

`semaprax editor-buffer compact-source-text MAX_BYTES` returns raw compact UTF-8
source with no envelope or added newline. `compact-source MAX_BYTES` returns the
same candidate in the usual digest-bound editor envelope, with `status`,
`source` and `candidate_sha256`. `compact-source-reversible MAX_BYTES` adds
`reverse_edits`: arrays `[start, end, original_whitespace]` in compact-source
UTF-8 byte coordinates. Apply them in reverse order to the exact candidate and
verify the original envelope `source_sha256` to reconstruct the original bytes.
These are transport views and never rewrite the canonical source.

All three read one standalone UTF-8 source up to 262,144 bytes, and accept a
positive decimal output limit through 16 MiB. The limit covers all stdout bytes,
including the envelope and LF for JSON routes. Invalid or unchecked sources,
unrepresentable spans, more than 8,192 whitespace edits and insufficient
output budgets fail without partial stdout. Token lexemes, comment text and
comment order are retained; the compiler re-lexes and checks the candidate,
compares canonical syntax, and reconstructs and byte-compares the original
before returning. Raw text is a view, not a self-contained reversible wire;
clients must retain the original or use the reversible JSON route.

`compact-source-replay SOURCE_SHA256 CANDIDATE_SHA256` reads the exact original
buffer, regenerates the JSON view, and refuses either stale digest. It does not
accept arbitrary reverse edits or write files. All digests use full lowercase
`sha256:` form. No Project or external source authority is acquired.
