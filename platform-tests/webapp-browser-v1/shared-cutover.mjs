// node shared-cutover.mjs GENERATED_WORKBOARD_DIR
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { spawnSync } from "node:child_process";
import { pathToFileURL } from "node:url";

assert.equal(process.argv.length, 3);
const moduleURL = pathToFileURL(resolve(process.argv[2], "state.mjs")).href;
const { openSharedStore } = await import(moduleURL);
const root = mkdtempSync(join(process.env.TMPDIR, "shared-cutover-"));
const A = "sha256:" + "a".repeat(64), B = "sha256:" + "b".repeat(64);
const secretText = secret => JSON.stringify({ secret, spent: [] });
const key = c => c.repeat(64);
let stores = [];
async function open(dir, projection, initialize = false) {
  const value = await openSharedStore(dir, projection, initialize);
  stores.push(value);
  return value;
}
function closeAll() { for (const store of stores.splice(0)) store.close(); }
try {
  const live = join(root, "live"); mkdirSync(live, { mode: 0o700 });
  const old = await open(live, A, true);
  assert.equal(old.save(0, "initial"), 1);
  const stale = old.read();
  const writer = await open(live, A);
  assert.equal(writer.save(1, "updated"), 2);
  assert.equal(old.cutover(stale, B, secretText), null);
  const expected = old.read();
  assert.equal(old.attempt(key("1"), key("2"), 1000), true);
  assert.equal(old.cutover(expected, B, secretText), 3);
  assert.throws(() => old.read());
  assert.throws(() => old.save(2, "stale"));
  assert.throws(() => old.attempt(key("1"), key("2"), 1001));
  const newer = await open(live, B);
  const state = newer.read();
  assert.equal(state.generation, 3);
  assert.notEqual(state.secret, expected.secret);
  assert.equal(state.text, secretText(state.secret));
  assert.equal(newer.attempt(key("1"), key("2"), 1001), true);
  assert.equal(newer.cutover(newer.read(), A, secretText), 4);
  assert.throws(() => old.read());
  assert.throws(() => old.attempt(key("1"), key("2"), 1002));
  const again = await open(live, A);
  assert.equal(again.read().generation, 4);
  closeAll();

  // Kill the child immediately before or after SQLite executes COMMIT.
  const preload = join(root, "preload.mjs");
  writeFileSync(preload, `import { DatabaseSync } from "node:sqlite";\nconst original = DatabaseSync.prototype.exec;\nDatabaseSync.prototype.exec = function(sql) { if (sql === "COMMIT" && process.env.CRASH === "before") process.kill(process.pid, "SIGKILL"); const result = original.call(this, sql); if (sql === "COMMIT" && process.env.CRASH === "after") process.kill(process.pid, "SIGKILL"); return result; };\n`);
  const child = join(root, "child.mjs");
  writeFileSync(child, `import { openSharedStore } from ${JSON.stringify(moduleURL)};\nconst store = await openSharedStore(process.argv[2], process.argv[3], false);\nstore.cutover(store.read(), process.argv[4], secret => JSON.stringify({secret, spent:[]}));\n`);
  for (const point of ["before", "after"]) {
    const directory = join(root, point); mkdirSync(directory, { mode: 0o700 });
    const store = await open(directory, A, true);
    assert.equal(store.save(0, "baseline"), 1);
    const baseline = store.read();
    closeAll();
    const result = spawnSync(process.execPath, ["--import", pathToFileURL(preload).href, child, directory, A, B],
      { env: { ...process.env, CRASH: point }, timeout: 10000 });
    assert.equal(result.signal, "SIGKILL", String(result.stderr));
    if (point === "before") {
      const restored = await open(directory, A);
      assert.deepEqual(restored.read(), baseline);
      await assert.rejects(() => openSharedStore(directory, B, false));
    } else {
      await assert.rejects(() => openSharedStore(directory, A, false));
      const restored = await open(directory, B);
      const current = restored.read();
      assert.equal(current.generation, 2);
      assert.notEqual(current.secret, baseline.secret);
      assert.equal(current.text, secretText(current.secret));
    }
    closeAll();
  }
  console.log("shared cutover controls passed");
} finally {
  closeAll();
  rmSync(root, { recursive: true, force: true });
}
