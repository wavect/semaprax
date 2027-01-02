# Borrowed diagnostic writer v1

Audience: compiler contributors and reviewers.

Status: private source-only renderer successor for OPT846. Executable qualification, physical measurements and scoped Clippy remain pending. This does not complete constructor/output funding or OPT825.

Diagnostic::write_json writes the exact six-field JSON key order and escaping to a caller fmt::Write. On the ordinary unbounded output route it borrows every field; no intermediate JSON, quoted-field or location String is acquired. Diagnostic::write_to retains the original human Display contract and adds related locations when there are any. writer::write_lines preserves error order and one final newline per diagnostic. The real CLI report path uses it with the existing stdout JSON / stderr human streams. Existing WorkspaceReportFailure Display uses the same human writer for already-owned reports; opaque selected failures keep their original fallback. No new initial-constructor channel is claimed.

Diagnostic::json and quote_json remain complete independent compatibility code. Active bounded output deliberately delegates to that route: its quotes reserve path/help before code/severity/message, despite the final JSON field order, and can retain partial escaped strings after a floor/sticky refusal. Streaming in JSON field order would alter that contract. The bounded route therefore retains its old intermediate allocations and all logical receipts, including unfavorable cases. No limits or reserved floors change.

IoWriter borrows an existing byte writer. It retains the first IO error and stops further writes; it does not replace the selected compiler status. Diagnostic streams are not authoritative workspace artifacts. No project/source publication occurs in this renderer. CLI output buffering/locks, renderer controls and caller output backing remain ordinary caller ownership, explicitly outside any new prepaid compiler-report certification. No zero-budget output or free-control claim follows from streaming.

The complete original Diagnostic production receiver remains cfg(test), including json, quote_json, Display, paths and every constructor. Focused controls compare all fields, nulls, order, Unicode/control/quote escaping, ordered arrays and human/newline behavior; every logical bounded byte/floor/retry; whole construction/renderer/Drop allocations with favorable and unfavorable routes; first writer error and actual CLI stream/status/source preservation. The source gate retains full immediate inverses and all three module-audit joins. Actual moved pins require their original producers/consumers, not a hand-edited value. No live benchmark, token, billed-cost or application-fit benefit is claimed.

## Related locations

These diagnostics can point to an earlier token or declaration.

| Code | Related location |
| --- | --- |
| `SPX-P106` | The opener of a single mismatched delimiter pair or the closing `)` of a call before a new-line negation |
| `SPX-U102` | The `let mut` that fixed the type of the binding |
| `SPX-T205` | The parameter of the called function or method, also in another file of the project |
| `SPX-T232` | The binding with the declared type |
| `SPX-T265` | The live loan conflicting with the transfer, when its source is available |
| `SPX-T399` | The previous task capture of the overlapping place |

Delimiter help includes the expected closer and the opener’s line and column,
even on the same line. Ownership conflicts `SPX-T265` and `SPX-T399` keep
an earlier location on that line when its column differs. This lets a reader
distinguish two occurrences of the same name in a compact task list. Other
diagnostics omit related locations on the reported line. A diagnostic
shows at most two. The human form adds one line before the help, with
the file only when it differs:

```text
error[SPX-U102]: assigned value type `bool` does not exactly match binding type `i64` at a.spx:14:9
  related: 13:13 `n` is declared here
```

A row of `check --json` gets the optional member `related` after `help` and
before `fix`: an array of `{path, line, column, label}`. Diagnostics without a
related location keep their exact bytes in both forms. The language server sends
`relatedInformation`.

The closed forms do not change: `Diagnostic::write_json` and `json`, and with
them check pages, `--batch-json`, `--verdict-json`, `--session-json`,
`--brief-json` and Project images, never show a related location.

## Single-source check pages

The opt-in `semaprax.check-page.v1` response uses the diagnostic writer to
bind the complete ordered report. The regular human and `check --json`
commands keep their formats. This CLI projection makes no claim about
physical allocation bounds inside the compiler.

```sh
semaprax check many.spx --diagnostics 4
semaprax check many.spx --diagnostics 4 --code SPX-T202
semaprax check many.spx --diagnostics 4 --after "$report:$next"
```

Use one readable UTF-8 source file. Directories, `semaprax.toml`, paths
beginning with a dash, Project selection, `--json` and extra flags are
excluded. Use a canonical decimal limit from 1 through 128. The optional
code starts with `SPX-`, followed by one or more uppercase ASCII letters,
digits or hyphens, with at most 64 bytes overall. Put `--code` before
`--after` and repeat it for every continuation of a filtered request.

Each request reads the file again, parses it and, on parse success, runs
the ordinary HIR analysis. On acceptance, pages and runs append the same
`SPX-S114` warnings as `check --json` before hashing, filtering or counting.
A verified revision can therefore carry a counterexample to a contract
or a warning that execution will stop. Exit 0 means the whole source verified.
Exit 1 includes a rejected source even if the selected set is empty.
Usage errors return 2 on stderr. A report occupies one UTF-8 JSON line
of at most 32,768 bytes including LF.

| Key | Meaning |
| --- | --- |
| `schema` | `semaprax.check-page.v1` |
| `revision` | The same graph revision as the verified JSON footer, or null on rejection |
| `total` and `counts` | Number of diagnostics and per-code occurrence counts across the full file |
| `matched` | Number of occurrences after optional exact code selection |
| `offset` and `next` | Zero-based position within the selection and next position, or null for completion in `next` |
| `report` | Lowercase 64-hex digest described below |
| `strings` | Unique strings on this page in first-use order |
| `rows` | Ordered occurrences. Identical diagnostics keep distinct ordinals |

A row is `[ordinal, code, severity, message, path, location, help]`.
The ordinal starts at zero in the full report. Code, message, path and
help are zero-based indexes into `strings`. Path and help may be null.
Severity is a literal string. Location is null or
`[line, column, start, end]` with exactly the legacy location values.
Discard the string table between pages.

To continue, take `report` and the positive decimal `next` from the last
page and join them with `:`. The next limit may change. The digest is
SHA-256 over five UTF-8 strings, each prefixed by its byte count as an
unsigned 64-bit big-endian integer. In order these are schema, literal
path argument, source bytes, selected code or empty string, verified
revision or empty string. Append the complete unfiltered diagnostic stream
to that hash input, each `Diagnostic::write_json` followed by LF. Omit
the verification footer. A cursor can address an interior position and
confers no authority. A consumer collecting a complete report must check
contiguous offsets, report identity, row counts and final completion.
Start again after any drift. No process or snapshot survives between calls.

The producer halves an oversized candidate until it fits. A short page
can have a continuation. A row that cannot fit alone fails explicitly.
Operational failures return 1 and a single object with only `schema` and
`error`. Codes are `source_unreadable`, `report_encoding`, `stale_report`,
`invalid_offset` and `page_too_large`. For an oversized row use the
ordinary JSON stream. Discard incomplete output on transport failure.

[The independent replay](../benchmarks/cross-language-v1/repair_context/diagnostic_cost.py)
checks the consumer against legacy records, including occurrence order,
locations, exit status, revision and complete report identity.

## Single-source diagnostic runs

`semaprax check <file> --diagnostics runs [--code <SPX-code>] [--after <cursor>]`
selects `semaprax.check-runs.v1`. Use it when repeated diagnostics would
otherwise require many requests. It has the same inputs, selection,
exit status, fields, page-local string references, errors and 32,768-byte
wire limit as [numeric pages](#single-source-check-pages). The digest
uses the new schema as its first length-prefixed string. A numeric cursor
is invalid in this mode and vice versa.

A candidate page starts with at most 4,096 selected occurrences. If it
exceeds the byte limit, halve the number of occurrences, round down and
encode again. The producer never splits an occurrence. If one will not
fit, use the ordinary JSON stream. Limits apply to the emitted response,
not the full work of checking a file.

An element of `rows` has one of two shapes.

* Seven fields represent a single occurrence, exactly as on numeric pages.
* Nine fields represent a run. The first seven fields describe the first
  occurrence. The eighth is the integer number of occurrences, at least
  three. The ninth is the signed step `[line, column, start, end]` for
  the four location fields. If the location is null the step is null.

For runs only, the fourth field can also be an array
`[prefix, first, suffix]`. Prefix and suffix are page-local string indexes
interned in that order. The message at occurrence `k` is the prefix,
the decimal representation of `first + k` without zero padding, then the
suffix. Only the first contiguous sequence of ASCII digits in a message
can vary. The prefix contains no ASCII digits and the suffix cannot
start with one. Both the first and last numbers must fit unsigned 32 bits.
For example, if strings 4 and 5 are `"f"` and `" returns bool"`, then
`[4,10,5]` represents `f10 returns bool`, `f11 returns bool` and so on.
The parser never treats the resulting message as a format string.

The producer requires consecutive original ordinals, a constant location
step, and identical code, severity, path and help. The first pair
determines whether messages must match exactly or follow a numeric
progression. At each row, use the longest matching prefix. A prefix
shorter than three emits only its first occurrence, then the search
restarts at the next row. No sort or deduplication occurs. A code filter
that skips an ordinal breaks the run.

For a zero-based occurrence `k` within a run, add `k` to the first
ordinal and `k` times each signed step to the corresponding first location
field. Check integer bounds, reject invalid spans and cap the sum of
expanded counts at 4,096 before materializing rows. A zero step retains
multiple identical occurrences. `total`, `counts`, `matched`, `offset`
and `next` always count occurrences. The first row on a continuation can
start inside what was previously a longer run.

[The reference reader](../benchmarks/cross-language-v1/repair_context/diagnostic_cost.py)
checks the expanded sequence against independent `check --json` output.

## Independent source checks in one process

`semaprax check --batch-json` accepts one UTF-8 JSON array of 1–32 standalone
source strings on standard input. The entire request, including JSON syntax
and whitespace, must fit in 1 MiB. Each decoded source is limited to 256 KiB.
The command validates the entire envelope before parsing any program. There
are no path arguments, manifest discovery, source writes or project imports
resolved by this route. Each item starts with a fresh parser and HIR analysis.
The process can reuse initialized compiler tables.

The response is one LF-terminated `semaprax.check-batch.v1` object with
`items` in input order. Each item has a zero-based `index`, `source` as
`sha256:` plus the lowercase digest of decoded UTF-8 bytes, numeric `exit`
and `rows`. Rows are the ordered JSON objects from standalone
`check probe.spx --json` for that source, including diagnostics and the
verified footer only on success. `probe.spx` is a fixed logical name. Repeated
sources remain separate even when their digests match.

A rejected source has exit 1 and later items still run. The process exits
with the maximum item exit. Invalid options, malformed requests and budget
refusals exit 2 with a diagnostic on stderr and no stdout. The 4 MiB response
limit includes the final LF. Bytes are staged until the response is complete.
An actual transport write error can leave a partial stream and exits 2.
These bounds cover request and response bytes. They do not measure compiler
heap use or execution time.

`tests/projections/diagnostic_pages.rs` compares the command with real single
checks, including parse errors, type errors, warnings and repeated inputs.

## Choose a check reply

These standalone stdin routes use the batch parser and HIR analysis above.
Each source has the logical path `probe.spx`. None edits source, runs a
program, or performs project discovery.

| Command after `semaprax check` | Stdin | Clean result | Identity |
| --- | --- | --- | --- |
| `--batch-json` | Array of sources | Per-item verified footer | Source digest and semantic revision |
| `--verdict-json` | Array of sources | `[0]` per item | Exact request digest |
| `--triage-json` | Array of sources | One `[count]` run | Exact request digest |
| `--brief-json` | One raw UTF-8 source | `[0]` | Caller associates the source and reply |

For the separate [read-only filesystem policy](FILESYSTEM-IO-V1.md#standalone-read-only-policy-check),
`--fs-readonly-json` checks raw UTF-8 input and returns a source-bound
declaration inventory. Exit 1 distinguishes denial from invalidity via `status`.

Use `--verdict-json` when a caller wants complete diagnostics but has no
use for a canonical revision. The LF-terminated `semaprax.check-verdict.v1`
object contains `request`, the lowercase `sha256:` digest of all stdin bytes,
and `items` in input order. Each item is `[exit, diagnostic, ...]` with
the JSON diagnostics in ordinary order. This route, `--fs-readonly-json` and
sessions omit the optional `fix` and `related` members of a row; request
`--batch-json` or `check --json` for them. Warnings are retained even on
exit 0. No success footer is rendered. Changing even insignificant JSON
whitespace changes the request digest. Request limits and exit codes match
`--batch-json`.

`--brief-json` reads a single source, at most 256 KiB. It writes one JSON
array terminated by LF. The first element is 0 for acceptance or 1 for
rejection. Remaining elements in compiler order are
`[severity, code, span, message]`. Severity is `error` or `warning`.
The span is a half-open UTF-8 byte pair or `null` when the diagnostic has no
location. Use a full reply for help, derived coordinates and reusable
identity. A brief response is meaningful only to the caller retaining that
exact input. Never treat a compact outcome as a semantic revision, evidence
or approval. Non-UTF-8 input or a size refusal returns exit 2 without a
response. All four commands bound the response to 4 MiB including LF.

## Batch triage

`semaprax check --triage-json` accepts the same bounded input as
`--batch-json`. The compiler checks every source independently before
grouping consecutive equal summaries. Its single LF-terminated JSON object
has exactly `schema` (`semaprax.check-triage.v1`), `request` (`sha256:`
followed by lowercase hex over the original request bytes) and `runs`.

- `[n]` means `n` consecutive sources with no diagnostics.
- `[n, errors, warnings, code, span]` describes `n` consecutive sources
  each with those counts. The code and span identify the first error in
  compiler order, or the first warning if the error count is zero. The
  span is a half-open UTF-8 byte pair or null for a diagnostic without
  a location. Counts apply to **each** source. Multiply by `n` for totals.
- Runs are maximal. Each length is positive. Their sum equals the input
  length. Equal summaries can represent different sources, messages and
  remaining diagnostics. Source identity stays with the ordered request.

For example, `[[2],[3,1,0,"SPX-P105",[7,8]],[1]]` represents six
positions with errors at zero-based indices 2 through 4. The command exits
1 if any source fails, 0 otherwise. Protocol refusals exit 2 without a
partial response. Use [the file reader](../scripts/target_review/TRIAGE.md)
to select an original index and retrieve its messages. For full help or
a semantic revision use the original batch route.

## Interactive source checks

`semaprax check --session-json` accepts one source array per LF-terminated
frame. Append `--verdict-json` or `--triage-json` to select one response
format for the entire session. Each request must be a single line without raw CR. Escape newlines
and CR inside JSON strings. The framing LF is excluded from a verdict's
request hash. Every reply equals the corresponding one-shot reply for that
frame without the framing LF. The compiler flushes it before reading the
next request. Order is the only association in the full session protocol
besides each source digest. No cross-request declarations are retained.

Per-frame input and output limits are unchanged. Session limits are 64
frames, 128 sources, 8 MiB received and 16 MiB returned including framing.
The client closes stdin to finish. A nonempty session exits with the largest
item exit. A source error does not terminate the session. An empty session,
malformed or unterminated frame, forbidden flag combination, or exhausted
protocol budget stops processing with exit 2. Earlier complete responses
remain visible. The offending frame contributes no output on a protocol
refusal. A blocked or broken transport needs caller timeouts and normal I/O
error handling. No timer changes compiler acceptance.

### Standalone editor requests

`semaprax check --session-json --editor-json` explicitly opts into six
frame shapes. A JSON array retains the exact `--verdict-json` response and
aggregate exit rules. Each inventory form counts as one frame; a module-group
frame counts each member toward the session source budget.

| JSON input | Reply on admitted UTF-8 bytes |
| --- | --- |
| A source array | `--verdict-json` |
| A source string | `editor-buffer outline` |
| An object with only `symbols` holding a source string | `editor-buffer symbols` |
| An object with only `modules` holding 2–16 source strings | Request-bound `semaprax.editor-modules.v1` inventory |
| An object with only `moduleReview` holding 2–16 source strings | Request-bound `semaprax.editor-module-review.v2` review |
| An object with only `lintReview` holding a source string | Request-bound `semaprax.editor-lint.v1` verdict and checked lint |

All [inventories](EDITOR-CALL-SITES-V1.md) are computed afresh. A module group
has a combined 256 KiB UTF-8 source limit. Its receipt contains `schema`,
`request` and `projection`; `request` is SHA-256 over the exact JSON request
bytes excluding the framing LF. A non-null projection contains ordered
`functions`, `calls` and `imports` with zero-based document indexes. A null
projection means the group was not admitted. The frame contributes no
diagnostic exit status and cannot authorize a later source revision.

The [module review](EDITOR-CALL-SITES-V1.md#module-review-and-checked-rename)
uses the same envelope and limits and adds a `diagnostics` array.
The positive projection also contains `references` and `indirect`. A
refused projection can retain up to 16 compiler errors with 512 UTF-8 bytes
per message and nullable source coordinates. Each mode is selected explicitly.
A failed review cannot fall back to another profile.

The `lintReview` request counts as one frame and one source (256 KiB).
The response has exactly `schema`, `request`, `items` and `review`. The
request digest uses the same exact bytes as the module receipt. The sole
`items` entry is an ordinary verdict array beginning with 0 or 1 followed
by the compiler diagnostics in order. A verdict of 1 contributes to
aggregate status 1 and requires a null `review`. On success the compiler
includes the [checked lint report](LINT-V1.md#checked-review) for the same
source, parsed and analyzed once. A null `review` with verdict 0 means
advisory evidence was unavailable, including when it would exceed the
response budget. Preserve the verdict and surface that distinction.
An oversized mandatory response still terminates the protocol with exit 2.

For outline and symbols, an unsupported or invalid source returns the operation's source-bound
envelope with `projection` set to JSON null. Inventory requests do not
contribute a diagnostic exit status. Protocol and budget failures still
stop the session with exit 2. Duplicate and unknown keys, non-string
`symbols` values, extra flags, and string or object requests in the original
session modes are invalid. No frame observes another frame's AST.

## Interactive byte edits

`semaprax check --edits-json` accepts LF-delimited JSON frames. The first is
`["source text"]`; each later frame is `["sha256:<lowercase hex>", start,
end, "replacement"]`, with the digest of the immediately previous raw UTF-8
source and a half-open byte span on UTF-8 boundaries. The previous source
advances even after a source diagnostic. By default, each accepted frame flushes exactly the
corresponding `--brief-json` reply before the next frame is read; the caller
retains source and associates replies by order. The digest is an edit precondition,
not a semantic revision, evidence, approval, or filesystem authority.

The session limits above apply, with one source per frame and an additional
8 MiB cumulative limit on reconstructed source bytes, including the initial
source. Each reconstructed source is limited to 256 KiB. Invalid framing,
stale digests, malformed edits, invalid UTF-8 boundaries, and exhausted limits
stop with exit 2 without a reply for the offending frame. Earlier replies remain
visible. On EOF the exit status is the largest accepted frame status; a
source diagnostic does not end the stream.

### Several replacements in one frame

`check --edits-json [--multi] [--full|--summary]` accepts optional flags in that
order. The initial frame remains `["source"]`. With `--multi`, subsequent
frames have the form below.

```json
["sha256:<prior raw source digest>",[[10,13,"long_name"],[40,43,"long_name"]]]
```

Supply 1–128 replacements. Every range addresses the previous source before
any replacement. Starts must strictly increase and ranges must be disjoint.
Adjacent ranges are allowed. A zero-width insertion and another edit at the
same start are ambiguous and refuse. The entire set, UTF-8 endpoints and
final size must validate before constructing the next buffer. The compiler
checks that result once, so changing a function and its callers together
produces no intermediate missing-name diagnostics. All interactive limits
still apply. No source file is modified.

### Summary edit replies

For an agent retaining every local buffer, add `--summary` to either edit
format. Each frame produces a single LF-terminated array. A clean source
returns `[]`. Otherwise the fields are `[errors,warnings,code,span]` from
[batch triage](#batch-triage), without its run length. Count every diagnostic.
Select the first error in compiler order or, in its absence, the first warning.
The span is a half-open UTF-8 byte pair or null. A warning alone leaves the
frame status at zero.

Each reply is flushed independently, including identical summaries. Associate
them by order with the exact source you retained. A summary carries no digest
or permission to apply a fix. Use the retained source with `check --brief-json`
for messages. For full help or a revision choose `--full` instead of
`--summary`. The two options are mutually exclusive. The frame, input,
output, reconstructed source and exit rules above apply unchanged.

### Full edit replies

`--full` works with either edit format. The response to each complete frame
is byte-identical to `--batch-json` for the one reconstructed source, including
the verified revision on success. A rejected candidate remains the base for
the next edit. Session exit and publication rules are unchanged. The
[local client](../scripts/check_edits/README.md) can supply an initial source
from a caller-designated file and buffer all responses before publication.
