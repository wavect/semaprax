// node constraint-writes.mjs /path/to/generated/booking (Node.js 22+)
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFileSync, mkdtempSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

const root = resolve(process.argv[2]);
const fixture = await start(root);
const read = name => readFileSync(join(fixture.dataDir, name), "utf8");
const database = () => JSON.parse(JSON.parse(read("state.json")).db);
const row = (room, start, end, label) => ({ room, start, end, label });

async function call(method, path, status, body) {
  const seed = await fetch(fixture.baseURL + "api/session/csrf", { signal: AbortSignal.timeout(10000) });
  assert.equal(seed.status, 200);
  const headers = { cookie: seed.headers.get("set-cookie").split(";")[0],
    "x-csrf-token": (await seed.json()).token };
  if (body !== undefined) headers["content-type"] = "application/json";
  const response = await fetch(fixture.baseURL + "api/" + path, {
    method, headers, body: JSON.stringify(body), redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const text = await response.text();
  assert.equal(response.status, status, `${method} ${path}: ${text}`);
  return response;
}

async function refuse(method, path, body) {
  const state = read("state.json"), audit = read("audit.jsonl"), next = database().next.booking;
  await call(method, path, 400, body);
  assert.equal(read("state.json"), state, "refusal changed the snapshot");
  assert.equal(read("audit.jsonl"), audit, "refusal changed the audit log");
  assert.equal(database().next.booking, next, "refusal consumed an id");
}

async function rejectStoredOverlap() {
  const dir = mkdtempSync(join(fixture.dataDir, "overlap-startup-"));
  const state = JSON.parse(read("state.json")), db = JSON.parse(state.db);
  db.rows.booking = [
    { id: "1", room: "1", start: "10", end: "20", label: "First" },
    { id: "2", room: "1", start: "15", end: "25", label: "Overlap" },
  ];
  db.next.booking = "3";
  writeFileSync(join(dir, "state.json"), JSON.stringify({ ...state, db: JSON.stringify(db) }));
  const child = spawn(process.execPath, [join(root, "server.mjs"), "--port", "0", "--host", "127.0.0.1", "--data", dir, "--setup"],
    { stdio: ["ignore", "pipe", "pipe"] });
  let output = "";
  child.stdout.on("data", chunk => { output += chunk; });
  child.stderr.on("data", chunk => { output += chunk; });
  const timer = setTimeout(() => child.kill("SIGKILL"), 10000);
  try {
    const [code, signal] = await new Promise((ok, fail) => {
      child.once("error", fail);
      child.once("close", (code, signal) => ok([code, signal]));
    });
    assert.equal(signal, null, "overlapping data did not fail startup promptly: " + output);
    assert.notEqual(code, 0, "overlapping data unexpectedly started the server");
    assert.match(output, /stored cross-row constraints fail/, "startup failed for an unrelated reason");
  } finally { clearTimeout(timer); }
}

try {
  await call("POST", "booking", 201, row(1, 10, 20, "First"));
  await refuse("POST", "booking", row(1, 15, 25, "Overlap"));
  await call("POST", "booking", 201, row(1, 20, 30, "Adjacent"));
  assert.equal(database().next.booking, "3");
  await call("POST", "booking", 201, row(2, 15, 25, "Other room"));
  await refuse("PUT", "booking/2", row(1, 19, 30, "Overlap update"));
  await call("PUT", "booking/2", 200, row(1, 20, 35, "Updated"));
  await call("DELETE", "booking/1", 204);
  await call("POST", "booking", 201, row(1, 10, 20, "Replacement"));
  await rejectStoredOverlap();
  console.log("Booking pair constraints reject overlapping writes and stored rows");
} finally { await stop(fixture); }
