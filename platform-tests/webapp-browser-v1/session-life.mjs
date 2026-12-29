// node session-life.mjs WORKBOARD_ROOT
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, rmdirSync } from "node:fs";
import { join } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

const fixture = await start(process.argv[2]);
const api = fixture.baseURL + "api/";
const state = () => readFileSync(join(fixture.dataDir, "state.json"), "utf8");
const sessions = () => Object.keys(JSON.parse(JSON.parse(state()).auth).sessions);

const local = (path, options) => fetch(api + path, {
  ...options, redirect: "error", signal: AbortSignal.timeout(10000),
});

async function mutate(method, path, body, status, cookie) {
  const csrf = await local("session/csrf", { headers: cookie ? { cookie } : {} });
  assert.equal(csrf.status, 200);
  const seed = csrf.headers.get("set-cookie").split(";")[0];
  const response = await local(path, {
    method, body: JSON.stringify(body),
    headers: {
      cookie: [cookie, seed].filter(Boolean).join("; "),
      "x-csrf-token": (await csrf.json()).token,
      "content-type": "application/json",
    },
  });
  const text = await response.text();
  assert.equal(response.status, status, method + " " + path + ": " + text);
  if (status === 500) {
    assert.equal(text, '{"error":"could not persist"}');
    assert.equal(response.headers.get("set-cookie"), null);
  }
  return response.headers.get("set-cookie")?.split(";")[0];
}

async function current(cookie, email) {
  assert.ok(cookie);
  const response = await local("session", { headers: { cookie } });
  assert.equal(response.status, email ? 200 : 401);
  if (email) assert.equal((await response.json()).email, email);
  else await response.text();
}

try {
  const owner = { email: "owner@example.test", active: true, viewer: false };
  const member = { email: "member@example.test", active: true, viewer: true };
  const password = "original-passphrase", replacement = "replacement-passphrase";
  const login = (email, password, status = 200) => mutate("POST", "session", { email, password }, status);
  await mutate("POST", "member", { ...owner, password }, 201);
  const admin = await login(owner.email, password);
  const ownerSessions = sessions();
  assert.equal(ownerSessions.length, 1);
  await mutate("POST", "member", { ...member, password }, 201, admin);
  const update = (changes, status = 200) => mutate("PUT", "member/2", { ...member, ...changes }, status, admin);
  const first = await login(member.email, password);

  // Fail staging after the mirrors are prepared, before the state rename.
  const before = state(), blocker = join(fixture.dataDir, "state.json.tmp");
  mkdirSync(blocker);
  try {
    for (const attempt of [
      () => update({ viewer: false }, 500),
      () => update({ password: replacement }, 500),
      // Use the owner here to keep the member within its five sign-in attempts.
      () => login(owner.email, password, 500),
      () => mutate("DELETE", "session", undefined, 500, first),
    ]) {
      await attempt();
      assert.equal(state(), before);
      await current(first, member.email);
      await current(admin, owner.email);
    }
  } finally { rmdirSync(blocker); }
  assert.equal(state(), before);
  await current(first, member.email);
  const second = await login(member.email, password);
  assert.notEqual(first, second);
  await current(second, member.email);
  // A subsequent successful publication must not expose any rolled-back writes.
  const prior = JSON.parse(before), recovered = JSON.parse(state());
  assert.equal(recovered.db, prior.db);
  assert.equal(recovered.audit, prior.audit);
  assert.deepEqual(JSON.parse(recovered.auth).passwords, JSON.parse(prior.auth).passwords);
  assert.equal(sessions().length, 3);

  await update({ password: replacement });
  assert.deepEqual(sessions(), ownerSessions);
  await current(first);
  await current(second);
  await current(admin, owner.email);
  await login(member.email, password, 401);

  const changed = await login(member.email, replacement);
  await current(changed, member.email);
  await update({ active: false });
  assert.deepEqual(sessions(), ownerSessions);
  await current(changed);
  await update({ active: true });
  await current(changed);

  const restored = await login(member.email, replacement);
  await current(restored, member.email);
  await mutate("DELETE", "member/2", undefined, 204, admin);
  assert.deepEqual(sessions(), ownerSessions);
  await current(restored);
  await current(admin, owner.email);
  await mutate("DELETE", "session", undefined, 204, admin);
  await current(admin);
  assert.deepEqual(sessions(), []);
} finally { await stop(fixture); }
