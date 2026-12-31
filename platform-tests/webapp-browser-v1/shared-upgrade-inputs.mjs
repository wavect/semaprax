// node shared-upgrade-inputs.mjs OLD_WORKBOARD NEW_WORKBOARD
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, cpSync, lstatSync, mkdirSync, mkdtempSync, readFileSync,
  readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

assert.equal(process.argv.length, 4, "pass OLD_WORKBOARD and NEW_WORKBOARD");
const [oldSite, newSite] = process.argv.slice(2).map(dir => resolve(dir));
const root = mkdtempSync(join(tmpdir(), "semaprax-shared-upgrade-"));
const live = join(root, "live"), backup = join(root, "backup");
const account = { email: "owner@example.test", active: true, viewer: false, password: "test-passphrase" };
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const snapshot = dir => readdirSync(dir).sort().map(name => {
  const file = join(dir, name), stat = lstatSync(file);
  return [name, stat.isDirectory() ? snapshot(file) : stat.isSymbolicLink() ? "symlink" : sha(readFileSync(file))];
});
function run(site, args, input) {
  const out = spawnSync(process.execPath, [join(site, "server.mjs"), "--shared-sqlite", ...args],
    { input, encoding: "utf8", timeout: 10000, cwd: root });
  assert.ifError(out.error);
  assert.equal(out.signal, null);
  assert.ok(!out.stdout.includes(account.password) && !out.stderr.includes(account.password));
  return out;
}
function refused(site, args, protectedDirs = []) {
  const before = protectedDirs.map(dir => snapshot(dir));
  const out = run(site, args);
  assert.notEqual(out.status, 0, "expected refusal");
  assert.equal(out.stdout, "");
  assert.deepEqual(protectedDirs.map(dir => snapshot(dir)), before);
}
function fresh(name) {
  const dir = join(root, name);
  mkdirSync(dir, { mode: 0o700 });
  return dir;
}

try {
  const oldSchema = await import(pathToFileURL(join(oldSite, "schema.js")));
  const newSchema = await import(pathToFileURL(join(newSite, "schema.js")));
  assert.notEqual(oldSchema.projectionDigest, newSchema.projectionDigest, "need changed title projection");
  fresh("live");
  const init = run(oldSite, ["--init-account", "--data", live], JSON.stringify(account));
  assert.equal(init.status, 0, init.stderr);
  const before = snapshot(live);
  const saved = run(oldSite, ["--data", live, "--backup-to", backup]);
  assert.equal(saved.status, 0, saved.stderr);
  assert.deepEqual(snapshot(live), before);
  const receipt = JSON.parse(saved.stdout);
  assert.match(receipt.sha256, /^[0-9a-f]{64}$/);
  const bytes = readFileSync(join(backup, "state.json"));
  assert.equal(sha(bytes), receipt.sha256);
  const document = JSON.parse(bytes);
  assert.equal(document.schema, "semaprax.webapp-shared-backup.v1");
  assert.equal(document.projection_digest, oldSchema.projectionDigest);
  assert.ok(Number.isSafeInteger(document.generation));
  assert.ok(Array.isArray(document.account) && document.account.length === 2);
  assert.match(document.binding_sha256, /^[0-9a-f]{64}$/);
  assert.equal(typeof document.state, "object");

  const empty = fresh("empty");
  const restore = ["--restore-from", backup, "--expect-sha256", receipt.sha256, "--data", empty];
  refused(newSite, restore, [empty, backup]); // changed title changes projection
  for (const bad of ["", "0", "z".repeat(64), "0".repeat(63), "A".repeat(64)])
    refused(oldSite, ["--restore-from", backup, "--expect-sha256", bad, "--data", empty], [empty, backup]);
  const existing = fresh("existing");
  writeFileSync(join(existing, "sentinel"), "preserve");
  refused(oldSite, ["--restore-from", backup, "--expect-sha256", receipt.sha256, "--data", existing], [existing, backup]);
  const link = join(root, "linked-backup");
  symlinkSync(backup, link);
  refused(oldSite, ["--restore-from", link, "--expect-sha256", receipt.sha256, "--data", empty], [empty, backup]);
  const unsafe = fresh("unsafe");
  chmodSync(unsafe, 0o755);
  refused(oldSite, ["--restore-from", backup, "--expect-sha256", receipt.sha256, "--data", unsafe], [unsafe, backup]);
  chmodSync(unsafe, 0o700);

  const planArgs = ["--plan-migration", backup, "--expect-migration-sha256", receipt.sha256];
  const planned = run(newSite, planArgs);
  assert.equal(planned.status, 0, planned.stderr);
  const plan = JSON.parse(planned.stdout);
  assert.match(plan.plan_sha256, /^[0-9a-f]{64}$/);
  const apply = ["--migrate-from", backup, "--expect-migration-sha256", receipt.sha256,
    "--expect-plan", plan.plan_sha256, "--data", live];
  refused(newSite, [...apply.slice(0, 5), "0".repeat(64), ...apply.slice(6)], [live, backup]);
  refused(oldSite, apply, [live, backup]); // plan targets the new projection
  refused(newSite, [...apply, "--setup"], [live, backup]);
  refused(newSite, [...planArgs, "--restore-from", backup], [live, backup]);
  const altered = join(root, "altered");
  cpSync(backup, altered, { recursive: true });
  chmodSync(altered, 0o700);
  chmodSync(join(altered, "state.json"), 0o600);
  const alteredFile = join(altered, "state.json");
  writeFileSync(alteredFile, Buffer.concat([bytes, Buffer.from(" ")]));
  refused(newSite, ["--plan-migration", altered, "--expect-migration-sha256", receipt.sha256], [live, altered]);
  const wrongAccount = join(root, "wrong-account");
  cpSync(backup, wrongAccount, { recursive: true });
  chmodSync(wrongAccount, 0o700);
  chmodSync(join(wrongAccount, "state.json"), 0o600);
  const accountFile = join(wrongAccount, "state.json");
  const modified = { ...document, account: [document.account[0], "different_login"] };
  const changed = Buffer.from(JSON.stringify(modified));
  writeFileSync(accountFile, changed);
  refused(newSite, ["--plan-migration", wrongAccount, "--expect-migration-sha256", sha(changed)], [live, wrongAccount]);
  // A recomputed file hash and a valid plan for an altered history
  // cannot authorize overwriting a different live generation.
  const spliced = join(root, "spliced");
  cpSync(backup, spliced, { recursive: true });
  chmodSync(spliced, 0o700);
  chmodSync(join(spliced, "state.json"), 0o600);
  const forged = structuredClone(document);
  assert.ok(forged.state.audit.length > 0);
  forged.state.audit = "";
  const wire = JSON.stringify(forged);
  writeFileSync(join(spliced, "state.json"), wire);
  const splicePlan = run(newSite, ["--plan-migration", spliced, "--expect-migration-sha256", sha(wire)]);
  assert.equal(splicePlan.status, 0, splicePlan.stderr);
  refused(newSite, ["--migrate-from", spliced, "--expect-migration-sha256", sha(wire),
    "--expect-plan", JSON.parse(splicePlan.stdout).plan_sha256, "--data", live], [live, spliced]);
  const broken = structuredClone(document);
  broken.state.audit += broken.state.audit;
  const invalid = JSON.stringify(broken);
  writeFileSync(join(spliced, "state.json"), invalid);
  refused(newSite, ["--plan-migration", spliced, "--expect-migration-sha256", sha(invalid)], [live, spliced]);
  console.log("shared upgrade input refusals passed");
} finally {
  rmSync(root, { recursive: true, force: true });
}
