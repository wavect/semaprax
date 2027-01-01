# Generate OpenAPI for a deployed web app

Give an external client the endpoints of a specific generated site. The
generator uses the compiler's full [Web inventory](../../docs/WEBAPP-CLIENT-V1.md)
and verifies the files of the deployment. The [scalar OpenAPI command](../../docs/OPENAPI-V1.md)
remains available for pure functions.

From the repository root, set `SPX` to an absolute compiler path and
`WORK` to an empty absolute directory. Use Python 3.10+ and Node 22+.

```sh
p=scripts/webapp_openapi
source_file=examples/webapp/workboard.spx
"$SPX" webapp "$source_file" -o "$WORK/site"
python3 -I -B "$p/generate.py" --compiler "$SPX" "$source_file" "$WORK/site" \
  > "$WORK/workboard.tmp" && mv "$WORK/workboard.tmp" "$WORK/openapi.json"
```

For a site with a custom title, pass the identical `--title` to both
commands. The generator writes one canonical UTF-8 OpenAPI 3.1 document
with a trailing newline. Set `--max-bytes N` to lower the 16 MiB output
limit. Refusals emit no document. Use a fresh temporary output to keep a
previous document intact. Keep the site, compiler and source immutable
during generation. The tool asks the compiler to verify the site before
and after rendering, reads only the two digest exports from the end of
the verified schema and never executes the site's JavaScript. Digests do
not authenticate the files or prevent concurrent replacement.

## Consume the contract

The [independent Node client](live.mjs) starts a loopback server and
uses standard fetch, cookie handling and exact numeric tokens. It
derives paths and parameter expectations from the published document.
Use a trusted generated site only. For an existing TypeScript or Python
client, import the JSON into an OpenAPI 3.1 reader and select the trusted
origin explicitly. The document specifies a relative server URL.

- Send `x-semaprax-source` and `x-semaprax-projection` as
  `X-Semaprax-Source` and `X-Semaprax-Projection`. Read
  `x-semaprax-preconditions` for the CSRF, session, row and ticket
  requirements. Check deployment flags with the operator.
- Preserve signed 64-bit JSON numbers with an exact decoder. JavaScript
  clients can use reviver source text and `JSON.rawJSON` as in the
  example. Sending quoted integers fails.
- Use the detail response's `X-Semaprax-Row` on guarded writes. On a
  stale row, fetch it again and review the new state. A marked 412
  indicates a different deployment. Do not retry a write blindly.
- Read `x-semaprax-runtime-policy` for conditions JSON Schema cannot
  enforce, including visibility, state transitions and byte counts.
  The server decides access. The document contains no session tokens
  and grants no permissions. Review field names before sharing a contract.

## Declared routes

An app with `WebRoute` declarations publishes each handler at its own path
and lists them all in `x-semaprax-handlers`. `x-semaprax-access.caller` is
`public`, `signed-in` or `projected`. The latter requires a session.
`x-semaprax-projected` lists entities that return only published fields
and IDs. They have no generic write, ticket, history or link operations.
A declared action returns the published row. Its row guard cannot detect a
change confined to private values. A public operation has an empty `security` list
and takes no session header. A signed-in read needs the session cookie. A
signed-in action also needs the CSRF cookie and token.

Declared actions have no `/api/.../actions/...` path. Send
`X-Semaprax-If-Row` to the declared path to guard one. Views return only
their view fields and no row digest, so read the digest from the entity's
detail response.

## Focused checks

```sh
python3 -I -B "$p/verify.py" "$SPX" "$WORK"
mkdir "$WORK/data"
node "$p/live.mjs" "$WORK/site" "$WORK/openapi.json" "$WORK/data"
```

The Python check compares the inventory and the document in both
directions, resolves local references and tests refused drift, unsupported
types, duplicate paths and size limits. It includes a public app, uploads,
live streams and declared routes with their access, refused aliases and a
policy change. It sends no requests to declared routes. The loopback check covers every method and path in the
Workboard document, including refusals for disabled features and missing
tickets. It checks request and response examples, hidden rows, exact
integers, stale row guards and both deployment pins. It exercises only the
schema keywords needed for these responses. Other clients, hosted sites,
live stream delivery and file transfers are outside this HTTP check.
