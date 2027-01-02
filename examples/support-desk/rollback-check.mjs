// Rollback drill that keeps work done after the upgrade, then rolls forward.
//   node rollback-check.mjs <site from support-desk.spx> <site from support-desk-rollback.spx>
// Loopback and synthetic people only. It removes its temporary directory.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { GUARDS, MULTIPART, SERVE, member, offline, password, start, succeed, upload } from "./client.mjs";

if (process.argv.length !== 4) {
  console.error("usage: node rollback-check.mjs <support-desk site> <support-desk-rollback site>");
  process.exit(2);
}
const [app, recovery] = process.argv.slice(2).map((arg) => path.resolve(arg));
const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "semaprax-desk-rollback-")));
const at = (name) => path.join(root, name);
let desk = null, requests = 0;
const close = async () => { if (desk) { requests += desk.requests; await desk.stop(); desk = null; } };
const expect = async (status, reply) => {
  const actual = await reply;
  assert.equal(actual.status, status, actual.text);
  return actual;
};
const created = async (by, entity, row) => (await expect(201, desk.create(by, entity, row))).value.id;
const hired = (by, row) => created(by, "member", { ...row, password: password(row.email) });
const read = async (by, route) => (await expect(200, desk.get(by, route))).value;
const pick = (value, names) => Object.fromEntries(names.map((name) => [name, value[name]]));
const published = (data) => fs.readFileSync(path.join(data, "state.json"));
const digest = (output, name) => new RegExp(`^${name}=([0-9a-f]{64})$`, "m").exec(output)[1];

const OPS = "ops@example.test", LEAD = "lead@one.test", AGENT = "agent@one.test", USER = "user@one.test",
  PEER = "peer@one.test", RIVAL = "lead@two.test";
const FIELDS = ["tenant", "contact_id", "member_id", "subject", "details", "priority", "stage", "requester", "resolution"];
const NO_TAG = "0".repeat(64);

/** Back up with one site, review the plan with the other and apply it to a
 *  fresh directory. Both releases store the same fields, so no migration step
 *  may run and the destination must hold exactly the bytes of the backup. */
function move(from, source, to, target, tickets) {
  const backup = target + "-input";
  const output = succeed(from, ["--data", source, "--backup-to", backup, "--for-migration"]);
  const saved = published(backup);
  const input = [backup, "--expect-migration-sha256", digest(output, "migration_sha256")];
  const plan = JSON.parse(succeed(to, ["--plan-migration", ...input]));
  assert.equal(plan.changed, false, "the releases no longer store the same fields");
  assert.equal(plan.enum_changes, undefined);
  assert.equal(plan.output_sha256, plan.input_sha256);
  for (const entity of plan.entities) {
    assert.equal(entity.status, "retained", `${entity.path} would be lost`);
    assert.deepEqual([entity.added, entity.removed, entity.retyped, entity.transformed], [[], [], [], []], entity.path);
    assert.equal(entity.changed_counts, undefined, entity.path);
  }
  assert.equal(plan.entities.find((entity) => entity.path === "ticket").rows, tickets);
  const apply = (approved) => ["--migrate-from", ...input, "--expect-plan", approved, "--data", target];
  const refused = offline(to, apply("0".repeat(64)));
  assert.equal(refused.status, 1, refused.stderr);
  assert.equal(JSON.parse(refused.stderr).code, "PLAN_MISMATCH");
  assert.ok(!fs.existsSync(target), "an unreviewed plan must not create the destination");
  succeed(to, apply(plan.plan_sha256));
  assert.ok(published(backup).equals(saved), "the move changed its input");
  assert.ok(published(target).equals(saved), "the move changed a row, a password or the audit log");
  const [before, after] = [source, target].map((data) => JSON.parse(published(data)));
  assert.deepEqual([after.db, after.audit], [before.db, before.audit]);
}

try {
  // ---- current release: one open, one assigned and one resolved ticket ----
  succeed(app, ["--init-account", "--data", at("live")], JSON.stringify({ ...member(OPS, 0, "Operator"), password: password(OPS) }));
  desk = await start(app, at("live"), SERVE);
  let ops = await desk.signIn(OPS);
  await hired(ops, member(LEAD, 1, "Lead"));
  await hired(ops, member(RIVAL, 2, "Lead"));
  let lead = await desk.signIn(LEAD);
  const agentId = await hired(lead, member(AGENT, 1, "Agent"));
  const userId = await hired(lead, member(USER, 1, "Requester"));
  await hired(lead, member(PEER, 1, "Requester"));
  const contact_id = await created(lead, "contact", { tenant: 1, member_id: userId, name: "User One" });
  let agent, user, peer, rival;
  const signIn = async () => {
    [ops, lead, agent, user, peer, rival] = [await desk.signIn(OPS), await desk.signIn(LEAD), await desk.signIn(AGENT),
      await desk.signIn(USER), await desk.signIn(PEER), await desk.signIn(RIVAL)];
  };
  await signIn();
  const request = (subject, priority) => ({ tenant: 1, contact_id, member_id: userId, subject, details: "It stopped.", priority, stage: "Open", requester: 0, resolution: "" });
  // Each priority occurs once, so a reset to any single value is visible.
  const waiting = await created(user, "ticket", request("Waiting", "High"));
  const held = await created(user, "ticket", request("Held", "Urgent"));
  const done = await created(user, "ticket", request("Done", "Normal"));
  for (const id of [held, done]) await expect(200, desk.act(agent, id, "assign", { input_assignee: agentId }));
  await expect(200, desk.act(agent, done, "resolve", { input_resolution: "Replaced the cable" }));
  const reply = (ticket_id, member_id, body) => ({ tenant: 1, ticket_id, requester: userId, member_id, body });
  const question = `/api/reply/${await created(agent, "reply", reply(held, agentId, "Which room?"))}`;
  const note = `/api/note/${await created(agent, "note", { tenant: 1, ticket_id: held, member_id: agentId, body: "Spare in store" })}`;
  const bytes = Buffer.from([0, 255, 13, 10, 128, 7]);
  const attach = async (by, label) => (await expect(201, desk.send("POST", "/api/attachment/once", await desk.prepare(by, "attachment"),
    upload({ tenant: 1, ticket_id: held, requester: userId, member_id: userId, label }, "room.log", bytes), MULTIPART))).value.id;
  const file = `/api/attachment/${await attach(user, "Log")}/uploads/file`;
  const route = (id) => `/api/ticket/${id}`;
  const ticket = async (by, id) => pick(await read(by, route(id)), FIELDS);
  const history = async (by, id) => (await expect(200, desk.get(by, route(id) + "/history"))).text;

  const original = {}, entries = {};
  for (const id of [waiting, held, done]) {
    original[id] = await ticket(user, id);
    entries[id] = await history(user, id);
  }
  assert.deepEqual([waiting, held, done].map((id) => original[id].priority), ["High", "Urgent", "Normal"]);
  assert.deepEqual(JSON.parse(entries[held]).map((entry) => entry.action), ["create", "update"]);

  /** Every release must give each reader the same rows and the same refusals. */
  const unchanged = async (ids) => {
    for (const id of ids) for (const by of [lead, agent, user]) {
      assert.deepEqual(await ticket(by, id), original[id]);
      assert.equal(await history(by, id), entries[id]);
    }
    assert.equal((await read(user, question)).body, "Which room?");
    assert.equal((await read(agent, note)).body, "Spare in store");
    await expect(404, desk.get(user, note));
    assert.deepEqual((await expect(200, desk.get(agent, file))).bytes, bytes);
    for (const outsider of [peer, rival, ops]) {
      for (const hidden of [route(held), route(held) + "/history", question, note, file]) await expect(404, desk.get(outsider, hidden));
      await expect(404, desk.put(outsider, route(waiting), { ...original[waiting], priority: "Normal" }, NO_TAG));
      assert.deepEqual(await read(outsider, "/api/ticket"), []);
    }
    for (const target of [route(held), question, note]) {
      const headers = { ...(await desk.prepare(agent)), "x-semaprax-if-row": await desk.tag(agent, target) };
      // The agent may not edit frozen tickets in recovery. Both releases refuse.
      await expect(403, desk.send("DELETE", target, headers));
    }
  };
  await unchanged([waiting, held, done]);
  await close();

  // ---- roll back: the same rows under the restricted rules ----
  move(app, at("live"), recovery, at("recovery"), 3);
  desk = await start(recovery, at("recovery"), [...GUARDS, "--allow-uploads"]);
  await expect(401, desk.get(user, route(held)));
  await signIn();
  await unchanged([waiting, held, done]);

  // Intake and discussion continue, and priority stays a working field.
  const late = request("After the rollback", "Urgent");
  await expect(400, desk.create(user, "ticket", { ...late, stage: "Assigned", member_id: userId, requester: userId }));
  await expect(400, desk.create(user, "ticket", { ...late, priority: "Later" }));
  const { priority: _, ...unranked } = late;
  await expect(400, desk.create(user, "ticket", unranked));
  const added = await created(user, "ticket", late);
  const revised = { ...original[waiting], details: "It stopped twice." };
  await expect(400, desk.put(user, route(waiting), { ...revised, requester: userId }));
  await expect(200, desk.put(user, route(waiting), revised));
  const answer = `/api/reply/${await created(user, "reply", reply(held, userId, "Room 12"))}`;

  // Assigned and resolved tickets are frozen, and no workflow action exists.
  for (const id of [held, done]) {
    const tag = await desk.tag(lead, route(id));
    for (const by of [lead, agent, user]) {
      await expect(403, desk.put(by, route(id), { ...original[id], details: "Changed" }));
      await expect(403, desk.put(by, route(id), { ...original[id], priority: "High" }));
    }
    for (const verb of ["assign", "release", "resolve", "reopen"]) await expect(404, desk.act(lead, id, verb));
    assert.equal(await desk.tag(lead, route(id)), tag, "a refusal changed the ticket");
  }
  await expect(404, desk.act(lead, waiting, "assign", { input_assignee: agentId }));
  // The assignee must still qualify when the desk rolls forward.
  const holder = `/api/member/${agentId}`, holderTag = await desk.tag(lead, holder);
  await expect(400, desk.put(lead, holder, member(AGENT, 1, "Agent", false)));
  await expect(400, desk.put(lead, holder, member(AGENT, 1, "Requester")));
  const kept = await expect(403, desk.send("DELETE", holder, { ...(await desk.prepare(lead)), "x-semaprax-if-row": holderTag }));
  assert.deepEqual(kept.value, { error: "not allowed to delete this Member" });
  assert.equal(await desk.tag(lead, holder), holderTag);
  for (const id of [waiting, added]) {
    original[id] = await ticket(user, id);
    entries[id] = await history(user, id);
  }
  assert.deepEqual(original[waiting], revised);
  assert.deepEqual(original[added], late);
  await close();

  // ---- roll forward: assignments resume and nothing written in between is lost ----
  move(recovery, at("recovery"), app, at("forward"), 4);
  desk = await start(app, at("forward"), SERVE);
  await expect(401, desk.get(user, route(held)));
  await signIn();
  await unchanged([waiting, held, done, added]);
  assert.equal((await read(agent, answer)).body, "Room 12");
  // The workflow resumes, and its actions leave the priority alone.
  await expect(200, desk.act(agent, held, "resolve", { input_resolution: "Swapped the spare" }));
  assert.deepEqual(await ticket(user, held), { ...original[held], stage: "Resolved", resolution: "Swapped the spare" });
  await expect(200, desk.act(agent, added, "assign", { input_assignee: agentId }));
  await expect(200, desk.act(agent, added, "release"));
  assert.deepEqual(await ticket(user, added), late);
  await expect(200, desk.act(agent, added, "assign", { input_assignee: agentId }));
  await expect(200, desk.act(agent, added, "resolve", { input_resolution: "Answered" }));
  assert.deepEqual(await ticket(user, added),
    { ...late, stage: "Resolved", member_id: agentId, requester: userId, resolution: "Answered" });
  await close();
  console.log(`support-desk-rollback-ok requests=${requests}`);
} finally {
  await close();
  fs.rmSync(root, { recursive: true, force: true });
}
