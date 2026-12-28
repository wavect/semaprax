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
SEMAPRAX_WEBAPP_ROOT="$OUT_DIR" SEMAPRAX_WORKBOARD_ROOT="$WORKBOARD" \
  SEMAPRAX_FLAGS_ROOT="$FLAGS" npm test
```

Workboard uses a separate database. It checks coordinated workflow changes,
presentation traps, exact numeric values and exclusion of view fields from
the snapshot and CSV. Its two very large row IDs come from an intercepted
read. All writes and the permissions governing them use the generated server.
The edit tests preserve stored CR, CRLF and LF through a points change,
then deliberately edit the title. Two tabs exercise conflicting updates
across adjacent integers above the safe JavaScript range, stale deletes,
malformed preconditions, unchanged history and retries after a reload.
With only the Workboard projection, run the focused cases from this directory.

```sh
SEMAPRAX_WORKBOARD_ROOT="$WORKBOARD" ./node_modules/.bin/playwright test workboard.spec.mjs --workers=1
```

The standalone action check runs directly against the generated server.
The browser also activates the generated actions and checks a dashboard
before and after a workflow transition, an overflowing sum and a switch
to a reader with limited visibility. Flags isolates Boolean counts and
checks that HTML-like strings stay plain text.
