// node utf8-storage.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync, unlinkSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

const root = resolve(process.argv[2]);
let fixture = await start(root, undefined, { restartable: true });
const dir = fixture.dataDir;
const mirrors = ["db.json", "auth.json", "audit.jsonl"];
const read = name => readFileSync(join(dir, name));
const write = (name, bytes) => writeFileSync(join(dir, name), bytes);
const title = "PRIVATE_STORAGE_\uFFFD_end";
const api = path => new URL("api/" + path, fixture.baseURL);

// Replace one real U+FFFD with an illegal byte. A lossy decoder would
// silently recover exactly the valid JSON string used by the control.
function corrupt(bytes) {
  const offset = bytes.indexOf("\uFFFD");
  assert.ok(offset >= 0);
  const bad = Buffer.concat([bytes.subarray(0, offset), Buffer.of(0xff), bytes.subarray(offset + 3)]);
  assert.equal(bad.toString(), bytes.toString());
  return bad;
}

function refused(name) {
  const files = readdirSync(dir).sort();
  const before = files.map(read);
  const child = spawnSync(process.execPath, [join(root, "server.mjs"), "--data", dir,
    "--host", "127.0.0.1", "--port", "0", "--setup"], { timeout: 5000, encoding: "utf8" });
  assert.ifError(child.error);
  assert.equal(child.status, 1, name);
  assert.doesNotMatch(child.stdout + child.stderr, /listening on|PRIVATE_STORAGE_/);
  assert.deepEqual(readdirSync(dir).sort(), files, name); // No lock or stages left behind.
  assert.deepEqual(files.map(read), before, name);
}

try {
  const csrf = await fetch(api("session/csrf"));
  assert.equal(csrf.status, 200);
  const created = await fetch(api("task"), {
    method: "POST",
    headers: {
      "content-type": "application/json", "x-csrf-token": (await csrf.json()).token,
      cookie: csrf.headers.get("set-cookie").split(";")[0],
    },
    body: JSON.stringify({ title, points: 1, stage: "Open", review: "Open" }),
  });
  assert.equal(created.status, 201);
  assert.equal((await created.json()).title, title);
  await stop({ server: fixture.server });
  assert.equal(fixture.server.exitCode, 0);
  const state = read("state.json"), good = mirrors.map(read);

  // The legacy auth loader ignores extra metadata. Keep it valid JSON
  // under lossy decoding so a syntax failure cannot satisfy the case.
  const legacy = [...good];
  legacy[1] = Buffer.from(JSON.stringify({ ...JSON.parse(good[1]), note: title }) + "\n");
  unlinkSync(join(dir, "state.json"));
  for (const [i, name] of mirrors.entries()) {
    write(name, corrupt(legacy[i]));
    refused(name);
    write(name, good[i]);
  }

  for (const name of mirrors) write(name, "stale " + name);
  write("state.json", corrupt(state));
  refused("state.json");

  write("state.json", state);
  mirrors.forEach((name, i) => write(name, corrupt(legacy[i])));
  fixture = await fixture.restart();
  assert.deepEqual(mirrors.map(read), good);
  assert.deepEqual(read("state.json"), state);
  const restored = await fetch(api("task/1"));
  assert.equal(restored.status, 200);
  assert.equal((await restored.json()).title, title);
  console.log("Workboard strict storage decoding and mirror repair passed");
} finally { await stop(fixture); }
