// Boundary check of a separately served UI. Needs no browser.
//   node split-check.mjs <site from support-desk.spx>
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { Desk, SERVE, member, password, start, succeed } from "./client.mjs";
import { splitSite, startProxy } from "./split.mjs";

if (process.argv.length !== 3) {
  console.error("usage: node split-check.mjs <support-desk site>");
  process.exit(2);
}
const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "semaprax-desk-split-")));
let desk = null, proxy = null;
// fetch() normalizes paths and owns Host, so send hostile requests directly.
const raw = (url, target, { method = "GET", headers = {} } = {}) => new Promise((resolve, reject) => {
  const { hostname, port } = new URL(url);
  http.request({ hostname, port, path: target, method, headers, agent: false }, (reply) => {
    reply.resume();
    reply.on("end", () => resolve(reply.statusCode));
  }).on("error", reject).end();
});

try {
  const { frontend, backend } = splitSite(path.resolve(process.argv[2]), root), data = path.join(root, "data");
  const OPS = "ops@example.test", LEAD = "lead@one.test";
  succeed(backend, ["--init-account", "--data", data], JSON.stringify({ ...member(OPS, 0, "Operator"), password: password(OPS) }));
  desk = await start(backend, data, SERVE);
  proxy = await startProxy(frontend, desk.url);
  const edge = new Desk(null, proxy.url);

  // The two roots are really separate.
  for (const name of ["/", "/app.js", "/style.css"]) {
    assert.equal(await raw(desk.url, name), 404, `backend must not serve ${name}`);
    assert.equal(await raw(proxy.url, name), 200, `proxy must serve ${name}`);
  }

  // Sign-in, a write, a read and live updates all cross the proxy.
  const ops = await edge.signIn(OPS);
  const hired = await edge.create(ops, "member", { ...member(LEAD, 1, "Lead"), password: password(LEAD) });
  assert.equal(hired.status, 201, hired.text);
  const lead = await edge.signIn(LEAD), live = await edge.follow(lead);
  const contact = await edge.create(lead, "contact", { tenant: 1, member_id: lead.id, name: "Lead One" });
  assert.equal(contact.status, 201, contact.text);
  const row = { tenant: 1, contact_id: contact.value.id, member_id: lead.id, subject: "Through the proxy", details: "Separate roots.", priority: "Normal", stage: "Open", requester: 0, resolution: "" };
  const made = await edge.create(lead, "ticket", row);
  assert.equal(made.status, 201, made.text);
  await live.until(({ entity, row: seen }) => entity === "ticket" && seen?.subject === row.subject);
  live.close();

  // Foreign callers are refused even with a valid session and CSRF token.
  const port = new URL(proxy.url).port;
  const forged = async (extra) => edge.send("POST", "/api/ticket/once", { ...(await edge.prepare(lead, "ticket")), ...extra }, row);
  for (const origin of ["https://evil.example", "null", `http://localhost:${port}`, desk.url]) {
    assert.equal((await forged({ origin })).status, 403, origin);
  }
  assert.equal(await raw(proxy.url, "/api/session", { headers: { "sec-fetch-site": "cross-site" } }), 403);
  assert.equal(await raw(proxy.url, "/", { headers: { host: `evil.example:${port}` } }), 403);
  const tickets = await edge.get(lead, "/api/ticket");
  assert.equal(tickets.value.length, 1, "a refused request must not create a ticket");
  assert.equal((await forged({ origin: proxy.url })).status, 201);

  // Only listed routes and methods pass.
  for (const target of ["/server.mjs", "/data/state.json", "/api", "/api/audit", "/api/~ready", "/api/ticket/", "/api//ticket",
    "/api/ticket/../audit", "/api/%61udit", "/%2e%2e/server.mjs", "//evil.example/", "http://evil.example/"]) {
    assert.equal(await raw(proxy.url, target), 404, target);
  }
  assert.equal(await raw(proxy.url, "/", { method: "POST" }), 405);
  assert.equal(await raw(proxy.url, "/api/ticket", { method: "PATCH" }), 405);
  await assert.rejects(startProxy(frontend, "http://192.0.2.1:80"), /loopback/);

  // The UI survives a backend outage and API calls fail clearly.
  await desk.stop();
  assert.equal(await raw(proxy.url, "/"), 200);
  assert.equal(await raw(proxy.url, "/api/session"), 502);
  console.log("support-desk-split-ok");
} finally {
  await proxy?.stop();
  await desk?.stop();
  fs.rmSync(root, { recursive: true, force: true });
}
