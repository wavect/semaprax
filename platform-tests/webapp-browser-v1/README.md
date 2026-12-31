# Webapp Browser v1

This local Chromium smoke exercises the generated TeamDesk v2 UI through a real
browser: first-account setup and sign-in, task creation, a permitted workflow
transition, a status-filtered list, and CSV download. It also fails on browser
JavaScript page errors. The server and its disposable data directory stay on
loopback. The test removes the data directory when it exits.

During first-account setup, a separate Node.js 22+ client first checks that
a team POST without credentials receives HTTP 403 with `invalid CSRF token`.
Before each of the five fixture writes it calls `GET /api/session/csrf` and
sends the returned `csrfSeed` cookie and `X-CSRF-Token` together, following
[the v3 mutation protocol](../../docs/WEBAPP-PROJECTION-V3.md#sign-in-and-csrf).
The client refuses redirects. Chromium starts with its own empty cookie jar
and uses the generated UI for account creation and sign-in.

Generate the app with the compiler under test, then install the pinned test
dependency and Chromium once:

```sh
SEMAPRAX_BIN=/absolute/path/to/semaprax
OUT_DIR="$(mktemp -d)/teamdesk"
"$SEMAPRAX_BIN" webapp benchmarks/webapp-tokens-v2/semaprax/teamdesk.spx -o "$OUT_DIR"
cd platform-tests/webapp-browser-v1
npm ci
npx playwright install chromium
SEMAPRAX_WEBAPP_ROOT="$OUT_DIR" npm test
```

The browser smoke checks the UI against a fresh local fixture. It does not
exercise hosted deployment, external services, or production data.

To check typed table columns, generate Repairs from the repository root
and run the focused case with the installed browser dependencies.

```sh
REPAIRS="$(mktemp -d)/repairs"
"$SEMAPRAX_BIN" webapp examples/webapp/repairs.spx -o "$REPAIRS"
cd platform-tests/webapp-browser-v1
SEMAPRAX_REPAIRS_ROOT="$REPAIRS" ./node_modules/.bin/playwright test tests/tables.spec.mjs --workers=1
```

For typed views, actions and dashboards, generate both additional
applications from the repository root. Supply all three output directories
to the same serial run.

```sh
WORKBOARD="$(mktemp -d)/workboard"
"$SEMAPRAX_BIN" webapp examples/webapp/workboard.spx -o "$WORKBOARD"
FLAGS="$(mktemp -d)/flags"
"$SEMAPRAX_BIN" webapp platform-tests/webapp-browser-v1/flags.spx -o "$FLAGS"
cd platform-tests/webapp-browser-v1
node action-server.mjs "$WORKBOARD"
node require-guards.mjs "$WORKBOARD"
node require-session-pin.mjs "$WORKBOARD"
BOOKING="$(mktemp -d)/booking"
"$SEMAPRAX_BIN" webapp booking.spx -o "$BOOKING"
node require-projection.mjs "$WORKBOARD" "$BOOKING"
SEMAPRAX_WEBAPP_ROOT="$OUT_DIR" SEMAPRAX_WORKBOARD_ROOT="$WORKBOARD" \
  SEMAPRAX_FLAGS_ROOT="$FLAGS" npm test
```

[Required row guards](require-guards.mjs) compares default and strict
Workboard servers. It checks access before preconditions, verifies each
refusal leaves the snapshot and audit unchanged, then exercises fresh
updates, actions and deletion. The browser case checks the locked control
and the exact digest sent after a redraw and full reload.

[Required session pins](require-session-pin.mjs) checks setup and two
concurrent sign-ins, rejects missing or mismatched pins and verifies
unchanged state after refused writes and sign-out.

[Required projection digests](require-projection.mjs) checks Workboard
and account-free Booking. It covers optional and required headers, cookie
and storage effects, duplicate headers, readiness and offline commands.
The Workboard browser case enables all three enforcement options through
setup, redraw and reload. The Rust session test also requires the deployed
projection and checks the exact headers sent by the generated client.

Workboard uses a separate database. It checks coordinated workflow changes,
presentation traps, exact numeric values and exclusion of view fields from
the snapshot and CSV. Its two very large row IDs come from an intercepted
read. All writes and the permissions governing them use the generated server.
The edit tests preserve stored CR, CRLF and LF through a points change,
then deliberately edit the title. Two tabs exercise conflicting updates
across adjacent integers above the safe JavaScript range, stale deletes,
malformed preconditions, unchanged history and retries after a reload.
After a stale save, use **Compare changes** to inspect **Stored changes**.
Check that the two integers remain distinct, the draft survives a failed
comparison read and saving again with the original guard still fails
without adding history.
With only the Workboard projection, run the focused cases from this directory.

```sh
SEMAPRAX_WORKBOARD_ROOT="$WORKBOARD" ./node_modules/.bin/playwright test workboard.spec.mjs --workers=1
```

The Workboard session case uses two tabs in one browser context. Both users
have write permission. After the other tab replaces the login, the first
tab tries an action, sign-out and a collection read paused after session
discovery. Each refusal must preserve the new session, row and history.
After a fresh navigation, the user explicitly applies an action and the
test checks the recorded actor. To isolate this case, add
`-g "pin reads, actions and sign-out"` to the command above.

The standalone action check runs directly against the generated server.
The browser also activates the generated actions and checks a dashboard
before and after a workflow transition, an overflowing sum and a switch
to a reader with limited visibility. Flags isolates Boolean counts and
checks that HTML-like strings stay plain text.

## First account

With Node.js 22 or later, pass the generated Workboard directory to
each check. Both use private temporary data and clean it up on exit.

```sh
node platform-tests/webapp-browser-v1/init-account.mjs "$BOARD"
node platform-tests/webapp-browser-v1/setup.mjs "$BOARD"
```

The [offline initializer](../../docs/WEBAPP-PROJECTION-V3.md#initialize-the-first-account-offline)
check observes snapshot publication and socket creation, inspects the
redacted audit and signs in after a restart. The setup check needs IPv4
and IPv6 loopback. It exercises host and origin restrictions, failed
publication and deletion of the last password-bearing account.

## Stored key validation

Generate Workboard with each revision and supply the two output directories.
The first command checks diagnostic ordering, failed publication, the
number of key evaluations and changes on both sides of a constraint.

```sh
node platform-tests/webapp-browser-v1/stored-keys.mjs "$AFTER"
node platform-tests/webapp-browser-v1/measure-stored-keys.mjs "$BEFORE" "$AFTER"
```

[Five alternating pairs](evidence/bd6a3c38b-stored-keys.json) after two
warmup pairs on arm64 macOS with Node 24.15.0 gave the following median
times for `loadState`. Each fixture had 2,048 rows. Both used the same
Workboard schema generated by the Web projection at `9b5c7055a` with
compiler library `36a40f168`. The second directory used the runtime
files from `bd6a3c38b`.

| Fixture | 9b5c7055a | bd6a3c38b |
| --- | ---: | ---: |
| Members with unique login emails | 87.647 ms | 4.576 ms |
| Tasks without keys | 13.171 ms | 5.717 ms |

The benchmark compares decoded rows, order, next IDs and the duplicate
login refusal. Timings include JSON decoding and validation. They exclude
disk I/O, server startup, backup serialization and HTTP. Keyed validation
holds one temporary map of distinct key values and their earliest row
positions per pass. Peak memory was not measured. Pairwise constraints
can still take quadratic time. Ordinary writes still scan for duplicates.

## Pairwise checks on live writes

Use the same [booking source](booking.spx) with the two compiler revisions.
Set `BEFORE` and `AFTER` to fresh output directories. From this directory run

```sh
"$OLD_COMPILER" webapp booking.spx -o "$BEFORE"
"$NEW_COMPILER" webapp booking.spx -o "$AFTER"
node constraint-writes.mjs "$AFTER"
node measure-constraint-writes.mjs "$BEFORE" "$AFTER"
```

[Local samples](evidence/dd8e433ca-constraint-writes.json) cover loopback
PUTs on 1,024 bookings in one room, including response consumption and
successful snapshot publication. The edit changes the last booking's
label. The rejected edit moves it onto the preceding booking. The
[comparison](measure-constraint-writes.mjs) checked response bytes, status
and the expected payload in two warmup and six timed pairs per operation,
alternating which server ran first. Both focused Web generators used the
same cached compiler library on arm64 macOS with Node 24.15.0. Their
schemas differed only in projection digest.

| Booking PUT | ba3e2d1fe median | dd8e433ca median |
| --- | ---: | ---: |
| Accepted edit | 56.17 ms | 15.18 ms |
| Refused overlap | 35.28 ms | 0.48 ms |

These times exclude startup, CSRF discovery and rendering. The
[server test](constraint-writes.mjs) also checks refusal before consuming
an ID, unchanged snapshot and audit, adjacent bookings, removal and
startup rejection of invalid stored pairs. The [runtime test](../../src/webapp/runtime-tests/v3.mjs)
compares the live check with the exhaustive candidate and counts 4,094
calls for one valid replacement in a 2,048-row table with one self-rule.
Loading a database still checks every pair. Successful writes still
serialize the database and audit.

## Snapshot recovery

Run these focused checks with a generated Workboard directory and
Node.js 22 or later. Each uses private temporary data.

```sh
node platform-tests/webapp-browser-v1/staging.mjs "$BOARD"
node platform-tests/webapp-browser-v1/backup.mjs "$BOARD"
node platform-tests/webapp-browser-v1/utf8-storage.mjs "$BOARD"
node platform-tests/webapp-browser-v1/id-limit.mjs "$BOARD"
```

The staging check verifies that a blocked save preserves the existing
temporary files, row and history. After a successful retry it checks that
startup refuses each occupied stage before repairing stale mirrors. It
also checks private file permissions on POSIX.

The [backup check](../../docs/WEBAPP-PROJECTION-V3.md#back-up-and-restore)
copies a running application's committed state with stale mirrors,
checks the exported digest and restores into a fresh directory. It starts
a second server there and verifies the archive stays unchanged. It checks
sign-in, session removal, audit redaction, password records, the next ID
and invalid inputs. The [storage decoding check](utf8-storage.mjs) verifies
that malformed bytes in snapshots or legacy mirrors stop startup. A valid
snapshot containing U+FFFD still repairs corrupt mirrors. The ID check creates the
last signed 64-bit ID and verifies exhaustion after restart and deletion.

### Rehearse a schema upgrade

From the repository root, with an absolute compiler path and private
`TMPDIR`, run the [migration replay](check-migration.mjs).

```sh
node platform-tests/webapp-browser-v1/check-migration.mjs "$SEMAPRAX_BIN"
```

The four cases cover the original Workboard, a priority field defaulting
to 42, a row rule violation and a new enum case combined with incremented
points. In the last case, check the ordered cases in `enum_changes` and
the number of affected rows in `changed_counts`. Both lists contribute
to the [plan digest](../../docs/WEBAPP-PROJECTION-V3.md#migrate-to-a-fresh-directory).

The [live test](migration.mjs) uses a running server's backup. Check that
stale inputs and plans give `INPUT_MISMATCH` and `PLAN_MISMATCH` respectively
in a single `semaprax.webapp-migration-error.v1` JSON line on stderr with
exit 1. The separate migrated database must preserve credentials, history
and the next ID while rejecting the old session.

## Check readiness

From this directory, set `WORKBOARD_ROOT` to a generated Workboard
application and run the [readiness check](../../docs/WEBAPP-PROJECTION-V3.md#check-readiness)
with Node.js 22 or later.

```sh
node readiness.mjs "$WORKBOARD_ROOT"
```

Check for an empty 204 before a persistence fault and an empty 503
afterward. A complete publication or validated restart restores 204.

## Direct HTTPS

From the repository root with Node 22+, OpenSSL 3, the pinned Playwright
dependencies and Chromium installed, run the two checks in sequence.
Use a private temporary directory and delete the test key after the run.

```sh
umask 077
d=$(mktemp -d)
"$SEMAPRAX_BIN" webapp examples/webapp/workboard.spx -o "$d/board"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
  -days 1 -subj '/CN=127.0.0.1' -addext 'subjectAltName=IP:127.0.0.1' \
  -keyout "$d/key.pem" -out "$d/cert.pem"
cd platform-tests/webapp-browser-v1
node https.mjs "$d/board" "$d/cert.pem" "$d/key.pem"
SEMAPRAX_WORKBOARD_ROOT="$d/board" SEMAPRAX_TEST_CERT="$d/cert.pem" \
  SEMAPRAX_TEST_KEY="$d/key.pem" ./node_modules/.bin/playwright test tests/https.spec.mjs --workers=1
```

The [Node fixture](https.mjs) exercises the [offline HTTPS check](../../docs/WEBAPP-PROJECTION-V3.md#direct-https)
with the temporary certificate and checks the live loopback server.
It covers startup refusal, Host, Origin, cookie scope, session changes
and CSRF. The [Chromium test](tests/https.spec.mjs)
allows that ephemeral public key, then signs in, saves a task and signs
out under the delivered policy. Chromium does not test public CA trust.
Before preflight coverage, both passed locally on macOS with the
Workboard schema from the CLI built at `36a40f168` and the runtime files from `0e25d7286`.
No external service was deployed.

## Initial dashboard

From the repository root, use a fresh directory and the installed browser
dependencies. Run each check separately.

```sh
ROOT="$(mktemp -d)"
"$SEMAPRAX_BIN" webapp platform-tests/webapp-browser-v1/flags.spx -o "$ROOT/flags"
"$SEMAPRAX_BIN" webapp examples/webapp/workboard.spx -o "$ROOT/board"
"$SEMAPRAX_BIN" webapp examples/webapp/tickets.spx -o "$ROOT/tickets"
"$SEMAPRAX_BIN" webapp examples/webapp/dispatch.spx -o "$ROOT/dispatch"
cd platform-tests/webapp-browser-v1
node render-dashboard.mjs "$ROOT/flags" "$ROOT/board" "$ROOT/tickets"
node render-dispatch.mjs "$ROOT/dispatch"
SEMAPRAX_FLAGS_ROOT="$ROOT/flags" ./node_modules/.bin/playwright test tests/render-dashboard.spec.mjs tests/dashboard-drift.spec.mjs --workers=1
```

On the same generated Flags site with three stored rows, the default
index and dashboard JSON took two GETs and 367 + 40 response body bytes.
With `--render-dashboard`, the index carried the summary in one GET and
838 bytes. This counts only the HTML and aggregate response, excluding
headers, styles, scripts and schema. Timing and other engines were not
measured. Chromium checked first paint with scripting disabled, reuse
of the visible node, fresh aggregates after a write, deep links, malformed
inputs, changed text and both mismatched digests.

### Pinned browser files

Use the three generated sites from [Initial dashboard](#initial-dashboard)
and run from this directory.

```sh
node pin-assets.mjs "$ROOT/board"
SEMAPRAX_WORKBOARD_ROOT="$ROOT/board" SEMAPRAX_FLAGS_ROOT="$ROOT/flags" \
  SEMAPRAX_TICKETS_ROOT="$ROOT/tickets" ./node_modules/.bin/playwright test \
  'tests/pin-assets.*spec.mjs' --workers=1
```

[Startup checks](pin-assets.mjs) change one file per copy and exercise
invalid flag combinations. The [HTTP tests](tests/pin-assets-http.spec.mjs)
replace files after startup and check HEAD, Brotli, validators and old
URLs. [Chromium](tests/pin-assets.spec.mjs) follows the two relative
module imports, reuses a rendered summary and navigates to live rows.
A controlled rollout serves the old Flags document once at the Tickets
origin. The asset request fails before any API read. The reload link
opens the new app. These are local server checks without a proxy.

### Start loading imports with the application

With the same generated Flags site, run the two pinned cases.

```sh
SEMAPRAX_FLAGS_ROOT="$ROOT/flags" ./node_modules/.bin/playwright test \
  tests/pin-preload.spec.mjs tests/dashboard-repeat.spec.mjs -g pinned --workers=1
```

[The matched check](tests/pin-preload.spec.mjs) serves the same
server-rendered HTML twice in fresh Chromium contexts. The control
removes just the two module hints. Each time, the test holds `app.js`
until the stylesheet and rendered summary are available.

| Local Flags page | HTML bytes | Imports requested before release | Total GETs |
| --- | ---: | ---: | ---: |
| Hints removed | 1,027 | 0 | 5 |
| Pinned with hints | 1,262 | 2 | 5 |

With hints, both imports finished before the test released `app.js`.
Both pages hydrated without an extra dashboard read. The separate
[reload test](tests/dashboard-repeat.spec.mjs) uses the network protocol
without interception. With revalidation enabled, the three fixed assets
returned 304 and the document and schema returned 200. A fourth row
created by another client appeared after reload. These local #3730
checks measure request order and HTML size. They do not measure elapsed
time on a production network.

### Repeat visits with pinned assets

From this directory use the [initial sites](#initial-dashboard) and
generate a second Flags deployment with a different title.

```sh
"$SEMAPRAX_BIN" webapp flags.spx --title "Flags next" -o "$ROOT/next"
SEMAPRAX_FLAGS_ROOT="$ROOT/flags" SEMAPRAX_FLAGS_NEXT_ROOT="$ROOT/next" \
  ./node_modules/.bin/playwright test tests/pin-cache.spec.mjs --workers=1
```

With [private caching](../../docs/WEBAPP-PROJECTION-V3.md#reuse-pinned-assets-between-visits)
enabled, [Chromium](tests/pin-cache.spec.mjs) navigated away to a blank
page and returned in the same context. The network protocol recorded
the following local GET counts for #3739.

| Dashboard | First visit | Return visit | Cache hits on return |
| --- | ---: | ---: | ---: |
| Client | 6 | 3 | 3 |
| Server | 5 | 2 | 3 |

Both visits fetched HTML and schema. Client rendering also fetched the
dashboard aggregate. Only `app.js`, `runtime.js` and `style.css` came
from cache on return. A separate context added a fourth flag between
visits. Both dashboards showed three active flags, up from two, and
the table showed all four rows. The counts exclude the writer and
subsequent table navigation. They measure ordinary navigation on
loopback. Reload behavior, latency and remote proxies were unmeasured.

Restarting on the same origin with the second deployment fetched all
four assets at the new digest and displayed the new title. The
[Workboard tests](tests/pin-assets-http.spec.mjs) check GET, HEAD,
identity, gzip, Brotli, conditional responses and cache exclusions.

### Cold dashboard transfer

Use the Flags site and browser dependencies from [Initial dashboard](#initial-dashboard).
From this directory run the following separately.

```sh
node dashboard-transfer.mjs "$ROOT/flags"
SEMAPRAX_FLAGS_ROOT="$ROOT/flags" ./node_modules/.bin/playwright test tests/dashboard-transfer.spec.mjs --workers=1
```

The [HTTP probe](dashboard-transfer.mjs) counts the raw response bodies
before decompression, including the HTML, three fixed JS and CSS assets,
generated schema and any dashboard JSON. It decodes the assets and
compares them byte for byte with the generated files. The [Chromium checks](tests/dashboard-transfer.spec.mjs)
use the same three rows, fresh contexts and the browser's own encoding
offer. They check the exact request inventory, Brotli responses, summary
and navigation. Both modes show two active flags.

| Dashboard | Asset coding | GETs | Body bytes |
| --- | --- | ---: | ---: |
| Client | gzip | 6 | 34,947 |
| Server | gzip | 5 | 35,378 |
| Client | Brotli | 6 | 33,512 |
| Server | Brotli | 5 | 33,943 |

Measured locally for #3656 and #3657 on arm64 macOS and Node.js 24.15.0.
Brotli saved 1,435 bytes in either mode, using [Node's text mode and quality 6](https://nodejs.org/api/zlib.html#brotli-constants).
Server rendering removed the dashboard request and added 431 bytes at
either coding. The smallest response total came from client rendering
with Brotli. This comparison excludes headers, framing and TLS. It
measures neither compression time nor page latency.

### Repeat dashboard transfer

Use the generated Flags and Workboard sites with the browser dependencies
above. Run each command separately from this directory.

```sh
node static-revalidation.mjs "$BOARD"
node dashboard-repeat.mjs "$ROOT/flags"
SEMAPRAX_FLAGS_ROOT="$ROOT/flags" ./node_modules/.bin/playwright test tests/dashboard-repeat.spec.mjs --workers=1
```

With [asset revalidation](../../docs/WEBAPP-PROJECTION-V1.md#revalidate-fixed-assets-on-each-visit)
enabled, the [HTTP probe](dashboard-repeat.mjs) records the first GET
for each resource and repeats it using any returned ETag. Both passes
use the same three rows. The [Workboard probe](static-revalidation.mjs)
checks GET and HEAD with all three encodings, changed content, malformed
conditions, HTTP 412 and 406, and the default disabled mode.

| Dashboard | Coding | GETs per visit | Cold body bytes | Repeat body bytes |
| --- | --- | ---: | ---: | ---: |
| Client | gzip | 6 | 34,947 | 1,891 |
| Server | gzip | 5 | 35,378 | 2,322 |
| Client | Brotli | 6 | 33,512 | 1,891 |
| Server | Brotli | 5 | 33,943 | 2,322 |

Each repeat visit received three 304 responses. The client mode still
transferred 367 bytes of HTML, 1,484 bytes of schema and 40 bytes of
JSON. The server mode sent 838 bytes of HTML and the same schema.
These local measurements for #3664 and #3665 used Node.js 24.15.0 on
arm64 macOS and exclude headers, framing, TLS and request bodies.
They do not measure page latency or server cost.

The [Chromium checks](tests/dashboard-repeat.spec.mjs) collect HTTP
statuses from the network protocol with caching enabled. A second
browser context creates a fourth flag between loads. In both modes
the reload revalidated just the three fixed assets, showed three
active flags instead of two and opened a four-row table.

## Session lifetime

From this directory, point `BOARD` at a generated Workboard application
and run the following separately.

```sh
node password-work.mjs "$BOARD"
node password-change.mjs "$BOARD"
node session-age.mjs "$BOARD"
node session-all.mjs "$BOARD"
node create-ticket.mjs "$BOARD"
node session-life.mjs "$BOARD"
node action-server.mjs "$BOARD"
```

[Password work](password-work.mjs) delays real scrypt callbacks in the
child process. It checks concurrent setup, password replacement, a stale
login, a signed-out writer and sign-in after restart. With two derivations
held, a session read completes and a third derivation is refused before
it starts. The fixture measures no throughput or response-time threshold.

[Password changes](password-change.mjs) covers disabled and enabled servers,
viewer access, session binding, shared attempt limits, revocation and
publication failures. The [Chromium cases](tests/password-change.spec.mjs)
exercise field clearing, a real password change and a lost reply.
The fixture enables [self-service](../../docs/WEBAPP-PROJECTION-V3.md#change-your-password)
for the browser cases.

```sh
SEMAPRAX_WORKBOARD_ROOT="$BOARD" ./node_modules/.bin/playwright test tests/password-change.spec.mjs --workers=1
```

On a local POSIX filesystem with Node 24 and a private temporary directory,
run the following checks separately against the generated Workboard site.

```sh
node shared-store-controls.mjs "$BOARD"
node shared-store.mjs "$BOARD"
node shared-rate.mjs "$BOARD"
```

The first checks private paths, atomic publication, rollback and competing
generations. The second runs two real servers, races creates and guarded
edits, then kills one process immediately after SQLite commits. It checks
the ticket, row, audit and session against a surviving and restarted server.
The third checks concurrent sign-in budgets, expiry, capacity, lock
contention and restart across the same two-process topology.

Generate another Workboard site in `$NEXT` with a new `Archived` case
after `Done` in `Stage`. Run each shared upgrade check separately.

```sh
node shared-cutover.mjs "$BOARD"
node shared-upgrade-inputs.mjs "$BOARD" "$NEXT"
node shared-upgrade.mjs "$BOARD" "$NEXT"
```

These exercise crashes on both sides of commit, input refusals, online
backup, fresh restore, stale plans, old process fencing, ticket and session
invalidation and an authenticated restart.

For the [prototype exporter](../../docs/WEBAPP-PROJECTION-V3.md#export-the-first-shared-sqlite-prototype),
use the original eight Workboard files generated by commit `81134fdf20`
as `$PROTOTYPE` and the new site above. Use trusted local fixtures only.

```sh
node shared-prototype.mjs "$PROTOTYPE" "$NEXT"
```

[Create tickets](create-ticket.mjs) checks simultaneous POSTs, cookie and
entity binding, rollback, mirror failure, restart, expiry and capacity.
The strict case enables [required tickets](../../docs/WEBAPP-PROJECTION-V3.md#require-a-create-ticket)
and checks access decisions, missing headers, replay and unchanged storage.
The Workboard browser case combines this with projection, session and row
checks. The Tickets browser retries after dropping a real 201 reply and
verifies that only one row and one audit event survive.

[Account-wide sign-out](session-all.mjs) checks the active count, exact
session binding, CSRF, account isolation, failed publication, recovery
after a committed mirror failure and restart. Password work also holds
two real sign-ins over one revocation. Only the affected login must fail.
Run the [browser cases](tests/session-all.spec.mjs) with two browser contexts.

```sh
SEMAPRAX_WORKBOARD_ROOT="$BOARD" ./node_modules/.bin/playwright test tests/session-all.spec.mjs --workers=1
```

### Expiry in an open tab

Run [session-age.mjs](session-age.mjs) above to check the generated
server with a controlled clock. The remaining lifetime starts at
28800000 ms, falls across reads and restart, reaches 1 ms and disappears
at the first 401. Setup, login and CSRF replies omit the header.

For the generated browser, use the same Workboard site.

```sh
SEMAPRAX_WORKBOARD_ROOT="$BOARD" ./node_modules/.bin/playwright test \
  'tests/session-deadline.*spec.mjs' tests/history-session.spec.mjs \
  tests/session-tabs.spec.mjs --workers=1
```

The [deadline tests](tests/session-deadline.spec.mjs) shorten the
advertised duration and control Chromium's clock. They cover password
clearing, replacement timers, explicit recovery, focus after sleep,
invalid headers and time spent waiting for discovery. The
[delayed responses](tests/session-deadline-race.spec.mjs) hold a task
read or CSRF response while the deadline passes. A late reply must
neither restore the view nor start another request, including a label
lookup. This is a simulation of elapsed time in a running browser.

### Hidden tabs

With a fresh Workboard projection, run the seven cases together.

```sh
SEMAPRAX_WORKBOARD_ROOT="$BOARD" ./node_modules/.bin/playwright test \
  'tests/session-hide.*spec.mjs' tests/history-session.spec.mjs --workers=1
```

[Hidden views](tests/session-hide.spec.mjs) compare the default with
`--clear-on-hide` on a generated server. They cover setup, sign-in,
drafts, a pending row read, navigation and explicit recovery.
[Pending requests](tests/session-hide-race.spec.mjs) delay session
discovery and a CSRF reply. These cases control visibility events in
Chromium. They do not measure OS suspension or browser event delivery.

### Session notices between tabs

Use a fresh Workboard projection and run this group with one worker.

```sh
SEMAPRAX_WORKBOARD_ROOT="$BOARD" ./node_modules/.bin/playwright test \
  'tests/session-tab.*spec.mjs' tests/history-session.spec.mjs tests/workboard.spec.mjs \
  -g 'pin reads|persisted|session-tab' --workers=1
```

All 11 cases passed on local Chromium with a focused Web generator
linked to a cached compiler core (#3674–#3676).

- [Sign-in and sign-out](tests/session-tabs.spec.mjs) check the exact
  notice payload. A sibling makes no automatic request, then uses GET
  for session review. An invalid password produces no login notice.
- [Pending requests](tests/session-tab-race.spec.mjs) hold a real CSRF
  response and an authorized task read in two tabs. A third signs out.
  Releasing both replies sends no further DELETE and restores no task.
- [Revocations](tests/session-tab-revoke.spec.mjs) cover password change,
  ending all sessions and keeping the current one. A lost logout reply
  and a mirror rename failure after snapshot publication both leave the
  session revoked. Blocking the DELETE before it reaches the server
  leaves the session active. The sibling discards its view in all three
  cases and waits for explicit review.
- The [stale pin regression](tests/workboard.spec.mjs) removes messaging
  in the tab that switches accounts. The server must still reject the
  other tabs' stale reads, exports, actions and sign-out.

The [Workboard history cases](tests/history-session.spec.mjs) dispatch
synthetic `pagehide` and `pageshow` events with `persisted: true`. They
exercise clearing private state, ignoring late results and checking the
session again before showing private data without replaying mutations.
These events cannot establish whether a browser actually admits a page
to its back/forward cache.

```sh
SEMAPRAX_WORKBOARD_ROOT="$BOARD" ./node_modules/.bin/playwright test tests/history-session.spec.mjs --workers=1
```

[Session age](session-age.mjs) supplies a clock only to the fixture child.
A session survives restart one millisecond before its deadline and fails
at the deadline. The fixture checks legacy password preservation, rejected
timestamps and removal on the next publication. [Session lifecycle](session-life.mjs)
checks two users, multiple sign-ins, password rollback on staging failure,
replacement, disable and re-enable, and deletion. [Held actions](action-server.mjs)
verify that a request cannot commit after its session ends during a body read.

## Application source changes

Generate three Workboard applications. One changes the checked action
body and one changes only the title. Run from the repository root with
the browser dependencies installed as above.

```sh
WORK="$(mktemp -d)"
sed 's/points: points + input_amount,/points: points + (input_amount - 1),/' \
  examples/webapp/workboard.spx > "$WORK/previous.spx"
"$SEMAPRAX_BIN" webapp examples/webapp/workboard.spx -o "$WORK/current"
"$SEMAPRAX_BIN" webapp "$WORK/previous.spx" -o "$WORK/previous"
"$SEMAPRAX_BIN" webapp examples/webapp/workboard.spx -o "$WORK/retitled" --title 'New Workboard'
cd platform-tests/webapp-browser-v1
SEMAPRAX_WORKBOARD_ROOT="$WORK/current" SEMAPRAX_OLD_WORKBOARD_ROOT="$WORK/previous" \
SEMAPRAX_RETITLED_WORKBOARD_ROOT="$WORK/retitled" \
  ./node_modules/.bin/playwright test tests/source.spec.mjs --workers=1
```

The [browser case](tests/source.spec.mjs) loads the earlier schema once
against the current server. It also switches the CSRF request to the
other server after a current page has rendered. The browser must stop
and offer a reload, without sending or retrying the pending write.
The retitled build has the same source digest and a different projection
digest. A browser using the stale schema must get the same marked 412
and reload prompt even though its source header matches. See the
[header checks](../../docs/WEBAPP-PROJECTION-V3.md#application-source-changes).

The [Rust fixture](rust-client/verify.sh) uses both source revisions
to send identical action bytes to the same server and checks row and
history preservation after a refusal.

## API reads by destination

With the generated TeamDesk directory and Chromium from the first example, run
`node measure-route-reads.mjs "$OUT_DIR"` from this directory. The script starts
a disposable loopback server and signs in an administrator. The fixture has
one team, customer, project, milestone and sprint, plus 26 tasks. Each
destination opens in a fresh page in the same authenticated context. The
detail check waits for the history actor and verifies the project link.

The following local Chromium runs used byte-identical generated schemas.
Each cell reports successful API GETs and decoded response-body bytes.
The linked JSONL records give the breakdown by endpoint. Counts include the
session and any history request. They exclude setup, static assets and HTTP
headers.

| Destination | [0eeaba49a](evidence/0eeaba49a-route-reads.jsonl) | [907bcb270](evidence/907bcb270-route-reads.jsonl) |
| --- | ---: | ---: |
| Team list | 21 / 7,456 | 2 / 184 |
| Task list | 21 / 7,456 | 6 / 7,183 |
| Task 1 | 22 / 7,818 | 9 / 1,230 |
| Total | 64 / 22,730 | 17 / 8,597 |

Both revisions loaded all 26 tasks for client-side filtering and paging.
The measurement covers transfer volume for this fixture only. It does not
measure elapsed time or server work.

## Dashboard reads

Run `node measure-route-reads.mjs "$OUT_DIR" --dashboard` in this
directory with generated TeamDesk output. This uses the same signed-in
fixture with 26 tasks. It checks all 20 rendered totals and every enum
count, including zeros. The two local Chromium runs used identical
`schema.js` files. The compiler built at `6a21f60c9` emitted the earlier
runtime, verified byte for byte against `f99955076`.

| TeamDesk runtime | Successful API GETs | Decoded response bytes |
| --- | ---: | ---: |
| [f99955076](evidence/f99955076-dashboard.jsonl) | 21 | 7,456 |
| [df960f82c](evidence/df960f82c-dashboard.jsonl) | 2 | 1,485 |

Both counts include session discovery. The new response carries totals
without row bodies. The old task collection alone was 6,570 bytes.
The server still scans stored rows and checks visibility. With a mostly
empty database, including every zero enum count can cost more bytes than
sending empty lists. These figures exclude HTTP headers and static assets
and make no latency claim.

## Form reads

Run `node measure-route-reads.mjs "$OUT_DIR" --forms` on TeamDesk. It
creates the same 26 tasks and verifies four reference selectors and
the title before recording the requests. Both local Chromium runs used
the same measurement script and byte-identical schemas. The earlier
binary was built at `a17828d1d`. Its generated runtime matched
`3036a4a27` byte for byte. Cells show API GETs and decoded response bytes.

| Destination | [3036a4a27 runtime](evidence/3036a4a27-forms.jsonl) | [b803f4701 runtime](evidence/b803f4701-forms.jsonl) |
| --- | ---: | ---: |
| New task | 6 / 7,183 | 5 / 613 |
| Edit task 1 | 6 / 7,183 | 6 / 864 |

The new form skips the 6,570-byte task collection. Editing uses a
251-byte task instead. The project form still needs its key check and
the member form still needs its implicit login check. The browser cases
also cover hidden rows, retry after a failed read, a stale save and an
account switch while a request is pending.

## List pages

Run `node measure-route-reads.mjs "$OUT_DIR" --list` on TeamDesk.
This fixture creates 101 tasks. Chromium checks the first 25 task
titles, detail links, project labels and the five-page count.

| Runtime | API GETs | Task data | Total body bytes |
| --- | ---: | ---: | ---: |
| [633fd1c53](evidence/633fd1c53-list.jsonl) | 3 | 25,549 | 25,918 |
| [8760f40b1](evidence/8760f40b1-list.jsonl) | 3 | 6,347 | 6,716 |

Both used the same TeamDesk schema generated locally at `53471376b`.
First-page decoded API bodies shrank by 74.1% including session and
reference labels. Headers, setup and static files are excluded. This
comparison measures neither latency nor the cost of paging through
every result. Each page, sort and search now needs another request.
Both revisions scanned all parents for the total and retained every
matching row when sorting.

[Window tests](tests/window.spec.mjs) cover global filters and ordering,
late replies, invalid data and links to parents outside the page. Supply
`SEMAPRAX_WORKBOARD_ROOT` and `SEMAPRAX_LINKS_ROOT` for both cases.
The HTTP cases in `pages.mjs` check clamping and exact integers, and
`rollup-server.mjs` checks hidden expenses and non-finite computed values.

### Labels for displayed rows

Generate [lesson.spx](lesson.spx) with the two compilers and run the
[Chromium comparison](measure-window-labels.mjs) from this directory.

```sh
"$BEFORE_BIN" webapp lesson.spx -o "$BEFORE"
"$AFTER_BIN" webapp lesson.spx -o "$AFTER"
node measure-window-labels.mjs "$BEFORE" "$AFTER"
```

The signed-in user can read 1,000 of 1,001 topics. Of the 25 lessons,
24 reference one readable topic and one references the hidden topic.
Only the board displays the reference. Both versions returned the same
lesson rows, rendered 24 working topic links and left the hidden ID
unlinked. The hidden title never appeared in an API response.

| Web sources | API GETs | Session bytes | Window bytes | Separate label bytes | Total bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| 19ba0b715 | 3 | 52 | 1,462 | 30,823 | 32,337 |
| 3964a6b69 | 2 | 52 | 1,530 | 0 | 1,582 |

[Local decoded body counts](evidence/3964a6b69-window-labels.jsonl)
include the switch to the board. The focused macOS generators used
compiler library `53471376b` and produced byte-identical schemas.
The earlier binary came from `9415214b6` with the same Web sources
as `19ba0b715`. Counts exclude headers, static assets and sign-in.
They measure this first page only. Later pages fetch their own labels
even if a previous page used the same target.

### Stored-column window selection

Run `node measure-windows.mjs "$BEFORE" "$AFTER"` with two generated
Workboard directories. The fixture loads the same 10,000 tasks into
both servers in setup mode. Each pair alternates which server goes first.
The driver checks the complete response text on every pair. Times include
the loopback GET and reading the body. Setup and rendering are excluded.

| Order | Page | Body bytes | cd499fb9c median | 9415214b6 median |
| --- | ---: | ---: | ---: | ---: |
| Shuffled points ascending | 1 | 1,895 | 3.654 ms | 0.691 ms |
| Shuffled points ascending | 4 | 1,905 | 3.450 ms | 0.640 ms |
| ID ascending | 1 | 1,835 | 0.462 ms | 0.432 ms |
| ID descending | 1 | 1,957 | 0.484 ms | 0.485 ms |

[Local samples](evidence/9415214b6-windows.json) used four warmup pairs
then twelve measured pairs per query on Apple silicon with Node 24.15.0.
The focused generators used compiler library `53471376b`. The baseline
was generated at `5f9eff7ed` with the same Web sources and Workboard as
`cd499fb9c`. Both projections emitted identical schemas. Treat the ID
timings as similar on this fixture.

The server still scans every row for the total. For stored keys a max-heap
keeps the best prefix, breaking ties by collection order. A strict reverse
run can replace the oldest slot directly until the first tie or reversal.
For page one the selector holds at most 25 candidates, down from 10,000
on these queries. This bounds candidate counts only. The server still holds
the database. Deep pages can retain all matches. Rollups also need per-parent reductions.

`pages.mjs` compares exact HTTP output against a full stable sort after
a reverse run gives way to shuffled IDs above 2⁵³. `rollup-server.mjs`
checks ties across the page boundary with hidden expenses and readable
parent rollups.

### Computed-column window selection

Generate `examples/webapp/repairs.spx` at each revision. From this
directory pass the two output directories to these checks.

```sh
node computed-windows.mjs "$BEFORE" "$AFTER"
node computed-failures.mjs "$AFTER"
node measure-windows.mjs --computed "$BEFORE" "$AFTER"
```

[Complete response checks](computed-windows.mjs) compare both servers
with a stable full sort for 42 windows over 732 repairs. The checks
include exact IDs and keys above 2⁵³, ties, reverse runs, filters,
clamping and technician labels. A [test-only startup hook](computed-failures.mjs)
injects two traps into the Hours left column. It checks failure order and
one key evaluation per matching row plus one per returned row for encoding.

[Local samples](evidence/68db2f725-computed-windows.json) used 10,000
repairs with shuffled estimates and hours spent. The Node 24.15.0
loopback GET includes body consumption and excludes server startup and
browser rendering. Each query had four warmup pairs and twelve timed
pairs in alternating order. All response bodies matched. Both focused
generators used the same cached compiler library on Apple silicon.
The emitted schemas differed only in the projection digest.

| Hours left | Page | Body bytes | 94ba57779 median | 68db2f725 median |
| --- | ---: | ---: | ---: | ---: |
| Ascending | 1 | 3,765 | 7.559 ms | 2.022 ms |
| Ascending | 4 | 3,778 | 6.982 ms | 2.000 ms |
| Descending | 1 | 3,742 | 7.484 ms | 1.973 ms |

On page one the selector retains at most 25 candidates and their keys.
It still scans all readable matches. Computed sorts on entities with
rollups still reduce all children for every matching parent.

### Project windows sorted by expenses

Generate `benchmarks/webapp-tokens-v2/semaprax/teamdesk.spx` at each
revision. From this directory pass the two output directories to the
[paired comparison](measure-rollup-windows.mjs).

```sh
node rollup-server.mjs "$AFTER"
node measure-rollup-windows.mjs "$BEFORE" "$AFTER"
```

[Local samples](evidence/a7c88c157-rollup-windows.json) used 10,000
projects and 10,000 shuffled expenses on Apple silicon with Node 24.15.0.
Both focused generators used the same cached compiler library. Their
schemas differed only in projection digest. Each query ran four warmup
pairs and twelve timed pairs in alternating order. Times include reading
the entire loopback response in setup mode, excluding startup and browser
rendering. Every pair matched byte for byte. An independent stable sort
checked the IDs and totals.

| Expenses | Page | Body bytes | 23da34946 median | a7c88c157 median |
| --- | ---: | ---: | ---: | ---: |
| Ascending | 1 | 5,800 | 28.086 ms | 20.271 ms |
| Ascending | 4 | 5,821 | 28.042 ms | 18.943 ms |
| Descending | 1 | 5,855 | 28.231 ms | 19.383 ms |

Page one retains at most 25 projected candidates and sort keys. The
server still holds all selected parent references and reduction slots.
The separate signed-in viewer test compares twelve complete windows
against individual project reads. It covers hidden expenses, non-finite
totals, ties across pages, filtering and requests past the last page.

## Incoming links

Run `node measure-route-reads.mjs "$OUT_DIR" --links` on TeamDesk.
The fixture puts one task on the first milestone and 25 on the second.
Chromium checks the heading, task name, link destination, outgoing
project label and presence of history before counting decoded API bodies.

| Runtime | API GETs | Task data | Total body bytes |
| --- | ---: | ---: | ---: |
| [53471376b](evidence/53471376b-links.jsonl) | 5 | 6,570 | 7,086 |
| [9a7d36838](evidence/9a7d36838-links.jsonl) | 5 | 86 | 602 |

Both runs used the schema generated by the local `53471376b` compiler.
The second used the runtime files from `9a7d36838` with that same schema.
The incoming link response replaced the task collection, reducing the
total by 91.5% on this fixture. The server still scans the tasks.
These counts exclude headers and static assets. They measure no latency.

The [browser tests](tests/links.spec.mjs) also cover a hidden invoice,
stale navigation, malformed responses and a self-reference with exact IDs.
Run from this directory with the TeamDesk projection and the small
numeric-label fixture.

```sh
LINKS="$(mktemp -d)/links"
"$SEMAPRAX_BIN" webapp links.spx -o "$LINKS"
SEMAPRAX_WEBAPP_ROOT="$OUT_DIR" SEMAPRAX_LINKS_ROOT="$LINKS" \
  ./node_modules/.bin/playwright test tests/links.spec.mjs --workers=1
```

### Limiting related rows

Run `node measure-links.mjs "$LINKS"` on the projection above. The fixture
checks the exact response for 1,000 readable children with IDs above the
safe JavaScript integer range. Run `node rollup-server.mjs "$OUT_DIR"`
on TeamDesk to check that hidden rows stay out of both labels and totals.

| Query | Labels returned | Response body bytes |
| --- | ---: | ---: |
| None | 1,000 | 52,048 |
| `?limit=5` (detail page) | 5 | 321 |
| `?limit=0` | 0 | 62 |
| `?limit=25` | 25 | 1,361 |

Measured locally on Node v24.15.0 with the Web generator and runtime at
`4c1b152f9` and the compiler library built at `3372a43f3`. The detail page
saved 99.38% of the uncompressed incoming link body on this fixture.
Exact totals still require a scan. The limit bounds the number of labels
per field, and individual label sizes can vary. This measures no latency.

### Rust incoming links

The [authenticated Lesson driver](rust-client/labeled.mjs) compares
the same two readable lessons using the original HTTP bodies. The
[consumer](rust-client/src/bin/labeled.rs) uses a read-only Topic module
without a Lesson module to request related labels. The ordinary filtered
window uses the Lesson module. Both requests are bound to the same source.

| Response | Bytes |
| --- | ---: |
| Filtered window with both rows | 171 |
| Both labels and count (`limit=25`) | 117 |
| First label and count | 89 |
| Count only | 62 |

Replay with [the client fixture](rust-client/verify.sh) and the locked
offline dependencies. Locally the focused `labeled` and `teamdesk` binaries
ran on macOS with Node v24.15.0. HTTP headers and latency are excluded.
The label and count responses omit row fields.

Using the [token procedure](#generated-rust-size) with tiktoken 0.12.0,
the read-only Topic client grew from 6,080 to 6,706 o200k_base tokens.
The full TeamDesk client grew from 18,155 to 19,060. The Lesson-only
client stayed byte-identical at 9,449 tokens. The baseline CLI built at
`36a40f168`. The generator at `8e09a2883` reused that compiler library.

## Display label reads

Run the two measurements above for forms and destinations with the
same TeamDesk seed. The form check compares each selector's display
text and option ID. The edit check also compares the selected values.
Each local Chromium cell below counts successful API GETs and decoded
response-body bytes. The baseline uses the binary from `32b55c77d`
with its runtime checked against `17eba18be`. Both runs used the same
measurement script and byte-identical application schemas.

| Destination | [17eba18be](evidence/17eba18be-labels.jsonl) | [4a476ec33](evidence/4a476ec33-labels.jsonl) |
| --- | ---: | ---: |
| New task | 5 / 613 | 2 / 369 |
| Edit task 1 | 6 / 864 | 3 / 620 |
| Team list | 2 / 184 | 2 / 184 |
| Task list | 6 / 7,183 | 3 / 6,939 |
| Task 1 | 9 / 1,230 | 6 / 986 |

On each task route, the four reference collections used 504 bytes.
One [label response](../../docs/WEBAPP-PROJECTION-V3.md#display-labels)
used 260. Those revisions scanned all requested targets and downloaded
all 26 tasks on the task list. This comparison excludes headers and
establishes no latency improvement.

Run the [large form case](tests/label-batches.spec.mjs) from this
directory with `SEMAPRAX_BIN` set to the absolute path of the compiler.
It projects 80 reference fields and checks that a malformed second
batch leaves the form empty. A retry must restore all 80 selectors
in order with no missing or repeated targets.

```sh
SEMAPRAX_BIN="$SEMAPRAX_BIN" ./node_modules/.bin/playwright test tests/label-batches.spec.mjs --workers=1
```

## Incremental collection reads

Run `node pages.mjs "$WORKBOARD"` on a generated Workboard. The fixture
loads 101 rows in descending ID order above JavaScript's safe integer
range. It checks every returned ID using the exact server spelling,
including a continuation cursor. It also checks malformed parameters,
Unicode search, enum filters, session refusal and rejected writes.
At `b803f4701`, the complete JSON response was 8,488 bytes. Its first
25 records in ascending ID order plus the page envelope took 2,133
bytes. These are different response sizes for different row counts.
A consumer that needs every row should account for all pages and
HTTP overhead. For browser ordering and totals, see [list pages](#list-pages).

## Project rollups

From this directory, supply a generated TeamDesk directory. The server check
starts an ephemeral loopback server and compares JSON lists byte for byte
with individual rows. It checks CSV and search results before and after an
expense update. A viewer who cannot read the expense still sees its amount
in the parent total, per the [v2 all-child rule](../../docs/WEBAPP-PROJECTION-V2.md#runtime-behavior).

```sh
node rollup-server.mjs "$OUT_DIR"
node measure-rollups.mjs "$OUT_DIR" "$ORIGINAL_DIR"
```

Generate `ORIGINAL_DIR` with the earlier compiler for a comparison across
revisions. Omit it to use the current build's single-row implementation
as the oracle. The measurement requires byte-identical schemas. It uses
the generated runtime in memory with 64 selected projects, 4,096 tasks
and 512 expenses. A counted run tracks child rows visited while computing
three task aggregates and one expense aggregate. Each timed run then uses
ordinary Map iterators and includes JSON encoding. The script alternates
the order, warms up three pairs, records seven pairs and checks every
result against the original JSON bytes.

| Local macOS arm64, Node 24.15.0 | Original 1b59e823a | Batched f9e03519a |
| --- | ---: | ---: |
| Task visits | 786,432 | 4,096 |
| Expense visits | 32,768 | 512 |
| Median time | 8.380 ms | 1.405 ms |
| Output | 14,479 bytes | 14,479 bytes |

See the [recorded samples](evidence/f9e03519a-rollups.json). The timing
excludes HTTP, permission checks, parent filtering, storage and browser
work. Other data distributions and machines can give different timings.

## Stored reference filters

Run `node rollup-server.mjs "$OUT_DIR"` on the generated TeamDesk app.
At `54a5aca63`, project 27 had two expenses. The administrator could
read both in successive cursor pages. A restricted agent could read
just one of them.

| Request by the same agent | Rows | JSON bytes |
| --- | ---: | ---: |
| `/api/expense` | 27 | 3,015 |
| `/api/expense?filter.project_id=27` | 1 | 113 |

Selecting the project reduced the uncompressed body by 96.3% in this
fixture. The check compares the result with filtering the readable list
locally. It also checks CSV, paging, sorted labels, multiple references
and invalid IDs. The server still scans rows. The comparison excludes
headers and says nothing about latency. The previous server at
`072cc1205` returned HTTP 400 for the filtered cursor request.

For the generated browser, run
`SEMAPRAX_WEBAPP_ROOT="$OUT_DIR" ./node_modules/.bin/playwright test tests/links.spec.mjs -g 'stored reference filters' --workers=1`.
The check opens a customer's contacts, inspects the requests, downloads
a filtered CSV and verifies that invalid IDs disable export. The browser
and Rust client checks used the compiler built at `3372a43f3`.

## Stored boolean filters

Run `node rollup-server.mjs "$OUT_DIR"` on the generated TeamDesk app.
At `f5902db59`, the same administrator received these uncompressed
JSON bodies for a collection of 28 invoices.

| Request | Rows | UTF-8 bytes |
| --- | ---: | ---: |
| `/api/invoice` | 28 | 2,623 |
| `/api/invoice?filter.paid=true` | 2 | 185 |
| `/api/invoice?filter.paid=false` | 26 | 2,439 |

The check compared both selections with filtering the original rows,
including CSV, cursors, sorted windows and label groups. A restricted
viewer saw no invoices and no customer labels. A separate member query
combined text, role and active status. The byte counts exclude headers
and depend on the matching rows. The focused generator linked compiler
library `53471376b`.

With the Flags projection above, run
`SEMAPRAX_FLAGS_ROOT="$FLAGS" ./node_modules/.bin/playwright test tests/flags.spec.mjs --workers=1`.
The browser checks both values and clearing the filter against the
displayed rows, actual request URLs and downloaded CSV bytes.

## Filtered CSV exports

Generate the [edge fixture](rust-client/edge.spx) from the repository root.
Use the same TeamDesk output and Chromium installation as above.

```sh
EDGE="$(mktemp -d)/edge"
"$SEMAPRAX_BIN" webapp platform-tests/webapp-browser-v1/rust-client/edge.spx -o "$EDGE"
cd platform-tests/webapp-browser-v1
SEMAPRAX_WEBAPP_ROOT="$OUT_DIR" SEMAPRAX_EDGE_ROOT="$EDGE" \
  ./node_modules/.bin/playwright test export.spec.mjs --workers=1
```

The test seeds three rows, filters fields named `q` and `format` and
compares a browser download with the exact CSV for the one matching row.
It also checks the unfiltered CSV, JSON IDs and refusals for ambiguous
or malformed filters. The Rust client fixture checks both formats through
a restricted viewer's session, including UTF-8 search, quoted text and a
leading spreadsheet formula character.

## Rust client

From the repository root, use a built compiler, Node.js 22+ and a Rust
installation with the [locked dependencies](rust-client/Cargo.lock) cached.

```sh
SEMAPRAX_BIN=/absolute/path/to/semaprax platform-tests/webapp-browser-v1/rust-client/verify.sh
```

The script generates Workboard, TeamDesk and a scalar and identifier
fixture under `TMPDIR`. It compares each JSON contract with the generated
application schema. It also generates selected Lesson and Node clients
and builds the consumers offline in one private target directory. The [Workboard driver](rust-client/workboard.mjs)
provides the loopback transport. Only the driver handles passwords, session
cookies and CSRF tokens. The Rust client sends method, relative path,
JSON bytes, a source precondition and any projection and row preconditions
over pipes. The task-only reader and writer opt into `--pin-projection`.
The driver compares both with the full Workboard schema. A second writer
uses identical source and a different title. Its GET and guarded PUT
must return marked 412s. The driver checks the unchanged row and history
before a matching writer submits the same edit with the same row guard.
Exactly one update must appear in history. The driver validates the complete header list and route before
forwarding the values. The same [Rust callback](../../docs/WEBAPP-CLIENT-V1.md#use-one-rust-transport)
handles reads, actions and guarded edits. A marked 412 reports a deployment
change. An unmarked 412 preserves the ordinary HTTP error. The test checks exact integers above 2⁵³, actions, CRUD and unchanged
history after denied requests. A restricted viewer requests a sorted
[window](../../docs/WEBAPP-CLIENT-V1.md#read-a-sorted-window-from-rust)
with the largest allowed page number. Only two of four tasks are
readable. The server clamps the response to page 1 and returns both
in descending points order. The viewer also follows a page cursor
after deleting the previous row. Higher hidden IDs cannot induce a
continuation.

Two Workboard readers start from the same authorized detail response
values. One replacement succeeds. The other reader's stale PUT and
DELETE both return 412 with unchanged row and history. A viewer with a
valid digest gets 403 on replacement. A hidden row returns 404 without
the digest. A fresh guarded deletion succeeds. TeamDesk compiles both
the full and task-only modules. It checks synchronous and asynchronous
callbacks in memory, including borrowed bytes across a suspension,
source and row errors, and cancellation before and after dispatch.
The scalar fixture builds a draft with
escaped names, an integer above 2⁵³, Unicode, a float and an enum.
No browser installation is needed.

### Session management from Rust

The [session driver](rust-client/sessions.mjs) provides the HTTP transport
for the [Rust consumer](rust-client/src/bin/session_client.rs). Use
[`--sessions`](../../docs/WEBAPP-CLIENT-V1.md#manage-sessions-from-rust)
to generate discovery, session review and deadline checks. Writers can
[sign in](../../docs/WEBAPP-CLIENT-V1.md#sign-in-and-confirm-the-account), sign out
the current session, end other sessions, end all sessions or request
[password changes](../../docs/WEBAPP-CLIENT-V1.md#change-a-password-from-rust).
Password changes require `--self-service-password` on the server. Keep
both passwords out of transport logs and never retry the POST automatically.
The driver keeps cookies and supplies CSRF protection. Forward the
generated source, optional projection and session headers exactly once.

Run just these two generated clients and their authenticated server
from the repository root with an absolute compiler path.

```sh
SEMAPRAX_BIN=/absolute/path/to/semaprax sh platform-tests/webapp-browser-v1/rust-client/verify.sh --sessions-only
```

The writer obtains a token with `client::csrf()` and signs in through a
generated POST. The reader discovers the
same account asynchronously with the returned cookie. The driver checks
both deployment pins on both requests and independently compares the
session pin. The [identity controls](rust-client/src/bin/session_client/binding/discovery.rs)
reject setup, duplicate IDs and login names, the wrong account, a
mismatched sign-in response and malformed binding fields.

For a new task, the Rust writer calls `prepare_create()` once. The
driver forwards the source, projection, entity and session headers in
order. It retains the seed cookie and passes the token body and ticket
header to Rust. A synchronous create and an asynchronous duplicate use
the same ticket and token. The [token controls](rust-client/src/bin/session_client/binding/tokens.rs)
also cover malformed replies and a changed deployment.

The [binding checks](rust-client/src/bin/session_client/binding.rs)
exercise both generated profiles with duplicate, missing and malformed
headers, a conflicting pin and elapsed times just before, at and after
expiry. They also check the writer's exact committed 503 decoder with
synthetic responses. The live driver passes both headers from one
signed-in response over a private pipe. Pinned sign-out rejects a stale
pin and a missing CSRF token before returning 204 with no replacement
cookie. A second login stays active.

The current [session caller](rust-client/src/bin/session_client.rs)
uses `with_session` to bind a generated read to a running Workboard
server. A stale pin gets 401 and the current pin reads the task. Local
transport checks also verify exact header order on a snapshot and an
asynchronous guarded write. Repeating the same pin keeps one header.
A conflicting or malformed pin stops the transport before network I/O.

At `e99c4c48b` both task-only clients compiled offline. A stale binding
failed on GET and DELETE. A missing CSRF token prevented revocation.
Both clients saw two active sessions and the authorized DELETE ended
both. The consumer also tested malformed responses and a simulated
committed 503. The Web command and generator ran in a focused harness
against a cached compiler core after the memory guard stopped two
compiler builds. No full compiler build passed for this revision.

The same harness at `e99c4c48b` produced these unpinned full Workboard outputs with
`--sessions`. Token counts use tiktoken 0.12.0 and `encode_ordinary`
on complete stdout, including the final newline.

| Mode | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| `--rust-api` | 2,034 | 556 | 561 |
| `--rust-client` | 36,998 | 9,817 | 9,825 |
| `--rust-api --read-only` | 1,370 | 388 | 391 |
| `--rust-client --read-only` | 27,565 | 7,346 | 7,341 |

Omitting `--sessions` reproduced the previous Workboard output bytes
in all four modes. The API report lists names and signatures for
inspection. Only the client output is compilable Rust.

### Page labels from Rust

The [read-only consumer](rust-client/src/bin/reader.rs) uses offline
responses for a selected TeamDesk task window and the full Workboard
client. It checks GET requests, the source header, display labels,
typed filters and asynchronous reads without sending network traffic.

The [Lesson driver](rust-client/labeled.mjs) starts the generated server
with a readable lesson pointing at a hidden topic and two lessons sharing
a visible topic. It checks the Rust request path and source precondition,
adds the session cookie and passes the unmodified response to the
[consumer](rust-client/src/bin/labeled.rs). The two topic IDs differ by
one above JavaScript's safe integer range. The consumer requests each
ID separately and checks the exact lesson IDs. For the hidden topic,
the lesson remains readable and the label stays absent. It also checks a
synthetic Node self-link and rejects a rounded numeric label. The
[TeamDesk cases](rust-client/src/bin/teamdesk.rs) exercise both full
and task-only clients against the same valid and malformed windows.

### Guarded Rust actions

The [authenticated Rust client](rust-client/src/main.rs) binds a four-point
increase to a task snapshot. The viewer receives 403 before row comparison.
The stale reader receives 412. A fresh request moves the estimate from 3 to
7 and adds exactly one update to history. The [driver](rust-client/workboard.mjs)
checks both headers, source drift, missing and malformed digests and the
unchanged row and history for each refusal.

The [action server probe](action-server.mjs) holds two POST bodies while
another writer replaces the row. The guarded action gets 412 with unchanged
persistent state. The ordinary action adds two to the latest estimate.
Run `node platform-tests/webapp-browser-v1/action-server.mjs "$OUT_DIR"`
against a freshly generated Workboard app.

On the same Workboard source, the local server from `64dfa457d` returned
404 for a guarded zero-input action. The server from `19b6af9ee` returned
200 once and 412 for the stale replay. Both used the same source digest.
The generated Rust module grew from 33,583 to 33,775 bytes, from 8,972
to 9,005 o200k_base tokens and from 8,976 to 9,008 cl100k_base tokens.
The generator harness used the `53471376b` compiler library and the
[measurement procedure below](#generated-rust-size).

### Rust page decoding limits

The [page probe](rust-client/src/bin/page_bounds.rs) checks that a cursor
page stops before the first row beyond its requested limit and a window
stops before row 26. It needs the generated Workboard `src/web.rs` and
the existing locked dependencies. Run from the repository root with
`SEMAPRAX_BIN` set to the compiler and `TMPDIR` on the scratch volume.

```sh
here=platform-tests/webapp-browser-v1/rust-client
out=$(mktemp -d "$TMPDIR/page-bounds.XXXXXXXX")
cp "$here/Cargo.toml" "$here/Cargo.lock" "$out/"
cp -R "$here/src" "$out/src"
"$SEMAPRAX_BIN" webapp examples/webapp/workboard.spx --rust-client >"$out/src/web.rs"
(cd "$out" && CARGO_TARGET_DIR="$out/target" cargo run --locked --offline --bin page_bounds --jobs 1)
```

The probe counts decoded rows. The caller owns the already buffered
response and must still limit bytes and individual row sizes.

In the local #3488 comparison, both clients used the same Workboard
source and locked dependencies. Each oversized response contained 4,096
rows. Both decoders rejected it. The probe counted calls to the test
row's ID deserializer.

| Request | Rows decoded at `44786261f` | With the limit enforced during decoding |
| --- | ---: | ---: |
| Cursor limit 1 | 4,096 | 1 |
| Cursor limit 100 | 4,096 | 100 |
| Window | 26 | 25 |

### Generated Rust size

Sharing the GET builder and JSON decoding code in #3489 recovered the
source size added by #3488. The same probe still stopped at 1, 100 and
25 rows on oversized replies. The authenticated [Workboard client](rust-client/src/pages.rs)
also checks method, path, status, absent body and source header on all
seven read routes and rejects HTTP 201 on each.

| Workboard generator | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| `44786261f` before the cap | 33,798 | 8,980 | 8,980 |
| `fa4c2b3ef` bounded decoding | 35,026 | 9,322 | 9,325 |
| `64dfa457d` shared requests | 33,583 | 8,972 | 8,976 |

For each revision the local Web generator harness used the `53471376b`
compiler library and the same Workboard source. Count all of the generated
`web.rs` above, including the final newline, with tiktoken 0.12.0.

```sh
python3 - "$out/src/web.rs" <<'PYTHON'
import pathlib, sys, tiktoken

data = pathlib.Path(sys.argv[1]).read_bytes()
print(len(data))
for name in ("o200k_base", "cl100k_base"):
    print(name, len(tiktoken.get_encoding(name).encode_ordinary(data.decode("utf-8"))))
PYTHON
```

## Rust request buffer

The [capacity probe](measure-body-buffer.rs) compares the original
`serde_json::to_vec` call at `e44224327` with the generated client's
writer at `c3a562fca` on identical single-field inputs. Both vectors
only grow, so their final capacities give the largest capacity in bytes.
All three requests exceed the limit. The probe also checks rejection
through the action builder.

| Label | Input bytes | JSON bytes | Previous capacity | Bounded capacity |
| --- | ---: | ---: | ---: | ---: |
| Plain ASCII | 4,194,304 | 4,194,316 | 8,388,628 | 128 |
| NUL characters | 1,048,576 | 6,291,468 | 8,388,608 | 1,048,576 |
| Two runs separated by LF | 1,400,001 | 1,400,014 | 1,400,020 | 1,048,576 |

The plain label arrives as one large chunk. The writer discards it after
buffering only the prefix. Escaped text arrives in small chunks. The
writer requests at most 1 MiB of vector capacity. Allocator overhead,
transient reallocations, input storage and process memory are outside
this measurement. Serialization continues to validate the input.

Run from the repository root with the locked Rust dependencies cached
and `TMPDIR` set to the scratch volume.

```sh
here=platform-tests/webapp-browser-v1
out=$(mktemp -d "$TMPDIR/body-buffer.XXXXXXXX")
mkdir "$out/src"
cp "$here/rust-client/Cargo.toml" "$here/rust-client/Cargo.lock" "$out/"
cp "$here/measure-body-buffer.rs" "$out/src/main.rs"
cp src/webapp/rust_client_support.rs.in "$out/src/"
CARGO_TARGET_DIR="$out/target" cargo run --offline --locked --jobs 1 --manifest-path "$out/Cargo.toml"
```

The [edge client](rust-client/src/bin/edge.rs) checks the exact byte
boundary, one extra byte and invalid float precedence for plain and
guarded writes. The shared writer adds 915 source bytes, 213 o200k_base
tokens and 211 cl100k_base tokens per generated module on Workboard,
TeamDesk, task-only TeamDesk and the edge fixture. Both renderers used
the same checked inputs with the local `53471376b` compiler library and
`tiktoken` 0.12.0 `encode_ordinary`.

## Tickets form controls

After installing Chromium and the pinned dependency above, run from the
repository root to check labels, help, validation and multiline edits.

```sh
export SEMAPRAX_TICKETS_ROOT="$(mktemp -d)/tickets"
"$SEMAPRAX_BIN" webapp examples/webapp/tickets.spx -o "$SEMAPRAX_TICKETS_ROOT"
(cd platform-tests/webapp-browser-v1 && npx playwright test tests/controls.spec.mjs)
```

## Stop and restart under load

With the generated Tickets directory above, run this check from the
repository root. It uses disposable loopback servers and includes a
ten-second wait for a deliberately stalled request.

```sh
node platform-tests/webapp-browser-v1/drain.mjs "$SEMAPRAX_TICKETS_ROOT"
```

The check pauses a create request after the server accepts its headers.
It requests shutdown, checks that a second writer cannot start, finishes
the request and pipelines a second create. After restart it checks the
saved rows and audit count. It also checks idle shutdown and forced timeout.
See [operator guidance](../../docs/WEBAPP-PROJECTION-V3.md#stop-and-restart)
before retrying a request with an unknown outcome.

## Reapply edits after a stale save

From the repository root with the pinned Playwright dependency and
Chromium installed, generate both apps and run the focused replay.

```sh
WORK="$(mktemp -d)"
"$SEMAPRAX_BIN" webapp examples/webapp/workboard.spx -o "$WORK/board"
"$SEMAPRAX_BIN" webapp examples/webapp/tickets.spx -o "$WORK/tickets"
cd platform-tests/webapp-browser-v1
SEMAPRAX_WORKBOARD_ROOT="$WORK/board" SEMAPRAX_TICKETS_ROOT="$WORK/tickets" \
  ./node_modules/.bin/playwright test tests/workboard.spec.mjs tests/reapply.spec.mjs \
  --workers=1 -g reapply
```

After **Compare changes**, **Reapply my edits** must send no request.
Check that unresolved conflicts preserve the draft and original guard.
Each conflicting field must offer **Keep mine** and **Use latest** with
no default. Editing that field or comparing again must clear its choice.
After explicit choices and another **Reapply my edits**, **Save** must
use the [reviewed row's guard](../../docs/WEBAPP-PROJECTION-V1.md#output)
so a further edit can still trigger 412 without adding history.

## Review a write after an interrupted request

Generate Tickets and Workboard with the compiler under test. From the
repository root with the browser dependencies installed, run

```sh
WORK="$(mktemp -d)"
"$SEMAPRAX_BIN" webapp examples/webapp/tickets.spx -o "$WORK/tickets"
"$SEMAPRAX_BIN" webapp examples/webapp/workboard.spx -o "$WORK/board"
cd platform-tests/webapp-browser-v1
SEMAPRAX_TICKETS_ROOT="$WORK/tickets" SEMAPRAX_WORKBOARD_ROOT="$WORK/board" \
  ./node_modules/.bin/playwright test tests/recovery.spec.mjs tests/workboard.spec.mjs \
  --workers=1 -g 'Tickets |review a committed task action|locks a saving draft'
```

The [Tickets cases](tests/recovery.spec.mjs) interrupt a CSRF request,
lose a real create response, and inject a mirror rename failure in a
test-only Node child after publishing the authoritative snapshot.
They check the stored rows, audit entries, disabled controls and draft
recovery. [Workboard](tests/workboard.spec.mjs) holds two PUT responses.
One simulates a field error to check focus after unlocking. The second
confirms an actual save after Cancel and verifies that the late response
leaves a new draft untouched. A separate Workboard case
replaces a real action response with the committed 503 envelope and
checks the read-only review and rejection of a string-valued marker.

## Recover an interrupted sign-in

From `platform-tests/webapp-browser-v1`, set `SEMAPRAX_WORKBOARD_ROOT` to
the generated Workboard directory and run
`./node_modules/.bin/playwright test tests/signin.spec.mjs --workers=1`.
The [sign-in replay](tests/signin.spec.mjs) interrupts CSRF discovery,
checks a normal rejection, aborts a login before delivery and fails body
consumption after a real session cookie arrives. It counts every POST and
checks the account shown after read-only session discovery.

## Browser request deadlines

From the repository root with the pinned Playwright dependency and
Chromium installed, generate Tickets and run the focused replay.

```sh
WORK="$(mktemp -d)"
"$SEMAPRAX_BIN" webapp examples/webapp/tickets.spx -o "$WORK/tickets"
cd platform-tests/webapp-browser-v1
SEMAPRAX_TICKETS_ROOT="$WORK/tickets" ./node_modules/.bin/playwright test \
  tests/deadline.spec.mjs tests/recovery.spec.mjs --workers=1 -g deadline
```

The [browser deadline](../../docs/WEBAPP-PROJECTION-V3.md#browser-request-deadlines)
applies separately to each fetch through body consumption. Recovery
must distinguish a stalled CSRF check from a write already sent.

## Web string lengths

The [AILANG suffix discussion](https://github.com/sunholo-data/ailang/pull/3086)
and [Bend byte-range work](https://github.com/bendlang/bend/pull/2407)
prompted a check for repeated text copying. These measurements compare
two SEMAPRAX length implementations on the same strings. They do not
measure substring extraction, other languages or application throughput.

Run from the repository root with `BOARD` set to the absolute path of a
generated Workboard site. For the last step use the pinned Playwright
dependencies with Chromium installed.

```sh
node platform-tests/webapp-browser-v1/text-length.mjs "$BOARD"
node platform-tests/webapp-browser-v1/measure-text-length.mjs "$BOARD"
cd platform-tests/webapp-browser-v1
SEMAPRAX_WORKBOARD_ROOT="$BOARD" ./node_modules/.bin/playwright test tests/text-length.spec.mjs --workers=1
```

At `e99c4c48b`, a Workboard generated by the [focused Web harness](#session-management-from-rust)
matched all 1,691 Node cases and the served Chromium check. UTF-8 byte
counts agree with TextEncoder, including replacement of isolated
surrogates. Character counts agree with string iteration. A surrogate
pair counts once. Combining marks count separately.

Median nanoseconds per call on macOS arm64 with Node 24.15.0 follow.
The [raw samples](evidence/e99c4c48b-text-length.json) include checksums,
the runtime digest, iteration counts and the baseline from `659d56658`.

| Input | UTF-16 units | Bytes before | Bytes after | Characters before | Characters after |
| --- | ---: | ---: | ---: | ---: | ---: |
| ASCII | 32 | 222 | 41 | 439 | 23 |
| Mixed | 32 | 298 | 103 | 422 | 79 |
| ASCII | 4,096 | 4,041 | 2,276 | 55,118 | 22 |
| Mixed | 4,096 | 13,450 | 11,014 | 46,524 | 6,078 |
| ASCII | 262,144 | 246,823 | 150,469 | 3,572,823 | 292 |
| Mixed | 262,144 | 823,302 | 704,021 | 3,043,292 | 403,052 |

Two warmup pairs precede eight alternating sample pairs. Timings
include pool lookup and checksum work. The character fast path checks
for high surrogates and can use the stored string length when none
occur. Its ASCII timings depend strongly on engine string representation.
Large cases have just two calls per sample. Treat very short timings as
noisy. Browser correctness was checked separately from Node timings.

## Ordered string expressions

The browser and server use the same runtime for SEMAPRAX string
expressions. Run these checks with a generated Workboard directory or
set `BOARD=src/webapp/runtime` to use the exact bytes embedded by the
generator. Run from the repository root with Node.js 22.7 or later.

```sh
node platform-tests/webapp-browser-v1/text-order.mjs "$BOARD"
node platform-tests/webapp-browser-v1/measure-text-order.mjs "$BOARD"
```

At revision `4a17e0ec9`, the shared runtime matched all 5,252 byte-order
comparisons with zero calls to `TextEncoder.encode` during comparison.
The cases include supplementary scalars, lone surrogates, ties, prefixes
and embedded NUL. The [AILANG substring change](https://github.com/sunholo-data/ailang/pull/3070)
prompted this review of repeated text operations. The measurements below
compare two SEMAPRAX implementations of ordered expressions. AILANG's
substring operation performs different work.

Median nanoseconds per comparison on macOS arm64, Node.js 24.15.0,
using the checked-in runtime and the comparator from `4f924f4c7` follow.

| Input | Bytes per string | Difference | Previous | Current |
| --- | ---: | --- | ---: | ---: |
| ASCII | 32 | interior | 565 | 35 |
| Mixed | 32 | interior | 669 | 32 |
| ASCII | 4,096 | first scalar | 10,458 | 16 |
| Mixed | 4,096 | first scalar | 13,954 | 11 |
| ASCII | 4,096 | last scalar | 15,159 | 10,297 |
| Mixed | 4,096 | final fragment | 17,275 | 8,898 |

The benchmark cycles through 32 prebuilt pairs, alternating implementation
order over two warmups and eight timed samples. Each sample checks a
running checksum over 8,192 short or 2,048 long comparisons. The early
difference cases avoid scanning the remaining input. Late differences
still require a scan. These timings include the checksum loop and exclude
string construction, page sorting, HTTP and rendering.

### Fixed browser asset transfer

Run `node platform-tests/webapp-browser-v1/static-gzip.mjs "$BOARD"` with
a generated Workboard directory. The script starts a private copy, checks
raw GET and HEAD responses and compares every decoded byte with the file.
It also tests replacement under the same name, the compression size limit,
and uncompressed HTML, schema, API and error responses.

On arm64 macOS with Node.js 24.15.0 and the Web projection at
`b57ed35de`, the three response bodies for `app.js`, `runtime.js` and
`style.css` totaled 91,084 bytes with identity and 28,535 with gzip.
The 62,549-byte saving excludes headers, the other files, TLS and API calls.
This measures transfer size only. Compression size can vary by runtime.

### Browser search timing

With `SEMAPRAX_WORKBOARD_ROOT` pointing to generated Workboard, run
`./node_modules/.bin/playwright test tests/search.spec.mjs tests/search-composition.spec.mjs --workers=1`
in this directory. The tests pause the Chromium page clock. Six keystrokes
for `Task 1` spaced 30 ms apart produced one window GET at 200 ms after
the last edit. An unfinished input method composition produced no window
GET, including after an enum change. Committing `東京` produced one.
These counts exclude initial page loads.

After the search change at `fe73e0d87`, the fixed browser asset check
above measured 92,386 identity bytes and 28,925 gzip bytes on the same
host and Node.js version.

## Signed word operations

From this directory, use the generated schema for both the arithmetic
oracle and the live HTTP and Chromium checks. The oracle reconstructs bits
with division and remainders and handles signed shifts with floor division.

```sh
WORDS="$(mktemp -d)/words"
"$SEMAPRAX_BIN" webapp words.spx -o "$WORDS"
node word-operations.mjs "$WORDS"
SEMAPRAX_WORDS_ROOT="$WORDS" ./node_modules/.bin/playwright test tests/words.spec.mjs --workers=1
```

## Mobile integer compatibility

Generate the [tracker](../../examples/request-web/README.md#run-the-full-stack-tracker)
first. From this directory, point `TRACKER` at its verified site.

```sh
node json-compat.mjs "$TRACKER"
SEMAPRAX_TRACKER_ROOT="$TRACKER" ./node_modules/.bin/playwright test tests/mobile-integers.spec.mjs --workers=1
```

The Node check compares exact numbers, references, quoted values and
malformed syntax with and without reviver source context. The Chromium
test masks that feature in a 390 by 844 touch viewport. It checks the
largest ticket through actions, reload and a title edit. This simulates
a browser capability gap. Safari and Android WebView require separate runs.
