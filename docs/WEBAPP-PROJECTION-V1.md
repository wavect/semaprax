# Web Application Projection v1

Status: implemented bounded projection. It is the second executable slice of
the "First-class application/state/UI dialect" row in the
[completion matrix](COMPLETION-MATRIX.md), after
[UI Schema](UI-SCHEMA-V1.md). Local evidence only.

Audience: language users, agents, and compiler contributors.

[Web Application Projection v2](WEBAPP-PROJECTION-V2.md) adds unique keys,
workflows, rollups, accounts, permissions, an audit history, and CSV export
on top of this contract; the v1 non-claims below that v2 covers no longer
apply to a module that uses those conventions.

`semaprax webapp <file> [-o|--output dir] [--title text] [--api]` projects one verified module into
a complete, dependency-free full-stack web application. `--title` supplies
explicit presentation metadata for the browser, sign-in heading, and server
startup line. It is a nonempty, control-character-free UTF-8 string of at most
256 bytes; invalid metadata is `SPX-WA106`. Without it, the title remains the
capitalised final module segment. The agent-facing
summary is the `web` topic of the [agent quick reference](AGENT-QUICK-REFERENCE.md#web-applications)
(`semaprax help language web`). The token benchmark that motivated it is
[benchmarks/webapp-tokens-v1](../benchmarks/webapp-tokens-v1/README.md).

## Inspect a checked module

Use `semaprax webapp examples/webapp/tickets.spx --graph` to inspect the
complete source graph on stdout, including presentation records, their
constructors, and helper bodies. This read-only form accepts no other
options. For a smaller inventory of HTTP operations, use `--api` instead.

Without a source `main`, the document schema is `semaprax.webapp.graph.v1`.
Its `node_schema` identifies the ordinary graph version that defines the
nodes and type facts. The view is `{"kind":"library"}` and `entrypoint`
is null. The revision covers the original canonical module and compiler
prelude. The resolver checks a private entry in memory and excludes it
from the node set. A module with its own valid `main` produces the
ordinary executable graph byte for byte.

Web binding, type checking and the final source snapshot check must all
succeed before the command prints anything to stdout. No output directory
is created. This report grants no execution authority. The ordinary
`semaprax graph` command still requires an executable entry point.

## Input

The module must verify under the ordinary verifier. `SPX-T105` (no `main`) is
the one exception, because a web application has no entry point. No new
syntax exists: the projection reads only existing declarations.

- Every `record` is an entity. Its fields are `i64`, `f64`, `bool`, `char`,
  `string`, or a variant whose cases have no payload. A field named `id` is
  reserved. A field `<entity>_id: i64` whose prefix names another entity's
  snake_case name is a reference. A `Bytes` field is a
  [bounded upload](WEBAPP-UPLOADS-V1.md). Generic records and other field
  types are `SPX-WA102`.
- Entity names must have distinct snake_case routes; route collisions are `SPX-WA102`.
- A function named `<entity>_<suffix>` is an entity function. `<entity>` is
  the snake_case record name or its lowercase spelling, and the longest
  matching prefix wins. Each parameter must be a field of that entity, passed
  by value, with the same name and type, or the projection reports
  `SPX-WA102`. Entity functions are pure and monomorphic.
  - The suffix `valid` contributes one validation rule per `requires` clause.
    A rule's text is the clause's source text with whitespace collapsed, and
    its fields are the parameters the clause reads.
  - Any other suffix is a read-only computed field of that name, returning an
    admitted scalar. Its own `requires` clauses are preconditions.
- Other functions are helpers. A helper is translated only when an entity
  function reaches it. A function other than `main` that is neither an entity
  function nor reached from one is `SPX-WA105`, because silently ignoring it
  usually hides a misspelled prefix.

## Expression subset and semantics

Admitted: literals of the admitted types, parameters, `let` bindings, `if`,
`match` with payload-free variant cases, `i64`/`bool`/`char` literal
patterns, wildcards, bindings, guards, unary `-` and `!`, the arithmetic and
comparison operators, `&&`, `||`, payload-free variant construction, calls to
`string_len`, `string_len_chars`, `string_is_empty`, `string_contains`,
`string_starts_with`, `string_concat`, `string_from_i64`, `string_from_char`,
the [signed word operations](NUMERIC-FUNCTIONS-V1.md#bitwise-functions-on-i64)
and their operator spellings, `i64_min`, `i64_max`, `i64_abs`, and calls to
other admitted functions. Everything else is `SPX-WA103`, which
names the construct and lists the subset.

The translation keeps SEMAPRAX semantics:

- `i64` is a JavaScript BigInt. `+ - * / %` go through `rt.add`/`sub`/`mul`/
  `div`/`rem`, which trap with `overflow` outside the signed 64-bit range,
  with `division_by_zero`, and on `MIN % -1`. Division truncates toward zero
  and the remainder takes the dividend's sign.
- A site using word operations includes their shared helpers in `schema.js`.
  Left shifts discard high bits. Right shifts extend the sign (`i64_shr`)
  or fill with zeros (`i64_ushr`). Both operands evaluate once, left to
  right, before a count outside 0 through 63 traps with `conversion`.
  The result always has a signed 64-bit interpretation, even for logical
  shift by zero. The magnitude of −2⁶³ traps with `overflow`. Nullary
  calls to `i64_min()` and `i64_max()` use their declared source bodies.
- Executed functions evaluate their body once, then check every `ensures` in
  declaration order before returning the provisional result. Body and precondition
  failures take precedence. `_valid` remains a rule-only convention.
- `f64` is an IEEE double, as in SEMAPRAX (`1.0 / 0.0` is infinity).
- `&&` and `||` stay lazy, and evaluation is left to right.
- `string_len` counts UTF-8 bytes and `string_len_chars` Unicode scalars.
  `char` ordering compares scalar values. Ordered string expressions use
  unsigned UTF-8 lexicographic order, which agrees with scalar order. For
  example, U+E000 precedes U+10000. The shared runtime stops at the first
  differing scalar without encoding both operands. This rule covers
  SEMAPRAX expressions in the browser and server, independently of table
  sorting.
- A failing rule rejects the row. A computed field that traps or fails a
  precondition or postcondition is reported as `{"error": "<code>"}` and never crashes the
  server.

## Start a project

Run `semaprax webapp --new my-board` under a trusted, writable parent.
This standalone form requires a fresh directory, even if an existing
directory is empty. It creates editable `workboard.spx`, the checked
application in `site/`, a [local guide](../src/cli_driver/source_execution/webapp-starter.md)
and a `.gitignore` for generated files, data and backups. It installs no
packages, starts no listener and creates no account. Inspect any partial
project left by an I/O failure before retrying in a fresh directory.

Follow the guide for private loopback setup or
[offline account provisioning](WEBAPP-PROJECTION-V3.md#initialize-the-first-account-offline).
After editing, stop the server and run
`semaprax webapp workboard.spx -o site` from the project directory.
Check stored data compatibility before restarting.

## Verify a site before launch

Run `semaprax webapp <file> --verify-site <dir> [--title text]` before
deployment and again on the deployed copy before starting Node. Use the
same trusted compiler, source basename, source bytes and title as generation.
For a starter with the default title, run this from the project directory.

```sh
semaprax webapp workboard.spx --verify-site site
```

The compiler regenerates the expected [output](#output) in memory and
compares all eight base file names and each declared optional module and contents byte for byte, including
the source filename comment in `schema.js`. It loads no JavaScript and
writes nothing. Only `--title` can accompany this check.

Missing, extra, redirected, non-regular or changed entries fail with
`SPX-WA104` and exit status 1. Symbolic links are refused, including
the site directory itself. A regular file can have other hard links.
Keep those aliases stable too. Keep data and backups outside the site.
On failure, stop deployment, inspect the mismatch and regenerate into
a fresh directory before checking again.

Use trusted parent directories and keep paths and contents stable through
launch. A successful comparison cannot authenticate the source or tell
you which code a running process loaded.

For apps without accounts, the optional
[server-rendered dashboard](WEBAPP-VIEWS-V1.md#render-the-initial-dashboard-on-the-server)
serves an HTML snapshot from the same aggregate inputs as the browser.
The static loading page remains the default.

## Browser asset compression

The Node server negotiates Brotli and gzip for `app.js`, `runtime.js` and `style.css`
on GET and HEAD. It sends `Vary: Accept-Encoding` and the selected byte
length with both methods. The default is `Cache-Control: no-store`. HTML,
the generated schema, API responses and errors stay uncompressed.

With no coding preference or an empty header the server sends identity.
Otherwise it uses the [HTTP coding weights](https://www.rfc-editor.org/rfc/rfc9110.html#section-12.5.3),
preferring an explicit `br` on a tie, then gzip, then identity. Brotli
requires an explicit offer. A wildcard can select gzip. Identity has
weight 1 unless explicitly weighted or excluded by `*;q=0`. An invalid
weight counts as zero. Duplicate names use their lowest weight. With
no eligible representation the server returns 406.

For each fixed asset the process retains one source buffer and at most
one result per coding. Identical concurrent requests share the same work.
A content change invalidates both results. Files larger than 128 KiB
fall back to identity when allowed. See the [transfer measurements](../platform-tests/webapp-browser-v1/README.md#cold-dashboard-transfer)
for response sizes with each option.

### Revalidate fixed assets on each visit

Start the generated Node server with `--revalidate-assets` to let a
private browser cache retain `app.js`, `runtime.js` and `style.css`.
Each reuse requires a response from the server. HTML (including a
rendered dashboard), schema, API data and errors keep `no-store`.
The flag can be used with or without accounts. It applies only when
serving the site.

On GET and HEAD the server negotiates the coding first. It sends
`Cache-Control: private, no-cache, must-revalidate`, `Vary: Accept-Encoding`
and a strong ETag containing the coding and the SHA-256 digest of the
selected response bytes. Changing the bytes or switching encodings
invalidates a previous tag. This check provides no authentication.

The [HTTP preconditions](https://www.rfc-editor.org/rfc/rfc9110.html#section-13.2.2)
apply to these three assets. A failed strong `If-Match` check returns
412. A matching `If-None-Match` uses weak comparison and returns 304
without a body. Both accept tag lists or a standalone `*`. A malformed
field counts as a nonmatch. An unacceptable coding still returns 406.
The [repeat dashboard measurement](../platform-tests/webapp-browser-v1/README.md#repeat-dashboard-transfer)
shows how many body bytes are saved. The server computes validators
on each request. With [pinned files](WEBAPP-PROJECTION-V3.md#keep-browser-files-on-one-deployment)
it reads the startup snapshot. Otherwise it reads from disk. For
versioned URLs, [private caching](WEBAPP-PROJECTION-V3.md#reuse-pinned-assets-between-visits)
also allows repeat visits to skip the request.

## Output

The `-o` directory (default `webapp`) receives `schema.js`, the only
generated file, and seven fixed runtime files embedded in the compiler.
They are `runtime.js`, `server.mjs`, `security.mjs`, `state.mjs`,
`index.html`, `app.js` and `style.css`. Upload fields add `uploads.mjs`. Declared live feeds add `live.mjs`. The pinned inventory appends these modules in that order. Use a fresh directory when removing either feature. The
output is deterministic. The first line of `schema.js` is a fixed header,
and the second line binds the source file name and SHA-256 digest. The
basename uses lossy UTF-8. Literal backslashes double. Tabs, carriage
returns and newlines appear as `\t`, `\r` and `\n`. Other controls and
Unicode line and paragraph separators use lowercase `\u{…}` escapes.
The digest covers the original source bytes.

The writer validates the ordered eight-name inventory before creating
directories. A non-empty output directory needs the fixed header at the
start of `schema.js`. Only the header bytes are read. A linked output
directory, a redirected or non-regular destination, or a differently
spelled entry resolving to a generated name fails preflight with
`SPX-WA104`. Unrelated files are preserved. The marker identifies an
output directory and does not authenticate its contents.

Use a trusted parent and a single writer. Exclude concurrent path changes.
Each file is staged exclusively in the output directory (mode 0600 on
Unix), synced, then renamed over its destination once all stages are
ready. Other hard links retain their bytes. The schema is published last.
Publication is atomic per file only. A crash can leave temporary files,
and a failed rename can leave mixed versions. Regenerate in a fresh
directory and verify success before serving the output.

The schema exports the same digest as `sourceDigest`. The browser
sends it alongside the [projection precondition](WEBAPP-PROJECTION-V3.md#application-source-changes).
The original source bytes determine `sourceDigest`, including whitespace.
The separate `projectionDigest` also covers the generated schema body,
including the title, and the bundled runtime. Neither digest includes
the basename or output directory.

`node server.mjs [--port N] [--host H] [--data DIR]` serves:

- `GET/POST /api/<entity>` and `GET/PUT/DELETE /api/<entity>/<id>`. Bodies
  are UTF-8 JSON, at most 1 MiB. The server rejects malformed UTF-8
  with HTTP 400 before decoding sign-in, row or action data. A genuine
  U+FFFD remains valid text. A leading BOM remains invalid JSON.
  JSON `i64`, `f64`, and reference fields require
  number tokens; quoted numeric strings are rejected. Browser form controls
  still accept decimal text and encode it as a number token. `i64` values
  round-trip exactly. When the engine omits the original numeric token
  from its JSON reviver, the decoder validates the input first, then tags
  string and numeric values separately before decoding. This extra pass
  preserves numeric precision in older WebViews with BigInt support.
  Integer and reference fields accept decimal and exponent tokens only
  when their exact value is a
  signed 64-bit integer. For example, `9007199254740993.0` is accepted,
  while `1.00000000000000001` and `1e-9999` are rejected. The decoder
  expands at most 19 digits for integer conversion.
- 400 with `{"errors":[{field, message}]}` for type errors, failed rules, and
  missing reference targets. 404 for unknown rows. 409 when deleting a row
  that another row references.
- A successful detail GET includes `X-Semaprax-Row`. It carries the digest
  of the same stored row as the response. A hidden or missing row returns
  404 without this header. Collections, history and mutations omit it.
  [Rust clients](WEBAPP-CLIENT-V1.md#edit-a-row-from-rust) can forward the
  digest on PUT, DELETE or a guarded action without re-encoding the row.
- Generated edit and delete controls send `X-Semaprax-If-Row`. Its value
  is the lowercase hexadecimal SHA-256 of UTF-8 bytes for the entity path,
  one LF and the original row encoded by [`toJSON`](../src/webapp/runtime/runtime.js)
  with its ID, stored fields in declaration order and exact integer tokens.
  It excludes computed fields, rollups, password material and session data.
  The browser requires Web Crypto on a trusted local origin for these writes.
- After checking current access and reading the PUT body, the server compares
  the supplied value to the live row before mutation. DELETE does the same
  after checking access. A mismatch or malformed value returns 412 with no
  row or audit change. The edit form keeps the draft.
- After a stale PUT or an [interrupted edit](WEBAPP-PROJECTION-V3.md#review-a-write-after-an-interrupted-request)
  on a non-account form, choose **Compare changes** to
  read just that row with the current source, projection and session headers.
  **Stored changes** shows only stored fields that differ between the row
  you opened and the latest read. Integers stay exact, strings appear in
  quotes and references show their IDs. Comparing leaves your draft and
  original row guard intact. A deployment or session mismatch clears the view.
- If an interrupted submission matches a changed row, **Continue editing**
  uses that reviewed row as the baseline and keeps subsequent edits.
  For other changes, choose **Reapply my edits** in **Stored
  changes**. This sends no request. The browser compares each typed field
  in the opened row, your current draft and the reviewed GET response.
  It keeps your edits and takes the reviewed values for fields you left
  unchanged. If both sides changed a field to the same value, they agree.
- If the edits disagree, a message such as **Both edits changed Message**
  identifies the first conflict. Each conflicting field has its own group
  of radio buttons with the field name as its legend. Review the exact
  encoded draft and latest values shown as text. Choose **Keep mine** or
  **Use latest** for every conflict. Neither option is preselected. Each
  choice covers the whole field, even for edits on separate lines.
- Choose **Reapply my edits** again. The browser accepts choices only for
  the exact draft values you reviewed. Editing a conflicting field clears
  its choice. Comparing again clears all choices. Until every conflict is
  resolved, the draft and original guard stay intact.
- Reapplying also stops if the draft is invalid, the form cannot represent
  the combined values or the displayed policy denies the write. The server
  checks current permissions again on every save. A refusal keeps
  the draft and original guard. On success, review the amended draft and
  choose **Save** explicitly. That PUT uses the reviewed row's guard.
  A further change to the stored values causes another 412. Reapplying
  edits is unavailable for accounts, actions and deletes.
- `POST /api/{entity}/{id}/actions/{verb}/guarded` requires
  `X-Semaprax-If-Row`. Copy the `X-Semaprax-Row` value from the detail
  GET that returned the reviewed row. In the browser, check
  [Require unchanged row](WEBAPP-VIEWS-V1.md#require-an-unchanged-row)
  to send the same digest computed from the opened row. After a stale
  refusal, **Compare changes** preserves the action inputs and guard.
  Use the action's `guarded_path` in `--api --json` with the usual input body.
  After reading the body and rechecking the session and permissions, the
  server compares the digest before applying the action. A missing,
  malformed or stale digest returns 412 without changing the row or history.
  Older servers reject this path. Never fall back to the ordinary action
  path. By default it ignores the row header and acts on the latest row.
- By default the row header is optional for PUT and DELETE. With
  [`--require-row-guards`](WEBAPP-PROJECTION-V3.md#require-row-guards),
  a missing header on either row operation returns 428 after access checks.
  The ordinary action path also returns 428 even with a header. Use the
  guarded path. A missing header there still returns 412. A malformed or
  stale digest on a guarded operation still returns 412. These refusals
  leave the row and history unchanged. Creation and session routes are
  unaffected.
- A guard grants no permissions and detects only differences in stored
  values. Reverting to the same values matches again. Password-only changes
  and changes to other rows are outside this comparison.
- Persistence publishes one fsynced atomic `DIR/state.json` snapshot containing
  rows, auth, and audit, then refreshes the `db.json`, `auth.json`, and
  `audit.jsonl` mirrors. Startup repairs mirrors from the snapshot. IDs are
  monotonic and never reused. After allocating ID `9223372036854775807`,
  the entity stores the decimal string `"9223372036854775808"` as its
  exhausted next counter. Further valid creates return 507 without changing
  state or audit, including after deletion and restart. Row IDs remain
  positive signed 64-bit integers.
  Before publication, write failure returns 500
  and preserves the previous state. After publication, a mirror failure returns
  503 with `committed:true`; restart recovers that mutation and its one audit fact.
  Staged files are flushed before rename. POSIX also flushes the containing
  directory; Windows flushes the published file because Node does not expose
  a directory descriptor there. Flush errors retain the same pre/post-publication
  failure behavior. This profile does not promise recovery from power loss.
- Reserve `state.json.tmp`, `db.json.tmp`, `auth.json.tmp` and
  `audit.jsonl.tmp` in the trusted local data directory. Saves and
  startup mirror repair create each temporary file exclusively with
  mode `0600` on POSIX. Cleanup removes only files that operation
  created. A collision during staging aborts the save before publication
  and rolls back its changes. At startup, any occupied stage path stops
  the server before it rewrites any mirror. See [recovery after an
  interrupted save](WEBAPP-PROJECTION-V3.md#recover-an-unfinished-storage-stage).
- The canonical data directory has one exclusive `.writer-lock` claim, acquired
  before loading state. A second writer, including through a symlink alias,
  fails startup. The [serving process](WEBAPP-PROJECTION-V3.md#stop-and-restart)
  retains the claim while draining accepted requests. On normal exit or
  its own shutdown timeout, the process removes only its matching claim.
  A crash, external forced termination or uncertain cleanup can leave
  `.writer-lock` behind. Inspect `.writer-lock/owner.json` and confirm
  the recorded PID is dead and no writer remains before removing the
  stale claim. There is no automatic takeover.
- A browser UI with hash routing: a dashboard of row counts per entity and
  per enumeration value; list pages with search, sorting, filters for enums,
  booleans and references, and 25-row pagination; detail pages with reference links and
  back-references; and forms with typed inputs and the same validation as
  the server.

`node server.mjs --self-test` checks the generated application against its
own schema. It synthesizes one valid row per entity in reference order, using
candidate values seeded with the string literals of that entity's rules and a
bounded search of 20,000 rule evaluations. It then checks create, read,
list, update, validation, 404, 409 for each reference, persistence across a
restart, and delete. On success it prints one line; on failure it prints one
`FAIL` line per check and exits 1. A row it cannot synthesize is reported
with the rule that blocks it, which also exposes unsatisfiable rules.

## Authority

The projection only reads the source and writes the output directory. The
generated server listens where its operator tells it to and reads and writes
only its data directory. It has no outbound network access, child processes,
or other authority, and the compiler grants none. The one exception is
`--self-test`. It runs the same server file as a child process on an
ephemeral loopback port with a fresh temporary data directory, or a given
empty one. It drives that child with loopback requests and removes the
temporary directory afterwards.

## Non-claims

No authentication, styling system, localisation, pagination on the server,
transactions across rows, or schema migration of an existing `db.json` after
fields change. Validation rules see one row; cross-row rules are not
expressible. No hosted, browser-automation, or production evidence is claimed.
The browser UI is exercised by its own module code only.

## Evidence

`src/webapp/tests.rs` covers the projection: entities, references, rules,
computed fields and helpers in `schema.js`; determinism; `SPX-WA102`,
`SPX-WA103`, `SPX-WA104`, and `SPX-WA105`; verifier errors still rejecting the
module; and the quick-reference example projecting and staying canonical.
`benchmarks/webapp-tokens-v1` records an end-to-end smoke run of the
generated TeamDesk server and a native-versus-JavaScript agreement check on
its computed fields.
