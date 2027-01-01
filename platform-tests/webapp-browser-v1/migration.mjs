// node migration.mjs "$BOARD" "$NEXT" "$BAD" "$FOURTH" (generated Workboard sites, Node.js 22+)
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { lstatSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

assert.equal(process.argv.length, 6, "expected BOARD NEXT BAD FOURTH");
const [board, next, bad, fourth] = process.argv.slice(2).map(dir => resolve(dir));
const { sourceDigest, projectionDigest } = await import(pathToFileURL(join(next, "schema.js")));
const root = mkdtempSync(join(tmpdir(), "semaprax-migration-"));
const live = join(root, "live"), backup = join(root, "backup"), dest = join(root, "new");
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const state = dir => readFileSync(join(dir, "state.json"), "utf8");
const email = "private@example.test", password = randomBytes(24).toString("hex");
const task = { title: "Private row data", points: 7, stage: "Open", review: "Open" };
let original, history, first;
function redacted(text) {
  for (const secret of [password, email, task.title, root, original?.slice(4)]) {
    if (secret) assert.ok(!text.includes(secret), "private data in command output");
  }
  assert.ok(!/[0-9a-f]{32}:[0-9a-f]{64}/.test(text), "password hash in command output");
}

// Catch unexpected files and rewrites without printing state, credentials or audit data.
function fingerprint(dir) {
  return sha(JSON.stringify(readdirSync(dir).sort().map(name => {
    const file = join(dir, name), stat = lstatSync(file, { bigint: true });
    assert.ok(stat.isDirectory() || stat.isFile());
    return [name, String(stat.ino), String(stat.mtimeNs), stat.isDirectory() ? fingerprint(file) : sha(readFileSync(file))];
  })));
}
function checkRefusal(out, expected) {
  assert.ok(!out.stdout && !/[a-f0-9]{64}/i.test(out.stderr), "expected redacted refusal");
  if (expected === "usage") {
    assert.equal(out.status, 2);
    assert.ok(out.stderr.startsWith("usage: node server.mjs "));
    return;
  }
  assert.equal(out.status, 1);
  assert.ok(/^[^\r\n]+\n$/.test(out.stderr), "expected one migration diagnostic");
  let diagnostic;
  try { diagnostic = JSON.parse(out.stderr); } catch { assert.fail("expected JSON diagnostic"); }
  assert.ok(diagnostic && Object.keys(diagnostic).sort().join() === "code,hint,schema");
  assert.ok(diagnostic.schema === "semaprax.webapp-migration-error.v1");
  assert.ok(diagnostic.code === expected, "expected migration error " + expected);
  assert.ok(typeof diagnostic.hint === "string" && diagnostic.hint.trim().length > 0);
  redacted(diagnostic.hint);
}
function offline(site, flags, { refuse = false, writes = false, input = "" } = {}) {
  const before = !writes && fingerprint(root);
  const out = spawnSync(process.execPath, [join(site, "server.mjs"), ...flags],
    { input, encoding: "utf8", timeout: 10000, cwd: root });
  assert.ok(!out.error && !out.signal, "offline command failed to exit");
  const text = out.stdout + out.stderr;
  redacted(text);
  assert.ok(!text.includes("listening on"));
  if (!writes) assert.ok(before === fingerprint(root), "offline operation modified files");
  if (refuse) {
    checkRefusal(out, refuse);
  } else {
    assert.equal(out.status, 0);
    assert.ok(!out.stderr);
  }
  return out.stdout;
}

async function serve(site, dir, check) {
  const child = spawn(process.execPath, [join(site, "server.mjs"), "--data", dir, "--host", "127.0.0.1", "--port", "0"],
    { cwd: root, stdio: ["ignore", "pipe", "pipe", "ipc"] });
  const closed = once(child, "close");
  let output = "";
  try {
    const base = await new Promise((ok, fail) => {
      const timer = setTimeout(() => fail(new Error("server startup timed out")), 10000);
      child.once("exit", () => { clearTimeout(timer); fail(new Error("server exited before startup")); });
      child.stderr.on("data", chunk => { output += chunk; });
      child.stdout.on("data", chunk => {
        output += chunk;
        const match = /listening on (http:\/\/127\.0\.0\.1:\d+\/)/.exec(output);
        if (match) { clearTimeout(timer); ok(match[1] + "api/"); }
      });
    });
    await check(base);
  } finally {
    if (child.connected) child.send("semaprax.webapp.stop.v1");
    const timer = setTimeout(() => child.kill("SIGKILL"), 5000);
    try { assert.deepEqual(await closed, [0, null]); } finally { clearTimeout(timer); }
    // Only the ordinary server's startup banner names the active DB.
    // Offline plan and apply commands must never expose even that path.
    redacted(output.replace("(data: " + join(dir, "db.json") + ")", ""));
  }
}
async function request(base, path, status, cookie = "", method = "GET", body) {
  const headers = { cookie };
  if (method !== "GET") {
    const seed = await request(base, "session/csrf", 200, cookie);
    headers.cookie = [cookie, seed.cookie].filter(Boolean).join("; ");
    headers["x-csrf-token"] = seed.value.token;
    headers["content-type"] = "application/json";
  }
  const res = await fetch(base + path, {
    method, headers, body: JSON.stringify(body), redirect: "error", signal: AbortSignal.timeout(10000),
  });
  assert.equal(res.status, status, method + " " + path);
  const text = await res.text();
  assert.ok(!text.includes(password));
  return { value: text && JSON.parse(text), cookie: res.headers.get("set-cookie")?.split(";")[0] };
}
async function login(base) {
  const { cookie } = await request(base, "session", 200, "", "POST", { login: email, password });
  assert.ok(/^sid=[a-f0-9]{64}$/.test(cookie));
  return cookie;
}
function snapshot(dir) {
  assert.deepEqual(readdirSync(dir), ["state.json"]);
  const file = lstatSync(join(dir, "state.json"));
  assert.ok(file.isFile() && file.nlink === 1);
  if (process.platform !== "win32") {
    assert.equal(lstatSync(dir).mode & 0o777, 0o700);
    assert.equal(file.mode & 0o777, 0o600);
  }
  const copy = JSON.parse(state(dir));
  assert.ok(!state(dir).includes(password));
  assert.equal(Object.keys(JSON.parse(copy.auth).sessions).length, 0);
  return copy;
}

try {
  offline(board, ["--data", live, "--init-account"], {
    writes: true, input: JSON.stringify({ email, active: true, viewer: false, password }),
  });
  let inputHash, receipt;
  await serve(board, live, async base => {
    original = await login(base);
    first = (await request(base, "task", 201, original, "POST", task)).value;
    await request(base, "task", 201, original, "POST", { ...task, title: "Discard" });
    await request(base, "task/2", 204, original, "DELETE");
    history = (await request(base, "audit", 200, original)).value;
    const before = fingerprint(live);
    const flags = ["--data", live, "--backup-to", backup, "--for-migration"];
    offline(board, [...flags, "--setup"], { refuse: "usage" });
    offline(board, [...flags, "--for-migration"], { refuse: "usage" });
    const output = offline(board, flags, { writes: true });
    assert.ok(before === fingerprint(live));
    const copy = snapshot(backup), active = JSON.parse(state(live));
    assert.equal(Object.keys(JSON.parse(active.auth).sessions).length, 1);
    assert.ok(active.db === copy.db && active.audit === copy.audit);
    inputHash = sha(state(backup));
    receipt = sha(JSON.stringify(["semaprax.webapp-migration-input.v1", inputHash, ["member", "email"]]));
    assert.ok(output === "backup complete; restored users must sign in again\nsha256=" + inputHash +
      "\nmigration_sha256=" + receipt + "\n");
    // A second valid backup from the same app cannot replace the reviewed input.
    await request(base, "task/1", 200, original, "PUT", { ...task, points: 12 });
    offline(board, ["--data", live, "--backup-to", join(root, "later"), "--for-migration"], { writes: true });
  });

  const saved = fingerprint(backup), initial = fingerprint(live);
  const plan = ["--plan-migration", backup, "--expect-migration-sha256", receipt];
  const output = offline(next, plan);
  assert.ok(output === offline(next, plan) && /^[^\r\n]+\n$/.test(output));
  const { plan_sha256: approved, ...report } = JSON.parse(output);
  const retained = { status: "retained", rows: 1, added: [], removed: [], retyped: [], transformed: [] };
  assert.deepEqual(report, {
    schema: "semaprax.webapp-migration.v1", changed: true,
    entities: [
      { path: "member", ...retained },
      { path: "task", ...retained, added: ["priority"], transformed: ["priority"] },
    ],
    source_digest: sourceDigest, projection_digest: projectionDigest,
    input_sha256: inputHash, output_sha256: report.output_sha256,
  });
  assert.match(report.output_sha256, /^[0-9a-f]{64}$/);
  assert.equal(approved, sha(JSON.stringify(report)));
  const unchanged = JSON.parse(offline(board, plan));
  assert.equal(unchanged.changed, false);
  assert.equal(unchanged.output_sha256, inputHash);
  assert.notEqual(unchanged.plan_sha256, approved);

  const migrate = ["--migrate-from", ...plan.slice(1), "--expect-plan", approved, "--data", dest];
  const refuse = (site, flags, code) => offline(site, flags, { refuse: code });
  for (const flags of [
    plan.slice(0, 2), [...plan, "--data", dest],
    [...plan, "--expect-plan", approved], [...plan, "--port", "0"], [...plan, "--migrate"],
    [...plan, "--for-migration"], [...plan, ...plan], [...plan.slice(0, 3), "invalid"],
    migrate.slice(0, -2), [...migrate.slice(0, 4), "--data", dest],
    [...migrate, "--setup"], [...migrate, "--expect-plan", approved],
  ]) refuse(next, flags, "usage");
  for (const flags of [plan, migrate]) {
    refuse(next, [flags[0], join(root, "missing"), ...flags.slice(2)], "INVALID_BACKUP");
    refuse(next, [flags[0], join(root, "later"), ...flags.slice(2)], "INPUT_MISMATCH");
    refuse(next, [...flags.slice(0, 3), inputHash, ...flags.slice(4)], "INPUT_MISMATCH");
    refuse(bad, flags, "CONSTRAINT_FAILED");
  }
  for (const stale of [unchanged.plan_sha256, report.output_sha256]) {
    refuse(next, [...migrate.slice(0, 5), stale, "--data", dest], "PLAN_MISMATCH");
  }
  for (const invalid of [live, join(backup, "nested"), join(root, "missing", "new")]) {
    refuse(next, [...migrate.slice(0, -1), invalid], "PUBLICATION_FAILED");
  }
  refuse(board, migrate, "PLAN_MISMATCH");

  // A new enum case and edits to surviving field values both affect approval.
  const fourthOutput = offline(fourth, plan);
  const { plan_sha256: revised, ...review } = JSON.parse(fourthOutput);
  const schema = await import(pathToFileURL(join(fourth, "schema.js")));
  assert.deepEqual(review, {
    ...report, source_digest: schema.sourceDigest, projection_digest: schema.projectionDigest,
    output_sha256: review.output_sha256,
    enum_changes: [{ name: "Stage", before: ["Open", "Done"], after: ["Open", "Done", "Deferred"] }],
    entities: [
      report.entities[0],
      { ...report.entities[1], transformed: ["points", "priority"], changed_counts: [{ field: "points", rows: 1 }] },
    ],
  });
  assert.equal(revised, sha(JSON.stringify(review)));
  assert.notEqual(revised, approved);
  assert.notEqual(review.output_sha256, report.output_sha256);
  refuse(fourth, migrate, "PLAN_MISMATCH");
  const alternate = join(root, "alternate");
  const apply = [...migrate.slice(0, 5), revised, "--data", alternate];
  assert.ok(offline(fourth, apply, { writes: true }) === fourthOutput);
  assert.equal(sha(state(alternate)), review.output_sha256);
  const tasks = JSON.parse(snapshot(alternate).db).rows.task;
  assert.equal(tasks.length, 1);
  assert.equal(tasks[0].points, String(task.points + 1));
  assert.equal(tasks[0].priority, "42");

  assert.ok(offline(next, migrate, { writes: true }) === output);
  const migrated = snapshot(dest), source = snapshot(backup);
  assert.equal(sha(state(dest)), report.output_sha256);
  assert.ok(migrated.audit === source.audit && migrated.auth === source.auth);
  refuse(next, migrate, "PUBLICATION_FAILED");
  await serve(next, dest, async base => {
    await request(base, "session", 401, original);
    const fresh = await login(base);
    const row = (await request(base, "task/1", 200, fresh)).value;
    assert.deepEqual(row, { ...first, priority: 42 });
    const audit = (await request(base, "audit", 200, fresh)).value;
    assert.ok(JSON.stringify(audit) === JSON.stringify(history));
    const added = await request(base, "task", 201, fresh, "POST", { ...task, priority: 3, title: "After migration" });
    assert.equal(added.value.id, 3);
  });
  assert.ok(saved === fingerprint(backup) && initial === fingerprint(live));
  console.log("Workboard migration receipt, plan, refusal cases and authenticated restart passed");
} finally {
  rmSync(root, { recursive: true, force: true });
}
