// node shared-prototype.mjs PROTOTYPE_DIR NEW_WORKBOARD_DIR
import assert from "node:assert/strict";
import { owner, task, children, command, siteCommand, start, stop, request, csrf, login } from "./shared-upgrade-helpers.mjs";
import { cpSync, readFileSync, writeFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, appendFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

assert.equal(process.argv.length, 4, "pass prototype and new Workboard directories");
const [oldSite, newSite] = process.argv.slice(2).map(dir => resolve(dir));
const { projectionDigest } = await import(pathToFileURL(join(oldSite, "schema.js")));
assert.match(projectionDigest, /^sha256:[0-9a-f]{64}$/);
const exporter = fileURLToPath(new URL("../../scripts/export-shared-prototype.mjs", import.meta.url));
const scratch = mkdtempSync(join(tmpdir(), "semaprax-prototype-upgrade-"));
const live = join(scratch, "live"), backup = join(scratch, "backup"), latest = join(scratch, "latest");
function exportSnapshot(site, projection, target, expected = 0) {
  const text = command(exporter, ["--old-site", site, "--expect-projection", projection,
    "--data", live, "--backup-to", target], expected);
  if (expected !== 0) { assert.equal(existsSync(target), false); return null; }
  const snapshot = JSON.parse(text);
  assert.match(snapshot.sha256, /^[0-9a-f]{64}$/);
  assert.equal(snapshot.projection_digest, projectionDigest);
  assert.ok(Number.isSafeInteger(snapshot.generation) && snapshot.generation >= 0);
  return snapshot;
}
function plan(snapshot, dir) {
  const output = siteCommand(newSite, ["--plan-migration", dir, "--expect-migration-sha256", snapshot.sha256]);
  const result = JSON.parse(output);
  assert.match(result.plan_sha256, /^[0-9a-f]{64}$/);
  return result.plan_sha256;
}
function migrate(snapshot, dir, planHash, expected = 0) {
  return siteCommand(newSite, ["--migrate-from", dir, "--expect-migration-sha256", snapshot.sha256,
    "--expect-plan", planHash, "--data", live], expected);
}

try {
  mkdirSync(live, { mode: 0o700 });
  siteCommand(oldSite, ["--init-account", "--data", live], 0, JSON.stringify(owner));
  const old = await start(oldSite, live);
  const session = await login(old);
  const ticket = await csrf(old, session, "task");
  assert.match(ticket.ticket, /^[0-9a-f]{112}$/);
  assert.equal((await request(old, "POST", "task/once", session,
    { csrf: ticket.token, ticket: ticket.ticket, body: task })).status, 201);

  const mismatch = "sha256:" + (projectionDigest[7] === "0" ? "1" : "0") + projectionDigest.slice(8);
  exportSnapshot(oldSite, mismatch, join(scratch, "bad-digest"), 1);
  const link = join(scratch, "site-link");
  symlinkSync(oldSite, link, "dir");
  exportSnapshot(link, projectionDigest, join(scratch, "bad-link"), 1);
  const altered = join(scratch, "altered-site");
  cpSync(oldSite, altered, { recursive: true });
  appendFileSync(join(altered, "server.mjs"), "\n// changed runtime\n");
  exportSnapshot(altered, projectionDigest, join(scratch, "bad-bytes"), 1);

  const schemaChange = join(scratch, "altered-schema");
  cpSync(oldSite, schemaChange, { recursive: true });
  const sentinel = join(scratch, "executed");
  const schema = join(schemaChange, "schema.js");
  writeFileSync(schema, readFileSync(schema, "utf8").replace("export const enums",
    `import fs from "node:fs"; fs.writeFileSync(${JSON.stringify(sentinel)}, "untrusted");\nexport const enums`));
  exportSnapshot(schemaChange, projectionDigest, join(scratch, "bad-schema"), 1);
  assert.equal(existsSync(sentinel), false);

  const first = exportSnapshot(oldSite, projectionDigest, backup);
  const firstPlan = plan(first, backup);
  const editCsrf = await csrf(old, session);
  assert.equal((await request(old, "PUT", "task/1", session,
    { csrf: editCsrf.token, body: { ...task, title: "Updated after export" } })).status, 200);
  migrate(first, backup, firstPlan, 1);
  assert.equal((await request(old, "GET", "task/1", session)).data.title, "Updated after export");

  const next = exportSnapshot(oldSite, projectionDigest, latest);
  assert.ok(next.generation > first.generation);
  assert.notEqual(next.sha256, first.sha256);
  migrate(next, latest, plan(next, latest));
  assert.equal((await request(old, "GET", "session", session)).status, 503);
  const upgraded = await start(newSite, live);
  assert.equal((await request(upgraded, "GET", "session", session)).status, 401);
  const current = await login(upgraded);
  const row = await request(upgraded, "GET", "task/1", current);
  assert.equal(row.status, 200);
  assert.equal(row.data.title, "Updated after export");
  console.log("prototype export, stale generation and shared upgrade passed");
} finally {
  for (const server of children.reverse()) await stop(server);
  rmSync(scratch, { recursive: true, force: true });
}
