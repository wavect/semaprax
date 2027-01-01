# Run a checked Project task graph in browser workers

Generate a typed module from the [example Project](fixtures/success).
Use Python 3.11 or newer, a trusted local compiler, a private scratch
directory and a fresh output directory.

```sh
python3 -IB scripts/web_tasks/generate.py --project scripts/web_tasks/fixtures/success \
  --compiler "$SPX" --scratch "$SCRATCH" --out "$SCRATCH/success"
```

Serve the five generated files together under a versioned directory on a
secure origin. Use a JavaScript MIME type for `.mjs`. Import the client
from a page on that origin. The [TypeScript declarations](pool.d.ts)
describe the grants and typed failures.

```js
import { runTasks } from "./success/pool.mjs";

const controller = new AbortController();
const { value, metrics } = await runTasks({
  workers: 4, queueCapacity: 4, memoryBytes: 65536, transferBytes: 8192,
  signal: controller.signal,
});
console.log(value, metrics.overlapped);
```

## Admission and authority

The generator checks the entire Project from a private snapshot. It uses
the entry file to emit both the semantic graph and Web package, then
requires matching revisions. A linked export closure alone can omit
`main`. The deployment revision binds both source files, manifest, compiler,
generator, runtime, graph, ABI package, module digest and task plan.

The v1 Project must have one test module and a self-contained entry.
The complete body of `main() -> i64` must be a single [task scope](../../docs/TASK-SCOPES-V1.md).
Arguments are i64 constants or earlier results. Every target requires a
persistent ID and an explicit `web_exports` entry. The generator checks
the actual Wasm symbols and signatures. No permits, effects, start section,
shared or private linear memory, or provider imports are admitted.
Only the checked arithmetic and failure hooks are available to Wasm.
The host loads trusted static modules. It never gives Wasm the page,
network, storage, credentials or message channel. Serve the worker with
a restrictive Content Security Policy like the [loopback test](browser.mjs).
A digest can detect a mixed deployment. It cannot authenticate a host
that replaces the verifier too.

Each invocation reserves the whole graph up front, including dependent
slots. A grant below that bound refuses the generation before startup.
There is no external submission queue. One to sixteen dedicated workers
can start, capped at the task count. The memory grant reserves module
bytes per worker. Browser heap, JIT, stack and process overhead remain
outside that limit. The transfer grant bounds the UTF-8 JSON form of
the protocol. Only decimal copies of scalar values cross the channel.
No buffer or ownership transfer occurs, including on refusal.

## Completion, failures and cancellation

All workers verify their module and report their revision before the
first dispatch. Each call gets fresh Wasm globals. On success every task
runs once and the joined value is a BigInt. A checked failure stops
higher-index dispatch while earlier calls can still determine the result.
A worker crash during a call fails that slot. Startup, protocol or revision
errors abort the generation. The client requests termination of all
workers before settling and ignores late replies. Each new call owns a
fresh pool. Browser reclamation can finish after the promise settles.

Use `controller.abort()` to interrupt the generation, including a running
loop. There is no built-in deadline. Navigation via `pagehide` also cancels,
including entry into the back/forward cache. Without module workers the
client rejects the run. The ordinary Web build retains sequential execution.

## Local verification

```sh
python3 -IB scripts/web_tasks/check_plan.py --compiler "$SPX"
for name in success failure
do
  python3 -IB scripts/web_tasks/generate.py --project "scripts/web_tasks/fixtures/$name" \
    --compiler "$SPX" --scratch "$SCRATCH" --out "$SCRATCH/$name-check"
done
value=$("$SPX" run scripts/web_tasks/fixtures/success/src/app.spx --max-steps 160000000)
# Expect a checked division by zero at failure.divide with operands 17 and 0.
"$SPX" run scripts/web_tasks/fixtures/failure/src/app.spx --max-steps 160000000
node scripts/web_tasks/browser.mjs "$SCRATCH/success-check" "$SCRATCH/failure-check" \
  "$value" "$PLAYWRIGHT_PACKAGE"
```

Use a local Playwright package and matching Chromium. The harness binds
only to loopback. The [22-case receipt](chromium.json) covers Chromium
151 on macOS, with a successful interpreter result of 2000042 and the
first failure selected even when the second reply arrived first. It
also covers simultaneous generations, unsupported workers, saturation,
crashes, cancellation, navigation, a missing worker, a corrupted module
and stale requests and workers. Each case checks for surviving workers.

The two independent countdown tasks overlapped in all ten runs, for
7.8 ms at the median. Observed intervals use worker timestamps bounded
by reply-before-dispatch order. The page handled six trusted input events
during work. The maximum timer gap was 42.5 ms and no main-thread long
task was observed. Peak sampled renderer RSS was 129,680 KiB across seven
samples. Shared pages may be counted twice and short peaks can be missed.

Four workers took 40.6 ms to start on the first run. Median repeat time
including startup was 15.8 ms. The single-worker control took 8.8 ms.
This small graph benefits from offloading work from the page, with no
measured latency advantage for four workers. No other browser, device
or deployment was tested.
