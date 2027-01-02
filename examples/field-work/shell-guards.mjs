// Exercise the generated field server through its CLI and HTTP surface.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readdirSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { password, start, succeed } from "../support-desk/client.mjs";

const args = process.argv.slice(2);
assert.ok(args.length === 2 && args.every(isAbsolute),
  "usage: node shell-guards.mjs ABSOLUTE_GENERATED_FIELD_SITE ABSOLUTE_EMPTY_SCRATCH");
const [site, scratch] = args;
assert.deepEqual(readdirSync(scratch), []);
const data = join(scratch, "data");
const email = "admin@example.test";
const input = JSON.stringify({ email, active: true, admin: true, supervisor: false, team: 0, password: password(email) });
const pinned = ["--pin-assets"];
const enabled = [...pinned, "--offline-shell"];

for (const flags of [
  ["--offline-shell"],
  ...["--setup", "--render-dashboard", "--self-test", "--init-account"].map(mode => [...enabled, mode]),
  [...enabled, "--host", "0.0.0.0", "--port", "0"],
]) {
  const run = spawnSync(process.execPath, [join(site, "server.mjs"), "--data", data, ...flags],
    { input, encoding: "utf8", timeout: 10_000, killSignal: "SIGKILL" });
  assert.ifError(run.error);
  assert.ok(run.status > 0, flags.join(" "));
  assert.match(run.stderr + run.stdout, /offline-shell/, flags.join(" "));
  assert.deepEqual(readdirSync(scratch), [], flags.join(" "));
}

succeed(site, ["--init-account", "--data", data], input);
const routes = ["/offline/", "/offline/worker.js"];
let pinnedRoot;
for (const flags of [[], pinned, enabled]) {
  const server = await start(site, data, flags);
  const request = (route, method = "GET") =>
    server.fetch(route, { method, redirect: "manual", signal: AbortSignal.timeout(5000) });
  try {
    const root = await request("/");
    assert.equal(root.status, 200);
    assert.ok(!root.text.includes("spx-offline"));
    if (flags === pinned) pinnedRoot = root.bytes;
    if (flags !== enabled) {
      for (const route of routes) assert.equal((await request(route)).status, 404, route);
      continue;
    }
    assert.deepEqual(root.bytes, pinnedRoot);
    for (const route of routes) {
      const get = await request(route);
      assert.equal(get.status, 200, route);
      assert.ok(get.bytes.length > 0);
      if (route === "/offline/") {
        assert.match(get.text, /<aside id="spx-offline"><\/aside>/);
      } else {
        assert.match(get.headers.get("content-type"), /^(application|text)\/javascript(?:;|$)/i);
        assert.match(get.headers.get("cache-control"), /\bno-store\b/i);
      }
      const head = await request(route, "HEAD");
      assert.equal(head.status, 200, route);
      assert.equal(head.bytes.length, 0);
      assert.equal(head.headers.get("content-type"), get.headers.get("content-type"));
      for (const [target, method] of [[route + "?v=1", "GET"], [route.replace("o", "%6f"), "GET"], [route, "POST"]]) {
        const reply = await request(target, method);
        assert.equal(reply.status, 404, method + " " + target);
      }
    }
    assert.equal((await request("/offline/model.mjs")).status, 404);
  } finally {
    await server.stop();
  }
}
console.log("field-work offline shell guards passed");
