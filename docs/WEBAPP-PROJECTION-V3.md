# Web Application Projection v3

Audience: language users and compiler contributors.

Status: implementation authored; focused verification pending the complete OPT
implementation batch. Additive source conventions over v2; the application
platform completion row remains Partial. No hosted or production evidence.

[Typed webapp views v1](WEBAPP-VIEWS-V1.md) shows how the single-file
Workboard example uses readable row fields for cards, boards and details.
Its two workflows demonstrate how to save a coordinated change.

## Application source changes

An open page can outlive a deployment. An action can change meaning
after a source edit. Even with identical source, a new title or generated
runtime can leave a page out of date. By default, two optional API request headers
bind the request to values exported by the loaded `schema.js`.

| Header | Schema value | Detects changes to |
| --- | --- | --- |
| `X-Semaprax-Source` | `sourceDigest` | Original SEMAPRAX source bytes |
| `X-Semaprax-Projection` | `projectionDigest` | Source, emitted schema body (including the title) and bundled runtime files |

Both values use `sha256:` followed by 64 lowercase hexadecimal digits.
For `projectionDigest`, start the SHA-256 input with the ASCII bytes of
`semaprax.webapp.projection.v1` and one zero byte. Append the following
UTF-8 items in order, prefixing **each** with its byte length as an
unsigned 64-bit big-endian integer.

1. The full `sourceDigest` string, including `sha256:`.
2. The emitted schema body, excluding the header, source filename comment
   and digest exports.
3. For each [runtime file](../src/webapp.rs) in `RUNTIME_FILES` order,
   its name and then its contents as two separately prefixed items.

Before dispatching any API request, including CSRF discovery, sign-in
and sign-out, the server checks every supplied header above. A mismatched,
malformed or repeated value for either gives HTTP 412 with
`X-Semaprax-Source-Mismatch: 1` and
`{"error":"Application changed. Reload this page."}`. No handler runs.
A stale row can also give 412 and omits that marker. Matching digests
still require the ordinary credentials, CSRF, session, row checks and
permissions for the operation.

The generated browser sends both headers on every API fetch, including
CSV downloads. On a marked refusal in the current view, it discards
the view and offers **Reload page**. Reloading fetches the application
again. No pending action is replayed. A separately opened CSV URL uses
the ordinary HTTP behavior without the custom headers.

Generated Rust clients check only the source by default. Use
[`--rust-client --pin-projection`](WEBAPP-CLIENT-V1.md#pin-the-deployed-projection)
with the deployed title to send both headers. The digest covers the
whole app even for a read-only client or a subset of entities. A marked
412 requires deployment review before another write. Never replay the
refused request.

### Require the deployed projection

Add `--require-projection` when starting the HTTP or [HTTPS server](#direct-https)
to reject requests that omit `X-Semaprax-Projection`. This applies to apps
with and without accounts, including setup. A missing digest gets the
same marked 412 as a stale digest before any API handler can issue a
cookie, check credentials or make a change. The source header stays
optional. Any supplied source digest must still match.

1. Deploy the site and update clients first. The generated browser sends
   the digest automatically. Regenerate Rust clients with
   [`--pin-projection`](WEBAPP-CLIENT-V1.md#pin-the-deployed-projection)
   and the matching title, compiler and source.
2. Check all API callers, including CSRF discovery, sign-in, sign-out and
   CSV downloads. Open downloads through the app. A direct CSV link
   cannot provide the required header.
3. Enable the flag on the serving command only. Static files and
   [readiness probes](#check-readiness) remain accessible without it.
   A source-only client will now get 412 even when the source matches.
   For an app with accounts, session pins and row guards can be required
   independently.

Both digests are public. Older servers can ignore them.
Deploy the generated files together. Comparing the declared digests
cannot detect mixed files served with the same schema, authenticate
a client or prove the running code is unmodified.

### Keep browser files on one deployment

By default, the server reads each browser file when requested. A file
replacement between requests can mix releases. Use `--pin-assets` when
serving from a verified directory. For example, after initializing an
account app offline, run the following from the generated site.

```sh
node server.mjs --host 127.0.0.1 --port 8080 --data DIR --pin-assets
```

At startup the server reads the eight generated files and recomputes
the framed projection digest above. A mismatch stops startup before
opening application data. The five public files stay in memory until
the process exits. Replacing a file on disk does not update a running
site. Restart from the next verified directory to deploy a change.

The HTML at `/` or `/index.html` points to
`/assets/<projection hex>/style.css` and `/assets/<projection hex>/app.js`.
The two relative imports resolve under the same prefix. The prefix uses
all 64 lowercase digits, without `sha256:`. Bare asset paths and paths
for other projections return 404. Preserve the path through any proxy.
If a rollout interrupts module loading, **Reload page** opens the
current home page without repeating an action. A server-rendered summary
can still be visible while the scripts are unavailable.

Pinned pages include two [module preload hints](https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Attributes/rel/modulepreload)
for `schema.js` and `runtime.js`. Browsers can start fetching these files
before `app.js` arrives. The regular relative imports still work without
preloading. The [controlled browser comparison](../platform-tests/webapp-browser-v1/README.md#start-loading-imports-with-the-application)
records the additional HTML bytes and request order.

Use `--require-projection` independently for the API. Optional static
revalidation and compression still apply to the three fixed assets.
Account and API responses never enter the startup snapshot.

Run `semaprax webapp SOURCE --verify-site SITE` before launching Node.
Use a trusted, immutable release directory. Node imports server modules
before this check can run. The digest is public and the source filename
comment is excluded. Pinning cannot authenticate a release or protect
against code replacement during startup. The [rollout tests](../platform-tests/webapp-browser-v1/README.md#pinned-browser-files)
cover accidental file changes and a switch between generated sites.

### Reuse pinned assets between visits

For a verified deployment, the following serving options let private
browser caches reuse `app.js`, `runtime.js` and `style.css` for one day.

```sh
node server.mjs --host 127.0.0.1 --port 8080 --data DIR --pin-assets --cache-pinned-assets
```

These three files have URLs bound to the verified projection. Their
successful GET and HEAD responses use
`Cache-Control: private, max-age=86400, immutable`. They retain
[encoding-specific validators](WEBAPP-PROJECTION-V1.md#revalidate-fixed-assets-on-each-visit)
for conditional requests. Browsers can evict files or revalidate early.
The schema includes a source comment outside the projection digest and
keeps `no-store`, as do HTML, session responses, API data and errors.

Use `--revalidate-assets` when every reuse should contact the server.
Combining these cache policies or omitting `--pin-assets` with
`--cache-pinned-assets` stops startup. Disabling caching later does
not evict previously stored files. Deploy a new verified projection to
change URLs. Use `--require-projection` independently to reject stale
API clients. [Chromium checks](../platform-tests/webapp-browser-v1/README.md#repeat-visits-with-pinned-assets)
cover a second visit after a write and a same-origin rollout.

### Keep an offline copy of the application shell

Add `--offline-shell` to let people save the public application files and
open them without a connection. The saved copy contains no records and
cannot sign in, read data or queue changes. It is off by default. The field work
example exercises this on loopback in headless Chromium.

```sh
node server.mjs --host 127.0.0.1 --port 8080 --data DIR --pin-assets --offline-shell
```

The option requires `--pin-assets` and either a loopback `--host`
(`127.0.0.1`, `::1` or `localhost`) or [direct HTTPS](#direct-https).
`--setup`, `--render-dashboard` and commands that do not serve the app
refuse it. An invalid combination stops startup before a listener opens
or application data changes. Use a dedicated origin and a fixed port.
Browsers treat each scheme, host and port as a separate origin with its
own saved copy.

1. Open `/offline/` while online. It serves the same pinned page as `/`
   with an added control. The page at `/` is unchanged and never offers
   or registers a worker.
2. Choose **Save offline copy**. The page registers no worker before this choice.
   Wait for **Offline copy ready**. If **Could not save offline copy**
   appears, check the connection and try again.
3. Open the same `/offline/` address when disconnected. Requests for
   account or application data fail until the server is reachable.

#### What is saved

The [service worker](https://developer.mozilla.org/en-US/docs/Web/API/Service_Worker_API)
at `/offline/worker.js` has the scope `/offline/`. It stores five public
files, namely the page and the pinned `app.js`, `style.css`, `runtime.js`
and `schema.js`. It checks the size and SHA-256 digest of each file at
installation and before serving its cached bytes. The cache name is `semaprax-offline-v1-`
followed by 64 hexadecimal digits derived from those files.

The worker answers only exact GET requests for `/offline/` and those four
asset URLs. Requests with a query string, `Range` or conditional headers
go to the network. The worker never caches API responses, sessions, uploads, changes or
rendered dashboards. The digests detect mixed or damaged files.
They cannot authenticate the server that supplied the worker.

Opening `/offline/` tries the network first. The saved page appears only
when that request fails to reach a server. An HTTP refusal such as 404 or
503, including one from a proxy, is shown as received.

#### Deploy a replacement

A new deployment installs as a separate complete copy. If any file is
missing or does not match, the installation fails and the earlier copy
stays usable. A complete replacement waits until every open `/offline/`
page is closed. Until then, an offline visit opens the earlier copy.
**Offline copy ready** therefore does not mean the copy is the latest
deployment. The [projection check](#application-source-changes) still
applies when an older page reaches the server again.

#### Remove the copy

Choose **Remove offline copy** on `/offline/` and wait for **Offline copy
removed**. This works offline too. It removes only the registration for
`/offline/` and the matching `semaprax-offline-v1-` caches in this browser
profile. It does not sign out, end a session or delete server data.

Ask people to remove their copies before withdrawing the option. Saved
copies persist after a restart without `--offline-shell`. The server
cannot delete them, and an online visit to `/offline/` then shows the
server's refusal instead of the removal control. At that point, clear the
site's data in the browser settings. This can also sign the person out
and delete other local data for the origin.

#### Persistence and shared profiles

- The browser can evict the copy at any time, and private windows usually
  discard it on closing. Reconnect and save it again.
- Anyone using the same browser profile can open the copy. It identifies
  no account, but `schema.js` exposes the same application structure and
  rules that the server already publishes. Use separate profiles and
  remove the copy from shared devices.
- Other code on the same origin can read or change these caches.

The [field work example](../examples/field-work/README.md#check-the-offline-shell)
describes the browser check.

### Private device records

The generated `runtime.js` also provides an explicit browser storage
operation for a client that needs to resume with no network. Importing
the module, signing in or saving the public shell opens no database.
The [offline queue](#offline-queue) uses this operation after explicit
setup or unlock.

1. Choose a stable, public scope specific to the application, account,
   device and record. Use 1 to 160 ASCII letters, digits or `._:-`.
   Avoid names, email addresses and other sensitive values.
2. Call `newDeviceKey()` in a secure context. Keep the 64 lowercase
   hexadecimal digits in a separate trusted location. Use a fresh key
   for each scope. Never derive one from a password, send it to the
   server or save it alongside the record.
3. Call `await createDeviceRecord(scope, key, text)` once. It refuses to
   overwrite an occupied scope. The text must be well-formed Unicode
   and fit in 65,536 UTF-8 bytes.
4. To resume, supply the key again and call
   `await openDeviceRecord(scope, key)`. A missing, malformed or
   unauthenticated record stops the operation. Do not initialize a new
   queue after an open failure. Check the origin, profile, scope and
   key before attempting recovery.
5. Both operations return a snapshot. Validate its `text`, including
   owner, schema and application invariants. Use
   `await snapshot.replace(nextText)` for a complete update or migration.
   Keep the returned snapshot for the next write. If another tab won,
   reopen the record and review the change before trying again.

IndexedDB database `spx-device-v1` stores a single string per scope in
`records`. The string encodes a random 96-bit IV followed by the
ciphertext and 128-bit tag in lowercase hex. [Web Crypto AES-GCM](https://developer.mozilla.org/en-US/docs/Web/API/AesGcmParams)
authenticates the format and scope along with the payload. Every write
uses a fresh IV, including a rewrite with identical text. One
[IndexedDB transaction](https://developer.mozilla.org/en-US/docs/Web/API/IDBTransaction)
compares the prior stored bytes and writes the replacement. It requests
strict durability and reports success only on completion. An abort
leaves the previous record intact. If a tab exits before it sees the
result, reopen and inspect the record before repeating an operation.

The scope, size and presence of a record are visible. Anyone with the
key can read it. Local decryption gives no server permissions. A hostile
same-origin script can capture keys during use, delete data or replay a
previous valid record. Use a dedicated origin and separate profiles.
Removing the offline shell leaves these records in place. Clearing site
data, eviction, device failure or losing the only key can permanently
lose unsynced work. Keep recoverable backups where the application
requires them.

### Offline queue

[Field work](../examples/field-work/dashboard.spx) opts in with an
explicitly identified `offline_queue() -> string`. The client mounts
only on the operator-enabled `/offline/` page. No ordinary visit creates
a record, obtains a device key or submits queued work. It uses the same
source, projection, account, session pin, CSRF, create-ticket and row
checks as an online create. Local state grants no HTTP access.

The following declarations are pure, monomorphic and have explicit
`@id`s. While opted in, the `offline_` prefix belongs to the queue.
Omitting a required callback, colliding with an entity function or adding
an unknown callback is a projection error (`SPX-WA102`). The compiler
uses the ordinary [checked expression subset](WEBAPP-PROJECTION-V1.md#expression-subset-and-semantics)
for their bodies and contracts.

- `offline_queue`, `offline_choices` and `offline_devices` return distinct
  entity paths as literal strings. All three require read rules. The
  queue requires a write rule, a form and a key over the device reference
  and sequence. The device references the signed-in account. The queue
  references the account, device and choice. Projected routes are excluded.
- `offline_group` names a shared integer field on those entities and the
  account. `offline_sequence` names the queue's integer sequence field.
  `offline_label` names a text field on the choice. The form supplies
  order and labels. The client fills identity, group, sequence and initial
  workflow values. The user selects a choice and enters the remaining
  integers and payload-free variants. All wire integers must fit the
  browser's safe integer range.
- `offline_text(key: string) -> string` supplies the messages and buttons.
  The [example](../examples/field-work/dashboard.spx) lists the keys.
  The host displays text via DOM nodes. It keeps keys in memory and
  discards the unlocked view on a session change or page exit.
- `offline_revision(format, revision)` checks the stored format and
  revision. `offline_advance(revision)` yields the next revision.
  The first encrypted document format has no revision. The host checks
  it with revision zero, validates every row and publishes format 2
  atomically on unlock. Each update advances the revision. The browser
  must support Web Locks. A cooperating tab takes a lock for one device,
  compares the encrypted record before dispatch and compares it again
  within the replacing IndexedDB transaction.
- `offline_valid`, `offline_first`, `offline_next`, `offline_can_capture`,
  `offline_capture`, `offline_acknowledge` and `offline_requeue` govern
  one integer outbox state. Its first and next numbers delimit the
  pending rows. A transition and the corresponding rows commit together.
- `offline_identity`, `offline_row`, `offline_refresh`, `offline_publish`,
  `offline_hold`, `offline_may_capture`, `offline_snapshot_valid` and
  `offline_access` check the choice snapshot. Access 1 admits capture.
  Refresh 0 publishes, 1 holds and 2 retries. Other outcomes stop for
  review. The host checks a complete response before replacing a snapshot.
- `offline_preflight` returns the status passed on from credential
  discovery. Only 200 permits submission. `offline_reply` and
  `offline_reconcile` map the write and lookup responses respectively
  to acknowledge (0), look up (1), hold (2), review (3), retry (4) or
  conflict (5). The host requires a 201 with matching fields from the
  write, or a 200 with a matching row from the lookup, before removing
  a reading. Keeping both checks the conflict again.

The [binder](../src/webapp/model/offline.rs) lists positional signatures.
The [operator guide](../examples/field-work/README.md#record-and-sync-offline)
covers setup and recovery. Server responses are bounded to 256 KiB,
choice lists to 32 entries and the whole encrypted document's plaintext
to 64 KiB. A lookup reads a device's visible history. Histories exceeding
the response bound need operator review. Offline operation cannot detect
remote revocation. A failed storage write can leave a previous authorized
snapshot available until the next successful contact.

## Initialize the first account offline

On a fresh deployment with accounts, provision the first user before
starting the HTTPS service. Run as the service user with a private data
directory and redirect a protected, short-lived secret file into stdin.
For example, with the [Workboard schema](../examples/webapp/workboard.spx),

```sh
umask 077
node server.mjs --init-account --data /srv/workboard/data < /run/secrets/first-account.json
```

Supply one UTF-8 JSON object of at most 1 MiB. Include every stored
account field and a strong, unique `password`. Omit `id`, computed
fields and other keys. For Workboard, set `email` to the operator's
email, `active` to `true` and `viewer` to `false`. A different schema
can grant different rights. Initialization checks the account's sign-in
rule, field types, keys, references, workflows and constraints. It does
not infer an administrator role. If references require prerequisite rows,
use [local setup](#loopback-setup) to create them first.

The command requires a new or empty directory and an exclusive writer
claim. Only `--data` can accompany `--init-account`. A terminal, invalid
UTF-8, duplicate names, ineligible accounts or existing state all fail.
No port opens. The server publishes the row, salted password hash and
audit entry together, creates no session and exits. The password appears
in neither output nor audit. Other stored account fields appear in the
audit as usual. Remove the bootstrap secret after use. On a committed
mirror failure restart normally with the same directory to repair the
mirrors. Never delete existing state to retry initialization.

## Loopback setup

For an account app, run `node server.mjs --setup --port 0 --data DIR` on
a trusted machine. Keep the port private and do not forward it. Anyone
who can connect has [full access](WEBAPP-PROJECTION-V2.md#runtime-behavior)
until the server saves the first password.

Setup accepts only `--host 127.0.0.1` (the default), `--host ::1` or
`--host localhost`. The last binds directly to `127.0.0.1`. The server
rejects other hosts and incompatible HTTPS options before opening the
data directory.

Open the printed numeric HTTP URL exactly as shown and create the first
account with a password. With `--port 0` the URL includes the port assigned
by the OS. Each request needs one `Host`
matching that URL's authority and, if supplied, one `Origin` matching
its origin. Use a request path beginning with a single slash. Absolute
URLs, network paths, backslashes and fragments are rejected. The HTTP
listener sends no HSTS header.

## Direct HTTPS

For a single server with an operator-managed key and certificate, run
the generated application over HTTPS. This example binds all IPv4
interfaces on port 8443. Replace the example hostname and paths.

```sh
node server.mjs --host 0.0.0.0 --data /srv/workboard/data \
  --https-origin https://app.example.org:8443 \
  --tls-cert /run/workboard/chain.pem --tls-key /run/workboard/key.pem
```

1. For an account app, [initialize offline](#initialize-the-first-account-offline)
   or finish [loopback setup](#loopback-setup) and stop that process.
   Start HTTPS with the same data directory and verify sign-in.
2. Use a dedicated hostname and the exact HTTPS origin without a trailing
   slash, credentials, query, fragment or default port. The origin supplies
   the listening port (443 by default). The bind address remains loopback
   unless `--host` selects another address. Restrict inbound traffic to
   the intended interface and port.
3. Give the service account exclusive write access to its data directory.
   Keep the PEM private key separate from the app and data. Limit key read
   access to the service account. Provide the leaf certificate first in
   the chain. Rotate certificates and restart the service before expiry.

All three HTTPS flags are required together. An invalid configuration,
an expired or mismatched leaf, a missing subject alternative name for
the host, a bad key, `--port` or `--setup` refuses startup before data
initialization. There is no HTTP fallback. The server uses
[Node HTTPS](https://nodejs.org/api/https.html) with TLS 1.2 or newer.
Clients still need to validate the trust chain and hostname.

Before deployment or rotation, run the offline check as the service
account against the proposed certificate and key. Use exactly these
options, even while the old service is running.

```sh
node server.mjs --check-https --https-origin https://app.example.org:8443 \
  --tls-cert /run/workboard/chain.pem --tls-key /run/workboard/key.pem
```

This runs the startup HTTPS checks without opening a listener or accessing
application data. Success prints `HTTPS configuration valid, leaf expires <ISO UTC>`
with the leaf expiry formatted by `Date.toISOString()` and exits 0.
Invalid usage, origin, certificate or key exits 2. The check cannot verify
client trust in the chain, port availability, DNS or routing. After a
successful check, [restart](#stop-and-restart) with the checked files and
verify the served certificate from a client before resuming traffic.

Every request needs the configured Host including any nondefault port.
If Origin is supplied it must exactly match. Forwarding headers confer
no trust. The session and CSRF cookie names become `__Host-sid` and
`__Host-csrfSeed`. Both have [Secure, Path=/ and no Domain](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Set-Cookie#cookie_prefixes)
in addition to HttpOnly and SameSite=Strict. HTTP cookie names are ignored.
The server sends a same-origin content security policy, disables framing
and referrers, and sets one year of HSTS. Plan for continued HTTPS on
this hostname before enabling HSTS.

HTTPS does not add authentication to an app without accounts. By default the server
has one local writer, process-local rate limits and operator-managed
backups. It provides no certificate automation, distributed coordination
or uptime guarantee. See the [local verification](../platform-tests/webapp-browser-v1/README.md#direct-https).

## Share a local SQLite database

Use `--shared-sqlite` to run multiple copies of the same generated site
on one host. Use a recent Node 24 with [node:sqlite](https://nodejs.org/api/sqlite.html),
a local POSIX filesystem with working SQLite locks, and a private directory
owned by the service user. Give the service user exclusive control of the
directory, its children and the path to it. Keep it outside the generated
site. Do not mount it over a network filesystem or replace files while a
process has the database open. The server checks paths and permissions
but cannot guard against a hostile directory owner racing those checks.

For Workboard, create an empty directory and initialize one account
offline using [the first account JSON](#initialize-the-first-account-offline).
Use the same generated site for the two serving commands. Run each in a
separate terminal. This example uses loopback HTTP for local testing.

```sh
mkdir -m 700 /srv/workboard/shared
node server.mjs --shared-sqlite --data /srv/workboard/shared --init-account < /run/secrets/first-account.json
node server.mjs --shared-sqlite --data /srv/workboard/shared --require-create-ticket --require-row-guards --require-session-pin --port 8081
node server.mjs --shared-sqlite --data /srv/workboard/shared --require-create-ticket --require-row-guards --require-session-pin --port 8082
```

For an app without accounts, use `--init-shared` in place of
`--init-account` and omit stdin and `--require-session-pin`. Initialization
is exclusive. A missing, incomplete or incompatible database prevents
startup. The server verifies all generated assets against the projection
digest and binds the database to it. Use the same access settings on
every instance. Shared storage disables unrestricted account setup.
Non-loopback listeners require direct HTTPS. All instances share the [sign-in budget](#sign-in-and-csrf).
A restart preserves active windows.

Each request reads the current generation before access checks and
rechecks after reading a body or deriving a password. Reads reflect the
generation selected at that point. Each write takes a short SQLite
[immediate transaction](https://www.sqlite.org/lang_transaction.html),
checks the expected generation, and commits rows, cursors, passwords,
sessions, history and spent tickets together. A conflicting generation
returns 409. An already stale row guard returns 412. A competing write to
another table can also cause a conflict. Reload and review before retrying.
A busy database has a 250 ms lock timeout. A failed refresh returns 503.
The readiness endpoint reports the last storage result without querying
SQLite. A write failure can return 500. Check the original ticket or read
back the affected state after an uncertain result.

In this mode, the application derives separate keys for CSRF,
session pins and tickets under one private database secret. The same
binding works on every instance and across restarts. Session revocation
takes effect on the next checked request. The 15-minute ticket lifetime
uses the host clock. A rollback below the saved clock watermark prevents
new ticket use until the clock recovers. Keep a reliable system clock.
After a lost reply use [Check submission](#check-a-submission-without-resending-it)
with the original cookies and ticket. A competing ticketed write can
receive a ticket rejection even when an unrelated update won.

This profile rewrites one application snapshot per commit. Keep the
dataset and audit history small. Protect `shared.sqlite` and its journal
as credentials. The file snapshot backup, restore and migration commands
below apply only to the default store. There is no automatic conversion
or cross-host replication. See the [two-process and crash checks](../platform-tests/webapp-browser-v1/shared-store.mjs).

## Upgrade a shared database

Use an old site that supports shared backup and a verified new site.
Keep both sites immutable, with trusted local parent directories.
Use absolute paths without symlinks. The example uses shell variables
for both sites, the live database directory and a fresh backup path.

```sh
node "$OLD/server.mjs" --shared-sqlite --data "$LIVE" --backup-to "$BACKUP"
```

The old site can keep serving. The command exports one committed
generation to a private `state.json` with rows, cursors, password hashes,
account binding and audit history. Protect the backup like the database.
Keep the returned `sha256` separately as `HASH` in a trusted location.
An attacker who can replace both bytes and digest can forge a restore.
Keep the original site for recovery. To restore that version into a
separate, empty private directory, use the following commands.

```sh
mkdir -m 700 "$RESTORED"
node "$OLD/server.mjs" --shared-sqlite --restore-from "$BACKUP" --expect-sha256 "$HASH" --data "$RESTORED"
```

For an upgrade, use the new site to plan the migration. Review both
projection digests, the source generation, affected entities and enum
changes. Set `PLAN` to the approved `plan_sha256`.

```sh
node "$NEW/server.mjs" --shared-sqlite --plan-migration "$BACKUP" --expect-migration-sha256 "$HASH"
node "$NEW/server.mjs" --shared-sqlite --migrate-from "$BACKUP" --expect-migration-sha256 "$HASH" --expect-plan "$PLAN" --data "$LIVE"
```

The second command recomputes the plan, verifies the original live
state and commits the new generation in place. Drain traffic first to
avoid concurrent writes. A competing write, including a sign-in, makes
the plan stale. Export and review again. If interrupted, check which
projection can open the database before retrying. Retire the old servers
and start the new site on `LIVE`. Requests that already read the old
generation can finish. Subsequent refreshes on old instances fail.

Restore and upgrade rotate the secret, invalidate sessions and tickets,
and reset rate limits. Require users to sign in again. Reconcile any
uncertain create against the recovered rows and audit before resubmitting.
A restore starts at generation one and discards all later writes.
[Upgrade checks](../platform-tests/webapp-browser-v1/shared-upgrade.mjs)
exercise this process with a running server.

### Export the first shared SQLite prototype

For a deployment generated by the unreleased [81134fdf20](https://github.com/wavect/semaprax/commit/81134fdf20)
runtime, run this command from the current checkout in place of
`--backup-to` on the old server. Set `PIN` to the trusted
`sha256:…` projection recorded when deploying the original site.

```sh
node scripts/export-shared-prototype.mjs --old-site "$OLD" --expect-projection "$PIN" --data "$LIVE" --backup-to "$BACKUP"
```

The exporter checks the eight original files against the known runtime
and your projection before loading the old schema. Keep that site and
its parents trusted and immutable throughout. Use canonical absolute
paths. Each file must be at most 16 MiB. Keep the old site separate
from both the private live directory and the fresh backup directory.
Use the returned `sha256` for the new site's plan and migration commands
above. Keep the original application available until the upgrade succeeds.
A changed generation requires another export. This bridge supports only
that prototype runtime. The prototype itself cannot restore the export.

## Require row guards

Add `--require-row-guards` to the HTTP or [HTTPS startup command](#direct-https)
to require a stored-row digest for edits, deletes and actions. This
serving-only option is off by default. Upgrade clients before enabling it.
After deployment checks, API GET responses advertise the requirement with
`X-Semaprax-Require-Row: 1`. Once detected, the generated browser checks
and locks **Require unchanged row** for the lifetime of the document.
A full reload discovers the serving policy again.

For Rust clients, use [snapshot replacement or deletion](WEBAPP-CLIENT-V1.md#edit-a-row-from-rust)
and the [guarded action builder](WEBAPP-CLIENT-V1.md#guard-an-action-from-rust).
Forward every generated header. An ordinary action still gets 428 even
with a digest. After a [428 or row mismatch](WEBAPP-PROJECTION-V1.md#output),
read the current row and review the intended change before resubmitting.
For a [projected entity](WEBAPP-ROUTES-V1.md#keep-stored-fields-on-the-server),
the guard covers the published row, including its ID. Private changes can
leave it unchanged. For ordinary entities it covers stored values on that row. Keep access, session,
CSRF and deployment checks in place.

## Check readiness

Send `GET` or `HEAD` to `/api/~ready` and route traffic only on 204.
The probe needs no session, even during setup. It returns an empty
response with `Cache-Control: no-store` and sets no cookies. Other
methods return 405. Origin and [shutdown](#stop-and-restart) checks
still apply. If supplied, the [source and projection headers](#application-source-changes)
must match or the server returns 412.

A persistence failure during a row or session change makes the probe
return an empty 503, whether the failure occurred before or after the
`state.json` rename. Check storage and [determine whether the change
committed](#failure-before-publication) before retrying. Readiness
returns to 204 after a complete successful publication or a successful
restart that validates the stored state.

The probe reports what this process has observed. It performs no test
write and cannot confirm available space, future writes, user access
or external reachability. A 204 during setup does not mean the service
is ready for public access.

## Stop and restart

1. Stop routing traffic to the HTTP or HTTPS server. Deliver `SIGTERM`
   or `SIGINT`, or have the spawning Node parent send the string
   `semaprax.webapp.stop.v1` over its private IPC channel. The
   self-test parent uses this channel. Use IPC on Windows, where Node's
   `kill("SIGTERM")` forcibly terminates the child and skips cleanup.
   Offline commands do not use this drain protocol.
2. Wait for process exit before starting a replacement on the same data
   directory. Allow more than ten seconds in the supervisor. The server
   logs `server draining`, closes the listener and retains its
   [writer claim](WEBAPP-PROJECTION-V1.md#output). Later requests reaching the
   handler on an existing connection get 503 with `Connection: close`.
   The server waits for admitted handlers, even after a peer disconnects,
   and for responses to finish or close. A completed drain exits with 0.
3. After ten seconds the server logs `server shutdown timed out` and
   exits with 1 if work remains. Repeated signals do not extend the timer.
   A blocked event loop can delay it. Check for a stale claim after an
   external kill or crash. Never remove the claim while a writer is live.

Even a clean exit cannot confirm that a client received its response.
A lost response or timeout can follow a committed write. Before retrying,
read the current row or collection and audit history. Replaying a create
or action can duplicate its effect. A 503 with `committed:true` confirms
publication. Restart to repair the mirrors and do not replay that write.

### Failure before publication

When a row write, sign-in or sign-out fails to persist before the
`state.json` rename, the server restores the previous in-memory state.
It replies with HTTP 500 and `{"error":"could not persist"}`. The client
receives no storage paths or filesystem exception text. A failed sign-in
issues no session cookie and a failed sign-out leaves the session active.
Check the writer's directory and available storage before trying again.

A 503 after the rename has different consequences. The snapshot already
contains the change. [Review the stored data](#review-a-write-after-an-interrupted-request)
or [check the active account](#when-sign-out-cannot-be-confirmed) before
deciding what to do next.

### Audit sequence limits

The server reads audit sequence numbers as positive decimal integers
through 9,007,199,254,740,991. A string, fraction, exponent or larger
number in a stored entry stops startup. For a file snapshot the check
precedes mirror repair. Preserve the directory and restore a verified
backup if the counter is damaged. Renumbering entries can obscure gaps.

A write can use the last valid number. Further audited writes return
HTTP 503 with `{"error":"audit sequence exhausted"}` before publication,
including after restart. Reads and sign-in can continue. Retrying cannot
advance the counter. This differs from a post-publication 503 carrying
`committed:true`.

### Recover an unfinished storage stage

Keep the data directory private on a trusted local filesystem. Only the
service account should be able to write there. Exclusive file creation
assumes a single writer and cannot protect against another process
replacing files during a save.

If startup reports `unfinished storage stage`, it has refused to repair
the mirrors because a [reserved temporary path](WEBAPP-PROJECTION-V1.md#output)
is occupied.

1. Pause automatic restarts and confirm the writer has stopped. Check
   `.writer-lock/owner.json` before removing a stale claim.
2. Move leftover stages to a private quarantine outside the data
   directory. They can contain credentials and personal data. Never
   rename a stage into place or copy its contents into live files.
3. Preserve `state.json`. Its rename commits the snapshot. Restart the
   same application to rebuild mirrors from it, then check readiness
   and audit history before resuming traffic.

Only when `state.json` is absent can startup read legacy files directly.
Those files may be incomplete or from different saves. Never delete a
damaged snapshot to force this fallback. If an expected snapshot is
missing or corrupt, [restore a verified backup](#back-up-and-restore).

Startup rejects malformed UTF-8 in the authoritative snapshot before
writing mirrors. If the snapshot is absent, startup also rejects malformed
UTF-8 in legacy mirrors. A genuine Unicode replacement character (U+FFFD)
remains valid text. When the snapshot exists, startup uses it to rebuild
even unreadable mirror contents.

## Back up and restore

Run the same generated app against its data directory while its single
writer continues serving. Choose a new directory outside `DIR` under an
existing, trusted parent.

```sh
node server.mjs --data DIR --backup-to BACKUP_DIR
```

For an [upgrade](#migrate-to-a-fresh-directory), add only `--for-migration`.
The command opens no listener and leaves
`DIR` unchanged. It reads one committed `state.json` snapshot (database
v2 and auth v2) and checks the schema, rows, constraints, next IDs and
password record format. It never falls back to mirrors. It drops sessions
from the copy and writes only `state.json` in the new private directory.
An existing destination is refused. A failed write may leave an incomplete
directory or a writer claim. Use only a copy that reported success. Retry
with a new destination. Validation loads the snapshot into memory and
checks the same constraints as startup, so allow room for a second process.

Backup and restore check audit timestamps, increasing sequence numbers,
numeric IDs, actions and scalar change pairs. Password changes carry only
`[null,"changed"]`. An account that still exists and has such an entry
must have a password record, even if disabled. Setup rows can lack
passwords. Deleted accounts and retired fields can remain in history.
These checks cannot establish whether the recorded history is complete,
whether credentials are current, or whether the app can reach every row.

On success the first line remains `backup complete; restored users must sign in again`.
The second line is `sha256=<64 lowercase hex>`, the SHA-256 digest of the
exact `state.json` bytes published in `BACKUP_DIR`. Save the 64 digits
separately in a trusted record alongside the matching app revision.
Protect the backup like live data. It contains password hashes, personal
data and audit history. The digest checks the bytes against your record.
It cannot authenticate the backup if someone can replace both. The
backup is unencrypted.

### Restore a private copy

Use the same generated app and replace `HEX` with the saved digits alone.
Choose a fresh `NEW_DIR` outside the backup under an existing trusted
parent. Keep the paths stable and the backup untouched during restore.

```sh
node server.mjs --restore-from BACKUP_DIR --expect-sha256 HEX --data NEW_DIR
```

Restore accepts only these three flags, each once. It runs offline and
opens no listener. The backup must be a directory containing exactly one
regular file named `state.json`. Links to the directory or file and extra
entries are refused. The bytes must match the saved digest and the
canonical encoding of a current, session-free snapshot for this app.
Restore creates a new private copy and leaves the backup unchanged.
Use only a destination that reported success.

Start the restored copy on loopback to rebuild its mirrors and inspect
the data locally. Keep the original backup directory for future recovery.

```sh
node server.mjs --host 127.0.0.1 --port 0 --data NEW_DIR
```

Sign in again and verify the records and audit history. Restoring can
reactivate accounts disabled since the snapshot and reinstate old passwords.
Reapply revocations and rotate affected credentials before exposing the
service. Stop the local check and [start HTTPS](#direct-https) with
`--data NEW_DIR`.

### Migrate to a fresh directory

Keep both generated sites. Verify each with `--verify-site` against its
own source, compiler and title. Rehearse with the old site reading the live
data and the new site reading only the resulting backup. These commands
open no listener. Use fresh destinations under trusted parents.

```sh
node old/server.mjs --data LIVE --backup-to BACKUP --for-migration
node new/server.mjs --plan-migration BACKUP --expect-migration-sha256 MIGRATION_HEX
```

The backup adds `migration_sha256=<hex>` after the ordinary receipt.
This domain-separated digest binds the SHA-256 of the exact session-free
snapshot to the old account entity and login field. Save it independently
with the ordinary digest. Supply its digits as `MIGRATION_HEX`. Keep the
ordinary `sha256` for same-version restore.

Both generated servers must support the new flags. If necessary, regenerate
the original application from its original source with a compatible compiler
and verify the resulting site. A previously saved ordinary digest alone
cannot authorize this workflow. The operator must trust the original site,
the selected data directory and the record of the migration digest.

The migration digest is lowercase SHA-256 over the UTF-8 bytes of compact
`JSON.stringify(["semaprax.webapp-migration-input.v1", input_sha256, account])`.
Here `account` is the pair of account entity path and login field name, or
`null` for a site without accounts. Changing either name or adding or
removing authentication requires a separate account transition.

Planning takes no `--data` and writes no destination. It uses historical
field descriptors and [explicit migration functions](#explicit-field-migration),
checks the resulting rows and all ordinary constraints, and refuses login
value changes. Password hashes and audit history carry over. Sessions do
not. Review the single JSON line with schema `semaprax.webapp-migration.v1`.

- Check `changed` and each entry in `entities` for `path`, `status`
  (`retained`, `added` or `removed`), `rows` and the field lists `added`,
  `removed`, `retyped` and `transformed`.
- Check `source_digest` and `projection_digest` against the intended site.
  Retain `input_sha256`, `output_sha256` and the reviewed `plan_sha256`.
  Supply the latter as `PLAN_HEX` when applying the plan.

`changed` indicates a stored schema change. Each `rows` count refers to
the input. The sorted `transformed` list names explicit migration steps
run on populated tables. A step can run even when its destination field's
type stayed the same. Review these steps on every schema change.

Two optional lists help distinguish a schema change from changes to data.
Both are omitted when empty and covered by `plan_sha256`.

- Top-level `enum_changes` lists changed enums sorted by `name`. Each
  entry gives `before` and `after` case arrays in declaration order.
  A missing enum on either side appears as `null`.
- Each entity's `changed_counts` lists `{field, rows}` pairs sorted by
  field name. Only retained fields of the same type with at least one
  changed decoded value appear. A transformation can leave every value
  unchanged.

The plan omits individual row values and changes to business logic and
policy. Review the source as well.

`input_sha256` and `output_sha256` identify the exact input and candidate
`state.json` bytes. The plan digest covers the UTF-8 bytes of the compact
JSON report in emitted key order before adding `plan_sha256`, without a
trailing newline. Apply repeats the read and validation, recomputes the plan
and checks both saved digests before creating the destination.

```sh
node new/server.mjs --migrate-from BACKUP --expect-migration-sha256 MIGRATION_HEX \
  --expect-plan PLAN_HEX --data NEW_DIR
```

Planning and applying report operational failures with exit 1 and one
JSON line on stderr containing `schema` (`semaprax.webapp-migration-error.v1`),
`code` and `hint`. Invalid arguments still print usage and exit 2.

| Code | What to check |
| --- | --- |
| `INVALID_BACKUP` | Check the backup directory and session-free snapshot. |
| `INPUT_MISMATCH` | Verify the migration digest, backup and account configuration. |
| `MIGRATION_FAILED` | Review historical field types and migration functions. |
| `CONSTRAINT_FAILED` | Check migrated rows against the new rules, keys and references. |
| `ACCOUNT_CHANGED` | Verify that account identities and login values are preserved. |
| `PLAN_MISMATCH` | Verify the new site and review a fresh plan. |
| `PUBLICATION_FAILED` | Files may already exist. Inspect the destination, keep it offline and retry with a fresh path. |

Successful application returns the same JSON and writes only `state.json`
in the fresh directory. Start the new site there on loopback. Verify sign-in, data,
audit history and role or policy changes, even when the schema is unchanged.
For cutover, stop writes and repeat the entire sequence with a final backup,
new destinations and a newly reviewed plan. Keep the old site and data
private. Switching back can lose later writes and restore revoked access
or old passwords. Reconcile changes before rollback.

## Sign-in and CSRF

The generated server accepts at most five sign-in attempts per login and twenty
per peer IP per sixty-second window, including successes and unknown logins.
The default store hashes login names in its process-local budget. It bounds the table to 4096
entries and refuses new entries while full instead of evicting active budgets.
A rate-limited attempt returns 429 with `Retry-After: 60` before scrypt.
A restart resets the default budget. With [shared SQLite](#share-a-local-sqlite-database)
the server uses separate, keyed digests for the socket address and login.
One short transaction expires old entries, checks both limits and records
both counters together. It leaves the application generation unchanged.
If the budget transaction cannot acquire its lock, the request gets 429
without a local fallback. Protect the host clock and storage. This limit
does not coordinate traffic across separate databases.
Only the actual socket peer identifies an IP; forwarded headers have no authority.

HTTP sign-in and password writes share two slots per process for
[asynchronous scrypt](https://nodejs.org/api/crypto.html#cryptoscryptpassword-salt-keylen-options-callback).
The server queues no requests for a slot. If both slots are busy or
derivation is unavailable, it returns 503 with `Retry-After: 1`. Sign-in
attempts consume their budgets before this check. Invalid credentials
still return a generic 401.

An account edit or revocation invalidates a sign-in check already in
progress for that account. After deriving a password hash, the server
rechecks write authority and validates the request against current state
before committing. A password update through the account row that races
another change to that account returns 409 if the writer still has access and all other checks
pass. Reload before retrying. The password format is unchanged. Offline account
initialization and self-test fixture preparation still use synchronous
scrypt.

`GET /api/session/csrf` issues an HttpOnly, SameSite=Strict `csrfSeed` cookie and
JSON `{token}`. Every API mutation, including sign-in and sign-out, requires that
cookie and `X-CSRF-Token`. The HMAC token binds the random seed to the current
session token; signing in invalidates a pre-login token. Sign-in also returns the
new token in `X-CSRF-Token`. A default-store restart invalidates CSRF tokens. Clients
refresh them through the GET route. The generated UI and self-test obtain a fresh
token before each mutation. Unauthenticated entity requests retain their 401.
Routes that require an existing session check identity before CSRF, so anonymous
sign-out and entity mutations return 401; a signed-in request with a missing or
mismatched token returns 403. These tokens supplement the existing SameSite cookie and do not grant permissions.
Existing HTTP clients must adopt this explicit mutation protocol.

## Session lifetime

**Upgrading requires signing in again.** The server keeps existing password
hashes and drops legacy sessions because they lack issuance times. The next
successful state write records auth format version 2. Keep the matching
server and data snapshot together when rolling back.

HTTP and HTTPS enforce an [absolute timeout](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html#absolute-timeout)
of eight hours from sign-in. This duration is a SEMAPRAX policy choice.
The server stores the account ID and issuance time in Unix milliseconds
under the token digest. Reading a row, refreshing CSRF or restarting the
server never renews the session. At the deadline the server refuses access
with 401. Missing, invalid and future issuance times give no access.
Expired entries are omitted on the next state write. This relies on a
correct server clock and trusted storage. It imposes no idle timeout.

Deleting the account, setting its password or making it ineligible for
sign-in revokes all its sessions in the same publication, including the
session that performed a self-edit. Re-enabling the account does not restore
them. A failed write before publication restores valid sessions and the
old password. Other accounts stay signed in. An outstanding mutation
rechecks its principal after reading the body.

See the [session checks](../platform-tests/webapp-browser-v1/README.md#session-lifetime).

### Expiry in an open tab

Deploy the generated server and browser files together. For a signed-in
account, a successful `GET /api/session` includes
`X-Semaprax-Session-Remaining-Ms`. Its value is the unexpired portion
of the eight hours at the server's access check, in canonical decimal
milliseconds from 1 through 28800000. Setup and denied requests omit
it. A missing or malformed value on a signed-in reply prevents the
new browser from showing private data. Preserve this header in transit.

The tab starts counting before sending that request. It can therefore
clear a view slightly early. When the time is up, the tab removes the
account, rows and form controls, including **unsaved drafts**. It offers
**Check session** without polling or repeating a change. Check the
current data before retrying a write that might already have reached
the server.

The browser compares elapsed wall time and [monotonic time](https://developer.mozilla.org/en-US/docs/Web/API/Performance/now#ticking_during_sleep)
and uses the larger value. A forward clock adjustment can clear the
view early. [Throttled timers](https://developer.mozilla.org/en-US/docs/Web/API/Window/setTimeout#timeouts_in_inactive_tabs)
or a suspended browser can delay clearing. The app checks again on
focus, visibility changes and before using late route data. This display
precaution neither signs out other tabs nor detects early revocation.
The server continues enforcing its own deadline on every request.

## Review and end all sessions

After signing in, choose **Sessions** to see how many sessions are active
for your account and when this session started and expires. Several
browsers on one device can have separate sessions. Tabs sharing one
cookie count once. The count is a snapshot taken when the view loads.

Use **Sign out** to end just this session. Choose **End other sessions**
to keep this browser signed in with the same expiry and revoke every other
session for the account. Tabs sharing this cookie stay signed in.
Choose **End all sessions**
on the review page to sign this account out everywhere, including this
browser. This works for a read-only member and requires no account edits.
It leaves other accounts and all passwords unchanged. If someone knows
your password they can still sign in again. If it may have been disclosed,
[change it](#change-your-password) or ask an authorized administrator for help.

All three operations below require the signed-in cookie and the matching
[`X-Semaprax-Session` header](#session-changes-in-another-tab) from
`GET /api/session`. Setup access is insufficient. Use the exact path
without a query or body. None of these operations sets a cookie.

| Request | Successful response |
| --- | --- |
| `GET /api/session/all` | 200 with `active`, `issuedAt` and `expiresAt`. Times are Unix milliseconds for the calling session. The response exposes no session IDs or digests. |
| `DELETE /api/session/others` | 204 with no body. Keeps the requesting session. Requires the CSRF cookie and token. |
| `DELETE /api/session/all` | 204 with no body. Also requires the [CSRF cookie and token](#sign-in-and-csrf). |

The server revokes the selected sessions in one snapshot, including
sessions created after the review but before publication. A password
check already running for that account cannot issue a session across
the revocation. A sign-in that begins checking credentials afterwards
can succeed. An already rendered page may remain visible in another
browser until it makes its next request.

Before publication a storage failure returns 500 and restores the
sessions. A 503 with `committed: true` means revocation succeeded and
the operator should restart to repair the mirrors. After a lost reply,
choose **Check session** for a fresh read. This checks only the account
currently attached to the browser. The browser never repeats the DELETE
automatically.

## Change your password

Self-service is off by default. For an account app, add
`--self-service-password` to the [HTTPS startup command](#direct-https)
to enable it in production. Keep HTTP use on trusted loopback. Any signed-in
user, including a viewer, can change their own password by proving the
current one. This grants no account-row editing privileges. Setup alone
is insufficient. There is no forgotten-password reset.

The browser shows **Change password** under **Sessions** only when a
successful `GET /api/session/all` returns `X-Semaprax-Password-Change: 1`.
It clears all three fields on submission and keeps confirmation local.
Send `POST /api/session/password` with the signed-in cookie, matching
`X-Semaprax-Session` and [CSRF cookie and token](#sign-in-and-csrf).
The JSON object must contain exactly two distinct keys, `current_password`
and `new_password`, with different string values.

Both passwords must contain at least eight UTF-8 bytes. Account creation,
updates and sign-in preserve Unicode scalar values without normalization.
Supplementary characters such as emoji are valid. A lone surrogate is
invalid even when the real password contains U+FFFD. At sign-in it still
goes through bounded password verification and receives the generic 401.

| Status | Meaning |
| --- | --- |
| 204 | The password changed and all sessions for this account ended. Sign in again. No cookie is set or cleared. |
| 404 or 405 | A disabled route or a query string gives 404. Other methods on the enabled route give 405. |
| 400 | Invalid body or password format, or unchanged password. |
| 401 or 403 | Missing or stale session or pin gives 401. Invalid CSRF or a wrong current password gives 403. |
| 413 | Body exceeds 1 MiB. |
| 429 or busy 503 | Shared sign-in budget exhausted or scrypt unavailable. Respect `Retry-After` of 60 or 1 second respectively. |
| 500 | Publication failed. The original password and sessions remain in place. |
| 503 with `committed: true` | The password changed and sessions ended. Restart to repair the mirrors. |

The server rechecks the account, session and stored hash after asynchronous
work. The audit entry records only the password change marker. After a
lost reply, choose **Check session** for a fresh read without replaying
the change. A signed-out session alone cannot confirm which password works.

## Session changes in another tab

Tabs share cookies. A fresh CSRF token alone can match a new login while
an earlier tab still shows the previous account. A successful
`GET /api/session` therefore returns `X-Semaprax-Session` with the account
or setup response. Its value is 64 lowercase hexadecimal characters derived
by the server from a process or shared-store secret and the session ID or setup state.
The value changes on a new login, including a second login to the same
account, and on restart with the default store. It cannot authenticate a request, grant
permission or replace the CSRF token.

The generated client requires that response header in apps with accounts.
It holds the value in memory and sends it back on the dependent row,
collection, audit and history reads, the Export CSV button, mutations and
sign-out. The CSV button downloads the response through a temporary blob
URL. The precondition never goes into a URL. Session discovery, explicit
sign-in and CSRF discovery are independent of the displayed view.

For ordinary row operations the server checks identity and any required
CSRF token first. A supplied
precondition that is malformed or belongs to a different session then gets
401. Writes that read a request body check the session again after the
read. On a session refusal during a data read or write, or an invalid CSRF
token for an entity mutation, the client clears the displayed state and shows
sign-in. It never retries the mutation. Reload to check the active account and
row before submitting again.

### Clear private views across tabs

Regenerate and deploy the browser files together. No extra server option
is needed. In an account app, signing in, signing out, ending all sessions
or changing your own password through **Sessions** now alerts other open
tabs. **End other sessions** keeps tabs sharing this session active.
A rejected sign-in sends no notice.

A receiving tab discards its private view, including unsaved drafts, and
offers **Check session**. It makes no request in response to the message.
Choose the button to discover the current account and read the authorized
view again. A request still waiting for CSRF cannot proceed in the old
view. A request already sent might have committed. Check current data
before repeating any change.

An interrupted request can also trigger a notice. A sign-out that fails
after the snapshot was published can return 503 even though access ended.
Neither a notice nor its absence confirms which account is active.

The browser sends only the string `changed` on
`semaprax.webapp.session.v1`. The [Broadcast Channel API](https://developer.mozilla.org/en-US/docs/Web/API/Broadcast_Channel_API)
requires a shared origin and storage partition. Other code on that origin
can also send a notice and cause an unsaved draft to be discarded. Keep
the app on a dedicated origin. No message can set an identity, supply a
session pin or authorize a write.

Delivery is best effort. A closed or suspended page can miss messages.
History restoration checks the session separately. Other devices, API
clients, administrative account edits and expiry do not send these
notices. The normal server checks apply on every request even when
browser messaging is unavailable. See the [browser tests](../platform-tests/webapp-browser-v1/README.md#session-notices-between-tabs).

### Clear private views when the tab hides

For a shared screen or workstation, start a generated account app with
an initialized data directory and opt in to clearing the display.

```sh
node server.mjs --data DIR --host 127.0.0.1 --port 8080 --clear-on-hide
```

**Switching tabs can discard unsaved work.** This serving option is off
by default. Regenerate and deploy the browser and server together. Only
`GET /api/session` advertises `X-Semaprax-Clear-On-Hide: 1`, including
setup and signed-out responses. Once the browser sees it, the policy
stays on for the life of that document. Older clients can ignore it.

On a hidden [visibility change](https://developer.mozilla.org/en-US/docs/Web/API/Document/visibilitychange_event),
the client clears displayed rows, session bindings, passwords and drafts.
It discards late results, including a first discovery spanning a hide and
return. Hiding sends no request. Returning or changing the route cannot
restore the view automatically. Select **Check session** in the visible
tab to read the current session and open the current destination.

The server session remains active. Clearing the display neither challenges
the password nor guarantees memory erasure. Delivery depends
on the browser. A write still waiting for CSRF cannot start, but a write
already sent may have committed. Check its result before trying again.
See the [focused browser cases](../platform-tests/webapp-browser-v1/README.md#hidden-tabs).

### Require a session pin

For an account app, add `--require-session-pin` to the HTTP or
[HTTPS startup command](#direct-https). This serving-only option is off
by default. It requires the pin from `GET /api/session` on ordinary API
reads, writes and logout, including during setup. Session discovery,
sign-in, CSRF discovery, readiness and static files remain exempt.
For ordinary mutations and logout the server checks CSRF before the
pin. A missing, malformed or stale required pin returns 401.

Upgrade clients before enabling enforcement. The generated browser sends
the pin. Update [Rust transports](WEBAPP-CLIENT-V1.md#bind-an-outgoing-request-to-a-session)
and other callers, including direct API downloads that previously used
cookies alone. After a restart or account switch, discover the session
again and review the current identity and data before submitting another
change. Never attach a fresh pin to a queued write and replay it.

### When sign-in cannot be confirmed

A browser can receive a session cookie even if it cannot read the rest
of the sign-in response. After an interrupted credential POST the page
clears the credential fields, removes the form and shows **Sign-in not
confirmed**. Choose **Check session** to discover the current account
using GET requests only. Check which account appears, especially when
another tab can change it. If no session is active, a fresh form appears.
The browser never repeats the credential POST automatically.

If the initial CSRF request fails, the page keeps the form and explains
that it did not send the credentials. An ordinary server refusal still
displays the sign-in error. A deployment mismatch requires a reload.

### When sign-out cannot be confirmed

A restart can preserve the login while invalidating a tab's session header.
Another tab can also change the active account. In either case a stale
`DELETE /api/session` can return 401 while the browser still has access.
If sign-out fails or the reply is lost, the page clears private data and
shows **Sign-out not confirmed**. A deployment mismatch still requires a reload.

**Check session** reads the session and reloads the authorized view using
only GET requests. If sign-in is required, the sign-in form appears. If an
account is active, check which account it is before choosing **Sign out**
again. The browser never repeats the DELETE automatically.

A successful sign-out with the precondition revokes the exact session on
the server. The response omits `Set-Cookie` so a delayed response cannot
clear another tab's newer login. The revoked cookie can remain in the
browser until replaced or expired. With enforcement off, other HTTP
clients may omit the logout precondition and retain cookie expiry on
sign-out. Opening an API URL separately sends cookies without a pin.
Apps without accounts do not use this header.

## Browser route and session state

In generated apps with accounts, the browser can keep a page in memory
for Back or Forward navigation. On `pagehide` with `persisted: true`,
the app clears the private view, form controls, loaded rows and session
binding. It ignores late results from work started before the page was
hidden. **Unsaved drafts are lost** on history restoration.

On `pageshow` with `persisted: true`, the app normally makes a fresh
`GET /api/session` before showing any private view. With
[`--clear-on-hide`](#clear-private-views-when-the-tab-hides) active, it
waits for **Check session** before that request. The current cookies
may now belong to a different account. Restoration never repeats a write,
sign-in or sign-out. Hiding the page cannot undo a request already sent.
If the page already requires a deployment reload, that prompt stays in
place until reload. Ordinary hash navigation and apps without accounts
are unchanged.

Each hash navigation stages its account, setup flag, readable rows and indexes
together. Apps with accounts check the session first. The client then selects
reads from the route and schema, without reusing rows from a previous view.

| Destination | Data requested |
| --- | --- |
| Dashboard | One [summary request](WEBAPP-VIEWS-V1.md#dashboard-response) for readable totals and summary inputs |
| List | One [25-row window](WEBAPP-PROJECTION-V2.md#read-a-browser-list-page) including [labels for displayed references](#labels-for-one-list-page) when needed |
| New | Reference labels for options, plus the entity collection when checking uniqueness |
| Edit | The requested row and reference labels for options. Use the entity collection for lookup if a key check or self-reference already requires it |
| Detail | The requested row, reference and actor labels, [incoming links](#incoming-links) when another row can refer to this entity and the row's history |
| Permitted audit | The audit log, actor labels and reference labels for changes |
| Unknown route, invalid ID or denied audit | No collections or history |

With a [typed table](WEBAPP-VIEWS-V1.md#choose-table-columns), the list
requests labels only for reference targets visible in its columns or in
the tags of any available workflow board. This includes visible self-links.
The browser can then switch boards without a new request. Custom cards
replace the default board tags. The window still returns complete readable
rows, including fields omitted from the table.

The account login field counts as a unique key even without a declared
key function. A self-reference needs the entity collection to populate
the selector. A new task with neither keys nor references needs no row
data. The server still validates all keys, references and policies on
submission, including against rows the caller cannot see.

Detail and edit requests use a canonical positive signed 64-bit ID. When a self-reference
or actor lookup already requires the entire collection, the client finds the
row there. Otherwise it fetches the row first. A 404 ends the lookup without
loading related rows, whether the row is absent or hidden. An unexpected ID or
malformed row is a load error. A form that needs the complete
collection still receives all readable rows.

Search, filter, sort and page changes each request a fresh window.
The search text travels in the request URL and may appear in server
or proxy logs. While waiting, the browser keeps the search and filter
controls available and removes old rows and actions. Only the latest
response for the current route can update the list. The browser checks
the page, total, row count, fields, distinct IDs and requested ordering
before rendering. Cards, tables and boards share the same page. CSV
exports include every readable match in collection order.

Only the current navigation can publish the staged data or show a
load error. This also applies to browser back and forward navigation. A failed
collection request, invalid array or invalid row gives a retryable error.
A genuine empty array still displays an empty list. A session-required 401
returns the user to sign-in. Late history responses cannot change a newer view.

The generated client serializes sign-in and sign-out. It discards rows, indexes,
searches, filters, sorting and pagination when signing out, receiving a session
refusal, changing account or setup identity, or clearing a failed load. Signing
back in starts with fresh list state even for the same account. This is local
to the current page. Independent HTTP reads do not constitute an atomic server
snapshot, and the server checks permissions on every request.

### Labels for one list page

`GET /api/lesson/window?page=1&labels=page` returns the usual `page`,
`total` and `rows`, plus `labels`. For two lessons referring to topics
7 and 3, with only topic 7 readable, the extra field looks like this.

```json
{"labels":[{"entity":"topic","labels":[{"id":7,"label":"Geometry"}]}]}
```

The server uses the final page after filtering, ordering and clamping.
It includes one group per target entity shown by the table or any local
board, in schema entity order. Empty groups stay present. Within each
group, IDs follow first use across rows, then stored field declaration
order within a row. The server looks up each distinct ID once and checks
read permission on the target. Missing or hidden targets contribute no
label. A self-link may point outside the page. A request on an entity
without displayed references returns `labels: []`. The [label spelling
rules](#display-labels) apply.

The browser adds this option only for lists with displayed references.
It validates the page and groups together, including ID membership,
order and uniqueness. Only the latest valid response replaces the label
index. An omitted ID renders without a link, even if a previous page
showed a name. Reloading a page can repeat labels. Label strings and the
number of displayed reference fields still affect response size. Forms
and audits continue to request complete readable groups separately.

### Display labels

For example, `GET /api/~labels?entity=project&entity=member` returns the
labels a task form needs for two selectors. The client sends the same
session precondition as for a collection read. The server checks every
selector before reading rows. Supply at least one `entity`. Unknown query
keys, malformed UTF-8 or escapes, missing or unknown paths, and repeated
paths after decoding produce HTTP 400. Each selected path appears once,
in request order. The server checks read permission for each row and
retains collection order.

```json
[{"entity":"project","labels":[{"id":7,"label":"Roadmap"}]},{"entity":"member","labels":[]}]
```

Each entry contains a positive signed 64-bit JSON integer and the exact
first stored string field, including an empty string. With no stored
string the label is `#` followed by the decimal ID. Hidden rows contribute
no label. Links to unavailable targets show an ID without a link.
No other stored fields, computed fields or rollups appear. The request
still scans each selected collection and returns every readable label.

The browser groups paths in schema order and starts another request
when adding a path would exceed 4,096 encoded query characters. It
keeps individual paths intact. A collection already needed for another
purpose supplies its own labels. The browser checks the group order,
shape, types, positive IDs and uniqueness before displaying the view.
A failed batch discards the whole view. Separate HTTP requests can
observe different server states.

### Incoming links

A milestone detail page can show its tasks without downloading every
task description. `GET /api/milestone/1/links` returns the links for
that milestone. The general route is `GET /api/{entity}/{id}/links`.

```json
[{"entity":"task","field":"milestone_id","labels":[{"id":7,"label":"Write tests"}]}]
```

The server requires the same readable parent as the detail route. A
missing or hidden parent gives 404. Use a canonical positive signed
64-bit ID. Session and application source preconditions still apply.

For a preview, request `GET /api/milestone/1/links?limit=1`. If three
tasks are readable, the group contains the first task and the exact
count of all three.

```json
[{"entity":"task","field":"milestone_id","total":3,"labels":[{"id":7,"label":"Write tests"}]}]
```

The only accepted query is literal `limit=N` with a canonical decimal
integer from 0 through 25. Leading zeros, signs, escapes, extra parameters
and repeated keys give 400. Omitting the query preserves the original
response bytes, including the absence of `total`.

Each reference field pointing to the parent entity gets a group in
entity and field declaration order. The server includes only readable
rows whose reference equals the requested ID, in collection order.
A group with no matches has `labels: []`. An entity with no incoming
fields returns `[]`. Each ID and label follows the
[display label rules](#display-labels).

With a limit, each group reports its own readable match count as a JSON
integer `total` and the first `min(N, total)` labels. Hidden rows contribute
to neither the count nor the preview. Use `limit=0` for counts with empty
label arrays. The server constructs at most N labels per field. Exact
totals still require one scan of each referencing collection, including
self-references. The limit bounds neither label length nor group count.

The browser requests `?limit=5` only when there are incoming fields.
It checks group names and order, totals, label counts and label shape
before displaying the result. It indicates when more matches exist.
A 404 discards the staged row. Actor and outgoing labels load
independently because those rows may have no link to the current
parent. The row, links and history can reflect different moments in time.
The [history read policy](WEBAPP-PROJECTION-V2.md#history-after-a-change-of-reader)
checks earlier versions separately from the current row.

Choose **View all** in a populated group to open the corresponding list
with only that reference selected. For example, on milestone 7, the task
list starts at page 1 with `filter.milestone_id=7`. This replaces prior
search, sort and filters for the list. The browser requests a new window
and its page labels. It does not need the full milestone collection.

Edit the reference ID to change the selection, or clear it for all IDs.
While an ID is invalid, the browser clears the old results and disables
CSV export. A valid selection applies to the whole filtered export,
including matches outside the displayed page.

### Pending operations

A view allows one pending create, save or delete. When you choose
**Create** or **Save**, the form disables its fields and submit button,
sets `aria-busy="true"` and displays **Saving…** throughout preflight
and while waiting for the response. If a failure leaves the draft open,
you can edit it again.

**Cancel**, navigation and **Sign out** remain available. Leaving the view
or changing sessions invalidates pending callbacks. The client checks
again after obtaining the CSRF token and before sending the write.
After dispatch, leaving the page cannot cancel a save the server has
accepted. Late responses cannot redirect a newer view or display an old
error there. The client never automatically resubmits a write.
[Review the stored data](#review-a-write-after-an-interrupted-request)
before retrying an unconfirmed change.

### Browser request deadlines

Use a recent browser with [`AbortSignal.timeout()`](https://developer.mozilla.org/en-US/docs/Web/API/AbortSignal/timeout_static)
support. The generated browser client gives each fetch its own
`AbortSignal.timeout(30_000)`, including time spent reading the response
body. The timer counts active time and can pause while the page is in
the back-forward cache. CSRF discovery and the subsequent write each
get 30 seconds, so one user action can take longer.

A timeout stops the browser waiting. The server may still finish the
request. If CSRF discovery timed out, the write was never sent. After
dispatch, use [**Review current data**](#review-a-write-after-an-interrupted-request)
to check the result with GET requests before considering another write.

Use **Check session** after a stalled
[sign-in](#when-sign-in-cannot-be-confirmed) or
[sign-out](#when-sign-out-cannot-be-confirmed).

### Review a write after an interrupted request

For a create, edit, row action or delete, the browser distinguishes three
outcomes. It ignores responses belonging to a view you have already left.

- **No change was sent** means a check such as CSRF discovery failed
  before dispatch. The draft stays open.
- **Your change may have been saved** means the browser could not confirm
  the result after dispatch. Check the latest data before retrying.
  For a create, **Return to draft** restores the unsent form fields,
  clearing any password. It sends nothing. Reviewing or leaving the page
  discards the draft.
- **Change saved** on HTTP 503 means the server explicitly reported
  `committed: true`. The authoritative snapshot already contains the
  write, even though a later persistence step failed. The browser removes
  the old write controls. Do not retry. Ask the operator to
  [restart the service](#stop-and-restart) to repair the mirrors.

After an interrupted edit, use **Compare changes** to keep the draft.
The browser reads the row under the current session and projection. It
compares stored values with the exact fields sent, even if you have kept
typing. A match does not establish who wrote the row.

- If the stored row changed and matches the submission, **Continue editing**
  keeps your current draft and adopts the reviewed row as its baseline.
- If the stored row changed and differs from the submission, **Reapply my
  edits** lets you review conflicts with the original row and your draft.
- If the stored row is unchanged, the original guard still applies.

Comparing alone keeps the original guard. Only **Save** sends another write.
Account edits are excluded. After an unconfirmed account update, the
browser clears the password and discards the editor. Review checks the
session again and may ask you to sign in.

**Review current data** reads the collection after a create or delete
and the current detail page after an edit or action. Normal session and
access checks apply. The review uses GET requests only. A row might have
changed again or no longer be readable. Inspect the audit history when
available. Review cannot guarantee delivery. A new draft is a separate
create, even when every field matches a previous draft.

### One create per draft

If a reply is lost, choose **Check submission** before sending anything
else. **Return to draft** keeps the original create ticket.
Submitting this draft again can create a row only if no earlier submission
with that ticket committed. Two simultaneous submissions can produce
different proposals. The first valid one to commit wins. If the server
rejects the ticket, use **Review current data** before opening a new form.
Rejection alone cannot tell you whether the original request succeeded.

For a custom client, send `X-Semaprax-Create-For: task` on the existing
`GET /api/session/csrf` exchange, substituting the entity's exact path
segment. Retain the returned CSRF cookie, token and
`X-Semaprax-Create-Ticket` response header. The last value is opaque
and consists of 112 lowercase hexadecimal characters. Send it unchanged
as a header of the same name on `POST /api/task/once` along with all
ordinary credentials, pins, CSRF and fields. This route requires the
ticket and rejects its absence with 428. An older server will refuse
the path. Never fall back to an unticketed create after a lost reply.
The generated browser always pins the projection and uses the same
ticket check on the existing collection POST. By default, existing clients
can still create without tickets on the collection path.

With the default file store, the following limits apply. See the [shared store](#share-a-local-sqlite-database) for restart behavior.

- A ticket is valid for 15 minutes on its issuing process and only for
  the same entity, CSRF seed and session. Signing in again, losing the
  cookie or restarting invalidates it. Issuance grants no permission.
- A used, malformed, expired or mismatched ticket receives 409 and
  `{"createTicketRejected":true}` after ordinary access checks. The
  response contains no stored row. A failed validation or a failure
  before snapshot publication leaves the ticket available. A committed
  503 consumes it even when a mirror write failed.
- The process keeps at most 65,536 spent tickets for 15 minutes after
  each commit, with no row data or saved responses. At capacity, new
  ticketed writes receive 503 until space returns. Issuing a ticket
  reserves no storage. A restart discards the table and rotates the key.

This applies only to creates using the same ticket. It does not suppress
separate drafts, row actions or other writes. Keep retries manual.
See the [HTTP checks](../platform-tests/webapp-browser-v1/create-ticket.mjs)
and [lost-response browser case](../platform-tests/webapp-browser-v1/tests/recovery.spec.mjs).

### Check a submission without resending it

After a lost create reply or a ticket rejection, **Check submission** reads
the original ticket once. A confirmed commit removes the draft and its
submit controls. Use **Review current data** to see the latest records.
The browser never repeats a write on its own. Leaving the view discards
the check result and any unsaved input.

Send `GET /api/task/once` with the original `X-Semaprax-Create-Ticket`,
seed and session cookies, and the same source, projection and session
pins. Supply no query string, fields or CSRF token. The server checks
current create eligibility and returns only the ticket state. It issues
no new seed or ticket.

- `200 {"committed":true}` means one proposal using this ticket committed.
  It cannot identify which proposal won, recover the original response
  or tell you whether the row still exists.
- `200 {"committed":false}` means no commit was visible at that instant.
  A request in flight could still succeed. Keep the same ticket if you
  choose to submit again.
- A missing ticket receives 428. An invalid binding, expiry or default-store restart
  yields 409 after the usual access and pin checks. Any refusal or
  unreadable reply leaves the outcome unknown. Review current data
  before starting a new draft.

The original 15-minute window applies even after a commit. Checking
does not extend it. See `routes.create_status` in `--api --json`.

### Require a create ticket

After upgrading every client, add `--require-create-ticket` to the HTTP
or HTTPS serving command. The generated browser sends a ticket for each
new draft, including the first account during setup. In Rust, use the
[typed ticket builder](WEBAPP-CLIENT-V1.md#create-once-from-rust).
Check scripts and importers before enabling the flag.

The flag applies to every entity in apps with or without accounts.
API GETs that pass the deployment checks advertise
`X-Semaprax-Require-Create-Ticket: 1`. The header describes this process.
The generated API lists the option in
`preconditions.create_ticket.serving_policy`. A missing ticket on
`POST /api/{entity}` now receives 428 after authentication, CSRF, session
and create eligibility checks. A rejected ticket still receives 409.
Neither refusal publishes a row. Login, edits, actions and offline
account initialization are separate operations.

Both create paths share the same spent-ticket table. Reusing the ticket
on the other path cannot create another row. Two different tickets can
still create identical rows. Keep the original ticket with its draft
and review saved data if its outcome is uncertain.

## Row-aware create preflight

For a row-aware `can_write` policy, the generated server evaluates the
compiler-derived `create(u)` partial predicate after ordinary route
authentication, CSRF, and method checks, before reading a POST body. Only an
exact `false` rejects the request at this point. A `true` preview does not
admit a row, and an unknown result, missing preview, or preview exception
continues to body decoding and validation. The server then resolves the session
again after the asynchronous body read and applies the concrete `can_write`
predicate to the proposed row before commit. Non-row policies retain their
existing preflight check; free and setup contexts remain unrestricted.

The browser's New control and the server use the same runtime decision:
definitive row denials hide the control or return 403 early, while unknown row
values preserve the form and leave permission to the concrete server check.
The partial predicate never grants write authority.

## Coordinated workflow changes

When a write policy reads several workflow fields with available next
states, an edit can propose those steps together. Each select offers only
the current state and its legal outgoing steps. A partial selection may
fail the policy until another field changes. The browser checks the full
proposal on Save. The server independently checks the old row, every
transition and the proposed row. A single movable workflow field still
uses the policy to filter its choices. This mechanism does not search for
combinations involving non-workflow controls.

## Pairwise cross-row rules

`<entity>_constraint` and `<entity>_constraint_<name>` are pure bool functions.
Parameters bind to this entity's fields, `self_id: i64`, and
`other_<entity>_<field>` or `other_<entity>_id: i64` from exactly one other entity.
All names and types must match; invalid conventions are `SPX-WA102`. For example:

```semaprax
record Booking { room: i64, start: i64, end: i64, }
fn booking_constraint_overlap(room: i64, start: i64, end: i64,
    other_booking_room: i64, other_booking_start: i64,
    other_booking_end: i64) -> bool
{
    room != other_booking_room || end <= other_booking_start || start >= other_booking_end
}
```

Every ordered pair in the proposed state must satisfy the rule, excluding
a row paired with itself in the same entity. A false result, precondition
failure, or trap rejects the mutation with 400 before state, passwords, ids, or
audit publication. Updates also recheck incoming constraints on other entities.
Deletion uses the same candidate check and retains existing reference restrictions.
Rules see all rows regardless of read permissions; responses name the entity and
constraint without exposing the other row identity or values. The generated
UI leaves this enforcement authoritative on the server. Empty other tables satisfy
pairwise rules vacuously; existence/count constraints and multi-row transactions
are not added by this contract.

Loading, recovery and migration check every pair, which takes quadratic
time for a same-table rule. The live server starts from this validated
state or an empty database. Each rule reads just its two rows. All pairs
without the changed row therefore keep their result. For a live insertion
or replacement, the writer checks the remaining pairs in their original
order, considering the new row on either side. For one same-table rule on
a resulting table of N rows, at most 2 × (N − 1) evaluations are needed.
Deletion adds no pairs. Reference, uniqueness and permission checks still
apply. See the [Booking measurements](../platform-tests/webapp-browser-v1/README.md#pairwise-checks-on-live-writes).

## Explicit field migration

New databases save envelope version 2 with stored field descriptors and enums.
Ordinary startup refuses a changed schema. Use the [fresh-directory workflow](#migrate-to-a-fresh-directory)
or opt into in-place migration with `--migrate`.
A missing, renamed, or retyped field requires a pure
`<entity>_migrate_<destination>` function returning that field's exact type.
Parameters `old_<field>` declare the previous scalar types. Zero parameters
supply a newly added field's default. Functions use the existing checked webapp
expression subset; preconditions and arithmetic traps fail migration.

```semaprax
fn booking_migrate_start(old_begin: i64) -> i64 { old_begin }
fn booking_migrate_label() -> string { "untitled" }
```

Migration decodes old inputs with their historical enum definitions, verifies
parameter type descriptors, and decodes produced values with the current schema.
Unchanged fields copy unchanged. Explicit `--migrate` permits removed fields;
removing a populated entity refuses instead of silently discarding its rows.
Legacy envelope v1 is also admitted; its absent historical descriptors cannot
prove a previous field type, so explicit migration parameters and ordinary value
decoding govern it. Legacy missing/extra fields refuse without `--migrate`.
All ids remain positive and unique, next ids remain monotonic, and every new
row, reference, key, ordinary rule and pairwise constraint must pass before the
in-memory state is published. Failed migration leaves `db.json` unchanged.
Before a successful atomic database rewrite the server saves the exact previous
bytes as `db.before-<sha256>.json` in its data directory. The new schema prevents
reapplying migration functions on later restarts. Account hashes and dated session records
are mirrored in `auth.json`. Account permission checks remain live.

## Ownership and verification

`webapp/model/v3` binds the two conventions, ordinary `webapp/translate` owns
expression semantics, and `webapp/emit` publishes deterministic schema objects.
`runtime/security.mjs` owns the bounded process-local protection;
`runtime/state.mjs` owns staging and full candidate constraints. The compiler
adds no authority. The generated server uses its existing socket, crypto, clock,
and explicitly selected data directory. No outbound connection is introduced.

`node server.mjs --self-test-offline` performs deterministic in-memory runtime
checks before data-directory initialization, listener creation, or a child
process. It accepts no runtime options and exits zero only when every check
passes. `--self-test [--data DIR]` remains the real loopback-server self-test;
the offline check does not replace the mandatory acceptance suite.

Focused selectors, to run after the complete implementation batch:
`webapp::tests::v3_`,
`webapp::tests::sg_regressions::sg_generated_http_runtime_regressions`, plus the
existing generated server self-test. The authored
runtime fixture checks CSRF session binding, expiry and both rate budgets, migration
failure atomicity, preserved ids, duplicate ids, and incoming constraint changes.
The HTTP fixture exercises rejected and accepted writes, sign-in, sign-out, CSRF,
rate limits, and unchanged disk bytes after rejected pairwise constraints.
