# Webapp live updates v1

Audience: web application authors and operators.

A generated web application can show changes committed in another session
without a reload. Two people must opt in: the author declares a feed for an
entity, and the operator starts the server with `--live-updates`.

Status: implemented for the generated Node.js server and browser UI. The
focused gate covers the projection, the stream bounds and the HTTP server with
two sessions and two tenants. A separate opt-in script drives the UI in two
browsers. It is not part of any default gate.

## Declare a feed

```text
record TaskLive {
    events: i64,
}

fn task_live() -> TaskLive
{
    TaskLive { events: 256 }
}
```

`events` is a literal from 1 to 1024. It sets how many recent changes the
server keeps for reconnecting readers. Any other shape is `SPX-WA102`.
Entities without a declaration never enter a stream.

```sh
node app/server.mjs --live-updates --data ./data
```

The flag is a usage error for an application without a feed, and with
`--shared-sqlite`.

## In the browser

Dashboards, lists and detail pages reread themselves when a declared entity
changes. Filters, sorting and the page number stay. A form or a partly filled
action is never replaced. It shows a notice with a button to load the latest
data instead, and the usual row check still protects the save.

The header shows the connection state and a **Pause** button. Pausing closes
the connection and lasts until the page is reloaded or resumed. A hidden tab
also disconnects, then continues from its last position when shown.

## The stream

`GET /api/~live` returns `text/event-stream`. Declare an `<entity>_account`
function or the compiler refuses the feed with `SPX-WA102`. Setup access
cannot subscribe. The signed-in reader must supply
`X-Semaprax-Session` in addition to the cookie, so the browser's `EventSource`
cannot open it. The generated client uses `fetch`.

| Event | Data | Meaning |
|---|---|---|
| `ready` | `{}` | The position was accepted |
| `change` | `entity`, `id`, `row` | The row's current state, or `null` if it is gone or no longer readable |
| `reset` | `{}` | Read the data again. The stream then ends |

`row` has the same JSON as an ordinary read, with exact 64-bit integers.

To miss nothing, take `X-Semaprax-Live` from the first API read and send it as
`Last-Event-ID`. After a disconnect send the last event `id`. Without that
header the stream starts at the present.

Events carry state, not operations. Several writes to one row can arrive as one
event, and a row can repeat after a reconnect. Replacing the row by `id` is
always correct. Positions are encrypted because their sequence would reveal
how much other tenants write.

## Authority

The server checks the session and the row's read policy immediately before it
sends each batch. A change the caller cannot read sends nothing.

Signing out, a revoked or expired session, a disabled account and any change to
the caller's account row end the stream with `reset`. They also invalidate its
positions. An expired session can hold an idle connection for up to 15 seconds,
but receives no rows.

## Limits

| Limit | Value | When reached |
|---|---|---|
| Streams | 64 per process, 8 per account | 503 |
| Kept changes | the sum of all `events`, at most 4 MiB | older positions get `reset` |
| One event | 256 KiB | `reset` |
| Queued for a slow reader | one event beyond the socket buffer | disconnected after 10 seconds |
| Keep-alive | every 15 seconds | the browser reconnects after 45 seconds of silence |

- Positions do not survive a server restart. Readers then read again.
- Only one process can serve live updates, so shared SQLite is refused.
- A change to an undeclared entity does not refresh totals or labels that use
  it. Rollups on a declared parent do follow their child rows.
- The generated Rust client has no stream support.
- A reverse proxy must not buffer the response, and must allow idle
  connections longer than 15 seconds.

## Verification

```sh
cargo test --locked -p semaprax --lib webapp::tests::live
```

The browser script needs Node.js and an existing Playwright package with its
Chromium. It installs nothing and uses only loopback connections.

```sh
SEMAPRAX_PLAYWRIGHT=/absolute/path/to/node_modules/playwright \
  cargo test --locked -p semaprax --lib \
  webapp::tests::live::live_updates_reach_a_second_browser -- --ignored --exact
```

Set `SEMAPRAX_CHROMIUM` to an executable to use another Chromium build. To run
the script alone, generate an application from `SOURCE` in
`src/webapp/tests/live.rs` and pass its directory:

```sh
node src/webapp/tests/live_browser.mjs APP /absolute/path/to/node_modules/playwright
```

Two browser processes sign in as different accounts. The script checks that:

- a change appears without a reload, and an open draft is kept;
- pausing stops updates, and resuming catches up;
- a dropped connection resumes from its position and shows each row once;
- a create whose reply was lost is not sent again on reconnection;
- signing out, or disabling the account in the other browser, removes the rows.

The browser script does not cover:

- Firefox, WebKit, mobile browsers or assistive technology;
- hidden tabs, pages restored from history, or the 45 second silence timeout;
- HTTPS, a reverse proxy, or a server restart while a browser is connected;
- slow readers, stale positions and tenant isolation. The HTTP gate covers
  these without a browser.
