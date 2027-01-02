// Independent A2A 1.0 HTTP+JSON client for the local checked agent (Node 22+).
// Shares no code with the server. Reads one JSON line {base, alice, bob} on stdin;
// prints one JSON line and never prints tokens, receipts or raw transport errors.
// Expects fresh tenants, with Alice's model budget set to exactly 64 tokens.
import { createHash, randomUUID } from "node:crypto";
import { createInterface } from "node:readline";

const PROMPT = "Compute 6 times 7.";
const TIMEOUT_MS = 120_000, MAX_BYTES = 1 << 20;
const TERMINAL = ["COMPLETED", "FAILED", "CANCELED"].map((s) => `TASK_STATE_${s}`);
const ACTIVE = ["SUBMITTED", "WORKING"].map((s) => `TASK_STATE_${s}`);
const HEX64 = /^[0-9a-f]{64}$/;
const sha256 = (text) => createHash("sha256").update(text, "utf8").digest("hex");
const passed = [];
let step = "input", base;
class CheckError extends Error {}
function check(condition, message) { if (!condition) throw new CheckError(message); }
async function probe(name, run) {
  step = name;
  const value = await run();
  passed.push(name);
  return value;
}
async function readInput() {
  let config;
  for await (const line of createInterface({ input: process.stdin })) { config = JSON.parse(line); break; }
  process.stdin.destroy();
  const port = /^http:\/\/127\.0\.0\.1:([1-9]\d{0,4})$/.exec(config?.base)?.[1];
  check(port && Number(port) <= 65535, "base must be exactly http://127.0.0.1:PORT");
  check([config.alice, config.bob].every((token) => typeof token === "string" &&
    /^[\w.~+/=-]{1,512}$/.test(token)) && config.alice !== config.bob, "malformed or equal tokens");
  // An environment proxy would receive the bearer tokens.
  check(!process.env.NODE_USE_ENV_PROXY && !process.execArgv.includes("--use-env-proxy"), "proxy refused");
  return config;
}
async function expect(status, method, path, token, body, version = "1.0") {
  const headers = { ...(token && { Authorization: `Bearer ${token}` }), ...(version && { "A2A-Version": version }),
    ...(body !== undefined && { "Content-Type": "application/a2a+json" }) };
  const response = await fetch(base + path, {
    method, headers, redirect: "error", signal: AbortSignal.timeout(TIMEOUT_MS),
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  let bytes = Buffer.alloc(0);
  for await (const chunk of response.body ?? []) {
    bytes = Buffer.concat([bytes, chunk]);
    check(bytes.length <= MAX_BYTES, "response too large");
  }
  check(response.status === status, `expected HTTP ${status}, got ${response.status}`);
  return status === 200 ? JSON.parse(bytes.toString("utf8")) : undefined;
}
// JSON.stringify drops undefined fields, so an omitted configuration is absent on the wire.
const message = (metadata = {}, configuration) => ({ configuration, message: {
  messageId: randomUUID(), role: "ROLE_USER", parts: [{ text: PROMPT }],
  metadata: { maxTokens: 32, allowRun: true, ...metadata },
} });
const send = (status, token, body) => expect(status, "POST", "/message:send", token, body);
const verify = (status, token, receipt) => expect(status, "POST", "/verify", token, { receipt });
function checkTask(task, states) {
  check(typeof task?.id === "string" && /^[\w-]{1,128}$/.test(task.id), "malformed task id");
  check(typeof task.contextId === "string" && task.contextId, "missing contextId");
  check(states.includes(task.status?.state), "unexpected task state");
  return task;
}
async function settle(token, id) {
  for (const deadline = Date.now() + TIMEOUT_MS; Date.now() < deadline;) {
    const task = checkTask(await expect(200, "GET", `/tasks/${id}`, token), [...ACTIVE, ...TERMINAL]);
    check(task.id === id, "wrong task returned");
    if (TERMINAL.includes(task.status.state)) return task;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new CheckError("task did not settle");
}

async function main() {
  const { base: endpoint, alice, bob } = await readInput();
  base = endpoint;
  await probe("discovery", async () => {
    const card = await expect(200, "GET", "/.well-known/agent-card.json");
    check(card.supportedInterfaces?.some((i) => i.url?.replace(/\/$/, "") === base &&
      i.protocolBinding === "HTTP+JSON" && i.protocolVersion === "1.0"), "no usable interface");
    check(Object.values(card.securitySchemes ?? {}).some((s) =>
      s.httpAuthSecurityScheme?.scheme?.toLowerCase() === "bearer"), "no bearer scheme");
    check(card.name && card.skills?.length > 0, "incomplete card");
  });
  await probe("credentials_refused", async () => {
    for (const token of [undefined, `invalid-${randomUUID()}`]) {
      await send(401, token, message());
      await expect(401, "GET", `/tasks/${randomUUID()}`, token);
      await verify(401, token, {});
    }
  });
  await probe("version_required", () => expect(400, "POST", "/message:send", alice, message(), null));
  await probe("authority_refused", async () => {
    for (const extra of [{ allowRun: false }, { allowRun: "true" }, { allowRun: undefined },
      { maxTokens: undefined }, { maxTokens: 0 }, { maxTokens: 65 }, { maxTokens: "32" },
      { allowNetwork: true }, { credentials: "none" }]) await send(400, alice, message(extra));
  });
  // If the server charges maxTokens, the two 32-token sends below need all 64: refusals must cost nothing.
  const { task, receipt } = await probe("task_executed", async () => {
    const done = checkTask((await send(200, alice, message())).task, ["TASK_STATE_COMPLETED"]);
    const data = done.artifacts?.[0]?.parts?.[0]?.data;
    check(data?.outcome === "success" && data.taskId === done.id, "receipt is not for this success");
    check(typeof data.stdout === "string" && data.stdout.trim() === "42", "wrong runtime output");
    check(typeof data.source === "string" && /6\w*\s*\*\s*7/.test(data.source), "wrong program");
    check(sha256(data.source) === data.sourceSha256, "source digest mismatch");
    check(HEX64.test(data.modelSha256) && HEX64.test(data.compilerSha256), "missing tool digests");
    check(Array.isArray(data.diagnostics) && /^[0-9a-f]+$/.test(data.seal), "malformed receipt");
    return { task: done, receipt: data };
  });
  await probe("tenant_isolation", async () => {
    for (const id of [task.id, randomUUID()]) {
      await expect(404, "GET", `/tasks/${id}`, bob);
      await expect(404, "POST", `/tasks/${id}:cancel`, bob, {});
    }
    await verify(400, bob, receipt);
  });
  await probe("receipt_replayed", async () =>
    check((await verify(200, alice, receipt)).verified === true, "receipt not verified"));
  await probe("forged_receipts_refused", async () => {
    const source = `${receipt.source}\n`;
    const seal = (receipt.seal[0] === "0" ? "1" : "0") + receipt.seal.slice(1);
    for (const change of [{ stdout: "43\n" }, { source }, { source, sourceSha256: sha256(source) }, { seal },
      { outcome: "diagnostic" }, { taskId: randomUUID() }, { modelSha256: "0".repeat(64) }])
      await verify(400, alice, { ...receipt, ...change });
  });
  await probe("cancellation", async () => {
    const started = checkTask((await send(200, alice, message({}, { returnImmediately: true }))).task, ACTIVE);
    await expect(200, "POST", `/tasks/${started.id}:cancel`, alice, {});
    const ended = await settle(alice, started.id);
    check(ended.status.state === "TASK_STATE_CANCELED", "task was not canceled");
    check(!ended.artifacts?.length, "canceled task published an artifact");
  });
  // 64 is a valid request but exceeds what is left. Bob's accepted send shows the 429 was not a full queue.
  await probe("quota_exhausted", async () => {
    await send(429, alice, message({ maxTokens: 64 }));
    const other = await send(200, bob, message({ maxTokens: 1 }, { returnImmediately: true }));
    const failed = await settle(bob, checkTask(other.task, [...ACTIVE, ...TERMINAL]).id);
    check(failed.status.state === "TASK_STATE_FAILED" && !failed.artifacts &&
      failed.status.message.parts[0].text === "model_budget_exhausted", "token cap ignored");
  });
  await probe("runtime_failure", async () => {
    const input = message();
    input.message.parts[0].text = "Divide 6 by 0.";
    const task = checkTask((await send(200, bob, input)).task, ["TASK_STATE_FAILED"]);
    const data = task.artifacts[0].parts[0].data;
    check(data.outcome === "runtime_failure" && data.stdout === "" &&
      data.status === "semaprax.status.v1/semaprax.arithmetic.v1/4" &&
      data.diagnostics.some(d => d.code === "SPX-S114" && d.severity === "warning"),
      "expected the division warning and checked arithmetic failure");
    check(!JSON.stringify(data).includes("/Volumes/"), "local path leaked");
    check((await verify(200, bob, data)).verified === true, "fault did not replay");
  });
}

try {
  await main();
  console.log(JSON.stringify({ ok: true, coverage: { local: passed, hosted: "not exercised" } }));
} catch (error) {
  // Transport and parser messages can quote headers or input, so only our own text is shown.
  const reason = error instanceof CheckError ? error.message : "transport or malformed data error";
  console.log(JSON.stringify({ ok: false, failed: step, reason, passed }));
  process.exitCode = 1;
}
