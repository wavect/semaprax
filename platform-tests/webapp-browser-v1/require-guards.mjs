// node require-guards.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

const root = resolve(process.argv[2]);
const task = "task/1", action = "/actions/add_points", guarded = task + action + "/guarded";
const row = points => ({ title: "Work", points, stage: "Open", review: "Open" });
const amount = { input_amount: 2 };
const password = "workboard-local", owner = "owner@example.test", viewer = "viewer@example.test";
const member = email => ({ email, password, active: true, viewer: email === viewer });

async function exercise(requireRowGuards) {
  const fixture = await start(root, undefined, { requireRowGuards });
  const read = name => readFileSync(join(fixture.dataDir, name));
  const request = async (method, path, status, cookie = "", data, tag, csrf = true) => {
    const headers = { cookie };
    if (method !== "GET" && csrf) {
      const seed = await request("GET", "session/csrf", 200, cookie);
      headers.cookie = [cookie, seed.cookie].filter(Boolean).join("; ");
      headers["x-csrf-token"] = seed.data.token;
    }
    if (data !== undefined) headers["content-type"] = "application/json";
    if (tag !== undefined) headers["X-Semaprax-If-Row"] = tag;
    const res = await fetch(fixture.baseURL + "api/" + path, {
      method, headers, body: JSON.stringify(data), redirect: "error", signal: AbortSignal.timeout(10000),
    });
    const text = await res.text();
    assert.equal(res.status, status, method + " " + path + " returned " + res.status);
    return { headers: res.headers, data: text && JSON.parse(text), cookie: res.headers.get("set-cookie")?.split(";")[0] };
  };
  const login = async email => (await request("POST", "session", 200, "", { login: email, password })).cookie;
  try {
    await request("POST", "member", 201, "", member(owner));
    const sid = await login(owner);
    await request("POST", "task", 201, sid, row(1));
    const detail = async points => {
      const { headers, data } = await request("GET", task, 200, sid);
      assert.equal(data.points, points);
      assert.equal(headers.get("X-Semaprax-Require-Row"), requireRowGuards ? "1" : null);
      const tag = headers.get("X-Semaprax-Row");
      assert.match(tag, /^[0-9a-f]{64}$/);
      return tag;
    };
    const first = await detail(1);
    if (!requireRowGuards) {
      await request("PUT", task, 200, sid, row(2));
      await request("POST", task + action, 200, sid, amount);
      await detail(4);
      await request("DELETE", task, 204, sid);
      return;
    }

    await request("POST", "member", 201, sid, member(viewer));
    const reader = await login(viewer);
    await request("POST", "task", 201, sid, row(9)); // Hidden from the viewer.
    const refuse = async (...args) => {
      const snapshot = read("state.json"), audit = read("audit.jsonl");
      await request(...args);
      assert.ok(read("state.json").equals(snapshot), "refusal changed the snapshot");
      assert.ok(read("audit.jsonl").equals(audit), "refusal changed the audit log");
    };
    for (const [method, suffix, body] of [["PUT", "", row(2)], ["DELETE", "", undefined], ["POST", action, amount]]) {
      const path = task + suffix;
      await refuse(method, path, 401, "", body);
      await refuse(method, path, 403, sid, body, undefined, false);
      await refuse(method, path, 403, reader, body);
      await refuse(method, "task/2" + suffix, 404, reader, body);
      await refuse(method, path, 428, sid, body);
    }
    await refuse("POST", task + action, 428, sid, amount, first);
    await refuse("POST", guarded, 412, sid, amount);
    await refuse("POST", guarded, 412, sid, amount, "malformed");
    assert.equal(await detail(1), first);

    await request("PUT", task, 200, sid, row(2), first);
    const second = await detail(2);
    assert.notEqual(second, first);
    await refuse("PUT", task, 412, sid, row(3), first);
    await refuse("DELETE", task, 412, sid, undefined, first);
    await refuse("POST", guarded, 412, sid, amount, first);
    await refuse("POST", task + action, 428, sid, amount, first);
    await request("POST", guarded, 200, sid, amount, second);
    const third = await detail(4);
    const history = await request("GET", task + "/history", 200, sid);
    assert.deepEqual(history.data.map(entry => entry.action), ["create", "update", "update"]);
    await refuse("DELETE", task, 412, sid, undefined, second);
    await request("DELETE", task, 204, sid, undefined, third);
    await request("GET", task, 404, sid);
  } finally { await stop(fixture); }
}

await exercise(false);
await exercise(true);
console.log("Workboard optional and required row guards passed");
