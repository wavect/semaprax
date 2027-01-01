// node require-projection.mjs /path/to/generated/workboard /path/to/generated/booking
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { request } from "node:http";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { start, stop } from "./tests/fixture.mjs";

const root = resolve(process.argv[2]);
const { sourceDigest, projectionDigest } = await import(pathToFileURL(join(root, "schema.js")));
const source = "x-semaprax-source", projection = "x-semaprax-projection";
const pins = { [source]: sourceDigest, [projection]: projectionDigest };
const fixture = await start(root, undefined, { requireProjection: true });
const url = path => new URL(path, fixture.baseURL);
const files = () => readdirSync(fixture.dataDir, { withFileTypes: true })
  .map(e => [e.name, e.isFile() ? createHash("sha256").update(readFileSync(join(fixture.dataDir, e.name))).digest("hex") : null])
  .sort(([a], [b]) => a.localeCompare(b));
async function call(path, status, options = {}) {
  const res = await fetch(url(path), { ...options, redirect: "error", signal: AbortSignal.timeout(10000) });
  const text = await res.text();
  assert.equal(res.status, status, `${options.method || "GET"} ${path}: ${text}`);
  return { status: res.status, headers: res.headers, text };
}
function duplicate(path, headers) {
  return new Promise((ok, fail) => {
    const req = request(url(path), { method: "POST", headers: { ...headers, [projection]: [projectionDigest, projectionDigest] } }, res => {
      let text = "";
      res.setEncoding("utf8");
      res.on("data", chunk => { text += chunk; });
      res.on("error", fail);
      res.on("end", () => ok({ status: res.statusCode, headers: res.headers, text }));
    });
    req.on("error", fail);
    req.setTimeout(5000, () => req.destroy(new Error("request timed out")));
    req.end("{}");
  });
}
function rejected(status, marker, cookie, text) {
  assert.equal(status, 412);
  assert.equal(marker, "1");
  assert.equal(cookie, null);
  assert.deepEqual(JSON.parse(text), { error: "Application changed. Reload this page." });
}
try {
  await call("api/~ready", 204);
  await call("api/~ready", 204, { method: "HEAD" });
  await call("api/~ready", 412, { headers: { [projection]: "invalid" } });
  await call("/", 200);
  await call("schema.js", 200);
  const seed = await call("api/session/csrf", 200, { headers: pins });
  const seedCookie = seed.headers.get("set-cookie").split(";")[0];
  const csrf = JSON.parse(seed.text).token;
  const headers = { ...pins, cookie: seedCookie, "x-csrf-token": csrf, "content-type": "application/json" };
  const account = { email: "owner@example.test", password: "workboard-passphrase", active: true, viewer: false };
  await call("api/member", 201, { method: "POST", headers, body: JSON.stringify(account) });
  const signed = await call("api/session", 200, { method: "POST", headers,
    body: JSON.stringify({ login: account.email, password: account.password }) });
  const cookie = signed.headers.get("set-cookie").split(";")[0];
  const authenticated = { ...headers, cookie: [cookie, seedCookie].join("; "),
    "x-csrf-token": signed.headers.get("x-csrf-token") };
  await call("api/task", 201, { method: "POST", headers: authenticated,
    body: JSON.stringify({ title: "Shared", points: 2, stage: "Open", review: "Open" }) });
  const before = files();
  const variants = [{}, { [source]: sourceDigest }, { [projection]: "invalid" },
    { [projection]: "sha256:" + "0".repeat(64) }, { ...pins, [source]: "invalid" } ];
  for (const variant of variants) {
    for (const [path, method, body] of [
      ["api/session/csrf", "GET"], ["api/session", "GET"], ["api/task/1", "GET"],
      ["api/session", "POST", JSON.stringify({ login: account.email, password: account.password })],
      ["api/session", "DELETE"], ["api/task?format=csv", "GET"], ["api/task/1/actions/add_point", "POST", "{}"],
    ]) {
      const requestHeaders = { ...authenticated, ...variant };
      if (!Object.hasOwn(variant, source)) delete requestHeaders[source];
      if (!Object.hasOwn(variant, projection)) delete requestHeaders[projection];
      const res = await call(path, 412, { method, headers: requestHeaders, body });
      rejected(res.status, res.headers.get("x-semaprax-source-mismatch"), res.headers.get("set-cookie"), res.text);
    }
  }
  const dup = await duplicate("api/task/1/actions/add_point", authenticated);
  rejected(dup.status, dup.headers["x-semaprax-source-mismatch"], dup.headers["set-cookie"] ?? null, dup.text);
  assert.deepEqual(files(), before);
  await call("api/task", 401, { headers: pins });
  await call("api/task/1/actions/add_point", 403, { method: "POST", headers: { ...pins, cookie }, body: "{}" });
  await call("api/task/1", 200, { headers: { ...pins, cookie } });
  await call("api/task/1/actions/add_point", 200, { method: "POST", headers: authenticated, body: "{}" });

  // Serving-only policy must not be accepted by offline commands or touch data.
  for (const flags of [["--self-test"], ["--self-test-offline"], ["--init-account"], ["--backup-to", join(fixture.dataDir, "copy")]]) {
    const prior = files();
    const data = flags.includes("--self-test-offline") ? [] : ["--data", join(fixture.dataDir, "absent")];
    const result = spawnSync(process.execPath, [join(root, "server.mjs"), ...data,
      "--require-projection", ...flags], { encoding: "utf8", timeout: 5000 });
    assert.ifError(result.error);
    assert.equal(result.status, 2, JSON.stringify(flags));
    assert.equal(existsSync(join(fixture.dataDir, "absent")), false);
    assert.deepEqual(files(), prior);
  }
} finally { await stop(fixture); }

const optional = await start(root);
try {
  const response = await fetch(new URL("api/session/csrf", optional.baseURL), { signal: AbortSignal.timeout(10000) });
  assert.equal(response.status, 200);
  await response.text();
} finally { await stop(optional); }

// The deployment check is independent of whether the app has accounts.
const booking = resolve(process.argv[3]);
const schema = await import(pathToFileURL(join(booking, "schema.js")));
const publicSite = await start(booking, undefined, { requireProjection: true });
try {
  const endpoint = new URL("api/booking", publicSite.baseURL);
  for (const [headers, expected] of [[{}, 412], [pins, 412], [{ [projection]: schema.projectionDigest }, 200]]) {
    const response = await fetch(endpoint, { headers, signal: AbortSignal.timeout(10000) });
    assert.equal(response.status, expected);
    if (expected === 200) assert.deepEqual(await response.json(), []);
    else rejected(response.status, response.headers.get("x-semaprax-source-mismatch"),
      response.headers.get("set-cookie"), await response.text());
  }
} finally { await stop(publicSite); }
console.log("Required projection pins, refusals and optional default passed");
