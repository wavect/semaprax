# Authenticated editor Project snapshots

Status: Editor guide.

Audience: editor and language server developers.

## Optional contract inventory

Insert `--contracts` immediately after `--editor-project` for the
[contract-aware editor](EDITOR-PROJECT-CONTRACTS.md). This option also
works before `--wide` and `--session`. Keep the selected profile fixed
when comparing revisions. A verified projection adds `contracts`, one
row per `functions` entry in the same order. Each row repeats `doc` and
`id`. The UTF-8 byte offset `header_end` points to the opening body brace.
`requires` and `ensures` are ordered lists of half-open expression
ranges `[start,end]` in the same member. Rows count against the existing
index and message limits. An unchanged or rejected response retains its
ordinary shape. A revision alone cannot turn a cached plain projection
into a contract inventory.

## Select a manifest

An editor can discover a saved Project, including closed files, through the
compiler. Supply a trusted `semaprax.toml` path explicitly. The command never
scans a directory for source files or opens a path supplied in a buffer.

```text
semaprax check <semaprax.toml> --editor-project --json
semaprax check <semaprax.toml> --editor-project --if-revision <revision> --json
semaprax check <semaprax.toml> --editor-project --overlay --json
semaprax check <semaprax.toml> --editor-project --wide [--overlay] [--if-revision <revision>] --json
```

For example, discover the calculator's sources and display the direct calls
made by its main function.

```sh
semaprax check examples/calculator-project/semaprax.toml --editor-project --json |
  jq '.projection.calls[] | select(.caller == "calculator.app.main")'
```

## Refresh, overlay and invalidate

1. Request the saved snapshot. A `verified` reply includes the exact UTF-8
   sources and checked projections. Treat its contents as source code and
   avoid logging the full response.
2. On refresh, pass the saved `base_revision` to `--if-revision`. A matching
   disk revision yields `unchanged`. Reuse an existing verified disk snapshot
   only if the manifest, revision and graph digest still match. A different
   revision produces a fresh `verified` snapshot. Every invocation loads and
   reauthenticates the held inputs, including cache hits.
3. For unsaved work, send the complete set of modified buffers as a single
   [Project overlay request](PROJECT-OVERLAY-V1.md) on stdin, then close the
   stream. Use the disk `base_revision` even after a successful overlay.
   Each request begins with the saved snapshot. Omitted sources keep their
   disk bytes. The compiler checks replacements together after verifying
   that frontend replay reproduces the saved revision.
4. Invalidate candidate navigation on rejection, refusal or any buffer drift.
   Refresh disk discovery on a stale base. The command never publishes
   changes, writes project files or grants rename authority.

## Wire contract

The result is one UTF-8 JSON object and LF. Every object contains `schema`
(`semaprax.editor-project.v1` by default), `status`, `base_revision`,
`project_revision`, `graph_digest`, `sources`, `projection` and `diagnostics`.
Revision and digest strings use `sha256:` followed by 64 lowercase hex
digits. The base always identifies the authenticated disk revision.

| Status | Exit | Revision and graph digest | Sources | Projection | Diagnostics |
| --- | --- | --- | --- | --- | --- |
| `verified` | 0 | Checked snapshot | Complete checked bytes | Checked index | Empty |
| `unchanged` | 0 | Matching checked snapshot | Empty | Null | Empty |
| `rejected` | 1 | Both null | Complete attempted bytes | Null | First 16 errors at most |

Sources are ordered lexically by manifest-relative `path`. Each row has
`path`, exact `source` text and `sha256` computed over those UTF-8 bytes
alone. The [Project reference query](PROJECT-REFERENCES-V1.md) uses a separate
domain-specific `source_digest`. Validate open buffer bytes before using any
locations. All rows use zero-based `doc` slots in this source array and
half-open UTF-8 byte ranges `start` through `end` in the indicated file.

The checked index contains four arrays, each ordered by slot and start. A
Project with class methods, invariants or law sources has one more, `records`.

| Array | Additional fields | Selected range |
| --- | --- | --- |
| `functions` | `id`, `name`, `name_start`, `name_end` | Function declaration with a separate name range |
| `identities` | `kind`, `target` | Quoted ID token of a `declaration_id` or `import_id` |
| `imports` | `target`, `name` | Local alias in a function import |
| `calls` | `caller`, `target`, `name` | Callee token of a direct call |
| `records` | `id`, `name`, `name_start`, `name_end` | Record whose invariant clauses call a function, with these clauses |

In such a Project a method is a row of `functions` with the ID of its class as
`owner`. Two classes can have methods of the same name, and a call of a method
has the method's own name in every source. The `caller` of a call can be a
record. The ID in `law contract "..."` is an `identities` row of the kind
`law_subject`. A law source is in `sources`, but an overlay cannot replace it.
A reader that does not know `records` must refuse the report. The Python adapter
uses these rows for navigation, references and call hierarchies. It offers no
rename, completion or signature help in such a Project; the
[installed server](LANGUAGE-SERVER-V1.md#rename) has rename there.

Target and caller values are resolved persistent function IDs. The index
includes checked providers outside entry and test closures, and calls in
contracts as well as bodies. It uses the same direct-function inventory and
scope restrictions as [Project references](PROJECT-REFERENCES-V1.md).

Each rejected diagnostic contains `doc`, `code`, `message`, `start` and `end`.
The compiler binds a diagnostic only to an exact attempted source path and
uses null for unknown slots. Unknown or invalid ranges have two null bounds.
Messages retain up to 512 UTF-8 bytes at a character boundary, with control
characters replaced by spaces. The diagnostic list can be incomplete.

## Larger snapshots and candidate polling

Select `--wide` explicitly when the combined source size exceeds 256 KiB.
This profile returns `semaprax.editor-project.v2` with the same fields and
byte coordinates. Its overlay input requires `semaprax.project-overlay.v2`
with the same three fields as the [v1 request](PROJECT-OVERLAY-V1.md).
The profiles reject each other's overlay schemas. No command automatically
widens its limits.

To refresh an unsaved candidate, keep both its original disk
`base_revision` and its checked `project_revision`. Send the current
replacement set with the disk revision in the request, then pass the
candidate revision on the command line.

```sh
semaprax check "$manifest" --editor-project --wide --overlay \
  --if-revision "$candidate_revision" --json < buffers.json
```

The compiler checks all selectors and the combined source budget before
frontend replay. If every replacement already matches the held disk bytes,
the authenticated disk revision supplies the candidate. Otherwise the
compiler checks the whole replacement set together. Only an exact match
to the resulting checked revision yields `unchanged`. It validates the
complete index and counts serialized row bytes without retaining JSON
rows or repeating source text. A different valid candidate returns a
full snapshot. Invalid edits still produce diagnostics and a stale disk
base refuses the request. Reuse an unsaved snapshot only when its input
bytes, disk revision, candidate revision and graph digest all match.

## Admission and limits

The disk Project must already verify. Both manifest layouts require
2 through 16 ordinary declared files. The editor admits only those exact
files, law sources included, and rejects additional dependency sources. The
compiler's internal module capacity includes dependencies and grants no
extra manifest slots. Each path is at most 240 bytes. Both disk and
attempted snapshots must fit the selected profile.

| UTF-8 byte budget | Default v1 | Wide v2 |
| --- | ---: | ---: |
| Each source | 262144 | 262144 |
| Combined sources | 262144 | 2097152 |
| Overlay stdin | 1048576 | 8388608 |
| Response including LF | 1048576 | 8388608 |
| Index | 1048576 across rows | 4194304 including array and object delimiters |

The index admits up to 4096 functions with explicit identities, 4096 function
imports and 32768 direct calls, subject to the Project compiler's own
limits. Name tokens are limited to 128 bytes and IDs to 256 bytes. The
serializer stops at the selected response cap before writing to stdout.
No budget permits a partial source or a truncated navigation index.

Malformed options and requests exit 2 with empty stdout. Failed disk checks,
held-input drift, stale bases, undeclared overlay selectors, unsupported
inventories and oversized reports exit 1 with empty stdout. Never reuse
navigation on a failed or incomplete response. The
[CLI tests](../tests/cli_check_routing_v1/editor_project.rs) use filter
`editor_project::` in `cli_check_routing_v1`.
