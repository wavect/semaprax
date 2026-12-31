// node shared-store-controls.mjs /absolute/generated/site
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, rmSync, symlinkSync, linkSync, chmodSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { DatabaseSync } from "node:sqlite";

assert.equal(process.argv.length, 3, "pass the generated site directory");
const { openSharedStore } = await import(pathToFileURL(resolve(process.argv[2], "state.mjs")).href);
const root = mkdtempSync(join(process.env.TMPDIR, "shared-store-controls-"));
const projection = "sha256:" + "a".repeat(64);
const otherProjection = "sha256:" + "b".repeat(64);
const dir = name => { const p = join(root, name); mkdirSync(p, { mode: 0o700 }); return p; };
const refusal = fn => assert.rejects(fn);
let first, second;
try {
  const missing = dir("missing");
  await refusal(() => openSharedStore(missing, projection, false));
  const empty = dir("empty");
  const initial = await openSharedStore(empty, projection, true);
  assert.equal(initial.read().generation, 0);
  assert.equal(initial.read().text, null);
  initial.close();
  await refusal(() => openSharedStore(empty, projection, false));

  const live = dir("live");
  first = await openSharedStore(live, projection, true);
  const secret = first.read().secret;
  assert.match(secret, /^[0-9a-f]{64}$/);
  const exact = '{"data":"hé\\u0000😀","n":9007199254740993}\n';
  assert.equal(first.save(0, exact), 1);
  second = await openSharedStore(live, projection, false);
  assert.deepEqual(second.read(), { generation: 1, text: exact, secret });
  assert.equal(first.save(1, "winner"), 2);
  assert.equal(second.save(1, "loser"), null);
  assert.deepEqual(second.read(), { generation: 2, text: "winner", secret });
  second.close(); second = undefined;
  first.close(); first = undefined;
  await refusal(() => openSharedStore(live, otherProjection, false));
  first = await openSharedStore(live, projection, false);
  assert.deepEqual(first.read(), { generation: 2, text: "winner", secret });

  // A test-only database trigger aborts the UPDATE before publication.
  const raw = new DatabaseSync(join(live, "shared.sqlite"));
  raw.exec("BEGIN IMMEDIATE");
  const start = performance.now();
  try {
    assert.throws(() => first.save(2, "blocked"), error => error.errcode === 5);
    assert.ok(performance.now() - start < 5000, "busy writer must stop waiting");
  } finally { raw.exec("ROLLBACK"); }
  assert.equal(first.read().text, "winner");
  raw.exec("CREATE TRIGGER reject_update BEFORE UPDATE ON shared_state BEGIN SELECT RAISE(ABORT, 'injected'); END;");
  assert.throws(() => first.save(2, "unpublished"));
  assert.deepEqual(first.read(), { generation: 2, text: "winner", secret });
  raw.exec("DROP TRIGGER reject_update;");
  raw.close();
  assert.equal(first.save(2, exact), 3);
  first.close(); first = undefined;
  first = await openSharedStore(live, projection, false);
  assert.deepEqual(first.read(), { generation: 3, text: exact, secret });
  first.close(); first = undefined;

  const symlink = dir("symlink");
  symlinkSync(join(live, "shared.sqlite"), join(symlink, "shared.sqlite"));
  await refusal(() => openSharedStore(symlink, projection, false));
  const hardlink = dir("hardlink");
  linkSync(join(live, "shared.sqlite"), join(hardlink, "shared.sqlite"));
  await refusal(() => openSharedStore(hardlink, projection, false));
  rmSync(join(hardlink, "shared.sqlite"));
  const sidecar = join(live, "shared.sqlite-journal");
  symlinkSync(join(root, "outside"), sidecar);
  await refusal(() => openSharedStore(live, projection, false));
  rmSync(sidecar);
  const publicDir = dir("public");
  chmodSync(publicDir, 0o755);
  await refusal(() => openSharedStore(publicDir, projection, true));
  chmodSync(publicDir, 0o700);
  const { createTickets } = await import(pathToFileURL(resolve(process.argv[2], "security.mjs")).href);
  let now = 100;
  const pool = () => createTickets({ sharedSecret: secret, clock: () => now, capacity: 1 });
  const issuer = pool(), t = issuer.issue("task", "csrf");
  assert.equal(typeof issuer.consume(t, "task", "csrf"), "function");
  const reader = pool();
  reader.restore(issuer.snapshot());
  assert.equal(reader.committed(t, "task", "csrf"), true);
  assert.equal(reader.committed(t, "other", "csrf"), null);
  const bad = issuer.snapshot();
  bad.spent[0][1] = 0;
  assert.throws(() => pool().restore(bad));
  now += 900001;
  const next = reader.issue("task", "csrf");
  assert.equal(typeof reader.consume(next, "task", "csrf"), "function");
  const restarted = pool();
  restarted.restore(reader.snapshot());
  now = 101;
  assert.equal(restarted.valid(t, "task", "csrf"), false);
  assert.throws(() => restarted.issue("task", "csrf"));
  console.log("shared store controls passed");
} finally {
  if (second) second.close();
  if (first) first.close();
  rmSync(root, { recursive: true, force: true });
}
