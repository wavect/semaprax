// Local Chromium test of the checked browser agent and its trusted host.
//   node browser.mjs <generated npm dir> <contract.json> <playwright package> <empty transcript dir> [chromium executable]
// Everything runs on ephemeral loopback ports. It never downloads a browser or
// contacts a model provider. One JSON report goes to stdout. After every case
// passes, accepted.json and denied.json hold the exact settled Proposal bytes
// for a separate native comparison.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import path from "node:path";
import { gzipSync } from "node:zlib";

const [packageDir, contractPath, playwright, transcriptDir, executable] = process.argv.slice(2);
if (!packageDir || !contractPath || !playwright || !transcriptDir) {
  console.error("usage: node browser.mjs <generated npm dir> <contract.json> <playwright package> <empty transcript dir> [chromium executable]");
  process.exit(2);
}

const PROVIDER_PATH = "/v1/agent/turn";
const AGENT_ID = "everyday.v2.agent";
const FIELD = `${AGENT_ID}.type.proposal`;
const SESSION = "browser-session-1";
const TASK = { objective: "Read one bounded observation.", budget: "100" };
const ACCEPTED = { budget: "40", urgent: true, sequence: "1" };
const DENIED = { budget: "101", urgent: false, sequence: "1" };
const USAGE = { input: 120, output: 30, cached: 80 };
const FLOOD_BYTES = 64 * 1024 * 1024;
const CAPTION_HOLD_MS = 450;
const MIN_STALL_MS = 200;
const TIMEOUT_MS = 10_000;
const credential = `test-${randomBytes(24).toString("hex")}`;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
function deferred() {
  let resolve;
  const promise = new Promise((done) => { resolve = done; });
  return { promise, resolve };
}
async function within(promise, label) {
  let timer;
  const late = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(`timed out: ${label}`)), TIMEOUT_MS);
  });
  try {
    return await Promise.race([promise, late]);
  } finally {
    clearTimeout(timer);
  }
}
async function listen(handler) {
  const server = http.createServer(handler);
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  return {
    origin: `http://127.0.0.1:${server.address().port}`,
    stop: () => new Promise((resolve) => {
      server.close(resolve);
      server.closeAllConnections();
    }),
  };
}

// ---------------------------------------------------------- application

// Serialized into /driver.js. It must not use anything from this module.
async function pageDriver() {
  const state = document.querySelector("#state");
  try {
    const [host, bindings] = await Promise.all([
      import("/host.mjs"),
      import("/generated/semaprax.bindings.js"),
    ]);
    const wasm = await fetch("/generated/app.wasm");
    const api = await bindings.default(new Uint8Array(await wasm.arrayBuffer()));
    const readyMs = performance.now();
    const caption = document.querySelector("#caption");
    const portable = (value) => JSON.parse(JSON.stringify(value, (_, item) => {
      if (typeof item === "bigint") return item.toString();
      return item instanceof Uint8Array ? new TextDecoder().decode(item) : item;
    }));
    let pending = null;
    let trace = [];
    let captions = [];
    let showing = 0;
    let maxShowing = 0;
    let grant = null;

    const runtime = Object.fromEntries(
      ["initialize", "observe", "authorize", "reduce"].map((name) => [name, (...args) => {
        trace.push({ name, args: portable(args) });
        return api.functions[`chat.${name}`](...args);
      }]),
    );

    function start(spec) {
      trace = [];
      captions = [];
      const tool = async (call) => {
        trace.push({ name: "tool", args: portable(call) });
        globalThis.noteTool(call.turn);
        if (spec.toolDelayMs) {
          caption.textContent = "Tool";
          await new Promise((resolve) => setTimeout(resolve, spec.toolDelayMs));
        }
        return { value: new TextEncoder().encode(`observation ${call.turn}`), status: 0n };
      };
      const onCaption = async (text) => {
        showing += 1;
        maxShowing = Math.max(maxShowing, showing);
        captions.push(text);
        caption.textContent = text;
        if (spec.captionDelayMs) {
          await new Promise((resolve) => setTimeout(resolve, spec.captionDelayMs));
        }
        showing -= 1;
      };
      pending = (async () => {
        let agent;
        try {
          grant = spec.grant && host.createProviderGrant(spec.grant);
          const supplied = spec.forgedGrant ? { revoke() {} } : grant ?? undefined;
          agent = host.createAgent({
            runtime,
            contract: spec.contract,
            grant: supplied,
            tools: spec.withoutTool ? [] : [tool],
            onCaption,
          });
        } catch (error) {
          return { status: "refused", code: error.code ?? "unexpected", phase: "configure" };
        }
        document.querySelector("#cancel").onclick = () => agent.cancel();
        if (spec.revokeFirst) grant.revoke();
        const controller = new AbortController();
        if (spec.abortFirst) controller.abort();
        const task = {
          objective: new TextEncoder().encode(spec.task.objective),
          budget: BigInt(spec.task.budget),
        };
        return { phase: "run", ...await agent.run(task, { signal: controller.signal }) };
      })();
    }

    async function finish() {
      const result = portable(await pending);
      return {
        result,
        trace,
        captions,
        maxShowing,
        exposure: {
          grant: JSON.stringify(grant),
          html: document.documentElement.outerHTML,
          url: location.href,
          history: JSON.stringify(history.state),
          cookie: document.cookie,
          resources: performance.getEntriesByType("resource").map((entry) => entry.name),
          local: Object.entries(localStorage),
          session: Object.entries(sessionStorage),
          databases: (await indexedDB.databases()).map((entry) => entry.name),
          caches: await caches.keys(),
          channels: globalThis.openedChannels,
        },
      };
    }
    globalThis.agentTest = { start, finish, readyMs };
    state.textContent = "ready";
  } catch (error) {
    state.textContent = `failed: ${error}`;
  }
}

const PAGE = `<!doctype html><html lang="en"><meta charset="utf-8"><title>Browser agent</title>
<link rel="icon" href="data:,"><p id="state">loading</p><output id="caption"></output>
<button id="cancel" type="button">Cancel</button><script type="module" src="/driver.js"></script></html>\n`;

const JS = "text/javascript; charset=utf-8";
const HTML = "text/html; charset=utf-8";
const generated = (name) => fs.readFileSync(path.join(path.resolve(packageDir), name));
const files = new Map([
  ["/", [HTML, Buffer.from(PAGE)]],
  ["/away", [HTML, Buffer.from("<!doctype html><title>Away</title><link rel=\"icon\" href=\"data:,\"><p>Away</p>\n")]],
  ["/driver.js", [JS, Buffer.from(`(${pageDriver})();\n`)]],
  ["/host.mjs", [JS, fs.readFileSync(new URL("./host.mjs", import.meta.url))]],
  ["/generated/semaprax.bindings.js", [JS, generated("semaprax.bindings.js")]],
  ["/generated/semaprax.js", [JS, generated("semaprax.js")]],
  ["/generated/app.wasm", ["application/wasm", generated("app.wasm")]],
]);
const appLog = [];

function serveApp(request, response) {
  appLog.push({ url: request.url, headers: JSON.stringify(request.headers) });
  const file = request.method === "GET" ? files.get(request.url) : undefined;
  if (!file) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, {
    "cache-control": "no-store",
    "content-length": file[1].length,
    "content-type": file[0],
    "x-content-type-options": "nosniff",
  });
  response.end(file[1]);
}

// ------------------------------------------------------------- provider

const contractBytes = fs.readFileSync(contractPath);
const contract = JSON.parse(contractBytes.toString("utf8"));
const policy = contract.definition.runtime_v1.policy;
const providerId = policy.allowed_provider_ids[0];
const modelId = policy.allowed_model_ids[0];

const frame = (value) => `${JSON.stringify(value)}\n`;

/** Builds Proposal bytes from the request's schema, without host code. */
function proposalText(request, { budget, urgent, sequence }) {
  return `${JSON.stringify({
    schema: "semaprax.agent-proposal.v1",
    agent_id: AGENT_ID,
    proposal_schema_digest: request.response_schema.properties.proposal_schema_digest.const,
    value: {
      fields: {
        [`${FIELD}.budget`]: budget,
        [`${FIELD}.urgent`]: urgent,
        [`${FIELD}.sequence`]: sequence,
      },
    },
  })}\n`;
}

function settledStream(source, { usage = USAGE, settled = source } = {}) {
  const third = Math.ceil(source.length / 3);
  return [
    frame({ kind: "caption", text: "Working" }),
    frame({ kind: "delta", text: source.slice(0, third) }),
    frame({ kind: "delta", text: source.slice(third, 2 * third) }),
    frame({ kind: "caption", text: "Checking" }),
    frame({ kind: "delta", text: source.slice(2 * third) }),
    frame({ kind: "complete", proposal: settled, usage }),
  ].join("");
}

const provider = { origin: null, allowedOrigin: null, log: [], errors: [], respond: null, closed: null };
function beginProvider(respond) {
  provider.log = [];
  provider.respond = respond;
  provider.closed = deferred();
}
const count = (method) => provider.log.filter((entry) => entry.method === method).length;

function checkProviderRequest(request, body) {
  const { headers } = request;
  assert.ok(headers.authorization === `Bearer ${credential}`, "provider credential");
  assert.equal(headers.cookie, undefined, "ambient cookie reached the provider");
  assert.equal(headers.referer, undefined, "referrer reached the provider");
  assert.equal(headers["content-type"], "application/json");
  assert.ok(!body.includes(credential), "credential in a request body");
  const value = JSON.parse(body);
  const { turn } = value;
  assert.equal(turn, count("POST"));
  assert.deepEqual(value, {
    schema: "semaprax.browser-agent-request.v1",
    session: SESSION,
    provider: providerId,
    model: modelId,
    turn,
    task: TASK,
    observation: { budget: TASK.budget, epoch: String(turn) },
    previous_outcome: turn === 1 ? null : {
      value_base64: Buffer.from(`observation ${turn - 1}`).toString("base64"),
      status: "0",
    },
    response_schema: contract.structured,
  });
  return value;
}

async function serveProvider(request, response) {
  const entry = { method: request.method, url: request.url, startedAt: performance.now(), closedMs: null };
  provider.log.push(entry);
  const { closed, respond } = provider;
  response.on("error", () => {});
  response.on("close", () => {
    entry.closedMs = performance.now() - entry.startedAt;
    if (request.method === "POST") closed.resolve(entry);
  });
  try {
    const cors = request.headers.origin === provider.allowedOrigin
      ? { "access-control-allow-origin": provider.allowedOrigin, vary: "origin" }
      : {};
    if (request.method === "OPTIONS") {
      assert.equal(request.headers.authorization, undefined, "credential in a preflight");
      response.writeHead(204, {
        ...cors,
        "access-control-allow-headers": "authorization, content-type",
        "access-control-allow-methods": "POST",
        "access-control-max-age": "0",
      }).end();
      return;
    }
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    assert.equal(request.method, "POST");
    assert.equal(request.url, PROVIDER_PATH);
    const value = checkProviderRequest(request, Buffer.concat(chunks).toString("utf8"));
    response.socket?.setNoDelay(true);
    const open = (status = 200, headers = {}) => {
      response.writeHead(status, {
        ...cors, "cache-control": "no-store", "content-type": "application/x-ndjson", ...headers,
      });
    };
    await respond({ request: value, response, open, entry, closed: closed.promise });
  } catch (error) {
    provider.errors.push(String(error.message));
    response.destroy();
  }
}

const once = (makeText) => async ({ request, response, open }) => {
  open();
  response.end(makeText(request));
};
const proposes = (fields, options) => once((request) =>
  settledStream(proposalText(request, fields), typeof options === "function" ? options(request) : options));

// Small writes cut JSON tokens and frame boundaries. TCP may still join them.
async function respondSplit({ request, response, open, entry }) {
  const bytes = Buffer.from(settledStream(proposalText(request, ACCEPTED), {
    usage: request.turn === 1 ? USAGE : { ...USAGE, cached: null },
  }));
  const size = request.turn === 1 ? 1 : 37;
  open();
  entry.writes = 0;
  for (let offset = 0; offset < bytes.length; offset += size) {
    response.write(bytes.subarray(offset, offset + size));
    entry.writes += 1;
    await (size === 1 ? new Promise(setImmediate) : sleep(1));
  }
  response.end();
}

// Shows one caption, waits for `release`, then sends a reply that would be valid.
const respondLate = (release) => async ({ request, response, open }) => {
  const text = settledStream(proposalText(request, ACCEPTED));
  const split = text.indexOf("\n") + 1;
  open();
  response.write(text.slice(0, split));
  await release;
  response.end(text.slice(split));
};

async function respondFlood({ response, open, entry, closed }) {
  const chunk = Buffer.from(frame({ kind: "delta", text: "x".repeat(16_000) }).repeat(4));
  let ended = false;
  const close = closed.then(() => { ended = true; });
  open();
  response.write(frame({ kind: "caption", text: "Working" }));
  await sleep(30);
  entry.flushed = 0;
  entry.longestStallMs = 0;
  let last = performance.now();
  while (!ended && entry.flushed < FLOOD_BYTES) {
    await Promise.race([new Promise((resolve) => response.write(chunk, resolve)), close]);
    const now = performance.now();
    entry.longestStallMs = Math.max(entry.longestStallMs, now - last);
    last = now;
    if (!ended) entry.flushed += chunk.length;
  }
  response.end();
}

// ----------------------------------------------------------------- cases

const report = {
  schema: "semaprax.browser-agent-browser-test.v1",
  status: "failed",
  evidence: "local Chromium with a scripted loopback provider",
  nonclaims: [
    "no live provider, real model, hosted service or provider billing was tested",
    "usage counts are fixture values",
    "loopback latency does not predict network or model latency",
    "the native comparison is not run by this script",
  ],
  cases: [],
};
let context = null;
let app = null;
let otherApp = null;
let toolNotes = 0;
let current = "setup";
const observedText = [];
const pageErrors = [];

const grantSpec = (overrides = {}) => ({
  origin: provider.origin,
  provider: providerId,
  model: modelId,
  session: SESSION,
  budget: 2,
  credential,
  loopback: true,
  ...overrides,
});
const spec = (overrides = {}) => ({ grant: grantSpec(), contract, task: TASK, ...overrides });
function changedContract(change) {
  const copy = structuredClone(contract);
  change(copy);
  return copy;
}

async function openPage(origin = app.origin) {
  const page = await context.newPage();
  page.setDefaultTimeout(TIMEOUT_MS);
  page.on("pageerror", (error) => pageErrors.push(`${current}: ${error.message}`));
  page.on("console", (message) => observedText.push(message.text()));
  page.on("request", (request) => {
    observedText.push(request.url(), request.postData() ?? "");
    const target = new URL(request.url());
    if (target.protocol !== "data:" && ![origin, provider.origin].includes(target.origin)) {
      pageErrors.push(`${current}: request left loopback: ${target.origin}`);
    }
  });
  await page.goto(`${origin}/`);
  const state = page.locator("#state");
  await state.filter({ hasText: /^(ready|failed)/ }).waitFor();
  assert.equal(await state.textContent(), "ready");
  return page;
}

const showsCaption = (page, text) => page.locator("#caption").filter({ hasText: text }).waitFor();

function checkExposure(finished) {
  assert.ok(!JSON.stringify(finished).includes(credential), "credential reached page-visible data");
  const { exposure } = finished;
  assert.deepEqual(
    [exposure.local, exposure.session, exposure.databases, exposure.caches, exposure.channels],
    [[], [], [], [], 0],
    "the host persisted or broadcast something",
  );
}

async function runCase(name, options) {
  const { input = spec(), respond, origin, during, after, verify, expected } = options;
  const { code, status = "refused", posts = 0, tools = 0, preflightOnly = false } = expected;
  current = name;
  beginProvider(respond ?? (async ({ open, response }) => {
    provider.errors.push(`${name}: unexpected request`);
    open(500);
    response.end();
  }));
  toolNotes = 0;
  const page = await openPage(origin);
  await page.evaluate((value) => globalThis.agentTest.start(value), input);
  await during?.(page);
  const finished = await within(page.evaluate(() => globalThis.agentTest.finish()), name);
  await after?.(page);
  // Leaves time for a late request, reply or dispatch to show up.
  await sleep(50);
  const { result } = finished;
  assert.deepEqual([result.status, result.code], [status, code], name);
  assert.equal(count("POST"), posts, `${name}: POST count`);
  if (posts === 0 && !preflightOnly) {
    assert.equal(provider.log.length, 0, `${name}: requests before refusal`);
  } else {
    assert.ok(count("OPTIONS") >= 1, `${name}: preflight count`);
  }
  assert.ok(provider.log.every((entry) => entry.url === PROVIDER_PATH), `${name}: provider path`);
  assert.equal(toolNotes, tools, `${name}: observed tool calls`);
  assert.equal(result.toolDispatches ?? 0, tools, `${name}: reported tool calls`);
  assert.equal(finished.trace.filter((entry) => entry.name === "tool").length, tools);
  if (status !== "completed") assert.ok(!result.result, `${name}: refused run returned a result`);
  checkExposure(finished);
  await verify?.(finished);
  const row = {
    name,
    status: result.status,
    code: result.code,
    providerPosts: posts,
    providerOptions: count("OPTIONS"),
    toolDispatches: tools,
    decisions: result.decisions ?? [],
    usage: result.usage ?? null,
  };
  report.cases.push(row);
  const readyMs = await page.evaluate(() => globalThis.agentTest.readyMs);
  await page.close();
  return { ...finished, row, readyMs };
}

const acceptedDecisions = [1, 2].map((turn) => ({
  turn, epoch: String(turn), proposal: ACCEPTED, granted: ACCEPTED.budget, step: turn === 1 ? "2" : "0",
}));

async function completedCases() {
  const transcripts = {};
  const first = await runCase("two_turns", {
    respond: async (exchange) => {
      transcripts.accepted = proposalText(exchange.request, ACCEPTED);
      await proposes(ACCEPTED)(exchange);
    },
    expected: { status: "completed", code: "ok", posts: 2, tools: 2 },
    verify: ({ result, trace, captions }) => {
      assert.deepEqual(result.decisions, acceptedDecisions);
      assert.deepEqual(result.result, { summary: "observation 2", status: "0" });
      assert.deepEqual(trace.map((entry) => entry.name), [
        "initialize", "observe", "authorize", "tool", "reduce", "observe", "authorize", "tool", "reduce",
      ]);
      assert.deepEqual(captions, ["Working", "Checking", "Working", "Checking"]);
      const { requests, input, output, cached, unknownAttempts, unknownCachedAttempts } = result.usage;
      assert.deepEqual(
        [requests, input, output, cached, unknownAttempts, unknownCachedAttempts],
        [2, 240, 60, 160, 0, 0],
      );
    },
  });
  const size = (names) => names.reduce((total, name) => total + files.get(name)[1].length, 0);
  const artifacts = [...files].filter(([name]) => name.startsWith("/generated/") || name === "/host.mjs");
  report.coldArtifacts = {
    files: artifacts.map(([name, [, bytes]]) => ({
      name, bytes: bytes.length, gzipBytes: gzipSync(bytes).length,
    })),
    totalBytes: size(artifacts.map(([name]) => name)),
    contractBytes: contractBytes.length,
    note: "served uncompressed, gzip sizes are computed",
  };
  const turns = first.result.metrics;
  assert.ok(turns.length === 2 && turns.every((turn) => turn.firstUpdateMs >= 0 && turn.settledMs >= turn.firstUpdateMs));
  report.latency = {
    samples: 1,
    navigationToWasmReadyMs: first.readyMs,
    firstUpdateMs: turns[0].firstUpdateMs,
    turns,
    note: "first update runs from the fetch call, and includes the CORS preflight",
  };

  await runCase("split_frames_and_slow_captions", {
    input: spec({ captionDelayMs: 20 }),
    respond: respondSplit,
    expected: { status: "completed", code: "ok", posts: 2, tools: 2 },
    verify: ({ result, maxShowing }) => {
      assert.deepEqual(result.decisions, first.result.decisions);
      assert.equal(maxShowing, 1);
      assert.equal(result.usage.cached, 80);
      assert.equal(result.usage.unknownCachedAttempts, 1);
      report.splitWrites = provider.log.filter((entry) => entry.method === "POST").map((entry) => entry.writes);
    },
  });
  await runCase("unknown_usage", {
    respond: proposes(ACCEPTED, { usage: null }),
    expected: { status: "completed", code: "ok", posts: 2, tools: 2 },
    verify: ({ result }) => {
      assert.deepEqual(result.decisions, first.result.decisions);
      assert.equal(result.usage.unknownAttempts, 2);
      assert.ok(result.usage.attempts.every((item) =>
        item.status === "unknown" && item.input === null && item.output === null && item.cached === null));
    },
  });
  return transcripts;
}

async function refusedBeforeRequest() {
  const grant = (overrides) => ({ input: spec({ grant: grantSpec(overrides) }) });
  const edited = (change) => ({ input: spec({ contract: changedContract(change) }) });
  const cases = [
    ["missing_grant", "missing_grant", { input: spec({ grant: null }) }],
    ["forged_grant", "missing_grant", { input: spec({ grant: null, forgedGrant: true }) }],
    ["loopback_not_granted", "origin_not_granted", grant({ loopback: false })],
    ["wrong_origin", "origin_not_granted", grant({ origin: "https://provider.invalid" })],
    ["origin_with_path", "invalid_origin", grant({ origin: `${provider.origin}/` })],
    ["origin_with_user_info", "invalid_origin", grant({ origin: provider.origin.replace("//", "//user@") })],
    ["missing_origin", "invalid_origin", grant({ origin: undefined })],
    ["missing_provider", "invalid_grant", grant({ provider: undefined })],
    ["missing_model", "invalid_grant", grant({ model: undefined })],
    ["missing_session", "invalid_grant", grant({ session: undefined })],
    ["missing_budget", "invalid_budget", grant({ budget: undefined })],
    ["missing_credential", "invalid_credential", grant({ credential: undefined })],
    ["provider_not_allowed", "provider_not_allowed", grant({ provider: "other" })],
    ["model_not_allowed", "model_not_allowed", grant({ model: "other" })],
    ["missing_tool_grant", "missing_tool_grant", { input: spec({ withoutTool: true }) }],
    ["tool_denied_by_policy", "tool_denied", edited((value) => {
      value.definition.runtime_v1.policy.allowed_tool_ids = [];
    })],
    ["tool_capability_denied", "tool_denied", edited((value) => {
      value.definition.runtime_v1.policy.granted_capabilities = [];
    })],
    ["edited_proposal_contract", "contract_digest_mismatch", edited((value) => {
      value.proposal.proposal_type_revision = `sha256:${"0".repeat(64)}`;
    })],
  ];
  for (const [name, code, options] of cases) await runCase(name, { ...options, expected: { code } });
  await runCase("revoked_before_run", {
    input: spec({ revokeFirst: true }), expected: { status: "cancelled", code: "revoked" },
  });
  await runCase("cancelled_before_run", {
    input: spec({ abortFirst: true }), expected: { status: "cancelled", code: "cancelled" },
  });
}

async function refusedAfterRequest(transcripts) {
  await runCase("over_budget_denied", {
    respond: async (exchange) => {
      transcripts.denied = proposalText(exchange.request, DENIED);
      await proposes(DENIED)(exchange);
    },
    expected: { code: "authorization_denied", posts: 1 },
    verify: ({ result }) => assert.deepEqual(result.decisions, [
      { turn: 1, epoch: "1", proposal: DENIED, granted: "-1", step: null },
    ]),
  });
  const malformed = (text) => once(() => text);
  const complete = (request) => settledStream(proposalText(request, ACCEPTED));
  const cases = [
    ["negative_budget_denied", "authorization_denied", proposes({ ...ACCEPTED, budget: "-1" })],
    ["tool_selection_denied", "authorization_denied", proposes({ ...ACCEPTED, sequence: "2" })],
    // 2^32 + 1 would become the allowed selection if it wrapped to 32 bits.
    ["wrapping_selection_refused", "sequence_unrepresentable", proposes({ ...ACCEPTED, sequence: "4294967297" })],
    ["number_instead_of_string", "proposal_invariant", proposes({ ...ACCEPTED, budget: 40 })],
    ["mismatched_settlement", "settlement_mismatch", proposes(ACCEPTED, (request) => ({
      settled: proposalText(request, { ...ACCEPTED, budget: "41" }),
    }))],
    ["missing_settlement", "stream_incomplete", once((request) =>
      complete(request).split("\n").slice(0, -2).join("\n") + "\n")],
    ["truncated_settlement", "stream_incomplete", once((request) => complete(request).slice(0, -1))],
    ["frame_after_settlement", "frame_after_settlement", once((request) =>
      complete(request) + frame({ kind: "delta", text: " " }))],
    ["unlisted_caption", "caption_refused", malformed(frame({ kind: "caption", text: "<b>Approved</b>" }))],
    ["malformed_frame", "stream_malformed", malformed("{\"kind\":\n")],
    ["provider_error", "response_refused", async ({ response, open }) => {
      open(503);
      response.end("provider detail that must not surface");
    }],
    ["wrong_content_type", "response_refused", async ({ request, response, open }) => {
      open(200, { "content-type": "text/html" });
      response.end(complete(request));
    }],
    ["redirect_refused", "transport_failed", async ({ response, open }) => {
      open(307, { location: `${provider.origin}/elsewhere` });
      response.end();
    }],
  ];
  for (const [name, code, respond] of cases) {
    await runCase(name, {
      respond,
      expected: { code, posts: 1 },
      verify: ({ result }) => {
        assert.ok(!JSON.stringify(result).includes("provider detail"));
        // A refused settlement still keeps the charge that the provider reported.
        if (name === "mismatched_settlement") assert.equal(result.usage.input, USAGE.input);
      },
    });
  }
  await runCase("request_budget_exhausted", {
    input: spec({ grant: grantSpec({ budget: 1 }) }),
    respond: proposes(ACCEPTED),
    expected: { code: "budget_exhausted", posts: 1, tools: 1 },
  });
  await runCase("cors_origin_refused", {
    origin: otherApp.origin,
    expected: { code: "transport_failed", preflightOnly: true },
    // The host cannot tell a CORS failure from a lost reply, so it stays unknown.
    verify: ({ result }) => assert.equal(result.usage.unknownAttempts, 1),
  });
}

async function stoppedCases() {
  let release = deferred();
  const lateReply = async () => {
    const entry = await within(provider.closed.promise, "provider connection close");
    release.resolve();
    return entry;
  };
  const deadlineMs = contract.definition.runtime_v1.limits.max_elapsed_ms;

  await runCase("user_cancel_then_late_reply", {
    respond: respondLate(release.promise),
    during: async (page) => {
      await showsCaption(page, "Working");
      await page.getByRole("button", { name: "Cancel" }).click();
    },
    after: lateReply,
    expected: { status: "cancelled", code: "cancelled", posts: 1 },
    verify: ({ result }) => assert.equal(result.usage.unknownAttempts, 1),
  });

  release = deferred();
  await runCase("pagehide_then_late_reply", {
    respond: respondLate(release.promise),
    during: async (page) => {
      await showsCaption(page, "Working");
      await page.evaluate(() => { globalThis.dispatchEvent(new Event("pagehide")); });
    },
    after: lateReply,
    expected: { status: "cancelled", code: "navigated", posts: 1 },
  });

  release = deferred();
  await runCase("deadline_then_late_reply", {
    respond: respondLate(release.promise),
    after: lateReply,
    expected: { code: "deadline_exceeded", posts: 1 },
  });

  await runCase("cancel_during_tool", {
    input: spec({ toolDelayMs: 300 }),
    respond: proposes(ACCEPTED),
    during: async (page) => {
      await showsCaption(page, "Tool");
      await page.getByRole("button", { name: "Cancel" }).click();
    },
    after: () => sleep(350),
    expected: { status: "cancelled", code: "cancelled", posts: 1, tools: 1 },
    verify: ({ result, trace }) => {
      assert.equal(result.decisions[0].step, null);
      assert.equal(trace.at(-1).name, "tool");
    },
  });

  // A real navigation destroys the run, so only the provider and tool can be observed.
  current = "navigation_then_late_reply";
  release = deferred();
  beginProvider(respondLate(release.promise));
  toolNotes = 0;
  const page = await openPage();
  await page.evaluate((value) => globalThis.agentTest.start(value), spec());
  await showsCaption(page, "Working");
  await page.goto(`${app.origin}/away`);
  const entry = await lateReply();
  assert.ok(entry.closedMs < deadlineMs, "navigation did not close the request before the deadline");
  await sleep(100);
  assert.equal(count("POST"), 1);
  assert.equal(toolNotes, 0);
  assert.equal(new URL(page.url()).pathname, "/away");
  report.cases.push({
    name: current, status: "page_gone", code: null, providerPosts: 1,
    providerOptions: count("OPTIONS"), toolDispatches: 0, decisions: [], usage: null,
    requestClosedMs: entry.closedMs,
  });
  await page.close();
}

async function backpressureCase() {
  await runCase("backpressure", {
    input: spec({ captionDelayMs: CAPTION_HOLD_MS }),
    respond: respondFlood,
    after: () => within(provider.closed.promise, "flood close"),
    expected: { code: "stream_limit", posts: 1 },
    verify: () => {
      const entry = provider.log.find((item) => item.method === "POST");
      report.backpressure = {
        captionHeldMs: CAPTION_HOLD_MS,
        offeredBytes: FLOOD_BYTES,
        flushedBytes: entry.flushed,
        longestWriteStallMs: entry.longestStallMs,
        note: "flushed bytes include kernel and browser buffers, not only bytes the host read",
      };
      assert.ok(entry.flushed < FLOOD_BYTES, "the provider sent the whole flood");
      assert.ok(entry.longestStallMs >= MIN_STALL_MS, "provider writes never stalled");
    },
  });
}

// ------------------------------------------------------------------ main

let browser = null;
let providerServer = null;
try {
  const output = path.resolve(transcriptDir);
  assert.deepEqual(fs.readdirSync(output), [], "the transcript directory must be empty");
  const { chromium } = createRequire(import.meta.url)(path.resolve(playwright));
  app = await listen(serveApp);
  otherApp = await listen(serveApp);
  providerServer = await listen(serveProvider);
  provider.origin = providerServer.origin;
  provider.allowedOrigin = app.origin;
  browser = await chromium.launch({
    headless: true, ...(executable && { executablePath: path.resolve(executable) }),
  });
  report.browser = `Chromium ${browser.version()}`;
  context = await browser.newContext();
  // Cookies ignore ports, so this one would reach the provider if the host sent any.
  await context.addCookies([{ name: "ambient", value: "page", url: app.origin }]);
  await context.exposeFunction("noteTool", () => { toolNotes += 1; });
  await context.addInitScript(() => {
    globalThis.openedChannels = 0;
    globalThis.BroadcastChannel = class extends globalThis.BroadcastChannel {
      constructor(name) {
        super(name);
        globalThis.openedChannels += 1;
      }
    };
  });

  const transcripts = await completedCases();
  await refusedBeforeRequest();
  await refusedAfterRequest(transcripts);
  await stoppedCases();
  await backpressureCase();

  current = "final_checks";
  assert.deepEqual(provider.errors, []);
  assert.deepEqual(pageErrors, []);
  assert.ok(!observedText.some((text) => text.includes(credential)), "credential in a console message, URL or body");
  assert.ok(!JSON.stringify(appLog).includes(credential), "credential reached the application server");
  assert.ok(!JSON.stringify(report).includes(credential), "credential in the report");

  fs.writeFileSync(path.join(output, "accepted.json"), transcripts.accepted, { flag: "wx" });
  fs.writeFileSync(path.join(output, "denied.json"), transcripts.denied, { flag: "wx" });
  report.transcripts = {
    task: TASK,
    accepted: { file: "accepted.json", usedForTurns: [1, 2], decisions: acceptedDecisions },
    denied: { file: "denied.json", usedForTurns: [1], granted: "-1" },
  };
  report.status = "passed";
} catch (error) {
  report.failure = {
    case: current,
    message: String(error?.stack ?? error),
    providerErrors: provider.errors,
    pageErrors,
  };
  process.exitCode = 1;
} finally {
  await browser?.close().catch(() => {});
  await Promise.allSettled([app, otherApp, providerServer].map((server) => server?.stop()));
  const text = JSON.stringify(report, null, 2).replaceAll(credential, "[redacted]");
  process.stdout.write(`${text}\n`);
}
