# A request that stays cancelled

Press **Start** with ticket 1, then **Cancel**. Press **Start** again
without changing the ticket. The page stays idle. Start ticket 2 and
finish ticket 1. The page still says `Waiting(2)`. Finishing ticket 2
makes it visible.

[One SEMAPRAX function](requests.spx) decides every transition.
[The TypeScript caller](consumer.ts) parses a decimal ticket, calls
the generated `requests.step` binding and displays its result. The demo
models events locally. It issues no application requests and loses its
history on reload.

[Run the native reducer on Android and iOS](MOBILE.md) for a separate
check of the same scalar program on an arm64 emulator and simulator.

## Run the full-stack tracker

[tracker.spx](tracker.spx) generates the forms, row actions, computed
fields and persistent Node server from one SEMAPRAX file. From the
repository root, use a fresh private directory and Node 22 or later.

```sh
ROOT="$(mktemp -d)"
"$SPX" webapp examples/request-web/tracker.spx -o "$ROOT/site"
"$SPX" webapp examples/request-web/tracker.spx --verify-site "$ROOT/site"
node "$ROOT/site/server.mjs" --host 127.0.0.1 --port 0 --data "$ROOT/data"
```

Open the printed address. Create a request with a title. Start ticket 2,
cancel it and then try finishing it. The phase stays Idle and the ticket
stays 2, even after reloading. Start and finish ticket 3 to see Visible.
The [locked state](../../docs/WEBAPP-VIEWS-V1.md#fields-updated-by-actions)
prevents an ordinary title edit from resetting the ticket. An accepted
action can add history even when its result leaves state unchanged.

Each action checks its own [postcondition](../../docs/WEBAPP-VIEWS-V1.md#check-the-proposed-result)
against the previous state and the submitted ticket. For example, finishing
a waiting ticket must make its result visible. Calling Cancel instead
would produce a valid idle state and pass the reducer's own contract for
Cancel. The Finish guarantee catches the wiring error before saving.

This is an account-free local app. Anyone with access can submit actions
or delete a row. A new row has its own sequence. The reducer proof applies to
the scalar source. You can also [check all three action functions](../../scripts/graph_review/VERIFY-ACTIONS.md)
before launching the app. To see the action IDs and fields without a
solver, replace `--all-actions --explain` with `--list-actions`. For proof,
use the [same proof environment](#reproduce-the-checks).

```sh
"$PYTHON" -IB scripts/graph_review/verify_actions.py --compiler "$SPX" \
  --scratch "$TMPDIR" --source examples/request-web/tracker.spx --all-actions --explain
```

The action proof includes the call to `step` with the event chosen by
each action. Server storage, HTTP dispatch and generated JavaScript
have separate executable checks.

With the browser dependencies installed, stop the server and run the
[Chromium and HTTP tests](../../platform-tests/webapp-browser-v1/tests/request-tracker.spec.mjs)
against temporary data. Generate a second site from a private copy with
Finish wired to Cancel. The test checks the exact postcondition trap,
disabled Finish button and HTTP 400 response even with a valid CSRF
token. The row, history and saved state bytes must stay unchanged.
A subsequent Cancel must still succeed.

```sh
sed 's/step(state, 2, input_ticket)/step(state, 1, input_ticket)/' \
  examples/request-web/tracker.spx > "$ROOT/incorrect.spx"
"$SPX" webapp "$ROOT/incorrect.spx" -o "$ROOT/miswired"
(cd platform-tests/webapp-browser-v1 && \
  SEMAPRAX_TRACKER_ROOT="$ROOT/site" \
  SEMAPRAX_MISWIRED_TRACKER_ROOT="$ROOT/miswired" \
  ./node_modules/.bin/playwright test tests/request-tracker.spec.mjs --workers=1)
```

## Call the same reducer from Rust

The [Rust client](consumer.rs) imports `requests.step` from
[requests.spx](requests.spx). Its [bridge](bridge/build.rs) selects
the file and compiles the native SDK. The client forbids unsafe code.
With the [local tool environment](../../crates/semaprax-inline/README.md#run-the-example)
and cached dependencies, run from the repository root.

```sh
cargo run --offline --locked --manifest-path examples/request-web/Cargo.toml -j 1
```

The client checks the typed contract error for ticket zero, recovers,
ignores a late completion, completes ticket 2, refuses reuse after
cancellation and finishes the maximum ticket. It prints
`Ticket 2 complete`. The Rust error carries domain
`semaprax.native-rust-semantics.v1`, class `Contract` and code 1.

Use the [proof environment](#reproduce-the-checks) and absolute paths to
the inline helper and SDK builder. The module verifier admits pure scalar
functions. It checks the Rust host's projection without running host code.

```sh
set -- scripts/graph_review/verify_contracts.py --compiler "$SPX" --scratch "$TMPDIR" \
  --rust-source examples/request-web/consumer.rs --module examples/request-web/requests.spx \
  --inline "$SEMAPRAX_INLINE" --builder "$SEMAPRAX_INLINE_BUILDER" --unique-result requests.step
"$PYTHON" -IB "$@" > "$TMPDIR/rust-request.json"
"$PYTHON" -IB "$@" --verify "$TMPDIR/rust-request.json" --verdict
```

In the local arm64 macOS run, all 16 obligations and scalar uniqueness
agreed with the [Web and mobile verification](../mobile-bindings/README.md#verify-a-shared-web-and-mobile-export).
Both checks used the same compiler, source and graph digests and revision.
The full Rust receipt used 2,853 o200k_base tokens and replay returned
117 (tiktoken 0.12.0). The native call and wrapper checks are separate
from the proof.

For one receipt covering the Rust selection and the generated browser,
Swift and Kotlin files, run the [combined export check](../mobile-bindings/README.md#include-a-rust-host-in-the-export-check).

## What the proof covers

A state is a nonnegative signed word. The high bits hold the largest
accepted ticket and the low two bits hold the phase. Initially both
are zero. A nonzero state must have a ticket and a phase of 0 (idle),
1 (waiting) or 2 (visible). Pass tickets from 1 through 2⁶¹ − 1 as
`bigint` throughout.

| Event | When it changes the state | New state |
| --- | --- | --- |
| 0, start | The ticket is strictly newer | Wait for that ticket |
| 1, cancel | The ticket is current | Idle, retaining the ticket |
| 2, finish | Waiting for this ticket | Show its result |

Every other admitted input preserves the state. At the maximum ticket
the reducer cannot start another request. Invalid inputs return a
contract error. A caller must retain the returned state to preserve the
ordering guarantee.

The [Bend example](https://github.com/bendlang/bend/pull/2340) motivates
the late-completion case and asks the caller to use fresh tickets.
Here the contract requires the reducer to ignore old and repeated starts.
The proof checks that the result is a valid state, that its ticket never
decreases and that the event fixes the answer. A separate query checks
for two different permitted results at one input. These claims concern
the checked source. They do not prove the compiler, the browser, delivery
order, persistent storage or any external service.

## Reproduce the checks

Use absolute paths to a trusted compiler in `SPX`, a Python environment
with [the pinned solver](../../scripts/graph_review/VERIFY-CONTRACTS.md#a-checked-example)
in `PYTHON`, and an existing private scratch directory in `TMPDIR`.
From the repository root, choose a fresh destination.

```sh
WORK="$TMPDIR/request-web"
"$PYTHON" -IB examples/request-web/replay.py --compiler "$SPX" --work "$WORK" --controls
```

[The replay](replay.py) generates and rechecks both full receipts, then
builds the [public Web scalar package](../../docs/WASM-SCALAR-EXPORTS-V1.md).
It compares the source, compiler, graph, schema and revision across proofs
and matches the revision against the package. It checks the sole export,
the empty capability list and all six artifact digests. The generated
loader checks the Wasm bytes before use. These checks assume trusted
tools and private files throughout. The manifest is unsigned.

With `--controls`, altered capabilities, ABI, revision and Wasm must
fail. Replacing the cancellation result with the previous state must
invalidate the receipt. Fresh interpreter replay must identify the same
failed guarantee at the reducer and its caller.

Use TypeScript 5.8.3, the browser test dependencies from
[the Web harness](../../platform-tests/webapp-browser-v1/README.md)
and an installed Chromium. Copy the spec to a separate test directory
with access to those dependencies. Run these commands separately.

```sh
tsc --strict --noEmitOnError --target ES2022 --module ES2022 --moduleResolution bundler "$WORK/site/consumer.ts"
cp examples/request-web/browser.spec.mjs "$WORK/"
ln -s "$PWD/platform-tests/webapp-browser-v1/node_modules" "$WORK/node_modules"
(cd "$WORK" && SEMAPRAX_REQUEST_WEB="$WORK/site" ./node_modules/.bin/playwright test browser.spec.mjs --workers=1)
```

[The test](browser.spec.mjs) serves only the UI and its imports on
loopback. It checks cancellation, replacement, late events, rejected
ticket reuse and the maximum ticket. It also calls the generated binding
directly with an invalid state, an invalid event and two invalid tickets.
To explore manually, serve only `$WORK/site` on loopback with
`"$PYTHON" -m http.server --bind 127.0.0.1 --directory "$WORK/site"`.

## Compare the two projections

After the proof replay and tracker generation above, use the same private
directories. Verify the site before loading its JavaScript.

```sh
"$SPX" webapp examples/request-web/tracker.spx --verify-site "$ROOT/site"
node examples/request-web/compare.mjs "$WORK" "$ROOT/site"
```

[The comparison](compare.mjs) checks the exact reducer declaration,
the tracker source digest and the link from the proof receipts to the
Wasm package. It relies on the earlier replay and on trusted local files.
It compares the generated action proposals with the Wasm export for
162 valid inputs and checks the resulting phase, ticket and unchanged
title. Another 18 inputs must fail a precondition on both sides. A control
wires Start to Cancel and must fail the same comparison. These cases
passed locally on scalar graph revision `fca4cfc2dcc0`. They exercise
the generated code on a finite sample. They do not prove the translation.

## Local results

With cached compiler `9e42ffeed496` and graph revision `fca4cfc2dcc0`,
the module proved 16 obligations and the independent result query
established uniqueness. The 1,107-byte Wasm module and the six other
package files matched on two builds. The strict TypeScript consumer
and Chromium test passed locally. The changed cancellation failed at
the fourth postcondition in both replays.

| Check | Full bytes | Verified bytes | Full o200k_base tokens | Verified o200k_base tokens |
| --- | ---: | ---: | ---: | ---: |
| Module | 6,207 | 285 | 2,552 | 94 |
| Unique result | 6,994 | 325 | 3,063 | 112 |

Counts use tiktoken 0.12.0 on complete outputs, including the final
newline. Tool and source digests affect the counts. A compact verdict
still requires replay of the full receipt.
