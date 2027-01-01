// node routes.mjs /path/to/generated/routes (Node.js 22+ and Playwright)
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { chromium } from "@playwright/test";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3, "usage: node routes.mjs GENERATED_ROOT");
const fixture = await start(resolve(process.argv[2]));
const { baseURL, dataDir } = fixture;
const password = "routes-local-password";
const owner = "owner@example.test", viewer = "viewer@example.test";
let browser;

// This client is independent of the browser cookie jar.
async function request(method, path, status, { cookie = "", body, headers = {}, csrf = true } = {}) {
  const all = { cookie, ...headers };
  if (method !== "GET" && csrf) {
    const seed = await request("GET", "api/session/csrf", 200, { cookie });
    all.cookie = [cookie, seed.cookie].filter(Boolean).join("; ");
    all["x-csrf-token"] = seed.data.token;
  }
  if (body !== undefined) all["content-type"] = "application/json";
  const res = await fetch(new URL(path, baseURL), {
    method, headers: all, body: body === undefined ? undefined : JSON.stringify(body),
    redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const text = await res.text();
  assert.equal(res.status, status, `${method} ${path}: ${res.status} ${text}`);
  return { headers: res.headers, data: text ? JSON.parse(text) : null,
    cookie: res.headers.get("set-cookie")?.split(";")[0] };
}
const login = async email => (await request("POST", "api/session", 200, {
  body: { login: email, password },
})).cookie;
const snapshot = () => ["state.json", "audit.jsonl"].map(name => readFileSync(join(dataDir, name)));
async function refuse(method, path, status, options) {
  const before = snapshot();
  await request(method, path, status, options);
  const after = snapshot();
  for (let i = 0; i < before.length; i++) assert.ok(before[i].equals(after[i]), `${method} ${path} mutated state`);
}

try {
  await request("POST", "api/member", 201, { body: { email: owner, password, active: true, viewer: false } });
  const sid = await login(owner);
  await request("POST", "api/member", 201, { cookie: sid, body: { email: viewer, password, active: true, viewer: true } });
  await request("POST", "api/article", 201, { cookie: sid, body: { title: "Visible", visible: true } });
  await request("POST", "api/article", 201, { cookie: sid, body: { title: "Hidden", visible: false } });
  await request("POST", "api/task", 201, { cookie: sid, body: { title: "Work", points: 1 } });
  await request("POST", "api/task", 201, { cookie: sid, body: { title: "Private", points: 9 } });
  const reader = await login(viewer);
  assert.deepEqual((await request("GET", "articles/1", 200)).data, { title: "Visible" });
  await refuse("GET", "articles/2", 404);
  await refuse("GET", "tasks/1", 401);
  assert.deepEqual((await request("GET", "tasks/1", 200, { cookie: sid })).data, { title: "Work" });
  await refuse("GET", "tasks/2", 404, { cookie: reader });
  const amount = { input_amount: 2 };
  const initialRow = await request("GET", "api/task/1", 200, { cookie: sid });
  const tag = initialRow.headers.get("x-semaprax-row");
  assert.ok(tag);
  const guarded = { cookie: sid, body: amount, headers: { "x-semaprax-if-row": tag } };
  for (const [method, path, status, options] of [
    ["POST", "tasks/1/add", 401, { body: amount }],
    ["POST", "tasks/1/add", 403, { cookie: reader, body: amount }],
    ["POST", "tasks/2/add", 404, { cookie: reader, body: amount }],
    ["POST", "tasks/1/add", 403, { cookie: sid, body: amount, csrf: false }],
    ["POST", "tasks/1/add", 412, { cookie: sid, body: amount, headers: { "x-semaprax-source": "stale" } }],
    ["POST", "tasks/1/add", 400, { cookie: sid, body: { input_amount: 0 } }],
    ["POST", "tasks/1/add", 400, { cookie: sid, body: { input_amount: 2, my_viewer: false } }],
    ["POST", "tasks/1/add", 400, { cookie: sid, body: { input_amount: 2, me: 1 } }],
    ["POST", "tasks/01/add", 404, { cookie: sid, body: amount }],
    ["POST", "tasks/1/add?alias", 404, { cookie: sid, body: amount }],
    ["POST", "tasks/1/add/", 404, { cookie: sid, body: amount }],
    ["POST", "tasks/1/%61dd", 404, { cookie: sid, body: amount }],
    ["POST", "tasks/1/add", 401, { cookie: sid, body: amount, headers: { "x-semaprax-session": "0".repeat(64) } }],
    ["GET", "tasks/1/add", 405, { cookie: sid }],
    ["POST", "articles/1", 405, { cookie: sid, body: {} }],
    ["POST", "api/task/1/actions/add", 404, { cookie: sid, body: amount }],
    ["POST", "api/task/1/actions/add/guarded", 404, { cookie: sid, body: amount }],
    ["GET", "private-helper/1", 404, { cookie: sid }],
  ]) await refuse(method, path, status, options);

  browser = await chromium.launch({ headless: true });
  const page = await browser.newPage();
  await page.goto(baseURL);
  const result = await page.evaluate(async ({ owner, password }) => {
    async function post(path, body) {
      const csrf = await fetch("/api/session/csrf");
      const { token } = await csrf.json();
      const response = await fetch(path, { method: "POST", headers: {
        "content-type": "application/json", "x-csrf-token": token,
      }, body: JSON.stringify(body) });
      return { status: response.status, data: await response.json() };
    }
    const login = await post("/api/session", { login: owner, password });
    const action = await post("/tasks/1/add", { input_amount: 2 });
    return { login, action };
  }, { owner, password });
  assert.equal(result.login.status, 200);
  assert.equal(result.action.status, 200);
  assert.equal(result.action.data.title, "Work");
  assert.equal(result.action.data.points, 3);
  assert.equal((await request("GET", "api/task/1", 200, { cookie: sid })).data.points, 3);
  await refuse("POST", "tasks/1/add", 412, guarded);
  const fresh = await request("GET", "api/task/1", 200, { cookie: sid });
  guarded.headers["x-semaprax-if-row"] = fresh.headers.get("x-semaprax-row");
  assert.equal((await request("POST", "tasks/1/add", 200, guarded)).data.points, 5);
  await request("DELETE", "api/session", 204, { cookie: sid });
  await refuse("POST", "tasks/1/add", 401, { cookie: sid, body: amount });
  console.log("Explicit routes: browser action, independent HTTP policies and refusal isolation passed");
} finally {
  if (browser) await browser.close();
  await stop(fixture);
}
