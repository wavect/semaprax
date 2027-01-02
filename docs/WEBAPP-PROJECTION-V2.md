# Web Application Projection v2

Status: implemented bounded projection, additive to
[Web Application Projection v1](WEBAPP-PROJECTION-V1.md). Local evidence
only. The completion matrix row "First-class application/state/UI dialect"
stays Partial.

Audience: language users, agents, and compiler contributors.

v2 adds the features every larger business application needs: unique keys,
workflows, rollups over referencing rows, accounts with sign-in, role- and
row-level permissions, an audit history, and CSV export. As in v1 there is no
new syntax. Each feature is a naming convention over ordinary records and
pure functions, checked by the ordinary verifier, translated with the v1
expression subset and semantics, and failing closed with `SPX-WA102`. The
agent-facing summary is `semaprax help language web`.

For a machine-readable route inventory and typed Rust requests, see the
[Webapp client v1 guide](WEBAPP-CLIENT-V1.md).

## Conventions

A function named `<entity>_<suffix>` belongs to that entity (v1 prefix
rules). The suffix selects its meaning:

| Suffix | Meaning | Parameters | Result |
| --- | --- | --- | --- |
| `valid` | v1 validation rules | fields | any |
| `key`, `key_<name>` | Unique key: no two rows share `value` | fields | admitted scalar |
| `<field>_step` | Workflow over the variant-typed `<field>` | exactly two values of that variant, bound positionally as current and proposed | `bool` |
| `account` | This entity holds the accounts; the first parameter is the string sign-in field, and the result says whether that row may sign in | fields | `bool` |
| `can_read`, `can_write` | Permission for the signed-in account | fields, `me: i64`, `my_<account field>` | `bool` |
| `can_delete` | Optional extra condition for deleting a row | as `can_write`, or none | `bool` |
| anything else | v1 computed field, which may also take rollups | fields, rollups | admitted scalar |

Unprefixed `can_read` / `can_write`, and `can_read_<name>` /
`can_write_<name>`, are defaults for entities without a policy of their own.
They take `me`, `my_<field>`, and row fields that some entity declares. A
default naming row fields applies to every entity that has all of them with
the same types. Among applicable defaults, the one naming the most row fields
wins, and declaration order breaks ties. A module may have at most one
`_account` function. Permissions and the defaults require one.

`<entity>_can_delete` exists only in the entity-specific form and also
requires an account entity. An unprefixed or named `can_delete` is no
default. The compiler rejects either form with `SPX-WA102`. The entity function may
take no parameters and return `false`, which retains every row of that entity.

For all three permissions, a parameter cannot refer to both an account
input and a stored row field of the same name and type. For example, if
the account has `active: bool`, a policy taking `my_active: bool` on a row
with its own `my_active: bool` fails with `SPX-WA102`. Rename the stored
field to distinguish the two. The rule covers `me: i64` as well. A default
is checked on the entities where it actually supplies the policy.

A rollup parameter of a computed field aggregates the rows of a child entity
whose single reference field names this entity:

- `count_<child>: i64`: the number of child rows.
- `count_<child>_<bool>: i64`: the number where the child's stored or
  computed `bool` is true.
- `sum_<child>_<number>`: the sum of the child's stored or computed `i64` or
  `f64`, with the parameter's type. An `i64` sum is checked.

A child computed field used by a rollup must not take rollups itself, so
rollups cannot form cycles. Stored, computed, and synthetic output names must
be unique. `id` and `password` are reserved stored and computed field names, and
`Audit` and `Session` are reserved record names.

## Runtime behavior

`schema.js` gains `export const account` and, per entity, `keys`, `steps`,
`rollups`, `canRead`, and `canWrite`. An entity with a deletion policy also
has `canDelete`, shaped like `canWrite` without the create preview. A v1
schema keeps its v1 behavior. The runtime files implement:

- **Keys:** a duplicate value is a 400 naming the key's fields. The
  account's sign-in field is always unique. Candidate or stored-row key
  evaluation failures reject with the field and trap category; undecodable
  input fields skip their dependent keys. For a valid snapshot the loader
  evaluates each key once per row. It records the earliest row for each
  value and [rechecks the first affected row](../platform-tests/webapp-browser-v1/README.md#stored-key-validation)
  with the ordinary key diagnostic order if it detects a duplicate or trap.
- **Workflows:** rows are created in the variant's first case. An update
  that changes the field must pass the step. The UI offers only allowed next
  states.
- **Rollups:** computed over all rows by the server, independent of what the
  viewer may read. A failing rollup (overflow, or an error in the child's
  computed field) marks only the computed fields that read it as errors.
  Collection JSON and CSV first select readable parents that match the
  request. For each distinct child table and reference field they then
  traverse the child rows once in stored iteration order, updating the
  selected parents by exact integer ID. This order matters for floating
  sums and checked integer overflow. An aggregate stops at its first
  failure even if later terms could bring the sum back into range.
  Slots belong to this request only. A detail read still reduces the
  matching children of one parent directly.
- **Accounts:** sign-in by login field and password. The canonical request key
  is `login`; the declared account login field is an equivalent key, so an
  `email` login field also accepts `{"email": value, "password": value}`.
  If both keys are present, canonical `login` wins. Passwords are stored
  only as scrypt hashes (N=16384, r=8, p=1, 16-byte salt) in a separate
  `auth.json` (mode 0600) and compared in constant time. Unknown logins
  use the same [bounded password derivation](WEBAPP-PROJECTION-V3.md#sign-in-and-csrf).
  Sessions use a 32-byte random
  token in an HttpOnly, SameSite=Strict cookie, and the server keeps only
  its SHA-256 digest, account ID and issue time. [Sessions expire after
  eight hours](WEBAPP-PROJECTION-V3.md#session-lifetime). Deleting the account,
  replacing its password or making it ineligible for sign-in ends its sessions.
  All sign-in credential failures return one generic 401.
  Passwords use at least eight UTF-8 bytes without Unicode normalization.
  [Self-service password changes](WEBAPP-PROJECTION-V3.md#change-your-password)
  require an explicit server opt-in and end all sessions for that account.
- **First run:** On a trusted machine, run `node server.mjs --setup` and
  open the [printed loopback URL](WEBAPP-PROJECTION-V3.md#loopback-setup).
  If no account has a password at startup, anyone who can reach the server
  has every permission until the first password commits. A failed write
  leaves setup open. Once closed, setup stays closed for that process even
  if the last account is deleted. Without `--setup`, an empty system returns
  401.
- **Permissions:** unreadable rows are absent from lists, CSV, the dashboard,
  and reference selects, and requesting one is 404. A forbidden write is 403.
  A create checks the new row, an update checks the old and the new row, and
  a delete checks the old row. After reading a mutation body and again after
  any password derivation, the server resolves the current principal and row.
  Final validation and commit run without an intervening await.
  Creates, updates and actions require read access to every referenced
  target, including unchanged references. Missing and unreadable targets
  receive the same response before uniqueness and cross-row checks.
  A well-formed proposal denied by the write policy still receives 403.
  A deletion blocked by a reference returns 409. It identifies the blocking
  row only when the caller can read it. The conflict itself remains visible.
  After a successful row action and refresh, the detail page shows a status
  message naming the action and row. It takes keyboard focus if the previous
  control was removed and focus returned to the document body. A stale
  request, navigation or session change cancels pending feedback.
  The UI hides actions the account cannot take. Row-aware
  write policies gain a compiler-derived `create(u)` preview with `true`,
  `false`, or `null` for unknown prospective row values. Only definitely false
  hides the New action; unknown permits opening the ordinary validated form,
  without granting server authority. A preview exception is also unknown,
  rather than evidence that no prospective row is writable. This preserves
  nondefault custom-field creation policies. Workflow options intersect the step edges with the checked
  write policy for each candidate next-state row, so approval states remain
  hidden from restricted accounts while their ordinary transitions remain
  available.
- **Deletion policy:** `<entity>_can_delete` can only narrow deletion. A
  `DELETE` of a row first passes CSRF, the read policy and the write policy
  with their existing responses. The server then requires a signed-in
  account and a true result for the stored row. A false result, a trap or
  a missing account returns 403 `not allowed to delete this <Entity>`.
  Setup and free mode therefore cannot delete rows of such an entity. This
  check precedes the `x-semaprax-if-row` comparison, so plain and
  conditional requests receive the same refusal and publish nothing.
  - Write policy. Create, `PUT`, actions and session routes ignore the
    deletion policy. An account can keep editing a row it may never delete.
  - References. An allowed deletion still meets the 409 reference check.
    A retained row keeps every row it refers to undeletable.
  - History. A refused deletion writes no audit entry. The row and its
    history page stay as they were.
  - Files. A refused deletion removes no uploaded file. Retained uploads
    keep counting toward the storage limits.
  - Migrations. The policy is a function over existing fields and adds no
    stored data. It governs the row `DELETE` route only. Backup, restore
    and migration do not consult it.
  - Contracts and UI. `api-contract.json` marks the entity with
    `"delete_policy": true`. Entities without a policy gain no field and
    delete as before. The browser omits Delete where the policy refuses
    the account and leaves Edit in place. The server check is the authority.
- **Audit:** every create, update, and delete is published with its required
  audit fact in the atomic `state.json` snapshot and mirrored to `audit.jsonl`
  with time, account, entity, id, and the changed fields with old and new
  values. Password changes are logged only as `changed`.
  `GET /api/<entity>/<id>/history` requires read access to the current
  row. For a signed-in reader with a row-dependent read policy, the server
  also checks [historical access](#history-after-a-change-of-reader).
  `GET /api/audit` has separate operator permissions and projection rules.
- **CSV:** `GET /api/<entity>?format=csv` honours `q`, enum, boolean and reference filters.
  It writes an `id` column, then the fields, then the computed fields, with
  RFC 4180 quoting. A leading `=`, `+`, `-`, `@`, tab, or carriage return
  that is not a plain number is prefixed with `'`, so spreadsheets do not run
  it as a formula.

`node server.mjs --self-test` extends v1. It also checks keys, workflows, the
audit history, CSV, and rollups. When accounts exist it also checks sign-in,
sign-out, and a 401 without a session. For every case of every enumeration
field of the account entity, it compares each entity's list visibility and
PUT result against the schema's own permission predicates.
For row-aware policies over account-reference fields, it also creates an owned
row for each test account and reports own-account, other-account, and unowned
row actions separately. The fixture lives in the [generated server
self-test](../src/webapp/runtime/server.mjs) and is exercised by the
[webapp tests](../src/webapp/tests.rs).

`semaprax webapp <file> --api` verifies and projects the module like a
normal run but writes nothing. Instead it prints a compact plain-text
listing: the sign-in route when accounts exist, the route shapes, and one
line per entity with its fields (`x_id->entity` for references), computed
fields with their types, keys, workflows, rule count, and whether reads and
writes are open, role rules, or row rules. An agent can confirm the API
without reading generated code.

A passing self-test ends with a `cleanup:` line. It records that the test
server process exited and that the temporary data directory was removed, as
observed after the run rather than assumed.

When a convention function's parameter does not bind, `SPX-WA102` lists
every name and type that is valid in that position: the entity's fields,
`me` and `my_<field>` in policies, and every rollup over the actual child
entities.

## History after a change of reader

For a row-dependent read policy, the generated server replays the stored
changes from creation and evaluates each version with today's policy and
the current account. A hidden or missing current row gives the usual 404.
A readable row gives a JSON array, possibly empty. It contains only the
latest uninterrupted run of readable changes. Both sides of an edit must
be visible. A transfer to a new requester hides the transfer itself and
all earlier entries from that requester. Staff who can read every version
can see the full history. A later transfer back does not revive an earlier
period of access.

The server checks field types, prior values, entry order and agreement
with the current row. It compares integer values exactly. File history
contains only a name, byte count and digest. A malformed record or a
schema change that prevents replay gives an empty array, including for
later edits. A gap in the application-wide sequence after creation also
hides that history because the missing change could have transferred the
row. Rows created after the gap can still have readable history.

This check runs on reads and leaves storage unchanged. It assumes
operator-controlled storage. It cannot detect a consistent rewrite of the
database and log together. Setup access, policies independent of row
values, the separate operator audit route and projected routes keep
their existing rules. The [support desk checks](../examples/support-desk/README.md#run-the-check)
exercise a handover, restart, migration and damaged history.

## Filter a collection or CSV

`GET /api/task?q=review&filter.stage=Open` returns the full list of
readable matches. Add `&format=csv` to export the same selection.
The search covers stored strings. Use `filter.<field>` for any stored
enum, even one named `q` or `format`. For example,
`?format=csv&filter.q=Open&filter.format=Closed` exports rows matching
both enum fields. A bare `q` always selects text search and
`format=csv` always selects the CSV representation.

For a stored `bool`, use the explicit field name with lowercase `true`
or `false`. For example, TeamDesk's `GET /api/invoice?filter.paid=false`
returns readable unpaid invoices. Omit the filter to include both values.
The browser offers all three choices and uses the same selection for
CSV. A bare `paid=false` on the full list or CSV is ignored for compatibility.
Empty values, `0`, `1`, mixed case, duplicate keys and explicit filters
on computed booleans return HTTP 400. The server applies all filters to
readable rows before determining the page, total or reference labels.

To list expenses for project 27 in TeamDesk, request
`GET /api/expense?filter.project_id=27`. Combine references such as
`filter.project_id=27&filter.member_id=4` to require both matches.
The server compares the stored ID on each readable expense. It does
not need to load the project or disclose its label. An inaccessible
project can still be referenced by a readable expense. A valid ID
with no matching readable rows returns an empty selection.

Only fields marked `ref` in the API accept this ID filter. Use decimal
digits from 1 through 9223372036854775807 without leading zeros.
A sign, space, fraction, empty value, overflow or an explicit filter
on an ordinary integer such as `day` gives HTTP 400. A bare
`project_id=27` is ignored on lists and exports. Use the explicit
`filter.` prefix on every route.

On full lists, the original bare field spelling still works for
ordinary enums such as `stage=Open`. If an enum is named `format`,
bare values other than `csv` retain the legacy filter behavior.
Malformed query pairs, bad UTF-8 or escapes, duplicate keys, two
spellings of the same filter and invalid namespaced fields or cases
return HTTP 400. The full collection still ignores unknown bare field
names. Use the namespaced spelling to catch mistakes.

## Read a page of records

Use `GET /api/task/page?limit=25&filter.stage=Open&q=review` to fetch up to
25 readable open tasks containing “review”. The general path is
`/api/{entity}/page`. It accepts a required `limit` from 1 through 100,
an optional exclusive `after` row ID, an optional `q` for case-insensitive
substring search over stored strings and optional `filter.<field>` keys
for stored enum, boolean and reference fields. All filters must match. Case names are exact.
Both numbers use positive decimal digits without leading zeros. The ID
must fit a signed 64-bit integer. Encode query components as UTF-8. A
literal plus is `%2B` and an unescaped plus means a space. Unknown or
repeated keys, missing equals signs, bad escapes, invalid UTF-8 and
out-of-range values produce HTTP 400. This route serves JSON only.

A successful page has exactly two fields, `rows` and `next_after`. Rows
are ordered by increasing ID. The server filters by permission, cursor
and query before deciding whether there is another match. When there is,
`next_after` is the last returned ID as an exact integer. Otherwise it is
`null`, including for an empty page or a full final page. Repeat the query
with that ID as `after`. The ID need not still exist. Avoid converting it
through a floating-point number. Each read checks the current session
and state independently. Concurrent changes to eligibility can affect
later pages. No snapshot or total row count is promised.

The server considers at most `limit + 1` matching parent rows at a time
and computes rollups for the returned page only. It can still scan the
entire table. Row size, child scans and response bytes have no additional
bound here. The original JSON list and CSV export keep their existing
ordering, filters and full-collection semantics. The
[Rust client](WEBAPP-CLIENT-V1.md#read-a-page-from-rust) exposes this
route through typed filters.

## Read a browser list page

The [generated Rust client](WEBAPP-CLIENT-V1.md#read-a-sorted-window-from-rust)
uses this same route with typed sort columns and filters.

Use `GET /api/task/window?page=2&filter.stage=Open&sort=points&dir=desc`
for the second group of up to 25 readable open tasks ranked by points.
The default result has exactly three fields. For example, an empty result is
`{"page":1,"total":0,"rows":[]}`. The server counts readable matches
before slicing and clamps the requested page to the last available one.
Every read sees current data. Edits can move rows between requests.

The general route is `GET /api/{entity}/window`. Supply `page` as a
decimal integer from 1 through 2147483647 without leading zeroes.
The optional `q` and `filter.<field>` follow the cursor rules above.
Use `sort` with `id`, a stored field or a computed field. Only a sorted
request accepts `dir`, either `asc` (default) or `desc`. Invalid, repeated
or unknown parameters return HTTP 400.

Append [`&labels=page`](WEBAPP-PROJECTION-V3.md#labels-for-one-list-page)
to include a fourth field with the readable labels for displayed
references. No other `labels` value is valid on this route.

The default order and all ties follow collection order. Sorts compare
numeric values including exact integer IDs, booleans with false first,
and strings, characters and enum names by UTF-16 code unit. Computed
failures tie after valid results in ascending order and before them
in descending order.

The server scans the collection for the count. Without sorting it keeps
up to 25 matching parents. For any sorted window, the selector
keeps at most
`min(readable matches, 25 × requested page)` candidates. For example,
page four needs at most 100 candidates even if 10,000 rows match.
A deep request can still retain every match. No allocation uses the
requested page number as its initial size.

For a [computed sort without rollups](../platform-tests/webapp-browser-v1/README.md#computed-column-window-selection),
the server evaluates the selected field once per match for ranking and
encodes the returned rows normally. On entities with rollups, computed
sorts keep parent references and reduction slots for every match.
After reducing the children, the server projects one parent at a time
and keeps only the best candidates and their keys for the requested prefix.
Other requests calculate rollups only for returned rows. The existing all-child
rollup rule still applies. The candidate bound covers selection only.
The database stays resident and response bytes and labels can be large.

### Browser search timing

The generated list waits for 200 ms without another nonempty search edit
before requesting page one. Press Enter to apply pending text immediately.
Clearing the search or changing a valid filter also applies immediately.
During input method composition, the browser waits for the committed text
even if another filter changes.

As soon as an edit starts, the old rows, paging controls and CSV action
become unavailable. Leaving the view invalidates the timer. Requests
already sent may still reach the server, but stale responses cannot
replace a newer view. The delay applies only to the browser. Direct HTTP
and Rust client requests are unchanged.

If a list request loses its connection, **Retry** can repeat the read with
the same search, filters, sort, page and view. The button holds only those
controls and the route and session identifiers in memory. It discards the
old rows and export link. In a signed-in app the browser checks the session
again before requesting the list. A changed account or session pin starts
a fresh list, as does leaving the failed route. Retry never replays a write.

## Authority

As in v1, the projection only reads its source and writes the output
directory. The server writes only to its data directory and opens no
outbound connection during ordinary service. The self-test starts a child
process running the same server file. Use plain HTTP only for private
loopback development. [Direct HTTPS](WEBAPP-PROJECTION-V3.md#direct-https)
also reads operator-selected certificate and key files and sets Secure cookies.

## Non-claims

[v3](WEBAPP-PROJECTION-V3.md) adds sign-in rate limits, explicit CSRF tokens,
pairwise cross-row constraints, and reviewed field migration. Its implementation
is authored with focused verification pending. No password reset, email,
multi-factor sign-in, distributed protection, hosted evidence, or production claims.

## Evidence

- **Unit tests:** `src/webapp/tests.rs` covers the v2 conventions (accounts,
  default and row-level permissions, keys, steps, filtered and summed
  rollups) and their `SPX-WA102` failures.
- **Benchmark self-test:** in `benchmarks/webapp-tokens-v2`, the generated
  20-entity TeamDesk Enterprise app passes its self-test across all four
  roles.
- **Negative controls:** while the runtime was developed, removing write,
  read, workflow, or key enforcement each made the self-test fail.

## Focused SG regression gate

`cargo test --locked -p semaprax --lib webapp::tests::sg_regressions`
checks normalized-route and output-name refusal plus actual compiler-generated
Node HTTP behavior: scalar postconditions, unique-key failures, prototype-shaped
field names, paused PUT deletion/workflow/auth races, canonical single-writer
claims, mirror staging failure rollback, and snapshot restart recovery with
exactly one history entry. This is local Node/filesystem evidence; it does not
claim browser, hosted, multi-process coordination or production support.

## Workflow boards

A generated entity list with a workflow has a **Board** button. Declare
`task_status_step` for a `Task` record with a variant field named
`status`, for example. The board follows the variant's declared cases in
order. With several workflows, choose **Board by** followed by the field
name. Entities without workflows keep the list only.

The list and board share the same readable rows, search, enumeration
filters, sort order and page. Each lane counts only the current page.
Switch back to the list to change sorting. CSV continues to export the
filtered result across pages. Use a card's title for details or **Edit**
to choose an allowed next state. Saving still requires the server's ordinary
authentication, CSRF, policy, transition and validation checks.

To try the 20-entity application on an empty local data directory, follow
the [TeamDesk browser recipe](../platform-tests/webapp-browser-v1/README.md).
Its automated setup seeds the prerequisites for creating a task.
