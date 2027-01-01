// Opt-in live update witness with two real browsers. It uses an already
// installed Playwright and never downloads one.
//   node live_browser.mjs <generated app> <playwright package> [chromium executable]
// The app must be generated from SOURCE in live.rs. Alice connects directly.
// Bob connects through a local proxy that can drop his connections.
import assert from "node:assert/strict";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { setTimeout as sleep } from "node:timers/promises";

const [appArg, playwrightArg, executable] = process.argv.slice(2);
if (!appArg || !playwrightArg) {
  console.error("usage: node live_browser.mjs <generated app> <playwright package> [chromium executable]");
  process.exit(2);
}
const app = path.resolve(appArg);
const { chromium } = createRequire(import.meta.url)(path.resolve(playwrightArg));
assert.equal(typeof chromium?.launch, "function", "not a Playwright package: " + playwrightArg);

const WAIT = 45_000; // longer than the largest reconnect delay
const QUIET = 1500; // longer than the delay before a received change is drawn
const root = fs.mkdtempSync(path.join(os.tmpdir(), "semaprax-live-browser-"));
let server = null, proxy = null;
const browsers = [], people = [];

// ---- server ----
const start = (...flags) => new Promise((resolve, reject) => {
  const child = spawn(process.execPath, [path.join(app, "server.mjs"), "--port", "0", "--data", path.join(root, "data"), ...flags],
    { stdio: ["ignore", "pipe", "pipe", "ipc"] });
  let output = "";
  const timer = setTimeout(() => { child.kill(); reject(new Error("startup timeout: " + output)); }, 10_000);
  const read = (text) => {
    output += text;
    const match = /listening on (http:\/\/127\.0\.0\.1:(\d+))/.exec(output);
    if (match) { clearTimeout(timer); server = { child, url: match[1], port: Number(match[2]) }; resolve(); }
  };
  child.stdout.on("data", read);
  child.stderr.on("data", read);
  child.once("close", (code) => { clearTimeout(timer); reject(new Error(`exit ${code}: ${output}`)); });
});
const stop = () => new Promise((resolve) => {
  if (!server || server.child.exitCode !== null || server.child.signalCode !== null) return resolve();
  server.child.once("exit", resolve);
  server.child.send("semaprax.webapp.stop.v1");
});
// Setup only. Every later write goes through the generated interface.
async function request(status, method, route, sid, value) {
  const csrf = await fetch(server.url + "/api/session/csrf", { headers: sid ? { cookie: sid } : {} });
  const seed = csrf.headers.get("set-cookie").split(";")[0];
  const response = await fetch(server.url + route, { method, body: JSON.stringify(value), headers: {
    cookie: [sid, seed].filter(Boolean).join("; "), "x-csrf-token": (await csrf.json()).token, "content-type": "application/json",
  } });
  assert.equal(response.status, status, await response.text());
  return response.headers.get("set-cookie")?.split(";")[0];
}
const member = (name, admin, password) => ({ email: name + "@example", active: true, admin, team: 1, password });

// ---- a connection that can fail ----
function startProxy(port) {
  const open = new Set();
  let down = false, doomed = null;
  const self = {
    lost: 0,
    cut() { down = true; for (const close of [...open]) close(); },
    restore() { down = false; },
    // Deliver the next request starting with this line, then lose its reply.
    loseReplyTo(line) { doomed = line; },
  };
  const listener = net.createServer((client) => {
    client.on("error", () => {});
    if (down) return client.destroy();
    const upstream = net.connect(port, "127.0.0.1");
    let losing = false;
    const close = () => { open.delete(close); client.destroy(); upstream.destroy(); };
    open.add(close);
    upstream.on("error", close);
    client.on("close", close);
    client.on("data", (chunk) => {
      if (doomed && chunk.includes(doomed)) { doomed = null; losing = true; }
      upstream.write(chunk);
    });
    upstream.on("data", (chunk) => {
      if (losing) { self.lost++; return self.cut(); }
      client.write(chunk);
    });
    upstream.on("end", () => client.end());
  });
  self.close = () => { self.cut(); listener.close(); };
  return new Promise((resolve, reject) => {
    listener.once("error", reject);
    listener.listen(0, "127.0.0.1", () => {
      self.url = "http://127.0.0.1:" + listener.address().port;
      resolve(self);
    });
  });
}

// ---- one person in their own browser ----
async function person(name, url) {
  const browser = await chromium.launch({ headless: true, ...(executable && { executablePath: path.resolve(executable) }) });
  browsers.push(browser);
  const context = await browser.newContext();
  const page = await context.newPage();
  page.setDefaultTimeout(WAIT);
  // streams holds the position sent with each stream request.
  const self = { name, url, context, page, streams: [], writes: [], errors: [], documents: 0 };
  people.push(self);
  page.on("pageerror", (error) => self.errors.push(String(error)));
  page.on("request", (sent) => {
    const { pathname } = new URL(sent.url());
    if (sent.resourceType() === "document") self.documents++;
    if (pathname === "/api/~live") self.streams.push(sent.headers()["last-event-id"] ?? null);
    if (sent.method() !== "GET" && !pathname.startsWith("/api/session")) self.writes.push(sent.method() + " " + pathname);
  });
  return self;
}
const button = (who, name) => who.page.getByRole("button", { name, exact: true });
const field = (who, name) => who.page.getByLabel(name, { exact: true });
const visit = (who, hash) => who.page.goto(who.url + "/" + hash);
async function signIn(who) {
  await field(who, "email").fill(who.name + "@example");
  await field(who, "password").fill("password-" + who.name);
  await button(who, "Sign in").click();
  await button(who, "Sign out").waitFor();
}
const status = (who, text) =>
  who.page.locator("#who .live").getByText(text, { exact: true }).waitFor();
// Poll from here. The application's content policy forbids eval in the page.
async function until(what, read, done) {
  const deadline = Date.now() + WAIT;
  for (;;) {
    const value = await read();
    if (done(value)) return;
    if (Date.now() > deadline) assert.fail(`${what}: last saw ${JSON.stringify(value)}`);
    await sleep(50);
  }
}
// Columns are id, team, title, points, actions. Comparing every title
// detects a missed row and a repeated row alike.
const titles = async (who) => (await who.page.locator("#main tbody tr td:nth-child(3)").allInnerTexts()).sort();
const same = (expected) => (actual) => JSON.stringify(actual) === JSON.stringify([...expected].sort());
const shows = (who, ...expected) => until(`${who.name} should see ${expected}`, () => titles(who), same(expected));
async function keeps(who, ...expected) {
  await sleep(QUIET);
  assert.deepEqual(await titles(who), [...expected].sort());
}
async function fillTask(who, title, points) {
  await visit(who, "#/task/new");
  await field(who, "team").fill("1");
  await field(who, "title").fill(title);
  await field(who, "points").fill(points);
}
async function create(who, title, points = "1") {
  await fillTask(who, title, points);
  await button(who, "Create").click();
  await who.page.waitForURL(/#\/task\/\d+$/);
}
async function rename(who, id, title) {
  await visit(who, `#/task/${id}/edit`);
  await field(who, "title").fill(title);
  await button(who, "Save").click();
  await who.page.waitForURL(new RegExp(`#/task/${id}$`));
}

let failed = true;
try {
  // Setup mode pins the origin, which would refuse the proxy. Restart after it.
  await start("--setup");
  await request(201, "POST", "/api/member", "", member("alice", true, null));
  await request(201, "POST", "/api/member", "", member("bob", false, null));
  await request(200, "PUT", "/api/member/1", "", member("alice", true, "password-alice"));
  const sid = await request(200, "POST", "/api/session", "", { login: "alice@example", password: "password-alice" });
  await request(200, "PUT", "/api/member/2", sid, member("bob", false, "password-bob"));
  await stop();
  await start("--live-updates");
  proxy = await startProxy(server.port);

  const alice = await person("alice", server.url), bob = await person("bob", proxy.url);
  await visit(alice, "#/task");
  await signIn(alice);
  await visit(bob, "#/task");
  await signIn(bob);
  await status(bob, "Live");
  await shows(bob);

  // A change appears without any action by Bob, with its exact integer.
  await create(alice, "one", "9007199254740993");
  await shows(bob, "one");
  assert.equal(await bob.page.locator("#main tbody tr td:nth-child(4)").innerText(), "9007199254740993");
  await rename(alice, 1, "two");
  await shows(bob, "two");

  // A draft is kept until Bob asks for the newer row.
  await visit(bob, "#/task/1/edit");
  await field(bob, "title").fill("draft");
  await rename(alice, 1, "three");
  await button(bob, "Discard and load latest").waitFor();
  assert.equal(await field(bob, "title").inputValue(), "draft");
  await button(bob, "Discard and load latest").click();
  await until("Bob's form should reload", () => field(bob, "title").inputValue(), (value) => value === "three");
  await visit(bob, "#/task");
  await shows(bob, "three");
  await status(bob, "Live");

  // Pausing stops both updates and reconnection. Resuming catches up.
  await button(bob, "Pause").click();
  await status(bob, "Live updates paused");
  let streams = bob.streams.length;
  await create(alice, "while paused");
  await keeps(bob, "three");
  assert.equal(bob.streams.length, streams, "no stream while paused");
  await button(bob, "Resume").click();
  await shows(bob, "three", "while paused");
  await status(bob, "Live");
  assert.ok(bob.streams.length > streams && bob.streams.slice(streams).every(Boolean), "resumed from a position");

  // A lost connection keeps the rows, then catches up on both changes once.
  streams = bob.streams.length;
  proxy.cut();
  await status(bob, "Connecting…");
  await create(alice, "while offline");
  await rename(alice, 1, "four");
  await keeps(bob, "three", "while paused");
  proxy.restore();
  await shows(bob, "four", "while paused", "while offline");
  await status(bob, "Live");
  await keeps(bob, "four", "while paused", "while offline");
  assert.ok(bob.streams.length > streams && bob.streams.slice(streams).every(Boolean), "reconnected from a position");
  assert.deepEqual(bob.writes, [], "following changes never writes");

  // The reply to Bob's create is lost together with his stream. Reconnecting
  // must not send it again, and his own row must appear once.
  await fillTask(bob, "bob", "5");
  proxy.loseReplyTo("POST /api/task HTTP/1.1\r\n");
  await button(bob, "Create").click();
  await button(bob, "Check submission").waitFor();
  assert.equal(proxy.lost, 1);
  await status(bob, "Connecting…");
  proxy.restore();
  await status(bob, "Live");
  await sleep(QUIET);
  assert.deepEqual(bob.writes, ["POST /api/task"]);
  await button(bob, "Check submission").click();
  await bob.page.getByText("Submission saved. Do not submit it again.").first().waitFor();
  await button(bob, "Review current data").click();
  const all = ["four", "while paused", "while offline", "bob"];
  await shows(bob, ...all);
  await keeps(bob, ...all);
  await visit(alice, "#/task");
  await shows(alice, ...all);

  // Signing out removes the rows and the stream. Later changes stay away.
  await button(bob, "Sign out").click();
  await button(bob, "Sign in").waitFor();
  assert.equal(await bob.page.locator("#who .live").count(), 0);
  streams = bob.streams.length;
  await create(alice, "after sign-out");
  await sleep(QUIET);
  assert.equal(bob.streams.length, streams, "no stream after sign-out");
  assert.equal(await bob.page.locator("#main tbody tr").count(), 0);
  assert.ok(!(await bob.page.locator("body").innerText()).includes("after sign-out"));
  await status(alice, "Live"); // the other session continues

  // A new session reads the current rows. Disabling the account from the
  // other browser returns Bob to the sign-in form without any action by him.
  await signIn(bob);
  await visit(bob, "#/task");
  await shows(bob, ...all, "after sign-out");
  await status(bob, "Live");
  await visit(alice, "#/member/2/edit");
  await field(alice, "active").uncheck();
  await button(alice, "Save").click();
  await alice.page.waitForURL(/#\/member\/2$/);
  await button(bob, "Sign in").waitFor();
  assert.equal(await bob.page.locator("#main tbody tr").count(), 0);

  // The server holds each accepted write once.
  const response = await alice.context.request.get(server.url + "/api/task");
  assert.equal(response.status(), 200);
  assert.deepEqual((await response.json()).map((row) => row.title).sort(), [...all, "after sign-out"].sort());
  assert.deepEqual(bob.writes, ["POST /api/task"]);
  for (const who of people) {
    assert.deepEqual(who.errors, [], who.name);
    assert.equal(who.documents, 1, who.name + " never reloaded the page");
  }
  failed = false;
} finally {
  if (failed) for (const { name, page } of people)
    console.error(`${name} at failure: ${await page.locator("body").innerText({ timeout: 2000 }).catch(() => "(unavailable)")}`);
  await Promise.allSettled(browsers.map((browser) => browser.close()));
  proxy?.close();
  await stop();
  fs.rmSync(root, { recursive: true, force: true });
}
console.log("live-browser-ok");
