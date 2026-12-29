// node id-limit.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const root = resolve(process.argv[2]);
const generated = file => import(pathToFileURL(join(root, file)));
const { entities, enums, account } = await generated("schema.js");
const { loadState } = await generated("state.mjs");
const { parseJSON } = await generated("runtime.js");
const max = "9223372036854775807", exhausted = "9223372036854775808";
const tasks = "/api/task", last = tasks + "/" + max;
const task = { title: "Last task", points: 1, stage: "Open", review: "Open" };
const dir = mkdtempSync(join(tmpdir(), "workboard-id-limit-"));
const state = join(dir, "state.json");
const snapshot = () => readFileSync(state, "utf8");
const audit = () => readFileSync(join(dir, "audit.jsonl"), "utf8");
const database = () => JSON.parse(JSON.parse(snapshot()).db);

async function serve(check) {
  const child = spawn(process.execPath, [join(root, "server.mjs"), "--host", "127.0.0.1",
    "--port", "0", "--data", dir, "--setup"], { stdio: ["ignore", "pipe", "inherit", "ipc"] });
  try {
    const base = await new Promise((ok, fail) => {
      let output = "";
      const timer = setTimeout(() => fail(new Error("startup timeout " + output)), 10000);
      child.once("error", fail);
      child.once("exit", code => { clearTimeout(timer); fail(new Error("server exit " + code)); });
      child.stdout.on("data", chunk => {
        output += chunk;
        const match = /listening on (http:\/\/127\.0\.0\.1:\d+)\//.exec(output);
        if (match) { clearTimeout(timer); ok(match[1]); }
      });
    });
    const headers = {};
    async function call(status, method, path, body) {
      const res = await fetch(base + path, { method, headers, body: JSON.stringify(body),
        redirect: "error", signal: AbortSignal.timeout(10000) });
      const text = await res.text();
      assert.equal(res.status, status, method + " " + path + " " + text);
      return { text, headers: res.headers };
    }
    const csrf = await call(200, "GET", "/api/session/csrf");
    headers.cookie = csrf.headers.get("set-cookie").split(";")[0];
    headers["x-csrf-token"] = JSON.parse(csrf.text).token;
    headers["content-type"] = "application/json";
    await check(call);
  } finally {
    if (child.connected) {
      const exited = once(child, "exit");
      child.send("semaprax.webapp.stop.v1");
      const timer = setTimeout(() => child.kill("SIGKILL"), 5000);
      try { assert.deepEqual(await exited, [0, null]); } finally { clearTimeout(timer); }
    }
  }
}

function checkSnapshots() {
  function load(db) {
    const tables = new Map(entities.map(ent => [ent.path, { ent, rows: new Map(), next: 1n }]));
    loadState(JSON.stringify(db), tables, enums, account, false);
    return tables.get("task");
  }
  const db = database();
  assert.equal(db.next.task, exhausted);
  assert.equal(db.rows.task[0].id, max);
  assert.equal(load(db).next, BigInt(exhausted));
  for (const invalid of ["0", "9223372036854775809", "0" + exhausted, { source: exhausted }]) {
    const copy = structuredClone(db);
    copy.next.task = invalid;
    assert.throws(() => load(copy), /invalid next id task/);
  }
  db.rows.task[0].id = exhausted;
  assert.throws(() => load(db), /invalid stored row task/);
}

async function refuseCreate(call) {
  const before = snapshot(), log = audit();
  await call(507, "POST", tasks, { ...task, title: "Another task" });
  assert.equal(snapshot(), before);
  assert.equal(audit(), log);
}

try {
  await serve(call => call(201, "POST", "/api/member",
    { email: "worker@example.test", active: true, viewer: false }));

  // Seed the authoritative snapshot offline. Restart repairs the old mirrors.
  const seeded = JSON.parse(snapshot()), db = JSON.parse(seeded.db);
  db.next.task = max;
  writeFileSync(state, JSON.stringify({ ...seeded, db: JSON.stringify(db) }));

  await serve(async call => {
    const created = await call(201, "POST", tasks, task);
    assert.equal(created.headers.get("location"), last);
    assert.equal(parseJSON(created.text).id.source, max);
  });
  checkSnapshots();

  await serve(async call => {
    const found = await call(200, "GET", last);
    assert.equal(parseJSON(found.text).id.source, max);
    assert.equal(JSON.parse(found.text).title, task.title);
    await refuseCreate(call);
    await call(204, "DELETE", last);
    assert.equal(database().next.task, exhausted);
  });
  await serve(async call => {
    await call(404, "GET", last);
    await refuseCreate(call);
  });
  console.log("Workboard final i64 ID, restart, exhaustion and snapshot checks passed");
} finally { rmSync(dir, { recursive: true, force: true }); }
