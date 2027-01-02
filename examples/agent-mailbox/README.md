# Exchange ticket updates between browser agents

This example uses one dedicated worker per tab. Both workers and the broker
load the Web build of [mailbox.spx](mailbox.spx). The checked code defines
a ticket update, encodes it for transport, decides admission and checks the
value again on receipt. The JavaScript host supplies ports, queues and
lifecycle events. There is no new compiler effect or hosted agent service.

## Run locally

From the repository root, set `WORK` to an empty absolute directory and
`SPX` to the compiler. Use a recent Node.js with ES modules. The browser
test uses an installed Playwright with Chromium. Set `SEMAPRAX_PLAYWRIGHT`
to its absolute module directory if it is outside the module search path.

```sh
cp examples/agent-mailbox/{index.html,*.mjs,browser.cjs} "$WORK/"
"$SPX" build examples/agent-mailbox/mailbox.spx --target web \
  --export mailbox.compose --export mailbox.admit --export mailbox.receive \
  -o "$WORK/generated"
node "$WORK/replay.mjs" "$WORK/generated"
node "$WORK/browser.cjs"
python3 -m http.server --bind 127.0.0.1 --directory "$WORK"
```

Open the loopback address, allow a popup and choose **Run exchange**.
Reload to start a new session. The report lists counts and elapsed time
without ticket contents. The offline browser test fulfills a fixed list of
local resources in memory. It also attempts a same-origin rendezvous with
the correct nonce from the wrong window. The Node replay repeats the
ordering trace and checks budgets, cancellation, broken bindings and
revocation without a browser or clock-dependent ordering.

## Using the broker

Create a `Mailbox` with the generated runtime. For each endpoint call
`attach(port, id, destination, capacity)` on the trusted side. Transfer
the paired port to one agent. IDs 1–16 cannot be reused during a session.
Destination zero grants receive only. A positive destination grants send
only to that endpoint. Each endpoint owns its inbox of 1–16 updates.
The [worker](worker.mjs) shows the one-outstanding-request protocol.

- Send `{op:"send", to, seq, value}`. Use `mailbox.compose` with ticket
  1–100000 and priority 1–10. The wire value is ten times the zero-based
  ticket plus priority. All fields except the operation are safe integers.
  Only admission consumes a sender sequence number, starting at one.
  A full queue allows retry with the same sequence. Duplicate and skipped
  numbers fail. Each recipient can accept at most 1024 messages in total.
- Poll with `{op:"receive"}`. Each successful poll removes the oldest
  accepted update and returns its sender, sequence and value. The broker
  orders simultaneous arrivals by dispatch order. A checked refusal leaves
  the update queued. Other replies contain a status alone.
- Withdraw an undelivered update with `{op:"cancel", seq}`. Cancellation
  releases a slot and keeps the sequence and lifetime debit spent.
  After 4096 requests on a port, the next request closes it.
- Call `shutdown(id)` on sender exit to revoke its port and remove all
  queued work to or from it. Call `signOut()` to revoke the entire session.
  The example also tears down on navigation or a 15-second deadline.
  Port close notification alone is unreliable. A revoked request can
  receive no reply.

## Trust and measurement

The controller, served modules, worker code and same-origin application
are trusted. Keep the application on a dedicated origin. The popup hands
over ports once, after a check of the exact window, origin and fresh
fragment nonce. A port is a transferable capability. There is no lookup
by channel name or envelope sender. The broker checks the grant before
examining sequence or payload. Browser structured cloning already happened
by then. These bounds cover accepted work and trusted clients, excluding
browser transport buffers, malicious script execution and memory exhaustion
before dispatch. Keep control ports private.

Delivery counts a checked dequeue. A receiver crash after dequeue can lose
work. No persistence, acknowledgments after processing, automatic retries,
cross-origin routing, native transport or remote identity is provided.
[Proof coordination](../../docs/MULTI-AGENT-COORDINATION-V1.md) grants no ports.

The [exchange](exchange.mjs) checks the replies and contents of 64 paired
rounds, each timing two concurrent sends through both workers and both
return polls. It also exercises backpressure, unauthorized requests, wrong
shapes, invalid values, ordering and cleanup. One local offline Chromium
151.0.7922.34 run measured about 0.1 ms median and 0.2 ms p95 per pair
at browser timer resolution. Across the whole scenario the queue peaked
at two updates, 129 of 132 accepted updates were delivered and three were
discarded by cancellation, shutdown and sign-out. No work was unaccounted
for. These numbers describe a local synthetic run only.
