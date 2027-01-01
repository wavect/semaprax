// node setup.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, rmdirSync } from "node:fs";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { once } from "node:events";

const script = resolve(process.argv[2], "server.mjs");
const dir = mkdtempSync(join(tmpdir(), "workboard-setup-"));

function refuse(...flags) {
  const data = join(dir, "absent");
  const result = spawnSync(process.execPath, [script, "--data", data, "--setup", ...flags],
    { timeout: 5000, encoding: "utf8" });
  assert.ifError(result.error);
  assert.equal(result.status, 2, JSON.stringify(flags) + " " + result.stderr);
  assert.doesNotMatch(result.stdout, /listening on/);
  assert.equal(existsSync(data), false, JSON.stringify(flags));
}

async function serve(host, data, check) {
  const server = spawn(process.execPath, [script, "--setup", "--data", data, "--host", host, "--port", "0"],
    { stdio: ["ignore", "pipe", "inherit", "ipc"] });
  try {
    const base = await new Promise((ok, fail) => {
      let output = "";
      const timer = setTimeout(() => fail(new Error("startup timeout " + output)), 10000);
      server.once("error", fail);
      server.once("exit", code => { clearTimeout(timer); fail(new Error("server exit " + code)); });
      server.stdout.on("data", chunk => {
        output += chunk;
        const match = /listening on (http:\/\/\S+\/)/.exec(output);
        if (match) { clearTimeout(timer); ok(match[1]); }
      });
    });
    const address = host === "::1" ? "[::1]" : "127.0.0.1";
    const { origin, port } = new URL(base);
    assert.ok(Number(port) > 0);
    assert.equal(base, `http://${address}:${port}/`);

    // Connect only to the verified loopback URL. Pass the original target
    // through unchanged, even for absolute and network-path references.
    async function call(status, path, headers = {}, method = "GET", body) {
      const res = await new Promise((ok, fail) => {
        request(base, { path, headers, method, agent: false, signal: AbortSignal.timeout(10000) }, ok)
          .on("error", fail).end(JSON.stringify(body));
      });
      let text = "";
      for await (const chunk of res) text += chunk;
      assert.equal(res.statusCode, status, method + " " + path + " " + text);
      assert.equal(res.headers["strict-transport-security"], undefined);
      return { text, cookie: res.headers["set-cookie"]?.[0].split(";")[0] };
    }

    await call(200, "/");
    await call(403, "/", { host: "other.invalid", "x-forwarded-host": new URL(base).host });
    await call(403, "/api/session", { host: address + ":0" });
    await call(403, "/api/session", { host: "localhost:" + port });
    await call(403, "/api/session", { origin: origin.replace("http:", "https:") });
    await call(403, "/api/session", { origin: "http://" + address + ":0" });
    await call(403, "/api/session", { origin: "null" });
    await call(403, "/", ["Host", new URL(base).host, "Host", "other.invalid"]);
    await call(403, "/", { origin: [origin, origin] });
    for (const target of ["http://other.invalid/api/session", "//other.invalid/api/session", "/\\other.invalid/api/session"])
      await call(403, target);
    await check(call, origin, data);
  } finally {
    if (server.connected) {
      const exited = once(server, "exit");
      server.send("semaprax.webapp.stop.v1");
      const timer = setTimeout(() => server.kill("SIGKILL"), 5000);
      try { assert.deepEqual(await exited, [0, null]); } finally { clearTimeout(timer); }
    }
  }
}

const session = "/api/session", member = "/api/member";
async function openSetup(call, origin) {
  assert.deepEqual(JSON.parse((await call(200, session, { origin })).text), { setup: true });
}

async function lifecycle(call, origin, data) {
  await openSetup(call, origin);
  const owner = { email: "owner@example.test", active: true, viewer: false };
  const password = "workboard-setup";
  const seed = await call(200, session + "/csrf");
  const headers = { origin, "content-type": "application/json", cookie: seed.cookie,
    "x-csrf-token": JSON.parse(seed.text).token };
  await call(403, member, { ...headers, "x-csrf-token": "" }, "POST", owner);
  await call(403, member, { ...headers, origin: "http://other.invalid" }, "POST", owner);
  await call(201, member, headers, "POST", owner);
  await openSetup(call, origin);

  // Fail after preparing the password but before publishing state.json.
  const snapshot = () => readFileSync(join(data, "state.json"), "utf8");
  const before = snapshot(), blocker = join(data, "state.json.tmp");
  const setPassword = status => call(status, member + "/1", headers, "PUT", { ...owner, password });
  mkdirSync(blocker);
  try { await setPassword(500); } finally { rmdirSync(blocker); }
  assert.equal(snapshot(), before);
  await openSetup(call, origin);
  await setPassword(200);
  await call(401, session);
  await call(403, "/", { host: "other.invalid" });

  const login = await call(200, session, headers, "POST", { login: owner.email, password });
  const signed = await call(200, session + "/csrf", { cookie: login.cookie });
  await call(204, member + "/1", { origin, cookie: login.cookie + "; " + signed.cookie,
    "x-csrf-token": JSON.parse(signed.text).token }, "DELETE");
  const state = JSON.parse(snapshot());
  assert.deepEqual(JSON.parse(state.auth).passwords, {});
  assert.deepEqual(JSON.parse(state.db).rows.member, []);
  await call(401, session);
  await call(401, member, headers, "POST", { ...owner, password });
}

try {
  for (const host of ["0.0.0.0", "::", "192.0.2.1", "::ffff:127.0.0.1"])
    refuse("--host", host, "--port", "0");
  for (const port of ["-1", "65536", "1e3"]) refuse("--port", port);
  refuse("--https-origin", "https://127.0.0.1", "--tls-cert", "unused", "--tls-key", "unused");
  await serve("localhost", join(dir, "localhost"), openSetup);
  await serve("::1", join(dir, "ipv6"), openSetup);
  const data = join(dir, "ipv4");
  await serve("127.0.0.1", data, lifecycle);
  // A new, explicitly requested setup process can bootstrap the empty store.
  await serve("127.0.0.1", data, openSetup);
  console.log("Workboard loopback setup, origin, CSRF and password publication checks passed");
} finally { rmSync(dir, { recursive: true, force: true }); }
