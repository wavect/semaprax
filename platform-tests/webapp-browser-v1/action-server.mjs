// node action-server.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const rt = await import(pathToFileURL(resolve(process.argv[2], "runtime.js")));
for (const type of ["int", "ref"]) {
  const decode = (text) => rt.decodeValue({ type }, {}, rt.parseJSON(text))[0];
  assert.equal(decode("-92233720368547758080e-1"), -9223372036854775808n);
  assert.equal(decode("9.223372036854775807e18"), 9223372036854775807n);
  assert.equal(decode("9007199254740993.0"), 9007199254740993n);
  assert.equal(decode("12300e-2"), 123n);
  assert.equal(decode("-0.000e9999999999999999999"), 0n);
  assert.equal(decode("0." + "0".repeat(10000) + "1e10001"), 1n);
  for (const bad of ["1.00000000000000001", "9007199254740991.1", "1e-9999", "-1e-9999",
    "9223372036854775808.0", "-9223372036854775809.0", "1e9999999999999999999", "9".repeat(10000)])
    assert.equal(decode(bad), undefined);
  assert.equal(rt.decodeValue({ type }, {}, "00042")[0], 42n);
  assert.equal(rt.decodeValue({ type }, {}, "42.0")[0], undefined);
}

const script = resolve(process.argv[2], "server.mjs");
const dir = mkdtempSync(join(tmpdir(), "workboard-actions-"));
let server, base, sid = "";
async function start() {
  const child = server = spawn(process.execPath, [script, "--host", "127.0.0.1", "--port", "0", "--data", dir, "--setup"],
    { stdio: ["ignore", "pipe", "inherit", "ipc"] });
  await new Promise((ok, fail) => {
    let output = "";
    const timer = setTimeout(() => fail(new Error("server startup timed out")), 10000);
    child.once("error", fail);
    child.once("exit", (code) => { clearTimeout(timer); fail(new Error("server exit " + code)); });
    child.stdout.on("data", (chunk) => {
      output += chunk;
      const match = /listening on (http:\/\/127\.0\.0\.1:\d+)\//.exec(output);
      if (match) { clearTimeout(timer); base = match[1]; ok(); }
    });
  });
}
async function stop() {
  if (!server?.connected) return;
  const exited = once(server, "exit");
  server.send("semaprax.webapp.stop.v1");
  const timer = setTimeout(() => server.kill("SIGKILL"), 5000);
  try { assert.deepEqual(await exited, [0, null]); } finally { clearTimeout(timer); }
}
async function credentials() {
  const csrf = await fetch(base + "/api/session/csrf", { headers: { cookie: sid }, redirect: "error" });
  assert.equal(csrf.status, 200);
  const seed = csrf.headers.get("set-cookie").split(";")[0];
  return { cookie: [sid, seed].filter(Boolean).join("; "), "x-csrf-token": (await csrf.json()).token, "content-type": "application/json" };
}
async function call(status, path, body, method = body === undefined ? "GET" : "POST", csrf = true) {
  const headers = method !== "GET" && csrf ? await credentials() : { cookie: sid };
  const res = await fetch(base + path, { method, headers, body, redirect: "error", signal: AbortSignal.timeout(10000) });
  const text = await res.text();
  assert.equal(res.status, status, `${method} ${path}: ${res.status} ${text}`);
  if (path === "/api/session" && method === "POST" && res.status === 200) sid = res.headers.get("set-cookie").split(";")[0];
  return text;
}

// The server receives the headers, then another request finishes first.
async function hold(path, body = "{}", guard) {
  const req = request(base + path, { method: "POST", headers: {
    ...await credentials(), ...(guard === undefined ? {} : { "X-Semaprax-If-Row": guard }),
    expect: "100-continue", "content-length": Buffer.byteLength(body),
  } });
  req.setTimeout(10000, () => req.destroy(new Error("pending action timed out")));
  const ready = once(req, "continue");
  const response = once(req, "response");
  req.flushHeaders();
  await Promise.race([ready, response.then(([res]) => assert.fail("early response " + res.statusCode))]);
  return async (status) => {
    req.end(body);
    const [res] = await response;
    let text = "";
    for await (const chunk of res) text += chunk;
    assert.equal(res.statusCode, status, text);
    return text;
  };
}
const snapshot = () => readFileSync(join(dir, "state.json"), "utf8");
const task = "/api/task/1", complete = task + "/actions/complete", add = task + "/actions/add_point";
const login = () => call(200, "/api/session", '{"login":"worker@example.test","password":"workboard-local"}');
const row = (points, title = "Work") => `{"title":"${title}","points":${points},"stage":"Open","review":"Open"}`;
try {
  await start();
  await call(201, "/api/member", '{"email":"worker@example.test","active":true,"viewer":false,"password":"workboard-local"}');
  await call(401, complete, "{}");
  await login();
  const initial = snapshot();
  const missing = await call(400, "/api/task", '{"title":"Work","stage":"Open","review":"Open"}');
  assert.deepEqual(JSON.parse(missing), { errors: [{ field: "points", message: "is required" }] });
  assert.equal(snapshot(), initial);
  await call(201, "/api/task", row(1));
  await call(201, "/api/task", row("9223372036854775807"));
  // Valid U+FFFD is data. Invalid bytes must never be repaired into it.
  const exact = await call(201, "/api/task", row("9007199254740993.0", "雪�"));
  assert.equal(JSON.parse(exact).title, "雪�");
  assert.match(exact, /"points":9007199254740993,/);
  const before = snapshot();
  const invalid = (prefix, suffix) => Buffer.concat([Buffer.from(prefix), Buffer.from([0xff]), Buffer.from(suffix)]);
  const badText = invalid('{"title":"', '","points":7,"stage":"Open","review":"Open"}');
  for (const [path, body, method] of [
    [task, badText, "PUT"],
    ["/api/task", badText, "POST"],
    ["/api/session", invalid('{"login":"worker@example.test","password":"', '"}'), "POST"],
    [task + "/actions/add_points", invalid('{"input_amount":"', '"}'), "POST"],
  ]) {
    const error = JSON.parse(await call(400, path, body, method));
    assert.deepEqual(error, { error: "request body must be valid UTF-8" });
    assert.equal(snapshot(), before);
  }
  await call(400, task, "\ufeff" + row(42), "PUT");
  assert.equal(snapshot(), before);
  for (const bad of ["1.00000000000000001", "9007199254740991.1", "1e-9999", '"42"', "9223372036854775808.0"])
    await call(400, task, row(bad), "PUT");
  assert.equal(snapshot(), before);
  await call(403, complete, "{}", "POST", false);
  await call(404, "/api/member/1/actions/complete", "{}");
  for (const path of [task + "/actions/constructor", complete + "/extra", complete + "?points=2", "/api/task/01/actions/complete"])
    await call(404, path, "{}");
  for (const method of ["GET", "PUT", "DELETE"]) await call(405, complete, undefined, method);
  for (const body of ["", "[]", "null", '{"points":0}', '{"__proto__":{}}', "{}{}", "{\u00a0}"])
    assert.deepEqual(JSON.parse(await call(400, complete, body)), { error: "action requires an empty object" });
  const trap = await call(400, "/api/task/2/actions/add_point", "{}");
  assert.deepEqual(JSON.parse(trap), { error: "action unavailable" });
  assert.equal(snapshot(), before);

  const adjust = task + "/actions/add_points";
  const amount = '{"input_amount":2}';
  await call(403, adjust, amount, "POST", false);
  for (const body of ["", "[]", "null", "{}", amount + "{}", '{"input_amount":"2"}',
    '{"input_amount":null}', '{"input_amount":false}', '{"input_amount":{}}',
    '{"input_amount":1.00000000000000001}', '{"input_amount":9223372036854775808}',
    '{"input_amount":1,"input_amount":2}', '{"input_amount":1,"input_\\u0061mount":2}',
    '{"input_amount":1,"title":"overwrite"}', '{"input_amount":1,"__proto__":{}}',
    '{"input_amount":1,"id":2}', '{"input_amount":1,"my_viewer":false}'])
    assert.deepEqual(JSON.parse(await call(400, adjust, body)), { error: "invalid action inputs" });
  assert.equal(await call(400, adjust, '{"input_amount":0}'), trap);
  assert.equal(await call(400, "/api/task/2/actions/add_points", amount), trap);
  assert.equal(snapshot(), before);

  const revoked = await hold(complete);
  const revokedInput = await hold(adjust, amount);
  await call(204, "/api/session", undefined, "DELETE");
  const signedOut = snapshot();
  await revoked(401);
  await revokedInput(401);
  assert.equal(snapshot(), signedOut);
  await login();

  // Both actions review the same row. Only the ordinary action may apply
  // its argument after the PUT completes while their bodies are pending.
  const third = "/api/task/3", verb = third + "/actions/add_points";
  const detail = await fetch(base + third, { headers: { cookie: sid }, redirect: "error" });
  assert.equal(detail.status, 200);
  const guard = detail.headers.get("X-Semaprax-Row");
  assert.match(guard, /^[0-9a-f]{64}$/);
  await detail.text();
  const guarded = await hold(verb + "/guarded", amount, guard);
  const pending = await hold(verb, amount);
  await call(200, third, row("9007199254740995", "Later"), "PUT");
  const afterPut = snapshot();
  await guarded(412);
  assert.equal(snapshot(), afterPut);
  const latest = await pending(200);
  assert.match(latest, /"points":9007199254740997,/);
  assert.equal(JSON.parse(latest).title, "Later");
  const thirdHistory = await call(200, third + "/history");
  assert.deepEqual(JSON.parse(thirdHistory).map((e) => e.action), ["create", "update", "update"]);
  assert.match(thirdHistory, /"points":\[9007199254740995,9007199254740997\]/);
  assert.ok(!thirdHistory.includes("input_amount"));

  const increment = await hold(add);
  await call(200, task, row("9007199254740992", "Revised"), "PUT");
  const updated = await increment(200);
  assert.equal(JSON.parse(updated).title, "Revised");
  assert.match(updated, /"points":9007199254740993[,}]/);
  const done = await call(200, complete, " \n{\r\t } ");
  assert.match(done, /"points":9007199254740993[,}]/);
  assert.equal(JSON.parse(done).stage, "Done");
  assert.equal(JSON.parse(done).review, "Done");
  const committed = snapshot();
  assert.equal(await call(400, adjust, amount), trap);
  for (const path of [complete, add]) assert.equal(await call(400, path, "{}"), trap);
  assert.equal(snapshot(), committed);

  await stop();
  await start();
  assert.equal(await call(200, task), done);
  assert.equal(await call(200, third), latest);
  const history = await call(200, task + "/history");
  const entries = JSON.parse(history);
  assert.deepEqual(entries.map((e) => [e.action, e.by]), [["create", 1], ["update", 1], ["update", 1], ["update", 1]]);
  assert.match(history, /"points":\[9007199254740992,9007199254740993\]/);
  assert.deepEqual(entries[3].changes, { stage: ["Open", "Done"], review: ["Open", "Done"] });
  assert.equal(snapshot(), committed);
  console.log("Workboard actions: current row, held session, exact points, restart and audit OK");
} finally {
  try { await stop(); } finally { rmSync(dir, { recursive: true, force: true }); }
}
