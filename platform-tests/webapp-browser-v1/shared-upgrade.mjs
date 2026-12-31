// node shared-upgrade.mjs OLD_WORKBOARD NEW_WORKBOARD
import assert from "node:assert/strict";
import { owner, task, children, siteCommand as command, start, stop, request, csrf, login } from "./shared-upgrade-helpers.mjs";
import { readFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

assert.equal(process.argv.length, 4, "pass old and new generated Workboard directories");
const [oldSite, newSite] = process.argv.slice(2).map(dir => resolve(dir));
const scratch = mkdtempSync(join(tmpdir(), "semaprax-shared-upgrade-"));
const live = join(scratch, "live"), restored = join(scratch, "restored");
const backup = join(scratch, "backup"), latest = join(scratch, "latest");
function report(text) { return JSON.parse(text); }
function hex(value) { assert.match(value, /^[0-9a-f]{64}$/); return value; }

try {
  mkdirSync(live, { mode: 0o700 });
  mkdirSync(restored, { mode: 0o700 });
  command(oldSite, ["--init-account", "--data", live], 0, JSON.stringify(owner));
  let old = await start(oldSite, live);
  const session = await login(old);
  const create = await csrf(old, session, "task");
  assert.match(create.ticket, /^[0-9a-f]{112}$/);
  assert.equal((await request(old, "POST", "task/once", session,
    { csrf: create.token, ticket: create.ticket, body: task })).status, 201);
  const pending = await csrf(old, session, "task");
  assert.match(pending.ticket, /^[0-9a-f]{112}$/);

  const firstBackup = report(command(oldSite, ["--data", live, "--backup-to", backup]));
  const backupHash = hex(firstBackup.sha256);
  const exported = JSON.parse(readFileSync(join(backup, "state.json")));
  assert.deepEqual(JSON.parse(exported.state.auth).sessions, {});
  assert.equal(Object.hasOwn(exported.state, "tickets"), false);
  assert.equal(Object.hasOwn(exported, "secret"), false);
  assert.ok(!JSON.stringify(exported).includes(pending.ticket));
  command(oldSite, ["--restore-from", backup, "--expect-sha256", backupHash, "--data", restored]);
  let copy = await start(oldSite, restored);
  assert.equal((await request(copy, "GET", "session", session)).status, 401);
  const restoredSession = await login(copy);
  const restoredCsrf = await csrf(copy, restoredSession);
  assert.equal((await request(copy, "POST", "task/once", restoredSession,
    { csrf: restoredCsrf.token, ticket: pending.ticket, body: task })).status, 409);
  assert.equal((await request(copy, "GET", "task", restoredSession)).data.length, 1);
  await stop(copy);
  copy = await start(oldSite, restored);
  const copySession = await login(copy);
  assert.equal((await request(copy, "GET", "task", copySession)).data.length, 1);
  await stop(copy);

  const firstPlan = report(command(newSite, ["--plan-migration", backup, "--expect-migration-sha256", backupHash]));
  assert.equal(firstPlan.generation, firstBackup.generation);
  assert.equal(firstPlan.from_projection_digest, firstBackup.projection_digest);
  assert.deepEqual(firstPlan.enum_changes, [
    { name: "Stage", before: ["Open", "Done"], after: ["Open", "Done", "Archived"] },
  ]);
  const firstPlanHash = hex(firstPlan.plan_sha256);
  const editCsrf = await csrf(old, session);
  assert.equal((await request(old, "PUT", "task/1", session,
    { csrf: editCsrf.token, body: { ...task, title: "Updated after backup" } })).status, 200);
  command(newSite, ["--migrate-from", backup, "--expect-migration-sha256", backupHash,
    "--expect-plan", firstPlanHash, "--data", live], 1);
  assert.equal((await request(old, "GET", "task/1", session)).data.title, "Updated after backup");

  const secondBackup = report(command(oldSite, ["--data", live, "--backup-to", latest]));
  const latestHash = hex(secondBackup.sha256);
  assert.notEqual(latestHash, backupHash);
  const plan = report(command(newSite, ["--plan-migration", latest, "--expect-migration-sha256", latestHash]));
  command(newSite, ["--migrate-from", latest, "--expect-migration-sha256", latestHash,
    "--expect-plan", hex(plan.plan_sha256), "--data", live]);
  const after = join(scratch, "after");
  const receipt = report(command(newSite, ["--data", live, "--backup-to", after]));
  assert.equal(receipt.generation, secondBackup.generation + 1);
  const readState = dir => JSON.parse(readFileSync(join(dir, "state.json"))).state;
  const beforeState = readState(latest), afterState = readState(after);
  assert.ok(beforeState.audit.length > 0);
  assert.equal(afterState.audit, beforeState.audit);
  for (const key of ["next", "rows"])
    assert.deepEqual(JSON.parse(afterState.db)[key], JSON.parse(beforeState.db)[key]);
  const stale = await request(old, "GET", "session", session);
  assert.equal(stale.status, 503, "old process must not serve stale projection after cutover");
  const upgraded = await start(newSite, live);
  assert.equal((await request(upgraded, "GET", "session", session)).status, 401);
  const newSession = await login(upgraded);
  const newCsrf = await csrf(upgraded, newSession);
  assert.equal((await request(upgraded, "POST", "task/once", newSession,
    { csrf: newCsrf.token, ticket: pending.ticket, body: task })).status, 409);
  assert.equal((await request(upgraded, "GET", "task/1", newSession)).data.title, "Updated after backup");
  await stop(upgraded);
  const restarted = await start(newSite, live);
  const afterRestart = await login(restarted);
  const persisted = await request(restarted, "GET", "task", afterRestart);
  assert.equal(persisted.status, 200);
  assert.equal(persisted.data.length, 1);
  assert.equal(persisted.data[0].title, "Updated after backup");
  console.log("shared SQLite backup, restore, stale plan and cutover passed");
} finally {
  for (const server of children.reverse()) await stop(server);
  rmSync(scratch, { recursive: true, force: true });
}
