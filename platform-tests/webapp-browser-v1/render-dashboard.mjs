// node render-dashboard.mjs FLAGS_ROOT WORKBOARD_ROOT TICKETS_ROOT
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 5, "pass generated Flags, Workboard and Tickets directories");
const [flagsRoot, workboardRoot, ticketsRoot] = process.argv.slice(2).map(path => resolve(path));
const scratch = mkdtempSync(join(tmpdir(), "semaprax-dashboard-"));
const data = join(scratch, "account-data");
try {
  const denied = spawnSync(process.execPath, [join(workboardRoot, "server.mjs"), "--host", "127.0.0.1", "--port", "0", "--data", data, "--setup", "--render-dashboard"], { timeout: 10000, encoding: "utf8" });
  assert.equal(denied.error, undefined);
  assert.equal(denied.status, 2);
  const offline = spawnSync(process.execPath, [join(flagsRoot, "server.mjs"), "--self-test-offline", "--render-dashboard"], { timeout: 10000 });
  assert.equal(offline.status, 2);
  assert.equal(existsSync(data), false);
} finally { rmSync(scratch, { recursive: true, force: true }); }

const flagsData = {
  version: 1,
  rows: { flag: [
    { id: "1", note: "First", active: true },
    { id: "2", note: "Second", active: false },
    { id: "3", note: "Third", active: true },
  ] },
  next: { flag: "4" },
};
const ticketsData = {
  version: 1,
  rows: { ticket: [
    { id: "1", contact: "private@example.test", message: "PRIVATE-STORED-MESSAGE", note_code: "A", urgent: false },
    { id: "2", contact: "other@example.test", message: "SECOND-STORED-MESSAGE", note_code: "B", urgent: true },
  ] },
  next: { ticket: "3" },
};
const request = (fixture, path, method = "GET") => fetch(new URL(path, fixture.baseURL), {
  method, redirect: "error", signal: AbortSignal.timeout(10000),
});
const schema = async root => import(pathToFileURL(join(root, "schema.js")));
let plain, flags, tickets;
try {
  plain = await start(flagsRoot, flagsData);
  const defaultResponse = await request(plain, "/");
  assert.equal(defaultResponse.status, 200);
  const defaultBody = Buffer.from(await defaultResponse.arrayBuffer());
  assert.deepEqual(defaultBody, readFileSync(join(flagsRoot, "index.html")));
  const ordinaryDashboard = await request(plain, "/api/~dashboard");
  assert.equal(ordinaryDashboard.status, 200);
  const ordinaryData = Buffer.from(await ordinaryDashboard.arrayBuffer());
  assert.deepEqual(JSON.parse(ordinaryData), { flag: { inputs: { count_active: "2" } } });

  await stop(plain); plain = null;
  flags = await start(flagsRoot, flagsData, { renderDashboard: true });
  const first = await request(flags, "/");
  const flagBody = Buffer.from(await first.arrayBuffer());
  assert.equal(first.status, 200);
  assert.match(first.headers.get("cache-control"), /no-store/i);
  const text = flagBody.toString("utf8");
  assert.match(text, /&lt;img src=x onerror=alert\(1\)&gt; &amp; active flags/);
  assert.doesNotMatch(text, /<img\b/i);
  assert.doesNotMatch(text, /<script\b(?![^>]*\bsrc\s*=)[^>]*>/i);
  assert.match(text, /class="big"[^>]*>2</);
  const flagSchema = await schema(flagsRoot);
  const main = text.match(/<main\b[^>]*>/i)?.[0];
  assert.ok(main);
  assert.match(main, /\bdata-dashboard=/);
  assert.ok(main.includes(`data-source="${flagSchema.sourceDigest}"`));
  assert.ok(main.includes(`data-projection="${flagSchema.projectionDigest}"`));
  const index = await request(flags, "/index.html");
  assert.equal(index.status, 200);
  assert.deepEqual(Buffer.from(await index.arrayBuffer()), flagBody);
  const head = await request(flags, "/", "HEAD");
  assert.equal(head.status, 200);
  assert.equal(Number(head.headers.get("content-length")), flagBody.length);
  assert.match(head.headers.get("cache-control"), /no-store/i);
  assert.equal((await head.arrayBuffer()).byteLength, 0);
  const next = await request(flags, "/");
  assert.deepEqual(Buffer.from(await next.arrayBuffer()), flagBody);

  await stop(flags); flags = null;
  tickets = await start(ticketsRoot, ticketsData, { renderDashboard: true });
  const ticketResponse = await request(tickets, "/");
  assert.equal(ticketResponse.status, 200);
  const ticketBody = await ticketResponse.text();
  assert.match(ticketBody, /class="big"[^>]*>2</);
  assert.doesNotMatch(ticketBody, /PRIVATE-STORED-MESSAGE|SECOND-STORED-MESSAGE|private@example\.test/);
  const ticketSchema = await schema(ticketsRoot);
  const ticketMain = ticketBody.match(/<main\b[^>]*>/i)?.[0];
  assert.ok(ticketMain && /\bdata-dashboard=/.test(ticketMain));
  assert.ok(ticketMain.includes(`data-source="${ticketSchema.sourceDigest}"`));
  assert.ok(ticketMain.includes(`data-projection="${ticketSchema.projectionDigest}"`));
  console.log(`Flags cold GETs: ordinary 2 (${defaultBody.length} + ${ordinaryData.length} bytes), rendered 1 (${flagBody.length} bytes)`);
} finally {
  if (tickets) await stop(tickets);
  if (flags) await stop(flags);
  if (plain) await stop(plain);
}
