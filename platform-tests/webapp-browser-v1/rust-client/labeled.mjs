// The generated client supplies a checked request and decodes the original HTTP bytes.
// Only this loopback adapter receives the account credentials.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { start, stop } from "../tests/fixture.mjs";

const [, , root, binary, source] = process.argv;
const run = (args, input) => execFileSync(binary, args, { input, env: {}, timeout: 10000 });
const path = "/api/lesson/window?page=1&labels=page";
const digest = "sha256:" + createHash("sha256").update(readFileSync(source)).digest("hex");
const [method, endpoint, header] = JSON.parse(run(["--request"]));
assert.deepEqual([method, endpoint, header], ["GET", path, ["X-Semaprax-Source", digest]]);

const hidden = "9007199254740992", visible = "9007199254740993";
const topic = [
  { id: hidden, title: "Hidden title", visible: false },
  { id: visible, title: "Visible 雪", visible: true },
];
const lesson = [hidden, visible, visible].map((topic_id, i) => ({
  id: String(i + 1), title: "Lesson " + i, topic_id, stage: "Open",
}));
const fixture = await start(root, {
  version: 1, rows: { topic, lesson }, next: { topic: "9007199254740994", lesson: "4" },
});
const local = (route, options) => fetch(new URL(route, fixture.baseURL), {
  ...options, redirect: "error", signal: AbortSignal.timeout(10000),
});
async function post(route, data, status) {
  const csrf = await local("/api/session/csrf");
  assert.equal(csrf.status, 200);
  const response = await local(route, {
    method: "POST", body: JSON.stringify(data),
    headers: {
      "content-type": "application/json", "x-csrf-token": (await csrf.json()).token,
      cookie: csrf.headers.get("set-cookie").split(";")[0],
    },
  });
  assert.equal(response.status, status);
  await response.text();
  return response.headers;
}
try {
  const email = "reader@example.test", password = randomBytes(16).toString("hex");
  await post("/api/member", { email, active: true, password }, 201);
  const session = await post("/api/session", { login: email, password }, 200);
  const headers = { cookie: session.get("set-cookie").split(";")[0], ...Object.fromEntries([header]) };
  assert.equal((await local("/api/topic/" + hidden, { headers })).status, 404);
  const response = await local(endpoint, { method, headers });
  assert.equal(response.status, 200);
  const body = Buffer.from(await response.arrayBuffer());
  assert.ok(!body.includes("Hidden title"));
  run([], body);

  // The IDs round to the same JS Number. Let the generated Rust client
  // request each one and decode the unmodified bytes from the server.
  for (const id of [hidden, visible]) {
    const [verb, route, pin] = JSON.parse(run(["--request", id]));
    assert.deepEqual([verb, route, pin], [
      "GET", "/api/lesson/window?page=1&filter.topic_id=" + id + "&labels=page", header,
    ]);
    const filtered = await local(route, { method: verb, headers });
    assert.equal(filtered.status, 200);
    const bytes = Buffer.from(await filtered.arrayBuffer());
    assert.ok(!bytes.includes("Hidden title"));
    run(["--decode", id], bytes);
  }
  // Compare one ordinary filtered window with a complete preview of the same
  // two readable lessons. Count raw response bodies, without HTTP headers.
  async function measure(args, expectedPath, status = 200) {
    const [verb, route, pin] = JSON.parse(run(args));
    assert.deepEqual([verb, route, pin], ["GET", expectedPath, header]);
    const response = await local(route, { method: verb, headers });
    assert.equal(response.status, status);
    const bytes = Buffer.from(await response.arrayBuffer());
    assert.ok(!bytes.includes("Hidden title"));
    run([...args, String(response.status)], bytes);
    return bytes.length;
  }
  const preview = (id, limit, status) => measure(
    ["--links", id, String(limit)], `/api/topic/${id}/links?limit=${limit}`, status,
  );
  await preview(hidden, 25, 404);
  const window = await measure(["--window", visible], "/api/lesson/window?page=1&filter.topic_id=" + visible);
  const counts = await preview(visible, 0);
  const first = await preview(visible, 1);
  const complete = await preview(visible, 25);
  console.log("Lesson response body bytes", JSON.stringify({ window, counts, first, complete }));
} finally {
  await stop(fixture);
}
