# Declare HTTP paths for a Web application

Use a checked view for a read and a checked action for a write. In the
[example](../platform-tests/webapp-browser-v1/routes.spx), anyone can
read the title of a visible article. A signed-in member can read a task
if its row policy permits it. Only a writer can add points to that task.

```spx
@id("routes.route.article")
fn route_article() -> WebRoute
{
    WebRoute { handler: "routes.article.view_fn", method: "GET", path: "/articles/{id}", access: "public" }
}

@id("routes.route.add")
fn route_add() -> WebRoute
{
    WebRoute { handler: "routes.task.add", method: "POST", path: "/tasks/{id}/add", access: "signed-in" }
}
```

Declare one record named `WebRoute` with exactly those four string fields
and no invariants. Each `route_<name>` is a pure, parameterless function
with an explicit identity and a direct record literal of string constants.
The handler names the explicit stable ID of a view or action. The Web
projection checks these ordinary declarations before creating a site.

| Request | Input and result | Caller |
| --- | --- | --- |
| `GET /articles/1` | Returns only the view, e.g. `{"title":"Visible"}` | Public, even if a cookie accompanies the request |
| `GET /tasks/1` | Returns the task view | Signed in, with read access to that row |
| `POST /tasks/1/add` | Send `{"input_amount":2}`. Returns the updated row | Signed in, with CSRF protection and read and write access |

A template starts with a literal and has exactly one `{id}` segment.
Other segments match `[a-z][a-z0-9-]*`. The ID is a canonical positive
decimal i64. The server matches the raw target, so queries, escaped
spellings and trailing slashes are outside the contract. Prefixes `/api`
and `/assets` are reserved. Each method and path pair is unique. Each
handler has at most one path. Once routes are declared, every action needs
a route and the automatic action and guarded action URLs are disabled.
For ordinary views, entity CRUD and the other built-in APIs retain their
existing permissions. Use a projected view to restrict the entire entity.

## Keep stored fields on the server

In the [ticket example](../platform-tests/webapp-browser-v1/projected.spx),
the author publishes the subject as a title, status as a badge and whether
the customer code matched as a highlight. A reader learns all three facts.
The code itself, internal notes and severity score stay on the server.

```spx
@id("projected.route.ticket")
fn route_ticket() -> WebRoute
{
    WebRoute { handler: "projected.ticket.view_fn", method: "GET", path: "/tickets/{id}", access: "projected" }
}
```

This GET declaration applies to **every read of Ticket**. Sign-in and an
effective read policy are required. Setup cannot open these rows. The
declared path returns just the view. Detail, collections and successful
actions include the row ID too. Filtering, sorting, text search, labels
and CSV use the published fields. The dashboard counts readable tickets.
Row IDs, counts, action outcomes and changes in visibility can all reveal
information. Review those disclosures alongside the view expressions.
The audit feed excludes ticket entries, including earlier changes. Gaps in
sequence numbers can still indicate activity.

A projected entity has no generic create, replace, delete, ticket issuance,
history or links. Use a separately declared signed-in action with a write
policy. The server checks permissions again after reading input, verifies
the proposed row remains readable and evaluates its view before committing.
The browser offers actions to readers without predicting authorization.
Row guards cover the ID and **published values only**. A concurrent change
to a private field can leave a guard valid. Check any private precondition
inside the action. The example uses an existing store with two seeded rows.
It does not provide an intake workflow.

The compiler refuses projected accounts, references in either direction,
computed columns, rollups, dashboards with custom summaries, live feeds,
uploads and form or table customizations on the projected entity. Pairwise
constraints are unsupported throughout an app with projections. Keep the
site directory private and serve it with its generated Node server. The
private `model.mjs` participates in the deployment digest and is never a
static route. Keep source, developer graphs, backups and logs private too.
Treat helpers shared with ordinary entities as public code. Use
`--require-projection` to reject clients that omit deployment pins.
A policy change cannot recall data a reader already downloaded.

## Access and failure behavior

Public access is limited to GET views with no account-dependent read policy.
A row-only filter still runs. Signed-in access requires an account entity.
Account entities cannot themselves have custom handlers. A setup session
cannot act as a member. The server establishes the caller and checks the
existing [policies](WEBAPP-PROJECTION-V2.md) with that account. An action
receives its row fields and declared `input_*` values. It cannot take a
caller identity from the request. The server checks authorization again
after reading the request body.

Use [`verified:<name>`](WEBAPP-VERIFIED-ROUTES-V1.md) for a GET or POST
that requires an operator-provided external identity. These routes refuse
browser credentials. With row guards required, pair each verified action
with a view on the same entity and verifier. Use
[`--verified-routes-only`](WEBAPP-VERIFIED-ROUTES-V1.md#serve-only-verified-integrations)
to expose just those integrations and the readiness probe.

For session routes, use the same deployment pins, session pin, cookies and CSRF token as for
the [generated client](WEBAPP-CLIENT-V1.md). For a conditional action,
read `X-Semaprax-Row` from the ordinary detail GET and send it as
`X-Semaprax-If-Row` to the declared path. The header is mandatory with
`--require-row-guards`. A session or public view omits the row digest.

| Status | Example |
| --- | --- |
| 400 | Undeclared input or rejected action requirement |
| 401 | No active account or mismatched session pin |
| 403 | Denied write or invalid CSRF token |
| 404 | Unknown path or unreadable row |
| 405 | Wrong method on a declared path |
| 412 | Stale deployment or row |
| 428 | Required row guard omitted |
| 500 | View evaluation failed |
| 503 | Shared store unavailable for verification |

Malformed route declarations normally produce `SPX-WA109`. Ordinary
type and shape errors can precede route validation. A valid route grants
no new effects. This version supports single-row views and actions on the
generated Node server. It does not expose arbitrary functions, collections,
token issuance or streaming responses.

## Inspect and test

```sh
p=platform-tests/webapp-browser-v1
"$SPX" webapp "$p/routes.spx" --graph
"$SPX" webapp "$p/routes.spx" --api --json
"$SPX" webapp "$p/routes.spx" --rust-client
"$SPX" webapp "$p/routes.spx" -o "$WORK/site"
python3 "$p/routes.py" "$SPX" "$WORK"
node "$p/routes.mjs" "$WORK/site"
python3 "$p/projected.py" "$SPX" "$WORK/publication"
node "$p/projected.mjs" "$WORK/publication/site" "$WORK/publication/open"
```

Use a fresh scratch directory and the browser harness's Playwright
installation with Chromium. The graph's `web_handlers` by entity path and
the API's per-entity `handlers` expose the same identities, paths, access,
inputs and results. The schema includes those bindings in the projection
digest. The [OpenAPI generator](../scripts/webapp_openapi/README.md)
checks the site before projecting them. Rust clients use `article::view(1)`
and `task::actions::add::request` or `guarded`. The transport still owns
cookies and credentials. The example uses loopback and local storage.
