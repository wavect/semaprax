// node examples/support-desk/history-sequence.mjs /absolute/generated/site /private/empty/scratch
// The site is the fresh history-policy projection: Member { email, active } accounts
// and Notice { text }, both writable by any signed-in member. Every snapshot is synthetic.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { password, start, succeed } from "./client.mjs";

const [site, root] = process.argv.slice(2);
assert.ok(process.argv.length === 4 && path.isAbsolute(site) && path.isAbsolute(root));
assert.deepEqual(fs.readdirSync(root), [], "use an empty scratch directory");
const at = (name) => path.join(root, name);
const FILES = ["state.json", "db.json", "auth.json", "audit.jsonl"];
const stored = (dir) => FILES.map((file) => fs.readFileSync(path.join(dir, file), "utf8"));
const LAST = Number.MAX_SAFE_INTEGER;
const EXHAUSTED = { error: "audit sequence exhausted" };

// One offline account supplies the row, credential and first audit fact of every snapshot.
const email = "writer@example.test";
succeed(site, ["--init-account", "--data", at("base")], JSON.stringify({ email, active: true, password: password(email) }));
const base = JSON.parse(fs.readFileSync(path.join(at("base"), "state.json"), "utf8"));
assert.match(base.audit, /^\{"seq":1,[^\n]*\n$/);
function snapshot(name, audit) {
  const dir = at(name);
  fs.mkdirSync(dir, { mode: 0o700 });
  const put = (file, text) => fs.writeFileSync(path.join(dir, file), text, { flag: "wx", mode: 0o600 });
  put("db.json", base.db); put("auth.json", base.auth); put("audit.jsonl", audit);
  put("state.json", JSON.stringify({ version: 1, db: base.db, auth: base.auth, audit }) + "\n");
  return dir;
}
const numbered = (token) => base.audit.replace('{"seq":1,', token === undefined ? "{" : `{"seq":${token},`);

// Refusal: a parsed line with any other sequence spelling stops startup and changes nothing.
for (const [name, token] of [
  ["missing", undefined], ["string", '"1"'], ["null", "null"], ["bool", "true"],
  ["zero", "0"], ["negative", "-1"], ["fraction", "1.5"], ["decimal", "1.0"], ["exponent", "1e1"],
  ["nan", "NaN"], ["infinity", "Infinity"], ["leading-zero", "01"], ["object", '{"source":1}'],
  ["unsafe", "9007199254740992"], ["infinite", "1e400"],
]) {
  const dir = snapshot("refuse-" + name, numbered(token));
  // A stale mirror must not be overwritten from an invalid snapshot.
  fs.writeFileSync(path.join(dir, "audit.jsonl"), base.audit);
  const before = stored(dir);
  await assert.rejects(async () => { const desk = await start(site, dir, []); await desk.stop(); }, /^Error: exit [1-9]\d*: [\s\S]*invalid audit sequence/, name);
  assert.deepEqual(stored(dir), before, name);
}

const sequences = async (desk, user, route = "/api/audit") => {
  const reply = await desk.get(user, route);
  assert.equal(reply.status, 200, reply.text);
  return reply.value.map((entry) => entry.seq);
};
async function serve(dir, work) {
  const desk = await start(site, dir, []);
  try { return await work(desk); } finally { await desk.stop(); }
}

// Control: ordinary history continues from a canonical sequence, across a restart,
// and a torn last line is still left unparsed rather than refused.
{
  const dir = snapshot("control", base.audit + '{"seq":2,"at"');
  const { writer, route } = await serve(dir, async (desk) => {
    const writer = await desk.signIn(email);
    const made = await desk.create(writer, "notice", { text: "first" });
    assert.equal(made.status, 201, made.text);
    const route = `/api/notice/${made.value.id}`;
    assert.equal((await desk.put(writer, route, { text: "second" })).status, 200);
    assert.deepEqual(await sequences(desk, writer), [1, 2, 3]);
    assert.deepEqual(await sequences(desk, writer, route + "/history"), [2, 3]);
    return { writer, route };
  });
  await serve(dir, async (desk) => {
    const user = await desk.pin(writer);
    assert.equal((await desk.send("DELETE", route, await desk.prepare(user))).status, 204);
    assert.deepEqual(await sequences(desk, user), [1, 2, 3, 4]);
  });
}

// Boundary: the last safe integer is one more ordinary write. Every later
// mutation is refused with its row, credential, session and ticket effects undone.
{
  const dir = snapshot("boundary", numbered(LAST - 2));
  const views = async (desk, user) => {
    const replies = [];
    for (const route of ["/api/audit", "/api/notice", "/api/member"]) replies.push((await desk.get(user, route)).text);
    return replies;
  };
  const refused = (reply) => {
    assert.equal(reply.status, 503, reply.text);
    assert.deepEqual(reply.value, EXHAUSTED);
  };
  const { writer, route, files } = await serve(dir, async (desk) => {
    const writer = await desk.signIn(email);
    const prior = await desk.create(writer, "notice", { text: "earlier" });
    assert.equal(prior.status, 201, prior.text);
    const made = await desk.create(writer, "notice", { text: "last" });
    assert.equal(made.status, 201, made.text);
    const route = `/api/notice/${made.value.id}`;
    assert.deepEqual(await sequences(desk, writer), [LAST - 2, LAST - 1, LAST]);
    const files = stored(dir), seen = await views(desk, writer), tag = await desk.tag(writer, route);
    assert.ok(files[3].includes(`\n{"seq":${LAST},`) && files[3].endsWith("\n"), "the last safe write is stored");

    // The refused create returns its ticket: the same request is refused again, never rejected.
    const ticketed = await desk.prepare(writer, "notice");
    for (let attempt = 0; attempt < 2; attempt++) refused(await desk.send("POST", "/api/notice/once", ticketed, { text: "lost" }));
    const lookup = await desk.send("GET", "/api/notice/once", ticketed);
    assert.equal(lookup.status, 200, lookup.text);
    assert.deepEqual(lookup.value, { committed: false });
    refused(await desk.put(writer, route, { text: "edited" }, tag));
    refused(await desk.send("DELETE", `/api/notice/${prior.value.id}`, await desk.prepare(writer)));
    assert.equal(await desk.tag(writer, route), tag);

    // No provisional account or credential, and the writer keeps password and sessions.
    const ghost = "ghost@example.test";
    refused(await desk.create(writer, "member", { email: ghost, active: true, password: password(ghost) }));
    const entry = await desk.send("POST", "/api/session", await desk.prepare(null), { login: ghost, password: password(ghost) });
    assert.equal(entry.status, 401, entry.text);
    refused(await desk.put(writer, `/api/member/${writer.id}`, { email, active: true, password: password(ghost) }));
    assert.equal((await desk.get(writer, `/api/member/${writer.id}`)).status, 200);
    const replaced = await desk.send("POST", "/api/session", await desk.prepare(null), { login: email, password: password(ghost) });
    assert.equal(replaced.status, 401, replaced.text);

    assert.deepEqual(await views(desk, writer), seen);
    assert.deepEqual(stored(dir), files);
    return { writer, route, files };
  });

  // Restart accepts the stored last safe integer, keeps the evidence and still refuses.
  await serve(dir, async (desk) => {
    const user = await desk.pin(writer);
    assert.deepEqual(await sequences(desk, user), [LAST - 2, LAST - 1, LAST]);
    assert.deepEqual(await sequences(desk, user, route + "/history"), [LAST]);
    refused(await desk.create(user, "notice", { text: "later" }));
    refused(await desk.put(user, route, { text: "later" }));
    assert.deepEqual(stored(dir), files);
  });
  assert.deepEqual(stored(dir), files);
}
console.log("history-sequence-ok");
