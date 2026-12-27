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

For the typed-view case, also generate the second application from the
repository root and supply both output directories to the same serial run.

```sh
WORKBOARD="$(mktemp -d)/workboard"
"$SEMAPRAX_BIN" webapp examples/webapp/workboard.spx -o "$WORKBOARD"
cd platform-tests/webapp-browser-v1
SEMAPRAX_WEBAPP_ROOT="$OUT_DIR" SEMAPRAX_WORKBOARD_ROOT="$WORKBOARD" npm test
```

This case uses a separate database. It checks coordinated workflow changes,
presentation traps, exact numeric values and exclusion of view fields from
the snapshot and CSV. Its two very large row IDs come from an intercepted
read. All writes and the permissions governing them use the generated server.
