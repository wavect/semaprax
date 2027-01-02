# Webapp client v1

[Declared HTTP paths](WEBAPP-ROUTES-V1.md) replace automatic action paths
when a module supplies WebRoute declarations. Check the entity’s handlers
for typed views and actions, their access and their exact URLs.

Status: additive compiler projections with local Web and Rust evidence.

Audience: Rust application developers, HTTP client authors and agents.

## Start with the checked application

From the repository root, inspect [Workboard](../examples/webapp/workboard.spx)
and generate a Rust module for a separate consumer.

```sh
semaprax webapp examples/webapp/workboard.spx --api --json
semaprax webapp examples/webapp/workboard.spx --rust-client
```

Each command verifies the same single source as the [webapp generator](WEBAPP-PROJECTION-V1.md)
and writes one projection to stdout. Use the JSON and Rust modes separately.
Omit `-o`/`--output` for both. For a [pinned Rust client](#pin-the-deployed-projection),
use `--title` to match a custom application title. Conflicting modes and `--json` without
`--api` are usage errors (exit 2). Neither mode starts a server,
runs Cargo, sends a request or writes an application directory. Check the exit status before replacing a previous artifact.
Library users can call `semaprax::webapp::api_json(&path)` or
`semaprax::webapp::rust_client(&path)`. Both recheck the source snapshot
before returning. Plain `--api` still prints a human summary. The [native Rust SDK](NATIVE-RUST-INTEROP-V1.md)
continues to provide in-process calls for a different use case.

A missing value after `--title`, `-o` or `--output` stops the command
before generation (exit 2). A Web option such as `--api` cannot serve as
that value. To generate an app in a directory literally named `--api`,
use `-o ./--api`. Other dash-prefixed names such as `-demo` work as usual.

## Look up Rust names

For a compact reference, use `--rust-api`. To find the inputs for a
Workboard task action, run this command from the repository root.

```sh
semaprax webapp examples/webapp/workboard.spx --rust-api --entity task
```

The report begins with the module and SHA-256 digest of the complete
source file. It lists the common request builders once, then the Rust
enum spellings and entity modules. For example, these two lines show
how to construct the input to `task::actions::add_points::request`.

```text
mod task [read-write]
  actions::add_points::Input {input_amount:i64}
```

Read this as a reference. Use `--rust-client` to generate compilable
code. The `?` after a builder marks a fallible call. The arrow shows the
type obtained after sending and decoding the request. The transport
and server still control authorization and access.

- A `Row` contains `id: i64`, the fields listed under `Fields` or
  `Stored`, and the computed results. A `Computed` entry such as
  `remaining:i64` means the row has `remaining: client::Computed<i64>`.
  Each row field has a corresponding `Column` variant.
- A `labeled_window columns` line lists the reference columns that
  [support label lookup](#read-a-window-with-reference-labels).
- A `links groups` line lists incoming entity and field pairs in response order.
- A read-only account module lists `Stored` and has no `Fields` type
  or write methods. A read-write module exposes write builders to
  the caller. It cannot grant permission to execute a write.
- `Filters` and action `Input` lines use the exact Rust field names,
  including [escaped names](#names-and-compatibility). An escaped
  entity module also shows the original path to use with `--entity`.

Library callers can use `semaprax::webapp::rust_api(&path, &["task"])`.
An empty slice selects all entities. The reference uses the checked
model and Rust name mapping directly. Source drift before the final
snapshot check refuses the report.

## Generate a read-only Rust client

For a dashboard, add `--read-only` to either Rust command. For example,
use the same selection to inspect the interface and generate the code.

```sh
app=benchmarks/webapp-tokens-v2/semaprax/teamdesk.spx
semaprax webapp "$app" --rust-api --read-only --entity task
semaprax webapp "$app" --rust-client --read-only --entity task
```

Omit `--entity task` to include all entities. The library equivalents are
`semaprax::webapp::rust_reader_api(&path, &["task"])` and
`semaprax::webapp::rust_reader(&path, &["task"])`. Pass `&[]` for all entities.

The reference lists stored columns under `Stored`. The client keeps typed
rows, filters, pages, sorted windows, display labels, CSV, source checks
and both transport adapters. For example, a dashboard can call
`task::labeled_window(1, &filters, None)?` without generating project or
member modules. Every request builder uses GET. The output omits write
fields, encoders, actions, snapshots and guarded mutations.

This flag limits the generated interface. It leaves the application,
server permissions and credentials unchanged. Use credentials with the
appropriate read permissions in your transport. Repeating the flag or
combining it with a non-Rust mode is a usage error.

## Select entities

Use the exact route segment shown by `--api`. For example, a TeamDesk
client that reads tasks and posts comments can generate both modules
without including billing, assets or other unrelated types.

```sh
app=benchmarks/webapp-tokens-v2/semaprax/teamdesk.spx
semaprax webapp "$app" --api --entity task
semaprax webapp "$app" --api --json --entity task --entity comment
semaprax webapp "$app" --rust-api --entity task --entity comment
semaprax webapp "$app" --rust-client --entity task --entity comment
```

All four commands validate the **entire application** first. Selection
preserves declaration order, even when flags appear in reverse order.
Scoped JSON includes a top-level `selection` array of entity paths.
The account metadata and shared routes still apply. A reference such as
`project_id` keeps its target path in JSON and its positive ID in Rust.
Include `--entity project` to get that module too. The generator includes
the enums used by the selected fields, computed values and action inputs.
The digest always covers the original source file. Selection changes
client output only. The server still enforces access to every route.

Choose one output mode from `--api`, `--api --json`, `--rust-api` and
`--rust-client`. Both Rust modes reject `--json` and output directories.
Only `--rust-client --pin-projection` accepts a selection with `--title`.
Unknown and repeated paths give `SPX-WA107`. Missing values and selections
with `-o` are usage errors. Supply exactly one output mode.
Library callers can use
`project_client(&path, ClientProjection::Rust, &["task", "comment"])`
from `semaprax::webapp`. The other formats are `Api` and `ApiJson`.
An empty slice selects everything and omits the JSON `selection` key.

## Read the contract

Require `schema` equal to `semaprax.webapp-api.v1`. The `module` and
`source_digest` identify the input. The digest is `sha256:` followed by the
lowercase SHA-256 of the exact source bytes. Compare these with the generated
Rust constants `MODULE` and `SOURCE_DIGEST`. A digest match identifies source
bytes only. It cannot authenticate a running server or detect a different
compiler version. Regenerate both projections with the deployed application's
source and compiler when the contract changes.

- Each `entities` entry gives the record name, route segment `path`, stored
  `fields`, read-only `computed` fields and named `actions`. Each action has
  its own ordered `inputs`, method, `path`, `guarded_path` and success status.
  In `preconditions.row_match`, `required_on` names the exception to the
  optional default. Only `guarded_action` requires a digest by default.
  Deployment policy can also require guards on all existing-row writes. If an
  older contract lacks `guarded_path`, treat guarded actions as unavailable.
- A `ref` field names its target entity path in `ref`. An `enum` field names
  a case list in `enums`. Only payload-free variants used in the wire types
  appear there. Helper functions, policy bodies, presentation records and
  partial change records have no separate endpoints.
- `read_policy` and `write_policy` indicate whether policies exist. They
  cannot predict access for a particular caller. `account` is null for apps
  without accounts. Otherwise it identifies the account entity and its
  login field. `account.password` describes write-only password requirements.
  The contract contains no passwords, sessions or row data.
- In account apps, `routes.session.signed_in_headers` describes
  `X-Semaprax-Session-Remaining-Ms` for [signed-in session discovery](WEBAPP-PROJECTION-V3.md#expiry-in-an-open-tab).
  It is a response duration. Never send it as a credential or session pin.
- `routes` supplies shared templates. Substitute the entity's exact path
  segment and a positive decimal row ID. The `list`, `page` and `window`
  query templates advertise `filter.{bool_field}` as `true_or_false`.
  They also advertise `filter.{ref_field}` as `positive_i64`. Substitute
  the stored field's wire name. `preconditions`, `authority` and
  `wire` describe request requirements and representation limits.

### Discover serving requirements

Use the [OpenAPI generator](../scripts/webapp_openapi/README.md) to combine
the complete inventory with the verified files of one deployment. For
custom clients, read `preconditions` from the full or scoped inventory.
Each `serving_policy` describes a startup switch and its default.
`serving.active_settings` is `not_recorded`. Only deployment configuration
and actual responses can establish which switches are active.

- Take `X-Semaprax-Projection` from the verified site's `projectionDigest`.
  It covers the schema body including the title and bundled runtime as
  well as the source. Never substitute `source_digest`. Under
  `--require-projection`, a missing pin is accepted only for readiness.
  An incorrect pin fails with 412 even there. The source mismatch header
  distinguishes either deployment mismatch from a stale row.
- For account applications, fetch the session pin after signing in.
  `--require-session-pin` applies to dependent requests, including setup
  writes and logout. Discovery, login, CSRF and readiness are exempt.
  Neither projection nor session enforcement has a discovery header.
- On a GET, `X-Semaprax-Require-Row: 1` advertises `--require-row-guards`.
  Supply the detail digest on PUT and DELETE. Ordinary action URLs return
  428 even with a digest under this policy. Use the guarded path. A missing
  or stale digest there gives 412. `X-Semaprax-Require-Create-Ticket: 1`
  separately advertises required tickets on ordinary creates.
- Read `cookie` for HTTP and `tls_cookie` for direct HTTPS on the CSRF
  and, when present, session entries. Let the client cookie jar enforce
  their origin and transport scope. The inventory never issues tokens.

### Resource operations

| Operation | Method and path | Success | Rust builder |
| --- | --- | --- | --- |
| List readable rows | `GET /api/{entity}` | 200, array | `list()` or `filtered(&filters)` |
| Export filtered rows | `GET /api/{entity}?format=csv` | 200, CSV text | `csv(&filters)` |
| [Readiness](WEBAPP-PROJECTION-V3.md#check-readiness) | `GET` or `HEAD /api/~ready` | 204, empty, no session required | HTTP only |
| Dashboard totals | `GET /api/~dashboard` | 200, [all entity tiles](WEBAPP-VIEWS-V1.md#dashboard-response) | HTTP only |
| Display labels | `GET /api/~labels?entity={entity}` | 200, [one label group](WEBAPP-PROJECTION-V3.md#display-labels) | `labels()` |
| Read a page | `GET /api/{entity}/page?limit=N` | 200, rows and cursor | `page(limit, after, &filters)` |
| Browser list | `GET /api/{entity}/window?page=N` | 200, [page, total and rows](WEBAPP-PROJECTION-V2.md#read-a-browser-list-page) | [`window(page, &filters, sort)`](#read-a-sorted-window-from-rust) |
| Read one | `GET /api/{entity}/{id}` | 200, row | `get(id)` |
| Create | `POST /api/{entity}` | 201, new row | `create(&fields)` |
| [Create once per draft](#create-once-from-rust) | `POST /api/{entity}/once` | 201, new row | `ticket.create(&fields)` |
| [Check a create](#create-once-from-rust) | `GET /api/{entity}/once` | 200, ticket state | `ticket.status()` |
| Replace | `PUT /api/{entity}/{id}` | 200, updated row | `replace(id, &fields)` |
| Delete | `DELETE /api/{entity}/{id}` | 204, empty | `delete(id)` |
| Perform a declared action | `POST /api/{entity}/{id}/actions/{verb}` | 200, updated row | `actions::<verb>::request(id, &input)` |
| [Act on a reviewed row](#guard-an-action-from-rust) | `POST /api/{entity}/{id}/actions/{verb}/guarded` | 200, updated row | `actions::<verb>::guarded(&snapshot, &input)` |
| Incoming links | `GET /api/{entity}/{id}/links` | 200, [readable links by field](WEBAPP-PROJECTION-V3.md#incoming-links) | HTTP only |
| Preview incoming links | `GET /api/{entity}/{id}/links?limit=N` | 200, [readable totals and up to N labels per field](WEBAPP-PROJECTION-V3.md#incoming-links) | HTTP only |
| Row history | `GET /api/{entity}/{id}/history` | 200 | HTTP only |
| Audit | `GET /api/audit` | 200 | HTTP only |
| CSRF discovery | `GET /api/session/csrf` | 200 | [Writer](#obtain-a-csrf-token) with `client::csrf()` or [`prepare_create()`](#create-once-from-rust) |
| Discover a signed-in session | `GET /api/session` | 200 | [Reader or writer with `--sessions`](#sign-in-and-confirm-the-account) |
| Sign in | `POST /api/session` | 200 | [Writer with `--sessions`](#sign-in-and-confirm-the-account) |
| Sign out this session | `DELETE /api/session` | 204, keeps other sessions | [Writer with `--sessions`](#manage-sessions-from-rust) |
| End other sessions | `DELETE /api/session/others` | 204, keeps the requesting session and its expiry | [Writer with `--sessions`](#manage-sessions-from-rust) |
| [Review or end all sessions](WEBAPP-PROJECTION-V3.md#review-and-end-all-sessions) | `GET` or `DELETE /api/session/all` | 200 with active count and current session times, or 204 on revocation | [Opt in with `--sessions`](#manage-sessions-from-rust) |
| [Change your password](WEBAPP-PROJECTION-V3.md#change-your-password) | `POST /api/session/password` | 204, empty, all sessions ended | [Writer with `--sessions`](#change-a-password-from-rust) |

Check for `routes.links.query.limit` before requesting a preview. Older
servers reject the query. Use a literal decimal from 0 through 25 with
no leading zeros. Each group in `wire.links.limited` includes the exact
readable match count as `total`. Use `limit=0` for counts alone. Omitting
the query keeps the original response with all labels and no `total`.
Keep a response byte limit because a single label can be large.

The dashboard always covers the application, even when a client
inventory selects a subset. Account entities expose only read operations
in Rust. Account creation over HTTP requires a password
outside setup. Account updates can omit it to retain the existing password.
A supplied password must be a string of at least eight UTF-8 bytes.

## Use the Rust module

Save successful `--rust-client` output as `src/web.rs` in a Rust consumer.
Use `serde` 1 with the `derive` feature and `serde_json` 1 with
`float_roundtrip` for correctly rounded floating-point reads. The generated
file needs neither the SEMAPRAX compiler nor a network library at runtime.
This consumer in `src/main.rs` prepares two requests. It uses example server
responses to exercise decoding without sending either request.

```rust
mod web;

use web::{client, enums::Stage, task};

fn new_task() -> Result<client::Request<task::Row>, client::Error> {
    task::create(&task::Fields {
        title: "Check the invoice".into(),
        points: 9_007_199_254_740_993,
        stage: Stage::Open,
        review: Stage::Open,
    })
}

fn add_points(id: i64) -> Result<client::Request<task::Row>, client::Error> {
    use task::actions::add_points;
    add_points::request(id, &add_points::Input { input_amount: 2 })
}

fn main() -> Result<(), client::Error> {
    let create = new_task()?;
    assert_eq!(create.method(), "POST");
    assert_eq!(create.path(), "/api/task");
    let row = create.decode(201, br#"{"id":7,"title":"Check the invoice","points":9007199254740993,"stage":"Open","review":"Open"}"#)?;
    let action = add_points(row.id)?;
    assert_eq!(action.path(), "/api/task/7/actions/add_points");
    let changed = action.decode(200, br#"{"id":7,"title":"Check the invoice","points":9007199254740995,"stage":"Open","review":"Open"}"#)?;
    assert_eq!(changed.points, row.points + 2);
    Ok(())
}
```

Workboard's `add_points` requires an open task and a positive amount.
For this example the caller must be a signed-in non-viewer after setup.
The server checks permissions and conditions on the current row. A zero-input action
such as `complete` takes its own `Input {}`, which serializes to `{}`.
Send exactly the declared input keys. Use all stored fields for create
and replacement, even when a [browser form](WEBAPP-VIEWS-V1.md) supplies
defaults. The server assigns the ID and evaluates computed fields.

IDs and references are positive. They and other integer values travel as
exact JSON numbers. Use
`i64` throughout, including above 2⁵³. Avoid intermediate floating-point
conversion. A float input must be finite. Booleans map to `bool`, text to
`String`, one Unicode scalar to `char` and an enum to its exact case string.
For example, `"High"` decodes to `Priority::High`. An unknown spelling,
integer ordinal or tagged object such as `{"High":null}` is invalid.
Generated enums support `TryFrom<String>`. The JSON decoder can also
match borrowed and transient strings directly. It accepts a JSON escape
when it decodes to the exact case name. The JSON reader may still need
scratch space for escapes.

A computed output is `client::Computed<T>`, either `Value(T)` or
`Error { error: String }`. A computed error can accompany a successful
row read. Computed fields are absent from `Fields`.

## Use one Rust transport

A host can implement one function for reads, actions and guarded writes.
For example, this Workboard caller uses the same transport for both
requests. The GET supplies the stored row and its digest. The replacement
sends the digest back so a concurrent edit causes a refusal.

```rust
use web::{client, task};

fn rename<E>(
    id: i64,
    title: String,
    mut send: impl FnMut(client::Outgoing<'_>) -> Result<client::Response, E>,
) -> Result<task::Row, client::SendError<E>> {
    let saved = task::snapshot_with(id, &mut send)?;
    let mut fields = saved.fields();
    fields.title = title;
    saved.replace(&fields)?.send_with(send)
}
```

For a single read use `task::get(id)?.send_with(send)`. The callback
gets a borrowed `Outgoing`. Send its `method`, relative `path`, optional
`body` bytes and every pair in `headers()` to your chosen origin. The
first pair pins the SEMAPRAX source. A [pinned client](#pin-the-deployed-projection)
adds the projection second. The row guard follows when present, then the
[session pin](#bind-an-outgoing-request-to-a-session) if supplied.
The callback supplies the remaining [session and CSRF information](#keep-transport-and-authority-separate)
and limits response bytes before buffering them.

Return a `client::Response` from that exchange. Set `status` to the HTTP
status, `body` to the original bytes, `row` to the value of
`client::ROW_HEADER` and `source_mismatch` to the value of
`client::SOURCE_MISMATCH_HEADER`. Use `None` for absent headers.
Reject repeated values in the transport. Never silently keep only the
first occurrence.

| Outcome | Result |
| --- | --- |
| Local validation fails before dispatch | `SendError::Client(error)` with no transport call |
| Transport returns an error | `SendError::Transport(error)` preserves the host error |
| HTTP 412 with source or projection mismatch marker `1` | `SendError::SourceChanged` |
| Any other response carrying that marker header | `SendError::Client(Error::InvalidResponse)` |
| HTTP 412 without a marker | `SendError::Client(Error::Status(412))` |
| Successful HTTP status | Existing body, ID and snapshot checks apply |

Each `send_with` consumes the request and invokes the callback once.
The client never retries. A connection error can follow a committed
write. Check the server state before deciding what to do next.
See the [complete Rust adapter](../platform-tests/webapp-browser-v1/rust-client/src/main.rs)
and its [authenticated transport](../platform-tests/webapp-browser-v1/rust-client/workboard.mjs).

### Borrow an async transport

With Rust 1.88, the repository baseline, the same Workboard operation
can borrow a mutable transport across the read and guarded write.
The callback can borrow the outgoing body and headers across an
`.await` while it uses host state such as a cookie jar.

```rust
use web::{client, task};

pub async fn rename_async<E>(
    id: i64,
    title: String,
    mut send: impl std::ops::AsyncFnMut(client::Outgoing<'_>) -> Result<client::Response, E>,
) -> Result<task::Row, client::SendError<E>> {
    let saved = task::snapshot_with_async(id, &mut send).await?;
    let mut fields = saved.fields();
    fields.title = title;
    saved.replace(&fields)?.send_with_async(send).await
}
```

Both `Request` and `Guarded` support `send_with_async`. The same source
and row headers, validation and error mapping above apply. The host runs
the future and supplies all I/O and authorization. The client adds no
executor, boxing requirement or dependency.

Dropping the future before its first poll sends nothing. After dispatch,
cancellation can leave the outcome unknown. The client never retries or
rolls back a write. Read the current row before considering another edit.

## Read display labels from Rust

Use `web::task::labels()` to populate a selector. The request works in
the full module and a `--entity task` client. The transport supplies the
cookie, session precondition and response size limit, just as for
`task::list()`. The response contains only readable IDs and display text.

```rust
fn choices(status: u16, body: &[u8]) -> Result<Vec<web::client::Label>, web::client::Error> {
    let request = web::task::labels();
    assert_eq!(request.path(), "/api/~labels?entity=task");
    request.decode(status, body)
}
```

Each `Label` exposes `id: i64` and `label: String`. Use the ID as the
selection key. Display strings can repeat and must be treated as text.
The decoder requires exactly the requested group with unique positive
IDs and rejects extra fields. Entities without a stored string field
require the exact `#<id>` fallback. HTTP callers can request
[multiple groups](WEBAPP-PROJECTION-V3.md#display-labels) in one read.

## Read related labels and counts from Rust

Generate a client for the parent alone. For example, the Lesson app
defines a Topic with related Lesson records.

```sh
semaprax webapp platform-tests/webapp-browser-v1/lesson.spx --rust-client --read-only --entity topic
```

With the [same caller-supplied transport](#use-one-rust-transport), ask
for five labels per field. For counts alone pass zero.

```rust
let groups = topic::links(topic_id, 5)?.send_with(&mut send)?;
for group in groups {
    println!("{}.{} ({})", group.entity, group.field, group.total);
    for label in group.labels {
        println!("{} {}", label.id, label.label);
    }
}
```

Each `client::LinkGroup` holds the child route and field as static strings,
a readable total (`u64`) and a `Vec<client::Label>` in collection order.
Both Rust modes emit `links` only for parents with incoming fields, including
self-references. The generator retains these facts even when the child
module is omitted. A nonpositive ID gives `InvalidId`. A limit above 25
gives `InvalidLimit`. The builder always supplies a limit.

The decoder requires the [complete ordered group list](WEBAPP-PROJECTION-V3.md#incoming-links).
It reads at most 25 labels per group, checks the exact requested count,
rejects totals above 2⁵³ − 1 and requires distinct positive IDs within
each group. It verifies numeric fallback labels. The server controls
visibility and display text. Set transport byte limits for long labels.
For full rows, select the child module too and filter by the parent's ID.

## Filter and export from Rust

Pass the same typed filters to a complete list, CSV export or page.
The generated builders percent-encode the text and use the exact enum
case spelling. The server checks permissions on every read.

```rust
use web::{enums::Stage, task};

let filters = task::Filters {
    search: Some("review + docs".into()),
    stage: Some(Stage::Open),
    ..Default::default()
};
let records = task::filtered(&filters);
let export = task::csv(&filters);
assert_eq!(records.path(), "/api/task?q=review%20%2B%20docs&filter.stage=Open");
assert_eq!(export.path(), "/api/task?format=csv&q=review%20%2B%20docs&filter.stage=Open");
```

Workboard's `member` module can select inactive members using the same
builders. Each stored boolean adds an `Option<bool>` in both regular
and read-only clients. `None` omits the filter.

```rust
let inactive = web::member::Filters {
    active: Some(false),
    ..Default::default()
};
assert_eq!(web::member::filtered(&inactive).path(), "/api/member?filter.active=false");
```

For TeamDesk, use the same project ID in the list and the CSV export.
The generated `ReferenceId` checks positivity once and preserves every
digit of an `i64`. Zero and negative inputs return `client::Error::InvalidId`.

```rust
use web::{client, expense};

let project = expense::Filters {
    project_id: Some(client::ReferenceId::new(27)?),
    ..Default::default()
};
assert_eq!(expense::filtered(&project).path(), "/api/expense?filter.project_id=27");
assert_eq!(expense::csv(&project).path(), "/api/expense?format=csv&filter.project_id=27");
```

The same `Filters` value works for cursor pages and sorted windows.
The filter matches the ID on readable rows. The target's own read
policy still controls whether the server sends a label.

Regenerate the server and client together. An older server rejects the
new explicit filter. When updating an exhaustive Rust `Filters` literal
for an entity with stored booleans or references, add the new fields or finish the
literal with `..Default::default()` to preserve the previous selection.

Send each request through your own transport and cap the response
before decoding. `records.decode(status, bytes)` checks the same typed
rows as `list()`. `export.decode(status, bytes)` returns the original
UTF-8 text including quoting and CRLF. It checks status, UTF-8, the
exact ordered header and final CRLF. It does not parse individual CSV
records. Use JSON for typed values and [pages](#read-a-page-from-rust)
to limit how many records a request returns.

## Read a page from Rust

Build a [page request](WEBAPP-PROJECTION-V2.md#read-a-page-of-records)
with the generated field and case names. Here the host supplies a
`send` function, including the session pin and a response byte limit.

```rust
use web::{client, enums::Stage, task};

fn open_tasks(
    mut send: impl FnMut(client::Request<client::Page<task::Row>>)
        -> Result<client::Page<task::Row>, client::Error>,
) -> Result<(), client::Error> {
    let filters = task::Filters {
        search: Some("review".into()),
        stage: Some(Stage::Open),
        ..Default::default()
    };
    let mut after = None;
    loop {
        let page = send(task::page(25, after, &filters)?)?;
        for task in page.rows {
            println!("{}", task.id);
        }
        let Some(next) = page.next_after else { break };
        after = Some(next);
    }
    Ok(())
}
```

The generated module percent-encodes each query component. It returns
`InvalidLimit` for a size outside 1–100 and `InvalidId` for a nonpositive
cursor. The decoder requires both keys in the envelope, one object per
row, increasing positive IDs after the requested cursor and at most
the requested row count. A non-null cursor must equal the final ID on
a full page and permit a larger signed 64-bit ID. Only the server can
decide if another readable match exists. The caller chooses how many
pages to request.

The decoder rejects an oversized page before decoding the first row
beyond the requested limit. A [sorted window](#read-a-sorted-window-from-rust)
stops before row 26. Both return `Error::InvalidResponse` without a partial
result. The caller still needs to bound response bytes before buffering,
individual row sizes and total calls. The row count alone cannot bound
the size of a single string.

`Filters::default()` selects no filters. The `search` member holds text
for `q`. A stored enum, boolean or reference named `search` gets the Rust filter
name `spx_736561726368` and the wire key `filter.search`. The corresponding
row field keeps its original name.

## Read a sorted window from Rust

The `window` builder requests the ordinary three-field response.
Use [`labeled_window`](#read-a-window-with-reference-labels) to read
the page and its displayed reference labels together.

Use `window` when you need the exact readable total and a numbered
[page of up to 25 rows](WEBAPP-PROJECTION-V2.md#read-a-browser-list-page).
For example, the following Workboard request asks for the second
page of open tasks with the largest point estimates first.

```rust
use web::{client::{Error, Sort}, enums::Stage, task};

fn ranked() -> Result<(), Error> {
    let filters = task::Filters {
        stage: Some(Stage::Open),
        ..Default::default()
    };
    let request = task::window(2, &filters, Some(Sort::Desc(task::Column::points)))?;
    assert_eq!(request.path(), "/api/task/window?page=2&filter.stage=Open&sort=points&dir=desc");
    Ok(())
}
```

Pass `None` to keep collection order or `Some(Sort::Asc(column))` to
sort ascending. Each entity has its own `Column` variants for `id`,
stored fields and computed results, even if a browser table omits
a field. Use the Rust row field spelling. The builder sends the
original wire name. A page outside 1–2,147,483,647 gives
`Error::InvalidPage` before dispatch. Include this case when updating
an exhaustive match on `client::Error`.

Use `send_with`, `send_with_async` or `decode` as for other reads.
The result is `client::Window<task::Row>` with `page: u32`, `total: u64`
and `rows: Vec<task::Row>`. The server clamps a high request to the
last page, or page 1 with zero rows for an empty result. Always use
the returned page number. Changes between reads can move rows.

The decoder checks the envelope, clamping, exact row count, distinct
positive IDs and adjacent sort order. It compares exact integers,
treats both floating-point zeros as equal and orders text, characters
and enum spellings by UTF-16 code units. Computed failures tie after
values ascending and before them descending. The client cannot
independently verify permissions, totals, tie order or rows outside
the response. Keep a response byte limit in the transport. A sorted
window can require the server to rank all matching rows. Use
[`page`](#read-a-page-from-rust) to walk the collection by ID.

## Read a window with reference labels

For a TeamDesk task list, request the first 25 tasks and look up the
project name without loading every project. Generating just
`--rust-client --entity task` is enough.

```rust
use web::{client, task};

fn first_project(status: u16, body: &[u8]) -> Result<Option<String>, client::Error> {
    let request = task::labeled_window(1, &Default::default(), None)?;
    assert_eq!(request.path(), "/api/task/window?page=1&labels=page");
    let page = request.decode(status, body)?;
    Ok(page.label(0, task::Column::project_id).map(str::to_owned))
}
```

The request takes the same filters and sort as `window` and supports
the same synchronous and asynchronous transports. The result is a
`client::LabeledWindow<task::Row>`. Read `page.window.rows`,
`page.window.page` and `page.window.total` as usual. The index passed
to `label` is zero-based within those rows. It returns `Option<&str>`.
An out-of-range index, a column without a displayed reference or an
unavailable target returns `None`. An empty display string is `Some("")`.
Render labels as text and keep using the exact row ID for identity.

Only modules with displayed reference fields have this builder.
Check `--rust-api` for the columns. They include references needed by
workflow board tags, even when omitted from a custom table. The
[page label contract](WEBAPP-PROJECTION-V3.md#labels-for-one-list-page)
must be present on the server. Look for `routes.window.query.labels`
equal to `page`. The two window decoders reject each other's envelopes.

In addition to the ordinary window checks, the decoder bounds the
group count by the displayed targets and each label list by 25 entries.
Each target has one `<path>_id` field. The decoder requires every group
in schema order, including empty groups, and accepts only distinct IDs
in first-use order within the page. Numeric labels must match `#<id>`.
The server decides which targets are readable. The client cannot
authenticate display text or tell why an ID was omitted. Keep byte
limits in the transport since individual labels can be large.

## Names and compatibility

The Rust module uses entity route segments, action verbs, field names and
the original enum and case names. A name passes through when it begins
with an ASCII letter, uses only ASCII letters, digits and underscores,
fits the 128-byte identifier bound and needs no Rust keyword escape.
The generator also reserves the prefix `spx_` and the names `client`,
`enums`, `serde`, `std`, `core`, `union`, `macro_rules`, `raw`, `safe`, `auto`
and `default`. Other spellings, including leading underscores and reserved
names, become `spx_` plus the lowercase hexadecimal UTF-8 bytes. For
example, `type` becomes `spx_74797065`. Wire names remain unchanged.

`list()` and `filtered` return a `Request<Vec<Row>>` directly. The `csv`
and `labels` builders return `Request<String>` and `Request<Vec<client::Label>>`.
Other request builders return `Result<Request<T>, client::Error>`, with
`T` equal to `Row`, `client::Page<Row>`, `client::Window<Row>` or `()`
for delete. The `links` builder returns a request for `Vec<client::LinkGroup>`.
A nonpositive path ID gives `InvalidId`. Serialization errors such
as nonfinite floats and nonpositive references give `InvalidBody`.

The request builder accepts up to 1,048,576 encoded JSON bytes, including
quotes, escapes and UTF-8. Create, replace, guarded replace and action
requests use the same [bounded buffer](../platform-tests/webapp-browser-v1/README.md#rust-request-buffer).
If a chunk would exceed the limit, the encoder discards it and all later
chunks. It still validates later fields. An invalid field therefore gives
`InvalidBody` even after overflow. Otherwise an oversized body gives
`BodyTooLarge`. Neither failure produces a request. Caller-owned strings
and time spent encoding them remain the caller's responsibility.

Send `method()`, `path()` and the optional JSON bytes from `body()` without
re-encoding them. Cap response bytes in the transport before calling
`decode(status, bytes)`. Pass the actual status. A mismatch with
`expected_status()` returns `Error::Status(actual)`. An invalid success
body returns `Error::InvalidResponse`. Rows must be objects with the exact
fields and positive IDs. Lists require distinct IDs. Detail, replacement
and action replies must match the requested ID. A successful delete must
have an empty body. Even a new computed field can make a previous Rust
client reject a response. Deploy matching schemas and clients together.

## Obtain a CSRF token

Writers can use `client::csrf().send_with(send)?` before signing in,
signing out or changing a row. This works with or without accounts.
The async form is `client::csrf().send_with_async(send).await?`. The
generated GET carries the same source and optional projection pins as
other requests. Preserve the seed cookie in the host's cookie jar.

The result is a `client::CsrfToken`. Add its `header()` pair once to the
mutation's outgoing headers. The token must be a string of 64 lowercase
hexadecimal digits in a JSON object with exactly one `token` field.
A malformed response gives `Error::InvalidResponse`. Only the server
can check the token against the cookies. Refresh it when the session
changes. Keep the token and cookie out of logs.

## Create once from Rust

A lost reply can leave the client unsure whether the server created a row.
Request a [single-use ticket](WEBAPP-PROJECTION-V3.md#one-create-per-draft)
before the first write. The ordinary `task::create` remains available for
clients using the collection endpoint. When the deployment
[requires a create ticket](WEBAPP-PROJECTION-V3.md#require-a-create-ticket),
an ordinary create without that header gets 428. Check for
`X-Semaprax-Require-Create-Ticket: 1` on API GETs. Using the ticket builder
works under either policy.

Use `task::prepare_create()` to obtain the CSRF token and typed ticket
from one GET. The generated request adds `task::CREATE_FOR`. Forward
`out.headers()` once, applying `with_session` first for a pinned session.
Keep the seed cookie. Return a `client::TicketReply` containing the
[ordinary response](#use-one-rust-transport) and a `Vec<String>` of all
`X-Semaprax-Create-Ticket` values from that same exchange. A missing,
repeated, combined or malformed ticket fails before either value is
returned. The async form is `task::prepare_create().send_with_async(send).await?`.

```rust
use web::{client, task};

fn reserve<E>(
    send: impl FnOnce(client::Outgoing<'_>) -> Result<client::TicketReply, E>,
) -> Result<(client::CsrfToken, client::CreateTicket<task::Row>), client::SendError<E>> {
    task::prepare_create().send_with(send)
}
```

Retain both values with the draft. Forward `out.headers()` from the
ticketed POST and add the token's `header()` once. The ticket is
separate from any row guard. A low-level transport can still add
`task::CREATE_FOR` to CSRF discovery and feed the single
`client::CREATE_TICKET_HEADER` value to `task::create_ticket`.
Never substitute an ordinary create on failure.

When regenerating writer clients, include the new `create_for` field
in exhaustive `Outgoing` patterns or use `..`. Code that forwards
`headers()` already includes the field when applicable.

```rust
use web::{client, task};

fn prepare(
    ticket: &client::CreateTicket<task::Row>,
    fields: &task::Fields,
) -> Result<client::Guarded<task::Row>, client::Error> {
    ticket.create(fields)
}
```

The client never retries automatically. If you choose to resubmit after an
uncertain result, reuse the **same ticket**, CSRF seed and session. The
server checks the ticket again immediately before publication. A used or
stale ticket yields `Error::Status(409)`. Review current data before
starting another draft. A 428 means the required header was missing.
A new ticket is an independent write. The ticket grants no permissions
and does not recover the response body.

To [check a submission](WEBAPP-PROJECTION-V3.md#check-a-submission-without-resending-it)
without resending fields, call `ticket.status().send_with(send)` or
`ticket.status().send_with_async(send).await`. The request is a
`client::Guarded<bool>`. Forward its ticket header, the same cookies
and any session pin. No CSRF token is needed for this GET.

`Ok(true)` confirms one commit for this ticket. `Ok(false)` is a snapshot
and an earlier request could still commit. Errors, including a 409 or
a malformed reply, leave the outcome unknown. Checking neither renews
the ticket nor recovers the submitted fields.

The machine-readable inventory exposes `routes.create_once`,
`routes.create_status` and `preconditions.create_ticket`. Only writable
entities expose these builders. The [live Rust session test](../platform-tests/webapp-browser-v1/rust-client/src/bin/session_client.rs)
checks both states across a create with session and projection pins,
then verifies duplicate rejection.

## Edit a row from Rust

Send `task::get(id)?` using your transport. Keep the status, original
response bytes and `client::ROW_HEADER` value from that **same response**
together. The header is `X-Semaprax-Row`, also named by
`preconditions.row_match.detail_header` in the JSON contract.

```rust
use web::{client, task};

fn rename(
    id: i64,
    status: u16,
    body: &[u8],
    header: Option<&str>,
    title: String,
) -> Result<client::Guarded<task::Row>, client::Error> {
    let original = task::snapshot(id, status, body, header)?;
    let mut draft = original.fields();
    draft.title = title;
    original.replace(&draft)
}
```

`original.row()` borrows the decoded row. `fields()` copies only the
stored fields that can be submitted. For a deletion use `original.delete()?`.
The snapshot checks the status, body, ID and header format. A missing
header or anything other than 64 lowercase hexadecimal digits on a
successful read gives `InvalidResponse`. The client trusts the transport
to pair the header with the right response.

**Send the header returned by `guarded.header()` with the write.** It
supplies the name `X-Semaprax-If-Row` and the digest. The other request
methods and response decoding work as above. Omitting that header on PUT
or DELETE skips the comparison by default. With
[`--require-row-guards`](WEBAPP-PROJECTION-V3.md#require-row-guards)
the same omission gives `Error::Status(428)` after access checks. If a
supplied digest no longer matches, decoding gives `Error::Status(412)`. Fetch the
latest row and review the draft before sending another write. The
[stored-row digest](WEBAPP-PROJECTION-V1.md) excludes computed fields
and cannot detect a change that was reversed. Account clients remain
read-only. See the [complete Rust caller](../platform-tests/webapp-browser-v1/rust-client/src/main.rs)
and [loopback transport](../platform-tests/webapp-browser-v1/rust-client/workboard.mjs).

## Guard an action from Rust

If your decision depends on the values you read, pass the snapshot from
that detail response to `guarded`. For example, prepare a two-point
increase only for the task you reviewed.

```rust
use web::{client, task, task::actions::add_points};

fn increase(
    snapshot: &client::Snapshot<task::Row>,
) -> Result<client::Guarded<task::Row>, client::Error> {
    add_points::guarded(snapshot, &add_points::Input { input_amount: 2 })
}
```

Send the result with `send_with` or `send_with_async` to include the
source, any projection pin and the row header. The guarded action requires `X-Semaprax-If-Row`.
A missing, malformed or stale row digest gives HTTP 412 without a write
or audit entry. Review a fresh snapshot before deciding what to do next.

Older servers reject the guarded path. Never retry on the ordinary path.
The ordinary `request` builder targets the latest row even if a row header
is present. With `--require-row-guards` that route returns HTTP 428.
Browser buttons use the ordinary route by default. Checking
[Require unchanged row](WEBAPP-VIEWS-V1.md#require-an-unchanged-row)
selects the guarded route.

## Check the deployed source

By default `--rust-client` still checks the source alone. Forward
`request.source_header()` on every generated Rust request. It returns
`("X-Semaprax-Source", web::SOURCE_DIGEST)`. Both `Request<T>` and
`Guarded<T>` expose this method. A guarded write also needs
`request.header()` for the stored row.

### Pin the deployed projection

To detect a change of title or bundled runtime even when the source
matches, generate the app and client with the same compiler, source and
title. For example, from the repository root run

```sh
app=examples/webapp/workboard.spx
work="$(mktemp -d)"
semaprax webapp "$app" -o "$work/board" --title 'New Workboard'
semaprax webapp "$app" --rust-client --pin-projection --title 'New Workboard' --entity task
```

Omit `--title` on both commands for the default title. The generator
computes `web::PROJECTION_DIGEST` from the complete application using
the same checked snapshot as the Rust types, before applying any
`--entity` selections. The pin also works with `--read-only`. It is
available only with `--rust-client`.

Forward every pair from `Outgoing::headers()` in both synchronous and
asynchronous transports. For a low-level transport, add the generated
`client::PROJECTION_HEADER` pair
(`"X-Semaprax-Projection"`, `web::PROJECTION_DIGEST`) after the source
header and before any row or session header. Keep the session and CSRF checks.

If the server uses [`--require-projection`](WEBAPP-PROJECTION-V3.md#require-the-deployed-projection),
source-only clients fail even if the SEMAPRAX file is unchanged. Set
the projection header on transport-owned requests too, including CSRF
discovery and login. A missing required digest or either mismatched
digest returns HTTP 412 with `X-Semaprax-Source-Mismatch: 1`.
The [callback API](#use-one-rust-transport) returns `SendError::SourceChanged`
for either mismatch. Check the marker yourself with the low-level API.
The body decoder reports `Error::Status(412)` for a deployment mismatch
and for a stale row. On a marked refusal, review the deployment,
regenerate the client and read current data before deciding on a new
write. Never replay the refused write or replace its digest to make it
pass. Older servers may ignore an unfamiliar header.

## Manage sessions from Rust

Add `--sessions` to `--rust-api` or `--rust-client` for an application with
accounts. An application without accounts gives `SPX-WA108`. Entity
selection is independent of session access. Use `--read-only` for session review
and binding without mutation builders. Only `--rust-client` also accepts `--pin-projection`.

```sh
app=examples/webapp/workboard.spx
semaprax webapp "$app" --rust-api --sessions --read-only --entity task
semaprax webapp "$app" --rust-client --sessions --pin-projection --entity task
```

[Sign in and confirm the account](#sign-in-and-confirm-the-account) to get
a binding. Pass its `pin()` to the following builders in `web::client::sessions`.
Each requires exactly 64 lowercase hex digits or returns
`Error::InvalidSession` before dispatch.

| Builder | Result | Operation |
| --- | --- | --- |
| `review(pin: &str)` | `Result<Request<Summary>, Error>` | GET `/api/session/all` for the account's active session count and this session's timestamps |
| `end_current(pin: &str)` | `Result<Request<()>, Error>` | DELETE `/api/session` ends only the session matching the pin and cookie. Writer clients only |
| `end_others(pin: &str)` | `Result<Request<()>, Error>` | DELETE `/api/session/others` keeps this session. Writer clients only |
| `end_all(pin: &str)` | `Result<Request<()>, Error>` | DELETE `/api/session/all` ends all sessions for this account, including this one. Writer clients only |

`Summary` exposes `active`, `issued_at` and `expires_at` as `u64`. The two
timestamps are Unix milliseconds exactly eight hours apart.

Forward `Outgoing::headers()` once in order, with the source first,
then any projection and row guards, then `X-Semaprax-Session`. Low-level callers
can obtain that last pair from `Request::session_header()`, which returns
`Option<(&'static str, &str)>`. Never append a second pin. The transport
still owns credentials, cookies and the CSRF token required for DELETE and POST.

An empty 204 confirms revocation. A nonempty 204 gives
`Error::InvalidResponse`. Only a DELETE 503 on `/api/session/all` with the following server
response gives `Error::SessionsEnded`.

```json
{"error":"sessions ended; restart repairs persistence mirrors","committed":true}
```

For `/api/session/others` the same shape with the exact error text
`other sessions ended; restart repairs persistence mirrors` gives
`Error::OtherSessionsEnded`. The two responses are route-specific.

For `end_current`, a pinned 204 leaves the cookie jar untouched so a
late reply cannot erase a newer login. A 503 with exactly this error
object on DELETE `/api/session` gives `Error::CurrentSessionEnded`.
The single-session route uses an earlier response format.

```json
{"error":"session change committed; restart repairs persistence mirrors"}
```

All three committed outcomes mean revocation succeeded. Ask the operator to restart the server
to repair the mirrors. Other 503 replies, including malformed bodies, give
`Error::Status(503)`. After an uncertain outcome, check the current session
with a fresh GET. Do not retry DELETE automatically.

### Sign in and confirm the account

A writer can send credentials once and use a separate GET to confirm
which account the cookie jar now represents. A reader can start at the
GET with an existing cookie and an independently known identity.

```rust
use web::client::{sessions, Outgoing, Response, SendError};

fn sign_in<E>(
    login: &str,
    password: &str,
    post: impl FnOnce(Outgoing<'_>) -> Result<Response, E>,
    get: impl FnOnce(Outgoing<'_>) -> Result<sessions::DiscoveryReply, E>,
) -> Result<sessions::Binding, SendError<E>> {
    let account = sessions::sign_in(login, password)?.send_with(post)?;
    let found = sessions::discover_with(get)?;
    Ok(found.for_account(account.id, &account.login)?)
}
```

The callbacks must share a cookie jar. Follow the
[transport rules](#keep-transport-and-authority-separate) for CSRF,
the trusted origin, response limits and both deployment headers.
The POST body contains a password. Keep it private. The writer checks
the eight-byte password minimum and the 1 MiB encoded request limit.
It sends the canonical `login` key and checks the reply against the
exact submitted string. A lost or ambiguous reply requires fresh
discovery. Never repeat the POST automatically.

For the GET return a `DiscoveryReply` pair containing the ordinary
[`Response`](#use-one-rust-transport) and a `Vec<(String, String)>` with
**every occurrence** of the session pin and remaining duration from that
same response. A setup reply, missing or repeated header, malformed
identity or nonpositive ID fails. An unauthenticated GET returns
`SendError::Client(Error::Status(401))`. The async equivalents are
`send_with_async(post).await` and `sessions::discover_with_async(get).await`.

`Discovery::account()` exposes only the positive `id` and the declared
login field as `login`, even for a task-only selection. Other row fields
are ignored. Confirm both values against the expected identity with
`for_account`. A mismatch gives `Error::InvalidSession`. Discard stale
views and check the account before any write. Measure elapsed time from
before dispatching the GET and use the [deadline](#check-the-session-deadline-in-rust)
when binding requests.

### Bind an outgoing request to a session

With `--sessions`, use `Outgoing::with_session` inside the transport
callback for reads and guarded writes alike. Keep the pin from the
`GET /api/session` that identified the account or setup view.

```rust
use web::client::{Error, Outgoing};

fn bind<'a>(request: Outgoing<'a>, pin: &'a str) -> Result<Outgoing<'a>, Error> {
    request.with_session(pin)
}
```

Forward the returned request's `headers()` exactly once. Applying the same
pin again preserves the single header, including on requests built by
`sessions`. A malformed pin or a conflict with an existing pin returns
`Error::InvalidSession`. Stop before sending. Keep the session cookie
and supply CSRF protection for mutations. After a 401, discover the
session again, verify the account and reread the affected data. Never
replay a write automatically.

### Check the session deadline in Rust

Both `--sessions` profiles can read a binding from a successful signed-in
`GET /api/session`. Supply all occurrences of the two headers from the
same response. The transport must check the intended account in the body
and the deployment pins. It keeps the cookie and handles CSRF.

```rust
use std::time::Duration;
use web::client::{sessions::Binding, Error, Outgoing};

fn bind_if_current<'a>(
    session: &'a Binding,
    request: Outgoing<'a>,
    elapsed: Duration,
) -> Result<Outgoing<'a>, Error> {
    session.bind(request, elapsed)
}
```

Build the binding with `Binding::from_headers(status, headers)?`, where
`headers` yields `(&str, &str)` pairs. Names are ASCII case insensitive.
The response must contain one `X-Semaprax-Session` pin and one
[`X-Semaprax-Session-Remaining-Ms`](WEBAPP-PROJECTION-V3.md#expiry-in-an-open-tab).
A missing, repeated, combined or malformed value gives
`Error::InvalidResponse`. Setup replies lack a duration and cannot make
this binding. A status other than 200 gives `Error::Status(status)`.

Pass `session.pin()` to a builder such as `sessions::end_current`. In
the transport callback, measure `elapsed` from **before** sending
discovery. Call `bind_if_current` immediately before dispatch and
forward the returned headers once. A conflicting pin or elapsed time
at or beyond `session.remaining_at_check()` gives `Error::InvalidSession`.
The duration is a snapshot. The helper reads no clock and sends no
requests. The server may revoke access earlier. After sleep or uncertain
timekeeping, check the account and reload its data before sending changes.

### Change a password from Rust

Writer clients generated with `--sessions` expose
`sessions::change_password(pin: &str, current_password: &str, new_password: &str) -> Result<Request<()>, Error>`.
The server must enable [`--self-service-password`](WEBAPP-PROJECTION-V3.md#change-your-password).
Check for `X-Semaprax-Password-Change: 1` in the transport during a successful
session review. The typed `Summary` contains only the JSON fields.
The endpoint returns 404 by default.

The builder checks the pin first (`Error::InvalidSession`). Equal passwords
or either password shorter than eight UTF-8 bytes give `Error::InvalidBody`.
A serialized JSON body over 1 MiB gives `Error::BodyTooLarge`. The body
contains both passwords in plaintext. Never log it or assume its buffers
are zeroized. Use an authenticated HTTPS transport with the session cookie,
generated headers and CSRF protection.

An empty 204 confirms the change and ends all sessions for this account.
Only a 503 with the following exact response gives `Error::PasswordChanged`.

```json
{"error":"mutation committed; persistence mirror recovery required","committed":true}
```

The change succeeded in that case. Ask the operator to repair the mirrors
by restarting. Other 503 replies give `Error::Status(503)`. After a lost
reply, check the session with a fresh GET. Never replay the POST automatically.

## Keep transport and authority separate

Supply a trusted server origin, a bounded HTTP transport and a cookie jar.
Keep the generated HTTP server on loopback or use a trusted TLS endpoint.
Do not forward credentials or request tokens across origins. Avoid logging
secrets, row contents or request bodies. The generated module acquires
no credentials, performs no I/O and retries nothing.

1. [Fetch `GET /api/session/csrf`](#obtain-a-csrf-token) and retain both the `csrfSeed` cookie and
   the JSON `token`. Send the cookie and `X-CSRF-Token` on every POST, PUT
   and DELETE, including login and logout, even for an app without accounts.
2. With accounts, sign in with `{"login":"…","password":"…"}` at
   `POST /api/session`. Retain the `sid` cookie and refresh the CSRF token
   from the login response header or the discovery route. Setup is an
   explicitly enabled unrestricted bootstrap until the first password.
3. For account-bound work, obtain `X-Semaprax-Session` from
   `GET /api/session` and echo it on dependent requests, including logout.
   The check rejects stale session state with 401. It grants no access.
   The header is mandatory on the `sessions`, `logout_all`, `logout_others` and `change_password` routes in
   `preconditions.session.required_on`. On ordinary requests and logout,
   it is optional by default. [Server enforcement](WEBAPP-PROJECTION-V3.md#require-a-session-pin)
   requires it even in setup.
4. To condition a PUT or DELETE on the row originally reviewed, supply
   `X-Semaprax-If-Row` as specified by the [row digest protocol](WEBAPP-PROJECTION-V1.md).
   The digest excludes computed fields and is distinct from the source
   digest. By default the [guarded action path](#guard-an-action-from-rust)
   requires it. Check [serving requirements](#discover-serving-requirements)
   for additional mandatory guards.

The server enforces the 1 MiB request body limit and authorizes each operation.
A hidden row returns 404 just like a missing one. A missing session can
produce 401, denied access or bad CSRF 403, invalid input 400, a referenced
delete 409 and a stale row 412. A lost response or persistence error can
leave a write committed. Read the current state before deciding whether
to submit another change. In particular, repeating `add_points` can add
the amount twice.

## Local evidence and response size

The [offline Rust fixture](../platform-tests/webapp-browser-v1/README.md#rust-client)
compares all three application inventories against the emitted modules. It
runs the Workboard consumer against a loopback server and checks TeamDesk
and the scalar fixture locally.

With compiler revision `612711791`, the following sizes include the final
newline. Each cell gives bytes, then tokens using `o200k_base` and
`cl100k_base` with `tiktoken` 0.12.0 and `encode_ordinary`.

| Application | Human `--api` | Typed `--api --json` | Generated `schema.js` |
| --- | ---: | ---: | ---: |
| Workboard | 702 / 190 / 190 | 2,654 / 735 / 706 | 5,190 / 1,656 / 1,648 |
| TeamDesk | 3,203 / 772 / 770 | 9,217 / 2,403 / 2,342 | 34,182 / 11,759 / 11,736 |

At `b803f4701`, the page route and wire description added 302 bytes
and 83 / 80 tokens to each JSON inventory. Workboard used 2,956 bytes
and 818 / 786 tokens. TeamDesk used 9,519 bytes and 2,486 / 2,422
tokens. Both plain listings and both JavaScript schemas stayed
byte-identical to the measurements above.

At `9738f7f9a`, selecting `--entity task` gave these results with the
same counting method. The default outputs matched `2c9baf63b` byte for
byte. Workboard has only two entities and retains most of its shared
client code. The larger savings apply to the 20-entity TeamDesk example.

| Application and output | All entities | Task only |
| --- | ---: | ---: |
| Workboard summary | 702 / 190 / 190 | 620 / 169 / 169 |
| Workboard JSON | 2,956 / 818 / 786 | 2,768 / 771 / 739 |
| Workboard Rust | 15,052 / 4,037 / 4,038 | 14,132 / 3,775 / 3,775 |
| TeamDesk summary | 3,203 / 772 / 770 | 605 / 159 / 158 |
| TeamDesk JSON | 9,519 / 2,486 / 2,422 | 2,896 / 803 / 775 |
| TeamDesk Rust | 60,642 / 16,544 / 16,555 | 15,680 / 4,160 / 4,163 |

At `6a21f60c9`, guarded writes added 33 bytes to each JSON report and
left both plain listings unchanged. Rust output grew because each
writable entity gained typed draft and conditional write methods.

| Application and output | All entities | Task only |
| --- | ---: | ---: |
| Workboard JSON | 2,989 / 828 / 796 | 2,801 / 781 / 749 |
| Workboard Rust | 17,463 / 4,687 / 4,693 | 16,543 / 4,425 / 4,430 |
| TeamDesk JSON | 9,552 / 2,496 / 2,432 | 2,929 / 813 / 785 |
| TeamDesk Rust | 77,086 / 20,836 / 20,906 | 18,375 / 4,869 / 4,877 |

At `df960f82c`, dashboards and collection filters added 281 bytes
to the JSON inventory and 28 to the plain summary. Rust clients include
the new filtered list and CSV builders and per-entity CSV headers.

| Application and output | All entities | Task only |
| --- | ---: | ---: |
| Workboard summary | 730 / 197 / 197 | 648 / 176 / 176 |
| Workboard JSON | 3,270 / 898 / 861 | 3,082 / 851 / 814 |
| Workboard Rust | 19,743 / 5,287 / 5,295 | 18,329 / 4,888 / 4,894 |
| TeamDesk summary | 3,231 / 779 / 777 | 633 / 166 / 165 |
| TeamDesk JSON | 9,833 / 2,566 / 2,497 | 3,210 / 883 / 850 |
| TeamDesk Rust | 88,790 / 24,059 / 24,143 | 20,254 / 5,357 / 5,365 |

### Sharing request definitions

At `32b55c77d`, a generated client shares the request builders for
paging, filtered reads and downloads across entities. With multiple
writable entities it also shares mutation and snapshot methods. The
macros stay inside the client module. Account modules have no write
builders. Single-entity clients keep their standalone definitions.

For the same sources and commands as `df960f82c`, full Rust output
changed as follows. Each cell gives bytes / o200k_base / cl100k_base,
including the final LF.

| Full Rust client | df960f82c | 32b55c77d |
| --- | ---: | ---: |
| Workboard | 19,743 / 5,287 / 5,295 | 19,248 / 5,165 / 5,169 |
| TeamDesk | 88,790 / 24,059 / 24,143 | 57,708 / 15,675 / 15,625 |

Both task-only clients and all eight plain and JSON reports matched
byte for byte. The [TeamDesk consumer](../platform-tests/webapp-browser-v1/rust-client/src/bin/teamdesk.rs)
compiles both forms together and compares filters, request bodies and
write preconditions on the same row. The 34.85% reduction in TeamDesk
o200k_base tokens measures generated source only.

Adding label reads at `4a476ec33` increased full TeamDesk Rust output
to 59,200 bytes / 16,066 / 16,014 tokens. Task-only output grew to
21,647 bytes / 5,721 / 5,727 tokens. Full Workboard used 20,641 bytes /
5,529 / 5,531 tokens. Each inventory gained 66 o200k_base tokens for
the route and wire format. See the [transfer comparison](../platform-tests/webapp-browser-v1/README.md#display-label-reads)
for the effect on browser requests.

At `53471376b`, the source header helpers added 233 bytes and 63
o200k_base tokens per Rust client. The source precondition added 174
bytes and 46 o200k_base tokens to each JSON report. TeamDesk Rust
output measured 59,433 bytes / 16,129 / 16,076 tokens in full and
21,880 bytes / 5,784 / 5,789 for the task-only projection.

Use the plain listing to find a route. The JSON adds typed inputs and
outputs, status codes, wire constraints and authentication requirements.
The JavaScript includes executable application logic omitted from both
reports. These measurements compare different projections of the same
source. They do not measure other languages or network traffic.


### Transport adapter size

At `493ce7518` the generated support for [one Rust transport](#use-one-rust-transport)
adds 3,137 bytes once to each measured module. The Workboard caller's
adapter now covers both checked source versions through a single macro.
The full caller also tests the new error cases. The figures include these
assertions. Each cell gives bytes, then `o200k_base` and `cl100k_base`
tokens from `tiktoken` 0.12.0 `encode_ordinary`.

| Rust source | Before | With callback support |
| --- | ---: | ---: |
| Workboard generated client | 20,874 / 5,592 / 5,593 | 24,011 / 6,433 / 6,439 |
| TeamDesk generated client | 59,433 / 16,129 / 16,076 | 62,570 / 16,970 / 16,922 |
| TeamDesk task only | 21,880 / 5,784 / 5,789 | 25,017 / 6,625 / 6,635 |
| Workboard adapter | 1,540 / 382 / 381 | 1,186 / 261 / 260 |
| Workboard caller including assertions | 7,370 / 1,946 / 1,942 | 7,991 / 2,015 / 2,013 |

The baseline caller is `a7ad73826`. For both callers, count
`platform-tests/webapp-browser-v1/rust-client/src/main.rs` and the
portion from `// One UTF-8` up to `fn concurrent_edits` separately.
A local harness used the `53471376b` compiler library for verification
and compared its original Rust output with the changed renderer on
the same checked inputs. These are source costs, excluding HTTP payloads.

### Sharing enum conversions

The `7a5a9c8fe` generator keeps public enum declarations visible. In
modules exposing two or more enums a private macro shares conversion
code. One enum gets an inline implementation. With no enum there is no
conversion code. The [TeamDesk test](../platform-tests/webapp-browser-v1/rust-client/src/bin/teamdesk.rs)
checks a deserializer that offers only borrowed text. The
[identifier fixture](../platform-tests/webapp-browser-v1/rust-client/src/bin/edge.rs)
checks the distinct spellings `dyn` and `spx_64796e` in JSON and filters.

Each cell gives generated bytes / o200k_base / cl100k_base using
`tiktoken` 0.12.0 `encode_ordinary`, including the final LF. A focused
Rust harness ran both renderers on identical inputs checked with the
`53471376b` compiler library. Both sides used the expanded identifier
fixture from `7a5a9c8fe`.

| Generated Rust | 84b0644ff | 7a5a9c8fe |
| --- | ---: | ---: |
| TeamDesk, twelve enums | 62,570 / 16,970 / 16,922 | 52,769 / 14,484 / 14,424 |
| TeamDesk task, two enums | 25,017 / 6,625 / 6,635 | 24,528 / 6,533 / 6,538 |
| Workboard, one enum | 24,011 / 6,433 / 6,439 | 24,681 / 6,622 / 6,627 |
| Identifier fixture, one enum | 25,159 / 6,910 / 6,900 | 25,770 / 7,083 / 7,072 |

The full TeamDesk module uses 14.6% fewer o200k_base tokens. Including
the new transport support, it uses 10.2% fewer than the earlier
16,129-token client. Workboard grows by 189 tokens because it pays for
the string visitor without sharing it. These figures measure generated
source. They establish no runtime speed or allocation count.

### Async transport cost

The async adapter adds 306 o200k_base tokens to each writable client
below. The account-only client omits the public snapshot and write
methods. These counts cover generated Rust source including the final
LF, using the same two encodings and counting method as above.

| Generated Rust | 21f5e5e8e | b9217b561 |
| --- | ---: | ---: |
| Workboard | 25,596 / 6,835 / 6,838 | 26,719 / 7,141 / 7,147 |
| TeamDesk | 53,684 / 14,697 / 14,635 | 54,807 / 15,003 / 14,944 |
| TeamDesk task only | 25,443 / 6,746 / 6,749 | 26,566 / 7,052 / 7,058 |
| TeamDesk member only | 22,474 / 5,943 / 5,946 | 23,339 / 6,177 / 6,181 |

A local harness ran both Web projections against the same inputs with
the compiler library from `53471376b`. The [TeamDesk consumer](../platform-tests/webapp-browser-v1/rust-client/src/bin/teamdesk.rs)
polls futures directly and checks that borrowed request data survives a
suspension. The test uses in-memory responses and measures no network
latency.

### Sharing row and list definitions

When two or more entities are selected, the private read macro also
defines the row metadata and `list()`. Each invocation supplies its
own CSV header and whether labels must use the exact `#` plus decimal
ID. The public row fields and `get` builder remain visible in each
module. The account entity still has no write builders.

| Generated Rust | 6661919e2 | 328671ccb |
| --- | ---: | ---: |
| Workboard | 26,719 / 7,141 / 7,147 | 26,601 / 7,106 / 7,111 |
| TeamDesk | 54,807 / 15,003 / 14,944 | 51,131 / 13,915 / 13,837 |

Using the same inputs, harness and byte and token counts as above,
the full 20-entity TeamDesk client saves 1,088 o200k_base tokens
(7.25%). Workboard has two entities and saves 35. The TeamDesk
task-only and member-only clients each remained byte-identical.
The consumer checks list decoding, duplicate ID rejection and the
distinct Task and Payment CSV headers and label rules.

### Sharing typed filter definitions

With multiple entities, each invocation of the private read macro lists
the Rust field, type and wire name once. The macro generates the public
`Filters` struct and its request mapping together. A single selected
entity still uses explicit declarations.

These counts include the final LF. Each cell gives bytes, o200k_base
tokens and cl100k_base tokens from `tiktoken` 0.12.0 `encode_ordinary`.
Both local Web projections used the compiler library from `36a40f168`.

| Generated Rust | 9b5c7055a | 3864c5bb9 |
| --- | ---: | ---: |
| TeamDesk | 70,372 / 19,060 / 18,975 | 67,110 / 18,258 / 18,192 |
| TeamDesk read-only | 56,050 / 15,172 / 15,104 | 52,788 / 14,370 / 14,321 |
| Workboard | 34,316 / 9,155 / 9,160 | 34,148 / 9,122 / 9,128 |
| Workboard read-only | 25,899 / 6,906 / 6,898 | 25,731 / 6,873 / 6,866 |
| Identifier fixture | 35,702 / 9,747 / 9,738 | 35,434 / 9,671 / 9,663 |

Both TeamDesk modes save 802 o200k_base tokens. All five API inventories
and three additional single-entity inventories matched byte for byte.
The TeamDesk task client in both modes and the read-only Workboard
member client stayed byte-identical. The locked offline consumers
checked [escaped names and empty queries](../platform-tests/webapp-browser-v1/rust-client/src/bin/edge.rs),
[typed reads](../platform-tests/webapp-browser-v1/rust-client/src/bin/reader.rs)
and [TeamDesk requests](../platform-tests/webapp-browser-v1/rust-client/src/bin/teamdesk.rs).
These comparisons measure source size only.

### Sorted window cost

The window builder and decoder add support for typed sorting, validation
and a per-entity column inventory. These local generated source counts
use the same compiler library, inputs and tokenizers as above.

| Generated Rust | 1f98dc028 | 6e32b7529 |
| --- | ---: | ---: |
| Workboard | 26,601 / 7,106 / 7,111 | 33,798 / 8,979 / 8,981 |
| TeamDesk | 51,131 / 13,915 / 13,837 | 59,729 / 16,198 / 16,111 |
| TeamDesk task only | 26,566 / 7,052 / 7,058 | 33,804 / 8,937 / 8,939 |
| TeamDesk member only | 23,339 / 6,177 / 6,181 | 30,497 / 8,040 / 8,041 |

The full TeamDesk client adds 2,283 o200k_base tokens. This cost is in
the generated Rust module. The HTTP route and browser bundle are unchanged.

### Rust API reference size

At `f309b9a3c`, a focused macOS harness ran the Web command and
projection with the `53471376b` compiler library. The columns count
stdout bytes / o200k_base / cl100k_base tokens including the final LF.
Use `tiktoken` 0.12.0 with `encode_ordinary` and the same input and
`--entity` options on both sides.

| Input | `--rust-client` | `--rust-api` |
| --- | ---: | ---: |
| Workboard | 33,798 / 8,979 / 8,981 | 1,554 / 430 / 433 |
| TeamDesk | 59,729 / 16,198 / 16,111 | 5,350 / 1,488 / 1,471 |
| TeamDesk task only | 33,804 / 8,937 / 8,939 | 1,519 / 428 / 430 |
| TeamDesk member only | 30,497 / 8,040 / 8,041 | 986 / 288 / 292 |
| [Identifier fixture](../platform-tests/webapp-browser-v1/rust-client/edge.spx) | 34,974 / 9,489 / 9,473 | 1,825 / 566 / 562 |

The full TeamDesk reference costs 90.8% fewer o200k_base tokens to
read. This comparison measures API lookup. Generated Rust code, runtime
behavior and network payload size are unchanged. The five Rust modules
and Workboard application matched the previous local outputs byte for byte.

### Labeled window cost

The [authenticated Lesson check](../platform-tests/webapp-browser-v1/rust-client/labeled.mjs)
sent the selected Rust client's path and source header to the generated
server. The client decoded the original response bytes. Target
`9007199254740992` had no label. Both references to `9007199254740993`
returned the same readable text. TeamDesk full and task-only clients
also rejected malformed group order, unrelated IDs and stale row order.

| Generated Rust | 99621923a bytes | e7dcc2594 bytes | o200k_base before → after | cl100k_base before → after |
| --- | ---: | ---: | ---: | ---: |
| TeamDesk | 59,514 | 64,019 | 16,190 → 17,393 | 16,107 → 17,306 |
| TeamDesk task only | 33,589 | 37,095 | 8,929 → 9,843 | 8,935 → 9,845 |
| Lesson only | 31,725 | 35,146 | 8,432 → 9,322 | 8,443 → 9,330 |
| Node only | 29,794 | 33,212 | 7,901 → 8,791 | 7,917 → 8,804 |
| Workboard | 33,775 | 34,001 | 9,005 → 9,071 | 9,008 → 9,075 |

These are complete `--rust-client` outputs including the final newline.
The local macOS generators used compiler library `53471376b`. The
baseline binary came from `3964a6b69`, with identical Web sources to
`99621923a`. Counts use tiktoken 0.12.0 `encode_ordinary`. Workboard
omits the labeled builder and pays only for the shared decoder changes.
The [browser comparison](../platform-tests/webapp-browser-v1/README.md#labels-for-displayed-rows)
measures HTTP bodies separately.

### Read-only client size

At `8f89a47f4`, the [offline reader](../platform-tests/webapp-browser-v1/rust-client/src/bin/reader.rs)
checked a selected TeamDesk task window and a full Workboard client. The
comparison below adds only `--read-only` to each `--rust-client` command.
It measures the entire generated module including the final newline with
tiktoken 0.12.0 `encode_ordinary`. The savings come from omitting write
support. A consumer that needs writes should use the default client.

| Input | Default bytes | Reader bytes | o200k_base default → reader | cl100k_base default → reader |
| --- | ---: | ---: | ---: | ---: |
| TeamDesk | 64,019 | 49,697 | 17,393 → 13,505 | 17,306 → 13,435 |
| TeamDesk task only | 37,095 | 29,105 | 9,843 → 7,720 | 9,845 → 7,708 |
| TeamDesk member only | 33,701 | 28,141 | 8,922 → 7,442 | 8,924 → 7,436 |
| Workboard | 34,001 | 25,584 | 9,071 → 6,822 | 9,075 → 6,813 |
| Repairs repair only | 35,816 | 28,159 | 9,489 → 7,447 | 9,498 → 7,441 |

On these five inputs both default Rust outputs matched the prior generator
at `e7dcc2594` byte for byte. The focused harness linked both generators
against the existing compiler library from `53471376b`.
