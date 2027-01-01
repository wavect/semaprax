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
Entity CRUD, sessions, and other built-in APIs retain their existing paths
and permissions. Review those permissions separately when publishing a view.

## Access and failure behavior

Public access is limited to GET views with no account-dependent read policy.
A row-only filter still runs. Signed-in access requires an account entity.
Account entities cannot themselves have custom handlers. A setup session
cannot act as a member. The server establishes the caller and checks the
existing [policies](WEBAPP-PROJECTION-V2.md) with that account. An action
receives its row fields and declared `input_*` values. It cannot take a
caller identity from the request. The server checks authorization again
after reading the request body.

Use the same deployment pins, session pin, cookies and CSRF token as for
the [generated client](WEBAPP-CLIENT-V1.md). For a conditional action,
read `X-Semaprax-Row` from the ordinary detail GET and send it as
`X-Semaprax-If-Row` to the declared path. The header is mandatory with
`--require-row-guards`. A view response omits the row digest.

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
custom authentication providers or streaming responses.

## Inspect and test

```sh
p=platform-tests/webapp-browser-v1
"$SPX" webapp "$p/routes.spx" --graph
"$SPX" webapp "$p/routes.spx" --api --json
"$SPX" webapp "$p/routes.spx" --rust-client
"$SPX" webapp "$p/routes.spx" -o "$WORK/site"
python3 "$p/routes.py" "$SPX" "$WORK"
node "$p/routes.mjs" "$WORK/site"
```

Use a fresh scratch directory and the browser harness's Playwright
installation with Chromium. The graph's `web_handlers` by entity path and
the API's per-entity `handlers` expose the same identities, paths, access,
inputs and results. The schema includes those bindings in the projection
digest. The [OpenAPI generator](../scripts/webapp_openapi/README.md)
checks the site before projecting them. Rust clients use `article::view(1)`
and `task::actions::add::request` or `guarded`. The transport still owns
cookies and credentials. The example uses loopback and local storage.
