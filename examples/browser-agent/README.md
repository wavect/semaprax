# Two checked agent turns in a browser

[The source](src/agent.spx) declares an agent, its Proposal type and its
decision functions. The compiler builds those functions into Wasm and
derives a provider contract from the same Project. A [trusted JavaScript
host](../../platform-tests/browser-agent-v1/host.mjs) owns the credential,
conversation state, transport, settlement and the one allowed tool.

## Build and verify

Use Node.js with an installed Playwright package and Chromium, a C compiler,
Python 3.11 or later and the development CLI. Set `SPX` to its absolute
path, `PLAYWRIGHT` to the absolute package directory and `WORK` to an
empty private directory. Run from the repository root.

```sh
p=examples/browser-agent
t=platform-tests/browser-agent-v1
"$SPX" build --manifest-path "$p/semaprax.toml" --target npm -o "$WORK/pkg"
"$SPX" agent client "$p/semaprax.toml" --agent everyday.v2.agent > "$WORK/contract.json"
mkdir "$WORK/transcripts" "$WORK/native"
node "$t/browser.mjs" "$WORK/pkg" "$WORK/contract.json" "$PLAYWRIGHT" "$WORK/transcripts" > "$WORK/browser.json"
python3 -IB "$t/native.py" --compiler "$SPX" --scratch "$WORK/native" \
  --transcripts "$WORK/transcripts" --browser-report "$WORK/browser.json"
```

The [browser test](../../platform-tests/browser-agent-v1/browser.mjs)
serves a page and a scripted provider on separate loopback ports. It
generates a temporary test credential. It needs no model account. The
[native comparison](../../platform-tests/browser-agent-v1/native.py)
passes the exact settled bytes to the Rust decoder with `--proposal`,
then compiles the corresponding stage inputs as native C11 tests.

## Host an interaction

Serve the generated package, the contract and trusted host together from
a controlled origin. Build from the same reviewed checkout and pin the
assets in your release. The Proposal digest authenticates neither the
delivery origin nor the rest of the application. This host accepts only
the example's specific three-field Proposal, one tool and zero-price
model policy. A different schema needs a matching decoder and adapter.

```js
import instantiate from "./pkg/semaprax.bindings.js";
import { createAgent, createProviderGrant } from "./host.mjs";

// The trusted caller supplies the reviewed assets, selections and tool.
export async function run(wasmBytes, contract, selection, tool, caption, signal) {
  const api = await instantiate(wasmBytes);
  const names = ["initialize", "observe", "authorize", "reduce"];
  const runtime = Object.fromEntries(names.map(name => [name, api.functions["chat." + name]]));
  const grant = createProviderGrant(selection);
  try {
    const agent = createAgent({ runtime, contract, grant, tools: [tool],
      onCaption(text) { caption.textContent = text; } });
    const objective = new TextEncoder().encode("Read one bounded observation.");
    return await agent.run({ objective, budget: 100n }, { signal });
  } finally {
    grant.revoke();
  }
}
```

The host must explicitly select `origin`, `provider`, `model`, `session`,
a request `budget` of 1 or 2 and a user-supplied `credential`.
The request budget counts attempts, including failed ones. The task
budget is a separate checked input. A tool receives a call with
`toolId`, `arguments.query` and `turn`, plus a second argument containing
the abort signal. It returns a bounded `Uint8Array` in `value` and a
bigint `status`.

The endpoint is `POST /v1/agent/turn` on the selected HTTPS origin.
The test-only `loopback` option admits local HTTP. The provider receives
the objective, observation, previous tool outcome and response schema.
It must support CORS for the page origin, authorization and content type.
The host omits ambient credentials, disables caching and redirects, and
keeps the bearer value out of URLs, generated code and telemetry.
Use an isolated origin with trusted scripts. Any script with control of
the page can observe browser activity. A shared key belongs behind a
server-side adapter. The grant lives in memory and expires on revocation
or page hide. Aborting cannot recall a sent request or undo a tool call.

The provider returns LF-terminated NDJSON. A `caption` can select only
`Working` or `Checking`. The host waits for that display step before
reading further. A `delta` contributes text to a candidate. Exactly
one final `complete` frame must repeat the joined Proposal including its
terminal LF. Only after EOF, exact decoding, Wasm authorization and a
tool grant can the tool run. Wasm reduction selects the next step. The
host retains one previous outcome. Nothing is persisted by default.
Usage is reported separately for observed input, output, cached input
and unknown attempts. Provider reports are unverified.

## Local measurement

Chromium 151 passed 45 cases on macOS, including split frames, withheld
grants, CORS, cancellation, navigation, late replies and failed settlement.
The JS and Wasm assets totaled 64,429 bytes uncompressed, including
15,557 bytes of Wasm. The contract added 4,861 bytes. In one loopback
sample, Wasm was ready 54.6 ms after navigation and the first caption
appeared 5.0 ms after fetch began. A 450 ms pause in the caption sink
stalled a provider write for 421 ms. Browser and kernel buffers still
accepted data. Fixture usage summed to 240 input, 60 output and 160
cached input tokens. A separate case kept unknown usage unknown.

Native execution matched both grants of 40, the continue and complete
decisions and the refusal of 101 against 100. Only the decision stages
were compared across targets. No live model, hosted provider, real
billing, durable state or production latency was measured.
