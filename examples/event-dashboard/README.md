# Follow a child process without losing the quit key

The [checked dashboard](src/dashboard.spx) picks one of three ready
sources, scores the event and decides whether to stop. The
[Node host](../../platform-tests/event-dashboard-v1/select.mjs) waits for
readable streams, acquires no descriptors itself and applies those decisions
through the generated Wasm bindings.

## Try it

Use Node, Python 3 on a POSIX host with pseudo-terminals, and an empty
output directory. The live test creates its own terminal, runs a fixed
Node child without a shell or inherited environment and uses a loopback
TCP pair. It types into the test terminal, leaving your terminal alone.

```sh
p=examples/event-dashboard
h=platform-tests/event-dashboard-v1
"$SPX" build --manifest-path "$p/semaprax.toml" --target npm -o "$WORK/pkg"
"$SPX" test "$p/semaprax.toml"
node "$h/check.mjs" "$WORK/pkg"
python3 -IB "$h/live.py" "$WORK/pkg"
```

For an interactive run on a terminal, press `q` while the child reports
progress.

```sh
node "$h/live.mjs" "$WORK/pkg" quit --terminal
```

## Apply the policy to other streams

1. Give `grant` a tag (`terminal`, `child` or `socket`), an exclusive binary
   Node readable and an async close function. Set producer buffer limits
   before granting. For a process, close must stop and reap the child.
2. Call `select(api, handles, {signal, timeoutMs, maxEvents, onEvent})`
   with one handle per tag. No handle is consumed on a refused set. The
   caller still owns those resources. Accepted handles are single use.
   Revoking an active grant stops the run and releases the accepted set.
3. Treat each callback as a synchronous notification. It receives
   `{tag, byte}` with a number from 0 to 255 or `null` for EOF. Handle
   binary data as sensitive. The example uses synthetic input. The host
   retains at most one waiting byte per stream plus a capture of at most
   4,096 delivered events. Node and the producer have their own buffers.
4. Save the capture only with permission. `replay(api, events)` recomputes
   the order-dependent score, rejecting invalid events, events after the
   corresponding EOF and events after quit. The score is a demonstration,
   unsuitable for integrity checking. Replay does not recreate readiness,
   deadlines, cancellation, callback failures or external effects.

A round starts at the terminal and rotates to the tag after the last
delivery. A continuously ready source waits at most two other deliveries.
When none is ready the host sleeps until a notification. A hot stream
still yields to timers and cancellation. The terminal byte 113 quits.
Other stops include three EOFs, the event budget, timeout, cancellation,
revocation, an I/O error or an exception from the callback. Cleanup runs
for all three accepted resources before return. It depends on trusted,
responsive streams and close functions. The deadline cannot interrupt a
blocking callback or an uncooperative close function.

This example targets Node with generated npm bindings. The POSIX test
does not exercise Windows, a remote network or a browser.

## Local observations

The macOS arm64 run passed 16 scripted checks and seven live cases.
The terminal stopped an active child, and an independent driver checked
the original terminal settings and child exit after each case. The hot
case stopped at 64 events. Idle cancellation and deadline each delivered
zero. Separate cases covered peer EOF, a failed handler and an initial
denied set followed by an authorized run.
