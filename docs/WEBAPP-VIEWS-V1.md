# Typed webapp views v1

Status: Local example with focused compiler and Chromium checks.

Audience: Developers generating the Workboard application.

[Workboard](../examples/webapp/workboard.spx) defines a task tracker in one
SEMAPRAX module. Its records and functions describe the stored data, sign-in
rule, workflow, write policy and presentation. The compiler generates the
browser and server. Change the module and generate again to change the view.
There is no HTML or JavaScript to maintain.

This example runs on loopback. The [Workboard browser tests](../platform-tests/webapp-browser-v1/tests/workboard.spec.mjs)
exercise the generated UI and server together, including edits from two tabs.

## Try Workboard

From the repository root, use a SEMAPRAX compiler with typed webapp views,
Node.js 22 or later, and a current Chromium browser. Use a fresh directory
for this example and keep the server on loopback.

```sh
WORKBOARD="$(mktemp -d)"
semaprax webapp examples/webapp/workboard.spx -o "$WORKBOARD/app"
node "$WORKBOARD/app/server.mjs" --host 127.0.0.1 --port 0 --data "$WORKBOARD/data" --setup
```

Open the loopback URL printed by the server.

1. Choose **Member**, then **+ New Member**. Enter an email such as
   `alex@example.test`, check **active**, leave **viewer** off and set a password of at least
   eight UTF-8 bytes. Choose **Create**. During setup anyone who can reach the
   server has unrestricted access until the first password is set.
2. Sign in with that email and password. Choose **Task**, then **+ New Task**.
   Enter `Review release notes` for **Task title**. Change **Story points**
   from its initial `3` to `8`.
   Both **Delivery stage** and **Review status** start at `Open`. Choose **Create**.
3. Look for the title, **Points 8** and **Ready** on the detail page. The
   example estimates two hours per point and highlights tasks at 16 hours
   or more. Choose **Back to list**. Switch between **Cards**, **List**,
   **Board by stage** and **Board by review** on the same filtered page.
4. Choose **Edit** on the card in either board. Set **Delivery stage** to `Done`
   and choose **Save**. The mixed proposal is refused. Leave **Delivery stage** at
   `Done`, set **Review status** to `Done` and save both together. The badge
   becomes **Complete**. Neither workflow permits a return to `Open`.

To revisit the same data, stop the server with Ctrl+C and run the following
in the same shell. Sign in again if prompted.

```sh
node "$WORKBOARD/app/server.mjs" --host 127.0.0.1 --port 0 --data "$WORKBOARD/data"
```

Use disposable credentials and data. Active members with **viewer** off
can administer members and edit tasks. To try the read-only role, create
another active member with **viewer** on, then sign in as that member.
They can read tasks worth up to eight points and see the member directory.
They cannot edit tasks or members. This example has no tenant isolation.

## Declare a view

For an entity named `Task`, pair a presentation record named `TaskView` with
one pure function named `task_view`. Use the entity's canonical snake-case
path as the function prefix. In [the example](../examples/webapp/workboard.spx)
the function takes `title: string`, `points: i64` and `stage: Stage`.
Parameters select fields of the current row by exact name and type. Omit
fields you do not need. The body returns a direct literal of the matching
view record. The compiler evaluates its field expressions once each in
the order written, using the supported webapp expression subset.

| Field | Type | Browser behavior |
| --- | --- | --- |
| `title` | `string`, required | Card and board link text or detail heading. An empty title falls back to the row number. |
| `subtitle` | `string`, optional | Supporting text, omitted when empty. |
| `badge` | `string`, optional | Short label, omitted when empty. |
| `highlight` | `bool`, optional | Selects predefined emphasis when true. |

All text becomes text nodes. Try a task titled `<b>Review</b>` to see the
literal brackets. The generated client owns the layout, styles, links and
actions. View values cannot supply markup, URLs, CSS or event handlers.

Use ordinary row invariants for stored values. Workboard requires a nonempty
title and nonnegative points. A view record cannot carry invariants, and a
view function cannot carry effects, contracts or protocols. A conflicting
`view` field, ambiguous owner, reference to the presentation record or
second convention on it can produce `SPX-WA102`. For `SPX-WA103`, check
that the result is a direct record literal and each field expression is
supported. A record name ending in `View` alone does not opt in. A scalar
`task_view` retains the ordinary computed-field convention.

## Live draft preview

On **+ New Task**, enter a title and change **Story points** from 3 to 8.
The draft card highlights immediately. Clear the number to remove the card.
Enter `9007199254740993` to see the exact integer, or `9223372036854775807`
to trigger **View unavailable**. Editing the number restores the card.
The preview uses the same text-only renderer as the detail page. For an
unsaved task, **Draft** takes the place of a row number.

Create and edit forms preview typed views only on non-account entities.
Each input or selection change reads the form again and runs the same
local checks as submission, using the loaded collections and permissions.
An incomplete, invalid or locally denied proposal clears the preview.
For example, when editing an open task, set **Delivery stage** to `Done` and the
preview disappears until **Review status** agrees. The preview also requires
read permission for the proposed values.

Previewing sends no request, adds no history entry and offers no actions.
A view arithmetic failure affects only the preview. Saving still runs the
usual checks independently. The server decides whether to accept the
change against current data, including constraints the form cannot check.

## Data, permissions and failure

For an ordinary view the browser evaluates the view on readable rows.
To publish only the view, use a [projected route](WEBAPP-ROUTES-V1.md#keep-stored-fields-on-the-server).
The rest of this section describes ordinary views. The presentation record has
no collection, storage schema, migration, form field or CSV columns.
Changing only presentation does not migrate stored rows. Use
`semaprax webapp examples/webapp/workboard.spx --api` to inspect the data
surface. Omitting a field from a view does not hide it from the API.

Workboard's `task_can_write` requires a non-viewer and `stage == review`.
Each selector
offers legal individual steps, and the browser evaluates the combined row
when saving. The server independently checks the current row, the proposed
row, transitions and invariants. A view cannot grant read or write access.
See [coordinated workflow changes](WEBAPP-PROJECTION-V3.md#coordinated-workflow-changes)
and [sign-in and CSRF](WEBAPP-PROJECTION-V3.md#sign-in-and-csrf).

For a checked arithmetic example, create a second task with
`9223372036854775807` points. The value fits an `i64` and satisfies the
record invariant. Doubling it in `highlight` overflows. That task's view
falls back to its row number and **View unavailable**. The other cards
remain visible. Use **List** or the row number to inspect the stored data
and edit the points down to a representable estimate.

## Named row actions

**Add point** and **Complete** on a task's detail page come from SEMAPRAX
functions. For example, Workboard completes both workflow fields in a
single operation.

```spx
record TaskChanges {
    points: i64,
    stage: Stage,
    review: Stage,
}

fn task_action_complete(points: i64, stage: Stage) -> TaskChanges
    requires stage == Stage::Open {}
{
    TaskChanges {
        points: points,
        stage: Stage::Done {},
        review: Stage::Done {},
    }
}
```

Define a pure `<entity>_action_<verb>` function on a stored entity other
than the account. Use snake case for the entity path and verb. Bind
row parameters to stored fields by name and type. Return a direct record
literal of the entity itself or a paired `<Entity>Changes` record.

Declare each field that an action will replace with its exact stored name
and type. A changes record must have at least one field. Multiple actions
can share it. The compiler evaluates the initializers once in source order
and fills the remaining fields from the current row. For example, neither
action needs to receive or copy the title. The changes record has no
collection, route or independent constraints. Keep invariants on the
stored entity. The server validates the entire resulting row.

Preconditions, field expressions and postconditions use the
same checked expression subset as other webapp functions. The compiler
emits the available routes in `webapp --api`. An existing scalar
`task_action_cost` still defines a computed field.

The button previews the operation on the readable row. A failed
precondition, overflow, invalid step or denied proposal disables it.
Actions without inputs post just `{}` to the named route, for
example `POST /api/task/1/actions/complete`. The client uses the same
session and CSRF exchange as the edit form. It cannot supply replacement
fields or choose the actor. A lost response requires checking current
state before another attempt. The client never automatically retries.

The server checks access again after reading the body. By default it
applies the operation to the latest stored row. A concurrent change can
affect the result. For example, **Add point** adds one to the latest
value. It does not send an old title or reset an intervening edit.
The normal update checks still apply, including row invariants, references,
keys, workflow edges, cross-row constraints and write permission for the
result. A checked failure returns HTTP 400 without committing a row.
A successful update publishes one row and its normal update history
entry. These operations cover one existing row per request. There is
no cross-table transaction, background job or arbitrary code endpoint.

### Accept a typed argument

Workboard uses this function to increase a task estimate by a chosen
amount. The compiler generates the amount control, a local preview
of whether submission is allowed, and a server handler.

```spx
fn task_action_add_points(points: i64, stage: Stage, review: Stage, input_amount: i64) -> TaskChanges
    requires stage == Stage::Open {}
    requires input_amount > 0
{
    TaskChanges {
        points: points + input_amount,
        stage: stage,
        review: review,
    }
}
```

Open an unfinished task, enter `2` under **Amount** and choose **Add points**.
The browser posts `{"input_amount":2}` to
`/api/task/1/actions/add_points` for task 1. If another tab has already
increased the estimate from three to four, the new total is six. Zero
fails the precondition. Checked overflow also leaves the row unchanged.

The compiler binds a parameter matching a stored field to that field.
This takes precedence even for names starting with `input_`. A type
mismatch is an error. For other parameters, use `input_` followed by
lowercase snake case. The suffix must start with a letter. Names `id`,
`*_id`, `me`, `my_*`, `actor` and `password` are reserved. Inputs are
by-value `i64`, `f64`, `bool`, `char`, `string` or payload-free variants.

`semaprax webapp examples/webapp/workboard.spx --api` lists the exact
keys and wire types. Send a flat JSON object with each input once.
Numbers must be JSON numbers. Strings, single Unicode characters and
variant names use JSON strings. A boolean uses `true` or `false`.
Missing, extra, repeated or mistyped arguments return HTTP 400. Session,
CSRF and row permissions still apply. The history records resulting field
changes. Inputs themselves add no storage fields.

### Check the proposed result

Use `ensures` to check the relationship between the old row, typed inputs
and the actual result. For example, an action that increases an estimate
can also promise to leave the workflow alone.

```spx
fn task_action_estimate(points: i64, stage: Stage, review: Stage, input_amount: i64) -> TaskChanges
    requires input_amount > 0
    ensures result.points == points + input_amount
    ensures result.stage == stage && result.review == review
{
    TaskChanges {
        points: points + input_amount,
        stage: stage,
        review: review,
    }
}
```

The generated browser and server check preconditions first, evaluate
each initializer once in source order, then check each guarantee in
declaration order. A direct `result.field` reads the value already
computed for that field. In a changes record only the declared fields
are available this way. Omitted stored fields come from the current row
after the checks. The expression subset supports scalar field reads and
pure scalar helpers. Passing the whole result record to a helper is
outside that subset and yields `SPX-WA103`.

A failed guarantee disables the preview. The server independently checks
the operation on the current row. A failed check returns HTTP 400 before
the row or its history changes. A successful check still requires the
usual row validation and permissions. These guarantees run on each
invocation. For one to eight `i64` or `bool` changes, the
[action checker](../scripts/graph_review/VERIFY-ACTIONS.md#check-several-fields-together)
can check the entire declared input domain and look for two complete
records that satisfy the same guarantees.
It can show the failing clause and a small set of inputs to reproduce it.

### Require an unchanged row

Check **Require unchanged row** in the action group to act only on the
stored values you reviewed. The checkbox covers actions with and without
inputs. By default it starts unchecked. The tab keeps your choice as you
navigate between views. A full page reload resets it to unchecked.

With [`--require-row-guards`](WEBAPP-PROJECTION-V3.md#require-row-guards),
the checkbox stays checked and disabled. Each page load reads the policy
from the server. An ordinary action request returns HTTP 428 in this mode.

Try this in Workboard with the default policy while signed in as a non-viewer.

1. Create an open task with the default three points. Open its detail
   page in two tabs. In the first, check **Require unchanged row** and
   enter `2` under **Amount**.
2. In the second tab, choose **Add point** and wait for **Points 4**.
3. In the first tab, choose **Add points**. The server returns HTTP 412.
   The estimate stays at four and the refused action adds no history entry.
4. Choose **Compare changes** to see the estimate change from three to
   four. This read keeps your input and the original row digest. It never
   updates the action to use the latest values or retries it.
5. To accept the new estimate, reload the first tab and review **Points 4**.
   Check **Require unchanged row** again, enter `2` and choose **Add points**.
   If the row still matches, the estimate becomes six with one new update
   in history.

For task 1 the browser posts the same `{"input_amount":2}` body to
`/api/task/1/actions/add_points/guarded`. It sends `X-Semaprax-If-Row`
with the lowercase hexadecimal SHA-256 digest of the UTF-8 bytes for the
entity path, one LF and the canonical JSON of the opened row. This includes the ID
and all stored fields in declaration order, with exact integer tokens.
A title edit alone can block the action. Restoring the same values matches
again. Changes to other rows fall outside the check.

The guard grants no permissions. Session, source, CSRF and access checks
still apply. If Web Crypto cannot compute the digest, the browser sends
no action request. It never falls back to the ordinary route. A
[Rust client](WEBAPP-CLIENT-V1.md#guard-an-action-from-rust) can use the
same guard with a snapshot from the detail response.

## Dashboard totals

Choose the dashboard after creating a task. Workboard's **Open tasks**
tile displays the number still open, the number of tasks and their total
points. Complete a task to change only the open count. Create a nine-point
task, then sign in as a viewer. The task disappears from both the list and
the totals.

Pair a pure `task_summary` function with a `TaskSummary` record. Return a
direct literal with `title: string` and `value: i64`. Optional fields are
`detail: string` and `highlight: bool`. The title and detail are plain text.
The account entity cannot define a summary. Like a view, this presentation
record adds no stored fields or routes.

Each input is an `i64` passed by value. For example, Workboard uses the
first, third and fourth forms in this table.

| Parameter | Input |
| --- | --- |
| `count_rows` | All rows this reader can see in the collection |
| `count_active` | Rows with a stored boolean `active` set to true |
| `count_stage_open` | Rows with stored variant field `stage` equal to `Open` |
| `sum_points` | Checked sum of the stored integer field `points` |

Use the exact field spelling and the snake-case variant name. The compiler
rejects ambiguous inputs, names that shadow stored or computed fields,
references and computed values. The generated server computes each input
over the rows the current reader can see, in stored order before filtering
or pagination. An empty sum is zero. An overflowing intermediate sum
or a failed presentation expression shows **Summary unavailable** on
that tile. Other tiles and navigation remain usable.

### Dashboard response

By default the browser reads `GET /api/~dashboard` once after session discovery.
The server applies the same session precondition and read policies as
a collection request. The response has one key for each entity path.
Every count and sum is a canonical decimal string in the signed 64-bit
range. Counts are nonnegative. For example, a Workboard reader with
one visible open task can receive the following response.

```json
{
  "member": {"count": "1", "enums": {}},
  "task": {"inputs": {"count_rows": "1", "count_stage_open": "1", "sum_points": "9007199254740993"}}
}
```

A default tile includes the total and an `enums` map from each stored
enum field to counts for every case, including zeros. A custom tile
supplies only its declared `inputs`, or `{"error":"overflow"}` if
aggregation failed. The browser validates the response before replacing
the page and runs the generated summary function on those inputs.
Malformed counts or missing tiles leave a retry prompt. The route
transmits no rows or computed columns. Its work still scales with
the number of stored rows and aggregate inputs.

### Render the initial dashboard on the server

For an application without accounts, pass `--render-dashboard` when
starting the generated server. Try the [Dispatch example](../examples/webapp/dispatch.spx)
on a private loopback port with Node.js 22 or later.

```sh
ROOT="$(mktemp -d)"
semaprax webapp examples/webapp/dispatch.spx -o "$ROOT/site"
node "$ROOT/site/server.mjs" --host 127.0.0.1 --port 0 --data "$ROOT/data" --render-dashboard
```

Open the printed URL, create a shipment and add parcels for it. Reload
the home page with JavaScript disabled to read the stage totals and
weight. A checked weight overflow leaves the stage totals visible.
Navigation, forms and writes require JavaScript. Keep the listener
private. Anyone with access to this example can edit the data.

- The flag is off by default. It is rejected for account apps, even
  during setup, and for offline commands. Account dashboards keep their
  session checks. The eight generated files remain unchanged on disk.
- Each GET or HEAD for `/` or `/index.html` computes the dashboard from
  current data. HTML is served with `Cache-Control: no-store`. The same
  typed summary definitions supply the page and subsequent browser
  views. Text and attribute values are escaped. The page includes only
  aggregate inputs and display text from the dashboard, never the rows.
- The initial dashboard checks the embedded source and projection
  digests against the loaded schema. Mismatch requires a reload.
  The browser validates the embedded aggregate data just like an API
  response. Invalid input shows a retry prompt. Only an exact match
  reuses the visible DOM. Otherwise the browser rebuilds the view from
  the checked values. The public digests identify versions and cannot
  authenticate the page or its data.
- The browser consumes that snapshot once. Further dashboard visits use
  the live API. A URL fragment never reaches the server, so a deep link
  also incurs the initial computation. The browser discards the snapshot
  on those routes. `--require-projection` still applies to every ordinary
  API read and write. The initial HTML is public to callers of the site.

This trades [one fewer request for a larger HTML response](../platform-tests/webapp-browser-v1/README.md#initial-dashboard).
Use the default for workloads dominated by deep links or expensive
aggregates. The server scans the rows on every document request.

## Choose table columns

[Repairs](../examples/webapp/repairs.spx) shows the item, stage, remaining
hours and technician in **List**. Choose **Hours left** to sort all matching
repairs by the computed value `estimated - spent`, across pages. Choose
**Assigned to** to sort by the stored technician ID. Each cell links to
the technician using their display name.

```spx
record RepairTable {
    item: string,
    stage: string,
    remaining: string,
    technician_id: string,
}

fn repair_table() -> RepairTable
{
    RepairTable { item: "Item", stage: "Status", remaining: "Hours left", technician_id: "Assigned to" }
}
```

Pair a non-account entity with a pure, parameterless `<entity>_table`
function that directly constructs `<Entity>Table`. Declare one or more
stored or computed field names on the table record. The declaration
sets column order, even when the constructor lists labels in another
order. Computations such as `repair_remaining` can appear later in the module.

Each column has type `string` and a literal heading. Headings render as
plain text and must be nonblank and unique after collapsing whitespace.
The browser always puts `id` first and `Actions` last. Both headings are
reserved in any ASCII letter case. Invalid table declarations produce
`SPX-WA102`. An indirect constructor produces `SPX-WA103`.
An unpaired record remains a normal entity. A scalar computation named
`<entity>_table` keeps its ordinary meaning.

The table only controls presentation. Omitted fields still reach the
browser in readable rows, and stored strings such as `notes` remain
searchable. Forms, workflow rules, validation, JSON, CSV order and Rust
client types stay the same. Apply read policies to control access to rows.
Without a table declaration **List** shows all columns.

## Order and label the form

Workboard puts both workflow selectors next to each other above the
estimate. Declare the order on `TaskForm`. In `task_form()`, supply a
label for each stored field.

```spx
record TaskForm {
    title: string,
    stage: string,
    review: string,
    points: string,
}

fn task_form() -> TaskForm
{
    TaskForm {
        title: "Task title",
        stage: "Delivery stage",
        review: "Review status",
        points: "Story points",
    }
}
```

All fields in the presentation record have type `string`, including
labels for numbers, booleans and references. Use literal text. Each label
must be nonblank and unique after collapsing whitespace. Each stored
field must appear exactly once. The declaration determines the order
even if the constructor lists labels in a different order.

The generated create and edit forms keep the original input types and
associate field errors with each control. Labels never become HTML,
field names, validation rules or request keys. For example, the last input
above is still stored as `points: i64` in the second position. Passwords
and account forms stay under the built-in sign-in convention. A scalar
`task_form` still defines a computed field.

When a stored string or character contains a line break, the edit form
uses a multiline control. Browsers display CR and CRLF as LF. If the
visible value matches the initial text, validation, permissions, preview
and saving use the original line endings. Changing the text uses the
control's current value, including any LF line breaks. Clearing the
control sends an empty value through the usual checks.

## Choose controls and field help

In [Tickets](../examples/webapp/tickets.spx), a new message starts with a
text area. The note code stays on a single line even though its name
contains `note`. The contact field requests an email keyboard.

```spx
record TicketControls {
    contact: string,
    message: string,
    note_code: string,
}

fn ticket_controls() -> TicketControls
{
    TicketControls { contact: "email", message: "multiline", note_code: "text" }
}
```

Select any subset of stored string fields. Use `text`, `multiline`,
`email`, `tel`, `url` or `search`. The last four set the keyboard hint on a
text input so the browser preserves whitespace. Put validation in the
record's `requires` clauses. Omitted fields keep their default controls,
and stored line breaks still take precedence when editing.

For help beside a field, pair `TicketHints` with `ticket_hints()` in the
same way. Each entry is a nonblank string and can describe any stored
field, including a checkbox. The browser renders help as plain text and
links it to the input with `aria-describedby`.

Both pairs are optional. Use a pure, parameterless function returning a
direct record constructor with literal strings. Neither pair changes the
stored data or API. Account fields keep the built-in controls and help.

## Explain form validation failures

[Workboard](../examples/webapp/workboard.spx) rejects negative estimates
with `requires points >= 0`. The form explains how to fix the estimate
when a user clicks **Create** or **Save**.

```spx
record TaskErrors {
    points: string,
}

fn task_errors() -> TaskErrors
{
    TaskErrors { points: "Enter zero or more story points." }
}
```

Pair `<RecordName>Errors` with a pure, parameterless `<entity>_errors`
function. Return a direct record constructor with a nonblank string literal
for each selected stored field. Account entities cannot use this convention.
Messages are public, plain text. The form associates the message with the
control and focuses the first invalid field in display order.

A local row rule reports against its first attributed field. When several
rules fail for the same configured field, the form shows its explanation
once. Write a message that covers all such rules. Unconfigured fields
keep their original rule text. To try both cases, leave the title empty
and enter `-1` for **Story points**. Change the estimate to `1.5` to see
the separate integer decoding error.

Only local rule messages change. The server still checks the original
rules and returns the same API errors. The form also preserves errors from
decoding, references, uniqueness, workflow steps, permissions and conflicts.

## Set editable starting values

Workboard starts each new task at three points. Enter a title to see
**Points 3** in the preview. Change the estimate to zero to see **Points 0**.
Clear the field and choose **Create**. The field stays empty and the form
asks for an integer.

```spx
record TaskDefaults {
    points: i64,
}

fn task_defaults() -> TaskDefaults
{
    TaskDefaults {
        points: 3,
    }
}
```

Pair a pure, parameterless `<entity>_defaults` function with a matching
`<Entity>Defaults` record. Return a direct record literal. Include at least
one stored field, matching its name and type exactly. Use literal booleans,
signed `i64` integers or single-line strings. Integers keep their full
precision. Text goes into the control as data. Leave out references, variant
and workflow fields, account entities and computed values. Keep the defaults
record free of invariants, references to it and other conventions.

These values initialize the create form once, before preview. Editing a
saved row starts from its stored values. Validation and permissions apply
as usual. The API still requires every stored field, even when the browser
supplies a starting value. Defaults add no collection, CSV column or migration.

## Fields updated by actions

Use `<Entity>LockedDefaults` as the result of `<entity>_defaults()` to
protect a set of stored fields. For example, the
[request tracker](../examples/request-web/tracker.spx) declares

```spx
record RequestLockedDefaults {
    state: i64,
}

fn request_defaults() -> RequestLockedDefaults
{
    RequestLockedDefaults { state: 0 }
}
```

The same literal, type and isolation checks as editable defaults apply.
Choose one defaults record per entity. Every member of the locked record
is protected. The browser displays disabled controls and sends the full
row. The API listing marks these fields with `locked(state)` in this example.

- Creation must supply the declared initial values. An ordinary PUT must
  supply each protected field's current value. The server compares decoded
  values after reading the body. A difference returns HTTP 400 without a
  write or audit entry. Stale guarded writes can fail earlier.
- A named action can change the fields after the usual permission, row
  and transition checks. Keep allowed changes in the action and enforce
  valid stored states in the record. A protected field with no action to
  change it stays fixed for that row's lifetime through the API.
- This convention leaves deletion, operator restore and migrations unchanged.
  It does not authenticate users or protect against an operator changing
  storage. Regenerate and deploy the server together with its schema.
