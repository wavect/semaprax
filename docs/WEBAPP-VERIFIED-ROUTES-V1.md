# Accept externally verified callers on Web routes

Local checks cover the generated Node server on loopback with file storage.

A support desk can let a separately deployed integration call selected
[declared routes](WEBAPP-ROUTES-V1.md). The integration sends a signed
token. A verifier chosen by the operator checks it and names one local
account. That account's existing permissions decide the rest.

## Declare a route

```spx
@id("desk.route.reply")
fn route_reply() -> WebRoute
{
    WebRoute { handler: "desk.ticket.reply", method: "POST", path: "/tickets/{id}/reply", access: "verified:support" }
}
```

Use `verified:<name>` with a GET view or a POST action. The name matches
`^[a-z][a-z0-9_]{0,31}$`. It is a public label that selects a verifier.
Keep issuers, subjects and keys out of it. The app needs an account entity.
Entities with a [projected view](WEBAPP-ROUTES-V1.md#keep-stored-fields-on-the-server)
cannot use verified routes.

## Serve only verified integrations

For a separate machine-facing listener, initialize the account store offline
with `--init-account`, then preload the [verifier](#supply-the-verifier)
pinned to the full generated site. For example, on loopback run

```sh
node --import ./identity-host.mjs server.mjs --data /srv/desk-data \
  --verified-routes-only --require-projection --require-row-guards
```

Only declared `verified:<name>` routes and the exact `GET` or `HEAD`
probe at `/api/~ready` are available. The probe requires no credentials or
projection header. A supplied stale deployment pin still fails. Other paths,
including the UI, static assets, session endpoints, generic API, public and
signed-in routes, return 404. Queries, encoded spellings and trailing
slashes do not create aliases. On a matching path a 405 lists only enabled
methods. No request on this listener issues a browser credential.

The server checks the same site files, identities, row policies and write
guards as usual. Startup requires a verified route, its verifier and an
account with a stored password record. Run setup and administrative commands
separately. Only host, port, HTTPS settings, data directory, shared SQLite,
projection and row guard options can accompany this flag. Do not start two
file-store servers on the same directory.

## Supply the verifier

The operator writes a trusted ES module and preloads it with Node's
`--import` option. In this example `identity-host.mjs` is the operator's
file and `/srv/desk-data` already holds an initialized account.

```sh
node --import ./identity-host.mjs server.mjs --data /srv/desk-data
```

Before `server.mjs` loads, the module must set
`globalThis[Symbol.for("semaprax.web.identity.v1")]` to a frozen object
with exactly these three properties.

| Property | Contract |
| --- | --- |
| `projection` | The reviewed deployment's `projectionDigest`, including the `sha256:` prefix |
| `names` | A frozen array holding each verifier name used by the app exactly once, in any order |
| `resolve(name, token)` | A synchronous function that returns an identity or `null`, or throws |

Pin `projection` as a reviewed value. Copying it from the site at startup
would make the comparison meaningless.

| Outcome of `resolve` | Meaning | Response |
| --- | --- | --- |
| `{ account: "7", login: "integration" }` | Token accepted and mapped to this local account | Continue with local checks |
| `null` | Invalid, expired, revoked or unmapped identity | 401 |
| Throws | Verifier outage, stale keys or untrusted time | 503 |
| Anything else, including a promise | Broken host | 503 |

`account` is a canonical positive decimal i64 string. `login` must equal
the login stored on that account, which catches a mapping that points at
the wrong row. Map the issuer and subject together.

The host is responsible for signature, issuer, audience, token type and
time checks, current keys, revocation and the account mapping. Because
`resolve` is synchronous, refresh keys outside the request and throw once
the snapshot is stale. The Rust
[external identity verifier](AUTHENTICATION-HOST-V1.md#verify-an-external-identity-before-dispatch)
describes a suitable narrow token profile. The Node server does not load it.

## Reference preload

The [reference host](../scripts/web_identity/host.mjs) uses Node's crypto
library and the signed token fields in the [Rust profile](AUTHENTICATION-HOST-V1.md#accepted-token-profile).
Supply trusted public data and synchronous clock and generation readers in
an operator-owned module. For example, with a reviewed deployment pin, a
32-byte Ed25519 public key, and Unix time in seconds, use this preload.

```js
import { install } from "./host.mjs";
import { projection, publicKey, validUntil, generation, now, currentGeneration } from "./operator.mjs";

install({
  projection, now, currentGeneration,
  verifiers: [{
    name: "support", issuer: "https://issuer.example", audience: "desk",
    tokenType: "semaprax-id+jwt", generation, validUntil,
    keys: [{ id: "jan", publicKey }],
    accounts: [{ subject: "support-service", account: "7", login: "integration" }],
  }],
});
```

The operator supplies `now()` and `currentGeneration(name)` independently
of the immutable snapshot. The generation must be a positive safe integer.
A mismatch or a time at or past `validUntil` stops dispatch. Advance the
trusted generation when revoking keys or account mappings and restart
with the replacement snapshot. Duplicate verifier names, profiles, key
IDs, key bytes and ambiguous mappings are refused. No private signing key
belongs in the server. The [test preload](../platform-tests/webapp-browser-v1/verified-host.mjs)
uses local files to simulate trusted updates.

The graph, API inventory and deployment schema retain the access string.
OpenAPI exposes each verifier as its own bearer scheme. The Rust client
returns `client::Verified<T>`. Its transport supplies the bearer header
and forwards the source pin and any `row_header()`. Use
`guarded(id, row, &input)` to submit the opaque guard. Browser controls
omit verified actions.

## Startup checks

The server reads the host once, before opening a listener or the data
directory. It exits with status 2 when any of these checks fails.

- The site files must match their projection digest. Verified routes turn
  this check on without `--pin-assets`.
- The host must be present, frozen and complete, name this projection and
  cover exactly the declared names. A host supplied to an app without
  verified routes is refused too.
- Plain HTTP must listen on `127.0.0.1`, `::1` or `localhost`. Use the
  [HTTPS options](WEBAPP-PROJECTION-V3.md) for any other address.
- `--setup` and `--self-test` are refused. Create the first account with
  `--init-account`.

Account initialization, `--check-https`, `--self-test-offline`, backup,
restore and offline migration do not consult the host. A migration that
continues into serving still requires the host.

## Send a request

Send one `Authorization: Bearer <token>` header. The token has three
base64url segments separated by dots and at most 1,536 characters. Omit
cookies, `X-CSRF-Token` and `X-Semaprax-Session`. Any of them makes the
caller ambiguous and returns 401. Verified routes need no CSRF token
because a browser never attaches this header by itself.

The body of a POST carries only the action's declared inputs. Caller
fields in the body are refused as undeclared inputs. The server ignores
caller names in other headers.

For a guarded action, read `X-Semaprax-Row` from a verified GET on the same
entity and return it as `X-Semaprax-If-Row`. The GET includes that digest
only when the caller can write the row and the entity has a POST route with
the same verifier name. With `--require-row-guards`, startup refuses an
unpaired verified action. The guard binds the deployment, verifier, local
account, entity, ID and stored row under a server key. A browser detail
digest cannot substitute for it. Fetch a fresh guard after a restart.

| Status | Cause on a verified route |
| --- | --- |
| 400 | Undeclared input, rejected action or unexpected create ticket |
| 401 | Missing, malformed, mixed or refused credential, or an account that is missing, disabled or has a different login |
| 403 | The account cannot write this row |
| 404 | Unknown path, or a row the account cannot read |
| 405 | Wrong method on a declared path |
| 412 | Stale deployment or row |
| 428 | Row guard omitted under `--require-row-guards` |
| 500 | View evaluation or storage failed |
| 503 | Verifier unavailable, broken host or shared store unavailable |

A 401 reads `verified identity required` for every cause. Responses never
include the token, a claim or the verifier's error.

## What a verified caller can do

- It acts as one local account. Sign-in eligibility, read and write
  policies, row rules, workflows and constraints apply as usual.
- It reaches only routes that name its verifier. In an app with verified
  routes, an `Authorization` header on any other path returns 401, even
  beside a valid browser session.
- It receives no session or cookie. Browser users keep their own sessions,
  CSRF checks and session pins. Their cookies cannot open a verified route.
- A POST resolves the token before reading the body and again before the
  mutation. Revocation, key rotation, expiry or an account change in
  between refuses the request. Both calls must name the same account.
- A successful action returns the updated row and records the local account
  ID in the audit log. The entry does not say that a verifier was used.
  Give each integration its own account.

## Trust boundaries and limits

| Threat | Handling |
| --- | --- |
| Spoofed caller fields | Identity comes only from `resolve` and the stored account |
| Session and token sent together | Refused as ambiguous |
| Token for a different route name | The server passes the declared name. The host must enforce its audience for that name |
| Host prepared for another deployment | Refused at startup by projection digest |
| Stale keys, wrong clock or verifier outage | The host must detect these and throw |
| Replay of a valid token | Possible until expiry. The server keeps no token history |
| Malicious or compromised preload | Outside this boundary. It runs with the full authority of the Node process |

Freezing the host protects its three properties from replacement. State
captured by `resolve` stays the operator's responsibility. Keep the preload
outside the public site directory, restrict who can edit it and keep tokens
and claims out of its logs. A slow `resolve` blocks every request in the
process. The server applies no rate limit to verified callers.

A reverse proxy must preserve the `Authorization` header and keep it out of
access logs. This version has no discovery, key download, token issuance,
asynchronous verifier, collection route or automatic account creation.

## Local checks

With Node 24.15.0, an existing compiler in `SPX` and an empty scratch
directory in `WORK`, the following commands exercised admission, a real
generated app, independent signatures and client metadata.

```sh
p=platform-tests/webapp-browser-v1
node --test scripts/web_identity/test.mjs
python3 "$p/routes.py" "$SPX" "$WORK"
"$SPX" webapp "$p/verified.spx" -o "$WORK/site"
TMPDIR="$WORK" node "$p/verified.mjs" "$WORK/site"
python3 scripts/webapp_openapi/generate.py --compiler "$SPX" "$p/verified.spx" "$WORK/site" > "$WORK/api.json"
```

The [loopback test](../platform-tests/webapp-browser-v1/verified.mjs) uses
Node HTTP requests, including a real session cookie and CSRF exchange.
It checks startup refusals, account policies, key rotation, revoked access,
wrong audience, expiry, stale projections and guards, mixed credentials
and outages before and during a POST. Refused requests must leave the
saved state and audit bytes unchanged. No interactive browser, hosted
deployment, live issuer, reverse proxy or shared store was tested here.
