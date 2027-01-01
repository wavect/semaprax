import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
const here = path.dirname(fileURLToPath(import.meta.url)), data = path.join(here, "http-data");
fs.mkdirSync(data);
fs.writeFileSync(path.join(here, "schema.js"), `export const app={title:"Contracts"}; export const enums={}; export const account={entity:"account",login:"name",allowed:()=>true}; export const entities=[{name:"Account",path:"account",fields:[{name:"name",type:"string"}]},{name:"Booking",path:"booking",fields:[{name:"room",type:"int"},{name:"start",type:"int"},{name:"end",type:"int"}],constraints:[{name:"no_overlap",other:"booking",fields:["start"],test:(r,o)=>r.room!==o.room||r.end<=o.start||r.start>=o.end}]}];`);
const child = spawn(process.execPath, [path.join(here, "server.mjs"), "--port", "0", "--data", data, "--setup"], { stdio: ["ignore", "pipe", "pipe"] });
let diagnostics = ""; child.stderr.on("data", (c) => { diagnostics += c; });
try {
  const base = await new Promise((resolve, reject) => {
    let output = "";
    const timer = setTimeout(() => reject(new Error("startup timeout " + diagnostics)), 10000);
    child.on("exit", () => { clearTimeout(timer); reject(new Error("startup exit " + diagnostics)); });
    child.stdout.on("data", (c) => { output += c; const match = /listening on (http:\/\/[^/]+)\//.exec(output); if (match) { clearTimeout(timer); resolve(match[1]); } });
  });
  let sid = "", seed = "", token = "";
  const refresh = async () => {
    const response = await fetch(base + "/api/session/csrf", { headers: sid ? { cookie: sid } : {} });
    seed = response.headers.get("set-cookie").split(";")[0]; token = (await response.json()).token;
  };
  const call = (method, route, body, csrf = token, pin) => fetch(base + "/api/" + route, { method, headers: { ...(pin === undefined ? {} : { "x-semaprax-session": pin }), cookie: [sid, seed].filter(Boolean).join("; "), "x-csrf-token": csrf, "content-type": "application/json" }, body: body === undefined ? undefined : JSON.stringify(body) });
  async function sessionPin() {
    const response = await call("GET", "session");
    assert.equal(response.status, 200);
    const pin = response.headers.get("x-semaprax-session");
    assert.match(pin, /^[a-f0-9]{64}$/);
    assert.ok(!sid || pin !== sid.slice(4));
    assert.notEqual(pin, token);
    return pin;
  }
  await refresh();
  const setup = await sessionPin();
  assert.equal((await call("POST", "account", { name: "owner", password: "long-password" }, "")).status, 403);
  assert.equal((await call("POST", "account", { name: "owner", password: "long-password" })).status, 201);
  assert.equal((await call("GET", "booking")).status, 401);
  const response = await call("POST", "session", { login: "owner", password: "long-password" });
  assert.equal(response.status, 200); sid = response.headers.get("set-cookie").split(";")[0];
  assert.equal((await call("POST", "booking", { room: 1, start: 0, end: 10 })).status, 403, "pre-login token is stale");
  await refresh();
  assert.equal((await call("POST", "booking", { room: 1, start: 0, end: 10 })).status, 201);
  const first = await sessionPin();
  assert.notEqual(first, setup);
  assert.equal((await call("GET", "booking", undefined, token, setup)).status, 401);
  assert.equal((await call("GET", "booking", undefined, token, first)).status, 200);
  assert.equal((await call("GET", "booking", undefined, token, "malformed")).status, 401);
  assert.equal((await call("DELETE", "booking/1", undefined, "", first)).status, 403);

  // The same account can sign in again. Its new cookie must not accept
  // a precondition from the earlier session, even with fresh CSRF.
  const second = await call("POST", "session", { login: "owner", password: "long-password" });
  assert.equal(second.status, 200);
  sid = second.headers.get("set-cookie").split(";")[0];
  await refresh();
  const live = await sessionPin();
  assert.notEqual(live, first);
  const original = await (await call("GET", "booking/1/history")).text();
  const booking = { room: 2, start: 5, end: 9 };
  for (const [method, route, body] of [
    ["GET", "booking/1"], ["GET", "booking/1/history"], ["GET", "booking?format=csv"],
    ["GET", "audit"], ["POST", "booking", booking], ["PUT", "booking/1", booking],
    ["DELETE", "booking/1"], ["DELETE", "session"],
  ]) {
    const stale = await call(method, route, body, token, first);
    assert.equal(stale.status, 401, method + " " + route);
    assert.equal(stale.headers.has("set-cookie"), false);
  }
  assert.equal(await sessionPin(), live);
  assert.equal(await (await call("GET", "booking/1/history")).text(), original);
  assert.equal((await (await call("GET", "booking")).json()).length, 1);
  const before = fs.readFileSync(path.join(data, "db.json"), "utf8");
  assert.equal((await call("POST", "booking", { room: 1, start: 9, end: 12 })).status, 400);
  assert.equal(fs.readFileSync(path.join(data, "db.json"), "utf8"), before, "rejected constraint must leave persistent rows unchanged");
  assert.equal((await call("POST", "booking", { room: 1, start: 10, end: 12 })).status, 201);
  assert.equal((await call("PUT", "booking/1", { room: 1, start: 0, end: 11 })).status, 400);
  assert.equal((await call("DELETE", "booking/1", undefined, "0".repeat(64))).status, 403);
  for (let n = 0; n < 5; n++) assert.equal((await call("POST", "session", { login: "unknown", password: "bad" })).status, 401);
  const limited = await call("POST", "session", { login: "unknown", password: "bad" });
  assert.equal(limited.status, 429); assert.equal(limited.headers.get("retry-after"), "60");
  const bound = await call("DELETE", "session", undefined, token, live);
  assert.equal(bound.status, 204);
  assert.equal(bound.headers.has("set-cookie"), false, "late response must not clear a newer cookie");
  assert.equal((await call("GET", "session")).status, 401);
  assert.equal((await call("GET", "booking", undefined, token, live)).status, 401);
  // An unbound client still receives cookie expiry.
  sid = response.headers.get("set-cookie").split(";")[0];
  await refresh();
  const legacy = await call("DELETE", "session");
  assert.equal(legacy.status, 204);
  assert.match(legacy.headers.get("set-cookie"), /Max-Age=0/);
  assert.equal((await call("GET", "booking")).status, 401);
} finally {
  if (child.exitCode === null) { const stopped = new Promise((resolve) => child.once("exit", resolve)); child.kill("SIGTERM"); await stopped; }
  fs.rmSync(data, { recursive: true, force: true });
}
console.log("v3 HTTP contracts passed");
