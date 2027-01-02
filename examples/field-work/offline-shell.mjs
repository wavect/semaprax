// Opt-in browser regression for the installable offline shell (#4206).
//   node offline-shell.mjs ABSOLUTE_SITE ABSOLUTE_PLAYWRIGHT ABSOLUTE_EMPTY_SCRATCH [ABSOLUTE_SECOND_SITE]
// Both sites are generated from dashboard.spx, titled "Field work" and
// "Field work next". The browser profile and server data live in the scratch
// directory. Everything stays on loopback and nothing is downloaded.
//
// The generated server is reached directly for consent, cache inspection, the
// refusal after the flag is removed, the offline browser restart and removal.
// Playwright's page.route does not see service worker requests, so a loopback
// reverse proxy supplies the faults: a truncated asset during installation,
// an unreachable server and an HTTP refusal.
import assert from "node:assert/strict";
import { prepareRecords, recoverRecords } from "./device-records.mjs";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, rmSync } from "node:fs";
import { createServer, request } from "node:http";
import { createRequire } from "node:module";
import { createServer as createSocketServer } from "node:net";
import { isAbsolute, join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { Desk, password, succeed } from "../support-desk/client.mjs";

const values = process.argv.slice(2);
if (values.length < 3 || values.length > 4 || !values.every(isAbsolute)) {
  console.error("usage: node offline-shell.mjs ABSOLUTE_SITE ABSOLUTE_PLAYWRIGHT ABSOLUTE_EMPTY_SCRATCH [ABSOLUTE_SECOND_SITE]");
  process.exit(2);
}
const [site, playwright, scratch, second] = values;
assert.ok(existsSync(scratch) && readdirSync(scratch).length === 0, "scratch must be an existing empty directory");
const { chromium } = createRequire(import.meta.url)(playwright);

const SAVE = "Save offline copy", REMOVE = "Remove offline copy";
const READY = /Offline copy ready/, REMOVED = /Offline copy removed/, FAILED = /Could not save offline copy/;
const SHELL = /^semaprax-offline-v1-[0-9a-f]{64}$/;
const email = "admin@example.test";
const account = JSON.stringify({ email, active: true, admin: true, supervisor: false, team: 0, password: password(email) });
const desks = new Set(), contexts = new Set(), proxies = new Set();

const within = (promise, what, ms = 20_000) => {
  let timer;
  const late = new Promise((_, fail) => { timer = setTimeout(() => fail(new Error(what + " timed out")), ms); });
  return Promise.race([promise, late]).finally(() => clearTimeout(timer));
};
async function until(read, accept, what, ms = 10_000) {
  for (const end = Date.now() + ms; ;) {
    const value = await read();
    if (accept(value)) return value;
    if (Date.now() > end) assert.fail(what + ": " + JSON.stringify(value));
    await sleep(100);
  }
}
const sha256 = bytes => createHash("sha256").update(bytes).digest("hex");
const byUrl = (a, b) => (a.url < b.url ? -1 : 1);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
// A public read: no cookie, no session.
async function plain(url) {
  const reply = await fetch(url, { redirect: "manual", signal: AbortSignal.timeout(10_000) });
  return { status: reply.status, bytes: Buffer.from(await reply.arrayBuffer()) };
}
const freePort = () => new Promise((ok, fail) => {
  const probe = createSocketServer();
  probe.once("error", fail).listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => ok(port)); });
});

// The generated server on a chosen port, so a restart keeps the browser origin.
function serve(root, data, port, flags = []) {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [join(root, "server.mjs"), "--host", "127.0.0.1", "--port", String(port),
      "--data", data, "--pin-assets", ...flags], { stdio: ["ignore", "pipe", "pipe", "ipc"] });
    let output = "";
    const timer = setTimeout(() => { child.kill(); reject(new Error("startup timeout: " + output)); }, 15_000);
    const read = text => {
      output += text;
      if (!output.includes(`listening on http://127.0.0.1:${port}/`)) return;
      clearTimeout(timer);
      const desk = new Desk(child, `http://127.0.0.1:${port}`);
      desks.add(desk);
      resolve(desk);
    };
    child.stdout.on("data", read);
    child.stderr.on("data", read);
    child.once("close", code => { clearTimeout(timer); reject(new Error(`exit ${code}: ${output}`)); });
  });
}

// Fault injection only. `fault` truncates matching requests made by fetch()
// (Sec-Fetch-Dest: empty), which is how a worker installs; the page's own
// script and style loads pass through.
async function startProxy() {
  const state = { target: null, mode: "pass", fault: null, faults: 0 };
  const server = createServer((req, res) => {
    if (req.headers.host !== new URL(proxy.url).host || (req.headers.origin && req.headers.origin !== proxy.url) ||
        !req.url.startsWith("/") || req.url.startsWith("//")) return res.writeHead(403).end();
    if (state.mode === "down") return req.socket.destroy();
    if (state.mode === "refuse")
      return res.writeHead(503, { "cache-control": "no-store", "content-type": "text/plain" }).end("unavailable\n");
    if (state.fault && req.url.endsWith(state.fault) && req.headers["sec-fetch-dest"] === "empty") {
      state.faults++;
      res.writeHead(200, { "cache-control": "no-store", "content-type": "text/javascript; charset=utf-8", "content-length": "4096" });
      return res.write("//", () => req.socket.destroy());
    }
    // Route the proxy's own origin and Host together. Module requests send
    // both, and the generated server deliberately checks them independently.
    const headers = { ...req.headers, host: new URL(state.target).host };
    if (headers.origin) headers.origin = state.target;
    const up = request(state.target + req.url, { method: req.method, timeout: 10_000, headers },
    reply => { res.writeHead(reply.statusCode, reply.headers); reply.pipe(res); });
    up.on("timeout", () => up.destroy());
    up.on("error", () => res.destroy());
    req.pipe(up);
  });
  await new Promise((ok, fail) => server.once("error", fail).listen(0, "127.0.0.1", ok));
  const proxy = { state, url: `http://127.0.0.1:${server.address().port}`,
    close: () => { server.closeAllConnections(); return new Promise(ok => server.close(ok)); } };
  proxies.add(proxy);
  return proxy;
}

// ---- Functions evaluated in the page. They use nothing from this module. ----
async function shells() {
  const found = [];
  for (const name of (await caches.keys()).sort()) {
    const cache = await caches.open(name), entries = [];
    for (const item of await cache.keys()) {
      const body = await (await cache.match(item)).arrayBuffer();
      const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", body));
      entries.push({ url: item.url, method: item.method, size: body.byteLength,
        sha256: Array.from(digest, byte => byte.toString(16).padStart(2, "0")).join("") });
    }
    found.push({ name, entries: entries.sort((a, b) => (a.url < b.url ? -1 : 1)) });
  }
  return found;
}
async function workers() {
  return (await navigator.serviceWorker.getRegistrations()).map(item => ({ scope: item.scope, updateViaCache: item.updateViaCache,
    active: item.active?.scriptURL ?? null, state: item.active?.state ?? null, waiting: item.waiting !== null }));
}
// Asks the browser to check the worker script and reports how installation ended.
async function update() {
  const registration = await navigator.serviceWorker.getRegistration("/offline/");
  await registration.update().catch(() => {});
  const worker = registration.installing ?? registration.waiting;
  if (!worker) return "none";
  return new Promise(done => {
    const check = () => { if (worker.state !== "installing") done(worker.state); };
    worker.addEventListener("statechange", check);
    check();
  });
}

// The five public responses a complete shell holds, read from `source` without
// a session and keyed as the browser at `origin` stores them.
async function expected(source, origin = source) {
  const html = await plain(source + "/offline/");
  assert.equal(html.status, 200);
  const hex = /\/assets\/([0-9a-f]{64})\/app\.js/.exec(html.bytes.toString("utf8"))[1];
  const entries = [{ url: origin + "/offline/", method: "GET", size: html.bytes.length, sha256: sha256(html.bytes) }];
  for (const name of ["app.js", "style.css", "runtime.js", "schema.js"]) {
    const path = `/assets/${hex}/${name}`, reply = await plain(source + path);
    assert.equal(reply.status, 200, path);
    entries.push({ url: origin + path, method: "GET", size: reply.bytes.length, sha256: sha256(reply.bytes) });
  }
  return entries.sort(byUrl);
}

async function launch(profile) {
  const context = await chromium.launchPersistentContext(profile, { headless: true });
  contexts.add(context);
  return context;
}
async function fresh(context) {
  const page = await context.newPage();
  page.setDefaultTimeout(15_000);
  page.setDefaultNavigationTimeout(15_000);
  return page;
}
const button = (page, name) => page.getByRole("button", { name, exact: true });
const status = (page, text) => page.getByRole("status").filter({ hasText: text });
const offline = (page, origin) => page.goto(origin + "/offline/");

// The generated server, reached directly.
async function direct(profile, data) {
  const port = await freePort(), origin = `http://127.0.0.1:${port}`;
  succeed(site, ["--init-account", "--data", data], account);

  // Without the flag there is no route, no worker script and no control.
  let desk = await serve(site, data, port);
  let context = await launch(profile), page = await fresh(context);
  const root = await plain(origin + "/");
  assert.equal(root.status, 200);
  for (const path of ["/offline/", "/offline/worker.js"]) assert.equal((await plain(origin + path)).status, 404, path);
  await page.goto(origin + "/");
  await button(page, "Sign in").waitFor();
  assert.equal(await page.locator("#spx-offline").count(), 0);
  assert.equal(await button(page, SAVE).count(), 0);
  assert.deepEqual(await page.evaluate(workers), []);
  await desk.stop();

  // With the flag the home page is byte-identical and /offline/ adds one element.
  desk = await serve(site, data, port, ["--offline-shell"]);
  assert.ok((await plain(origin + "/")).bytes.equals(root.bytes), "the flag changed the home page");
  const home = root.bytes.toString("utf8"), at = home.lastIndexOf("</body>");
  assert.ok(at > 0);
  assert.equal((await plain(origin + "/offline/")).bytes.toString("utf8"),
    home.slice(0, at) + '<aside id="spx-offline"></aside>' + home.slice(at));

  // Sign in first, so that authenticated content is on screen while saving.
  await page.goto(origin + "/");
  await page.getByLabel("email", { exact: true }).fill(email);
  await page.getByLabel("password", { exact: true }).fill(password(email));
  await button(page, "Sign in").click();
  await button(page, "Sign out").waitFor();
  assert.equal(await button(page, SAVE).count(), 0);
  await offline(page, origin);
  await button(page, "Sign out").waitFor();
  await button(page, SAVE).waitFor();
  assert.deepEqual(await page.evaluate(workers), [], "a worker was registered without consent");
  assert.deepEqual(await page.evaluate(shells), []);

  await button(page, SAVE).click();
  await status(page, READY).waitFor();
  await button(page, REMOVE).waitFor();
  const registered = [{ scope: origin + "/offline/", updateViaCache: "none", active: origin + "/offline/worker.js",
    state: "activated", waiting: false }];
  await until(() => page.evaluate(workers), found => same(found, registered), "registration");
  assert.equal(await page.evaluate(() => navigator.serviceWorker.controller), null, "the worker claimed an open page");
  // Exactly the five public responses, byte for byte as served without a session.
  const saved = await page.evaluate(shells);
  assert.equal(saved.length, 1);
  assert.match(saved[0].name, SHELL);
  assert.deepEqual(saved[0].entries, await expected(origin));

  // Loading the app and installing the public shell must never open a
  // private database. The test explicitly invokes the platform service.
  assert.deepEqual(await page.evaluate(() => indexedDB.databases()), []);
  const runtime = saved[0].entries.find(entry => entry.url.endsWith("/runtime.js")).url;
  const record = await prepareRecords(page, runtime);
  assert.deepEqual(await page.evaluate(shells), saved);

  // The flag is removed. The online 404 is shown, not the saved copy, which
  // nevertheless stays in the profile.
  await desk.stop();
  desk = await serve(site, data, port);
  const refused = await offline(page, origin);
  assert.equal(refused.status(), 404);
  assert.equal(await button(page, REMOVE).count(), 0);
  await page.goto(origin + "/");
  assert.deepEqual(await page.evaluate(shells), saved);

  // Close the browser, stop the server and reopen the same profile.
  await context.close();
  await desk.stop();
  await assert.rejects(fetch(origin + "/"));
  context = await launch(profile);
  page = await fresh(context);
  const cold = await offline(page, origin);
  assert.equal(cold.status(), 200);
  assert.equal(cold.fromServiceWorker(), true);
  assert.equal(await page.title(), "Field work");
  await button(page, REMOVE).waitFor();
  await status(page, READY).waitFor();
  assert.equal(await button(page, "Sign out").count(), 0);
  assert.equal((await page.locator("body").innerText()).includes(email), false);

  // The key stayed outside the browser profile. Supply it again only
  // after verifying that the disconnected page starts signed out.
  await recoverRecords(page, runtime, record);
  assert.deepEqual(await page.evaluate(shells), saved);

  // Only the exact shell requests are answered.
  const asset = saved[0].entries[0].url;
  const probe = (path, init) => page.evaluate(async ([path, init]) => {
    try { return (await fetch(path, init)).status; } catch { return 0; }
  }, [path, init]);
  assert.equal(await probe(asset), 200);
  for (const [path, init] of [["/"], ["/offline/"], ["/api/session"], [asset + "?v=1"], [asset, { method: "HEAD" }],
    [asset, { headers: { range: "bytes=0-0" } }], [asset, { headers: { "if-none-match": "*" } }]]) {
    assert.equal(await probe(path, { ...init, cache: "no-store" }), 0, "answered offline: " + path + " " + JSON.stringify(init ?? {}));
  }
  const other = await fresh(context);
  for (const path of ["/", "/offline/?x=1", "/offline/index.html"]) await assert.rejects(other.goto(origin + path), path);
  await other.close();

  // Same-size damage after installation must fail closed even when the
  // server is down. Keep the current document open for offline removal.
  await page.evaluate(async ([name, url]) => {
    const cache = await caches.open(name);
    const original = await cache.match(url);
    const bytes = new Uint8Array(await original.arrayBuffer());
    bytes[0] ^= 1;
    await cache.put(url, new Response(bytes, { headers: original.headers }));
  }, [saved[0].name, asset]);
  assert.equal(await probe(asset, { cache: "no-store" }), 0, "served damaged cached bytes");

  // Removal works offline and leaves every other cache alone.
  const decoys = ["other", "semaprax-offline-v1-decoy"];
  await page.evaluate(async names => { for (const name of names) await caches.open(name); }, decoys);
  await button(page, REMOVE).click();
  await status(page, REMOVED).waitFor();
  assert.deepEqual((await page.evaluate(shells)).map(cache => cache.name), decoys);
  await assert.rejects(offline(page, origin));

  // Back online nothing is registered and saving is offered again.
  desk = await serve(site, data, port, ["--offline-shell"]);
  await offline(page, origin);
  await button(page, SAVE).waitFor();
  assert.deepEqual(await page.evaluate(workers), []);
  assert.deepEqual((await page.evaluate(shells)).map(cache => cache.name), decoys);
  await page.close();
  return { context, desk };
}

// The same server behind the fault proxy, which is a separate browser origin.
async function faulted(context, upstream, next) {
  const { state, url } = await startProxy();
  let page = await fresh(context);
  const saved = async () => (await page.evaluate(shells)).filter(cache => SHELL.test(cache.name));
  const fromShell = async title => {
    const reply = await offline(page, url);
    assert.equal(reply.status(), 200);
    assert.equal(reply.fromServiceWorker(), true);
    assert.equal(await page.title(), title);
    await status(page, READY).waitFor();
    await button(page, REMOVE).waitFor();
  };

  // An interrupted first installation leaves no worker and no partial cache.
  state.target = upstream;
  state.fault = "/runtime.js";
  await offline(page, url);
  await button(page, SAVE).click();
  const panel = page.locator("#spx-offline");
  await panel.getByText(FAILED).waitFor();
  assert.ok(state.faults > 0, "the installation never requested the faulted file");
  await until(saved, found => found.length === 0, "partial shell kept");
  assert.equal((await page.evaluate(workers)).some(worker => worker.active), false);
  state.fault = null;
  await panel.getByRole("button", { name: /retry|try again|save offline copy/i }).click();
  await status(page, READY).waitFor();
  const first = await saved();
  assert.equal(first.length, 1);
  assert.deepEqual(first[0].entries, await expected(upstream, url));

  if (next) {
    // An interrupted replacement keeps the prior shell whole and unmixed.
    state.target = next;
    state.fault = "/runtime.js";
    const before = state.faults;
    await offline(page, url);
    assert.equal(await page.title(), "Field work next");
    assert.match(await within(page.evaluate(update), "interrupted update"), /^(redundant|none)$/);
    assert.ok(state.faults > before, "the replacement never requested the faulted file");
    await until(saved, found => same(found, first), "prior shell changed");
    const [worker] = await page.evaluate(workers);
    assert.deepEqual([worker.waiting, worker.state], [false, "activated"]);
  }

  // Unreachable: the saved shell. Reachable but refusing: the refusal.
  state.fault = null;
  state.mode = "down";
  await fromShell("Field work");
  state.mode = "refuse";
  const refused = await offline(page, url);
  assert.equal(refused.status(), 503);
  assert.notEqual(await page.title(), "Field work");
  assert.equal(await button(page, REMOVE).count(), 0);
  state.mode = "pass";

  if (next) {
    // A complete replacement waits while the old worker still controls a page.
    await offline(page, url);
    assert.equal(await within(page.evaluate(update), "update"), "installed");
    const [held] = await page.evaluate(workers);
    assert.deepEqual([held.waiting, held.state], [true, "activated"]);
    const both = await saved();
    assert.equal(both.length, 2);
    assert.deepEqual(both.find(cache => cache.name === first[0].name), first[0]);
    assert.deepEqual(both.find(cache => cache.name !== first[0].name).entries, await expected(next, url));
    // It takes over once that page is gone. The home page is outside its scope.
    await page.close();
    page = await fresh(context);
    await page.goto(url + "/");
    await until(() => page.evaluate(workers), found => found.length === 1 && !found[0].waiting && found[0].state === "activated",
      "replacement did not activate", 15_000);
  }

  state.mode = "down";
  await fromShell(next ? "Field work next" : "Field work");
  await button(page, REMOVE).click();
  await status(page, REMOVED).waitFor();
  assert.deepEqual(await saved(), []);
  await page.close();
}

async function run() {
  const { context, desk } = await direct(join(scratch, "profile"), join(scratch, "data"));
  let next;
  if (second) {
    const data = join(scratch, "data-next");
    succeed(second, ["--init-account", "--data", data], account);
    next = (await serve(second, data, await freePort(), ["--offline-shell"])).url;
  }
  await faulted(context, desk.url, next);
  return { status: "passed", chromium: context.browser()?.version() ?? null, replacement: Boolean(second), privateRecords: true, synthetic: true };
}

try {
  console.log(JSON.stringify(await within(run(), "offline shell regression", 240_000)));
} finally {
  for (const context of contexts) await context.close().catch(() => {});
  for (const proxy of proxies) await proxy.close();
  for (const desk of desks) await desk.stop();
  for (const name of ["profile", "data", "data-next"]) rmSync(join(scratch, name), { recursive: true, force: true });
}
