// End-to-end check of the generated support desk over loopback HTTP.
//   node check.mjs <site from support-desk.spx> <site from support-desk-v1.spx>
// It uses synthetic people and a temporary directory, which it removes.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { GUARDS, MULTIPART, SERVE, member, offline, password, start, succeed, upload } from "./client.mjs";

if (process.argv.length !== 4) {
  console.error("usage: node check.mjs <support-desk site> <support-desk-v1 site>");
  process.exit(2);
}
const [app, v1] = process.argv.slice(2).map((arg) => path.resolve(arg));
const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "semaprax-desk-")));
const at = (name) => path.join(root, name);
const began = performance.now();
let desk = null, requests = 0;
const open = async (...args) => { desk = await start(...args); };
const close = async () => { if (desk) { requests += desk.requests; await desk.stop(); desk = null; } };
const expect = async (status, reply) => {
  const actual = await reply;
  assert.equal(actual.status, status, actual.text);
  return actual;
};
const created = async (user, entity, row) => (await expect(201, desk.create(user, entity, row))).value.id;
const hired = (by, row) => created(by, "member", { ...row, password: password(row.email) });
const hex = (output, name) => new RegExp(`^${name}=([0-9a-f]{64})$`, "m").exec(output)[1];

const OPS = "ops@example.test", LEAD = "lead@one.test", AGENT = "agent@one.test", SECOND = "second@one.test",
  USER = "user@one.test", PEER = "peer@one.test", RIVAL = "lead@two.test";
// Each requester needs one contact. A ticket refers to it for its whole life.
const contacts = new Map();
const introduce = async (by, tenant, member_id, name) =>
  contacts.set(member_id, await created(by, "contact", { tenant, member_id, name }));
const ticket = (tenant, member_id, subject, rest = {}) =>
  ({ tenant, contact_id: contacts.get(member_id), member_id, subject, details: "It stopped after the update.", priority: "Normal", stage: "Open", requester: 0, resolution: "", ...rest });
const actions = async (user, route) => (await expect(200, desk.get(user, route + "/history"))).value.map((entry) => entry.action);

try {
  // ---- first release: provision offline, then take one request ----
  succeed(v1, ["--init-account", "--data", at("v1")], JSON.stringify({ ...member(OPS, 0, "Operator"), password: password(OPS) }));
  await open(v1, at("v1"), GUARDS);
  const ops = await desk.signIn(OPS);
  const leadId = await hired(ops, member(LEAD, 1, "Lead"));
  const earliestLead = await desk.signIn(LEAD);
  // Probe exactly the same ID before and after the other workspace owns it.
  const nextId = leadId + 1;
  const blindContact = () => expect(400, desk.create(earliestLead, "contact",
    { tenant: 1, member_id: nextId, name: "Other workspace" }));
  const absent = await blindContact();
  assert.equal(await hired(ops, member(RIVAL, 2, "Lead")), nextId);
  await expect(404, desk.get(earliestLead, `/api/member/${nextId}`));
  assert.equal((await blindContact()).text, absent.text);
  assert.deepEqual((await expect(200, desk.get(earliestLead, "/api/contact"))).value, []);
  // The operator provisions leads and nothing else. It cannot see tickets.
  await expect(403, desk.create(ops, "member", { ...member("x@one.test", 1, "Agent"), password: password("x") }));
  const firstLead = earliestLead;
  const agentId = await hired(firstLead, member(AGENT, 1, "Agent"));
  const secondId = await hired(firstLead, member(SECOND, 1, "Agent"));
  const userId = await hired(firstLead, member(USER, 1, "Requester"));
  const peerId = await hired(firstLead, member(PEER, 1, "Requester"));
  await introduce(firstLead, 1, leadId, "Lead One");
  await introduce(firstLead, 1, userId, "User One");
  await introduce(firstLead, 1, peerId, "Peer One");
  // An operator may remove a lead but cannot inspect that lead's contact.
  const blockedLead = `/api/member/${leadId}`;
  const leadTag = await desk.tag(ops, blockedLead);
  await expect(404, desk.get(ops, `/api/contact/${contacts.get(leadId)}`));
  const blocked = await expect(409, desk.send("DELETE", blockedLead,
    { ...(await desk.prepare(ops)), "x-semaprax-if-row": leadTag }));
  assert.deepEqual(blocked.value, { error: "cannot delete: row is referenced" });
  assert.equal(await desk.tag(ops, blockedLead), leadTag);
  const firstUser = await desk.signIn(USER);
  const { priority: _, requester: _none, ...intake } = ticket(1, userId, "Printer offline");
  const migrated = await created(firstUser, "ticket", { ...intake, assignee: 0 });
  assert.deepEqual((await expect(200, desk.get(ops, "/api/ticket"))).value, []);
  await close();

  // ---- upgrade into a fresh directory; the old data stays for rollback ----
  const output = succeed(v1, ["--data", at("v1"), "--backup-to", at("v1-backup"), "--for-migration"]);
  const receipt = hex(output, "migration_sha256"), rollback = hex(output, "sha256");
  const input = [at("v1-backup"), "--expect-migration-sha256", receipt];
  const plan = JSON.parse(succeed(app, ["--plan-migration", ...input]));
  assert.equal(plan.changed, true);
  const moved = plan.entities.find((entity) => entity.path === "ticket");
  assert.deepEqual([moved.added, moved.removed], [["priority", "requester"], ["assignee"]]);
  const apply = (approved) => ["--migrate-from", ...input, "--expect-plan", approved, "--data", at("live")];
  assert.notEqual(offline(app, apply("0".repeat(64))).status, 0, "an unreviewed plan must not apply");
  assert.ok(!fs.existsSync(at("live")));
  succeed(app, apply(plan.plan_sha256));

  // ---- second release: the whole desk ----
  await open(app, at("live"), SERVE);
  let lead = await desk.signIn(LEAD), agent = await desk.signIn(AGENT), user = await desk.signIn(USER);
  const rival = await desk.signIn(RIVAL), second = await desk.signIn(SECOND);
  let peer = await desk.signIn(PEER);
  await introduce(rival, 2, rival.id, "Lead Two");
  // Contacts follow the same workspace and role rules as tickets.
  await expect(400, desk.create(rival, "contact", { tenant: 2, member_id: secondId, name: "Foreign member" }));
  await expect(403, desk.create(user, "contact", { tenant: 1, member_id: secondId, name: "Somebody else" }));
  for (const outsider of [rival, peer]) await expect(404, desk.get(outsider, `/api/contact/${contacts.get(userId)}`));
  const old = `/api/ticket/${migrated}`;
  assert.equal((await expect(200, desk.get(user, old))).value.priority, "Normal");
  let screen = await desk.follow(lead);
  const foreign = await desk.follow(rival);

  // Forged and invalid submissions leave nothing behind.
  const forged = async (status, by, row) => {
    await expect(status, desk.create(by, "ticket", row));
    assert.equal((await desk.get(lead, "/api/ticket")).value.length, 1);
  };
  await forged(403, user, ticket(1, leadId, "As somebody else"));
  await forged(400, user, ticket(2, userId, "Into another workspace"));
  await forged(400, user, ticket(1, userId, ""));
  await forged(400, user, ticket(1, userId, "Assign myself", { stage: "Assigned", requester: userId }));
  const row = ticket(1, userId, "VPN rejects my login", { priority: "Urgent" });
  const draft = await desk.prepare(user, "ticket");
  await expect(401, desk.send("POST", "/api/ticket/once", { ...draft, cookie: draft.cookie.replace(user.sid + "; ", "") }, row));
  await expect(403, desk.send("POST", "/api/ticket/once", { ...draft, "x-csrf-token": "0".repeat(64) }, row));
  await expect(401, desk.send("POST", "/api/ticket/once", { ...draft, "x-semaprax-session": lead.pin }, row));
  await expect(428, desk.send("POST", "/api/ticket", await desk.prepare(user), row));

  // A failed save rolls the whole change back. The same draft then commits
  // once, and delivering it again changes nothing.
  const blocker = path.join(at("live"), "state.json.tmp");
  fs.writeFileSync(blocker, "occupied", { flag: "wx", mode: 0o600 });
  await expect(500, desk.send("POST", "/api/ticket/once", draft, row));
  assert.equal((await desk.get(lead, "/api/ticket")).value.length, 1);
  fs.unlinkSync(blocker);
  const id = (await expect(201, desk.send("POST", "/api/ticket/once", draft, row))).value.id;
  await expect(409, desk.send("POST", "/api/ticket/once", draft, row));
  const { "x-csrf-token": _token, ...check } = draft;
  assert.deepEqual((await expect(200, desk.fetch("/api/ticket/once", { headers: check }))).value, { committed: true });
  assert.equal((await desk.get(lead, "/api/ticket")).value.length, 2);
  const route = `/api/ticket/${id}`;
  await screen.until(({ entity, row: seen }) => entity === "ticket" && seen?.subject === row.subject);

  // Neither another workspace nor another requester can reach the ticket.
  for (const outsider of [rival, peer]) {
    assert.deepEqual((await expect(200, desk.get(outsider, "/api/ticket"))).value, []);
    for (const hidden of [route, route + "/history", route + "/links"]) await expect(404, desk.get(outsider, hidden));
    await expect(404, desk.send("POST", `${route}/actions/assign/guarded`,
      { ...(await desk.prepare(outsider)), "x-semaprax-if-row": "0".repeat(64) }, { input_assignee: outsider.id }));
    assert.equal((await desk.get(outsider, "/api/~dashboard")).value.ticket.inputs.count_rows, "0");
  }
  await expect(404, desk.get(rival, `/api/member/${userId}`));
  // The runtime's audit log spans workspaces, so no role may read it.
  for (const anyone of [lead, agent, user, rival]) await expect(403, desk.get(anyone, "/api/audit"));
  await expect(403, desk.put(lead, `/api/member/${leadId}`, member(LEAD, 1, "Lead", false)));

  // Assignment. Only existing, active staff of this workspace may hold a
  // ticket. Each refusal leaves the row and its history as they were.
  const opened = await desk.tag(lead, route);
  const goneId = await hired(lead, member("gone@one.test", 1, "Agent", false));
  await expect(403, desk.act(user, id, "assign", { input_assignee: agentId }));
  const refused = { missing: 999999, disabled: goneId, requester: userId, foreign: rival.id, zero: 0 };
  const denied = async (tag) => {
    let absentBody;
    for (const [why, input_assignee] of Object.entries(refused)) {
      const reply = await desk.act(lead, id, "assign", { input_assignee });
      assert.equal(reply.status, 400, `${why}: ${reply.text}`);
      if (why === "missing") absentBody = reply.text;
      if (why === "foreign") assert.equal(reply.text, absentBody);
      assert.equal(await desk.tag(lead, route), tag, `${why}: the ticket changed`);
    }
  };
  await denied(opened);
  assert.deepEqual(await actions(lead, route), ["create"]);
  await expect(428, desk.send("POST", `${route}/actions/assign`, await desk.prepare(lead), { input_assignee: agentId }));
  const race = await Promise.all([lead, agent].map((by) => desk.act(by, id, "assign", { input_assignee: agentId }, opened)));
  assert.deepEqual(race.map((reply) => reply.status).sort(), [200, 412]);
  await expect(412, desk.act(lead, id, "assign", { input_assignee: secondId }, opened));
  await expect(403, desk.act(second, id, "assign", { input_assignee: secondId }));
  // Existing-row access must not authorize an agent's proposed reassignment.
  await expect(403, desk.act(agent, id, "assign", { input_assignee: secondId }));
  const held = (await expect(200, desk.get(agent, route))).value;
  assert.deepEqual([held.member_id, held.requester], [agentId, userId]);
  await denied(await desk.tag(lead, route));
  // An ordinary edit cannot name a missing holder or replace the requester.
  const { id: _id, ...fields } = held;
  const plain = Object.fromEntries(Object.keys(row).map((name) => [name, fields[name]]));
  const missingHolder = await expect(400, desk.put(lead, route, { ...plain, member_id: 999999 }));
  const hiddenHolder = await expect(400, desk.put(lead, route, { ...plain, member_id: rival.id }));
  assert.equal(hiddenHolder.text, missingHolder.text);
  await expect(400, desk.put(lead, route, { ...plain, requester: peerId }));
  assert.deepEqual((await expect(200, desk.get(user, route))).value.requester, userId);
  await expect(404, desk.get(peer, route));
  assert.deepEqual(await actions(lead, route), ["create", "update"]);
  // An assignee stays active and present until the ticket moves on.
  const holder = `/api/member/${agentId}`;
  await expect(400, desk.put(lead, holder, member(AGENT, 1, "Agent", false)));
  const visible = await expect(409, desk.send("DELETE", holder, { ...(await desk.prepare(lead)), "x-semaprax-if-row": await desk.tag(lead, holder) }));
  assert.match(visible.value.error, new RegExp(`referenced by Ticket ${id} `));
  await expect(403, desk.put(user, route, { ...row, details: "Changed after assignment" }));
  await screen.until(({ entity, row: seen }) => entity === "ticket" && seen?.member_id === agentId);

  // Discussion, private notes and one file.
  const reply = (member_id, body, rest = {}) => ({ tenant: 1, ticket_id: id, requester: userId, member_id, body, ...rest });
  const answer = await created(agent, "reply", reply(agentId, "Which client version?"));
  await created(user, "reply", reply(userId, "Version 7 <b>beta</b>"));
  await expect(403, desk.create(user, "reply", reply(agentId, "As the agent")));
  await expect(400, desk.create(agent, "reply", reply(agentId, "Wrong addressee", { requester: peerId })));
  await expect(400, desk.create(rival, "reply", reply(rival.id, "From outside", { tenant: 2 })));
  const note = await created(agent, "note", { tenant: 1, ticket_id: id, member_id: agentId, body: "Known beta fault" });
  await expect(404, desk.get(user, `/api/note/${note}`));
  await expect(403, desk.create(user, "note", { tenant: 1, ticket_id: id, member_id: userId, body: "x" }));
  const links = (await expect(200, desk.get(user, route + "/links"))).value;
  const linked = (entity) => links.find((group) => group.entity === entity).labels.length;
  assert.deepEqual([linked("reply"), linked("note")], [2, 0]);
  const bytes = Buffer.from([0, 255, 13, 10, 128, 7]);
  const file = { tenant: 1, ticket_id: id, requester: userId, member_id: userId, label: "Client log" };
  const send = async (by, metadata, content) =>
    desk.send("POST", "/api/attachment/once", await desk.prepare(by, "attachment"), upload(metadata, "client.log", content), MULTIPART);
  await expect(403, send(user, { ...file, member_id: agentId }, bytes));
  await expect(400, send(user, file, Buffer.alloc(0)));
  await expect(413, send(user, file, Buffer.alloc(262145)));
  const attachment = `/api/attachment/${(await expect(201, send(user, file, bytes))).value.id}`, download = attachment + "/uploads/file";
  assert.deepEqual((await expect(200, desk.get(agent, download))).bytes, bytes);
  await expect(404, desk.get(rival, download));
  await expect(404, desk.get(peer, download));

  const uploadLog = await expect(200, desk.get(user, attachment + "/history"));
  assert.match(uploadLog.value[0].changes.file[1], /^client\.log \(6 bytes, sha256 [a-f0-9]{64}\)$/);
  assert.ok(!uploadLog.text.includes(bytes.toString("base64")));
  // A dropped reader resumes from its position without missing a change.
  screen.close();
  await expect(400, desk.act(agent, id, "resolve", { input_resolution: "" }));
  await expect(400, desk.put(agent, route, { ...row, stage: "Resolved", member_id: agentId, requester: userId, resolution: "Skip the action" }));
  await expect(200, desk.act(agent, id, "resolve", { input_resolution: "Installed version 8" }));
  screen = await desk.follow(lead, screen.cursor);
  await screen.until(({ entity, row: seen }) => entity === "ticket" && seen?.stage === "Resolved");
  await expect(200, desk.act(lead, id, "reopen"));
  await expect(200, desk.act(agent, id, "resolve", { input_resolution: "Installed version 8.1" }));
  const done = (await expect(200, desk.get(user, route))).value;
  assert.deepEqual([done.stage, done.member_id, done.requester, done.resolution], ["Resolved", agentId, userId, "Installed version 8.1"]);
  // Refused, stale and rolled-back attempts are absent from the history.
  assert.deepEqual(await actions(user, route), ["create", "update", "update", "update", "update"]);

  // The conversation is permanent. Each writer below may edit the row, which
  // the edit proves, but may not delete it. The older ticket has no replies, so
  // only the policy protects it. Writers are read late: sessions are renewed.
  const retained = [
    { entity: "Ticket", at: route, by: () => agent, edit: { details: "It stopped after the update to version 7." } },
    { entity: "Ticket", at: old, by: () => user, edit: { details: "It also prints blank pages." } },
    { entity: "Reply", at: `/api/reply/${answer}`, by: () => agent, edit: { body: "Which client version do you use?" } },
    { entity: "Note", at: `/api/note/${note}`, by: () => agent, edit: { body: "Known fault in the version 7 beta" } },
    { entity: "Attachment", at: attachment, by: () => user, edit: { label: "Client log, version 7" } },
  ];
  const remove = async (by, target, tag) =>
    desk.send("DELETE", target, { ...(await desk.prepare(by)), ...(tag !== undefined && { "x-semaprax-if-row": tag }) });
  const record = async ({ at: target, by }) => {
    const seen = await expect(200, desk.get(by(), target));
    return { text: seen.text, tag: seen.headers.get("x-semaprax-row"), history: (await expect(200, desk.get(by(), target + "/history"))).text };
  };
  for (const item of retained) {
    const { id: _row, ...value } = (await expect(200, desk.get(item.by(), item.at))).value;
    item.stale = await desk.tag(item.by(), item.at);
    const earlier = await actions(item.by(), item.at);
    await expect(200, desk.put(item.by(), item.at, { ...value, ...item.edit }, item.stale));
    if (item.at === old) {
      // The old schema cannot be replayed as a current ticket. The audit
      // still records both events even though the row route withholds them.
      assert.deepEqual(earlier, []);
      for (const by of [user, lead]) assert.deepEqual(await actions(by, old), []);
      const snapshot = JSON.parse(fs.readFileSync(path.join(at("live"), "state.json"), "utf8"));
      const events = snapshot.audit.trimEnd().split("\n").map(line => JSON.parse(line))
        .filter(event => event.entity === "ticket" && event.id === migrated);
      assert.deepEqual(events.map(event => event.action), ["create", "update"]);
      assert.deepEqual(events[1].changes.details, [value.details, item.edit.details]);
    } else {
      assert.deepEqual(await actions(item.by(), item.at), [...earlier, "update"]);
    }
    item.record = await record(item);
    assert.notEqual(item.record.tag, item.stale);
  }
  // A missing, stale or current guard gives the same refusal, and the published
  // snapshot, which holds rows, history and files, keeps every byte.
  const permanent = async (data) => {
    const state = path.join(data, "state.json"), published = fs.readFileSync(state);
    for (const item of retained) {
      assert.deepEqual(await record(item), item.record, `${item.at}: the record changed`);
      for (const tag of [undefined, item.stale, item.record.tag]) {
        const reply = await expect(403, remove(item.by(), item.at, tag));
        assert.deepEqual(reply.value, { error: `not allowed to delete this ${item.entity}` });
      }
      assert.deepEqual(await record(item), item.record, `${item.at}: a refusal changed the record`);
    }
    assert.deepEqual((await expect(200, desk.get(user, download))).bytes, bytes);
    assert.ok(fs.readFileSync(state).equals(published), "a refused deletion was published");
  };
  await permanent(at("live"));
  await expect(403, remove(lead, route, retained[0].record.tag));
  // An outsider gets the answer for a row that does not exist, even with its tag.
  for (const item of retained) {
    const [, api, entity, number] = item.at.split("/");
    for (const outsider of [rival, peer]) {
      const missing = await expect(404, remove(outsider, `/${api}/${entity}/999999`, item.record.tag));
      const hidden = await expect(404, remove(outsider, item.at, item.record.tag));
      assert.equal(hidden.text, missing.text.replace("999999", number));
    }
  }
  // Contacts declare no such restriction and keep the ordinary guarded path.
  const spare = `/api/contact/${await created(agent, "contact", { tenant: 1, member_id: agentId, name: "Agent One" })}`;
  await expect(428, remove(agent, spare));
  await expect(412, remove(agent, spare, "0".repeat(64)));
  await expect(204, remove(agent, spare, await desk.tag(agent, spare)));
  await expect(404, desk.get(agent, spare));

  // The other workspace saw none of this. Its first event is its own ticket.
  await created(rival, "ticket", ticket(2, rival.id, "Second workspace"));
  const first = await foreign.next();
  assert.equal(first.event, "change");
  assert.equal(first.data.row.tenant, 2);

  // The requester outlives the assignment (#4010). While an agent holds the
  // ticket, neither the requester nor their contact can be deleted.
  const kept = await created(peer, "ticket", ticket(1, peerId, "Keep my request")), keptRoute = `/api/ticket/${kept}`;
  await expect(200, desk.act(agent, kept, "assign", { input_assignee: agentId }));
  const keptTag = await desk.tag(lead, keptRoute);
  const account = `/api/member/${peerId}`, contact = `/api/contact/${contacts.get(peerId)}`;
  const undeletable = async () => {
    for (const target of [account, contact]) {
      const tag = await desk.tag(lead, target);
      await expect(409, desk.send("DELETE", target, { ...(await desk.prepare(lead)), "x-semaprax-if-row": tag }));
      assert.equal(await desk.tag(lead, target), tag, `${target}: the row changed`);
    }
  };
  await undeletable();
  // Nor can the link be moved to somebody else, from either side.
  await expect(400, desk.put(lead, contact, { tenant: 1, member_id: secondId, name: "Peer One" }));
  const current = (await expect(200, desk.get(lead, keptRoute))).value;
  const keptRow = Object.fromEntries(Object.keys(row).map((name) => [name, current[name]]));
  await expect(400, desk.put(lead, keptRoute, { ...keptRow, contact_id: contacts.get(userId) }));
  assert.equal(await desk.tag(lead, keptRoute), keptTag, "a refusal changed the ticket");
  const mine = (await expect(200, desk.get(peer, keptRoute))).value;
  assert.deepEqual([mine.stage, mine.member_id, mine.requester], ["Assigned", agentId, peerId]);
  // Deactivation is the supported removal. The ticket can still be released.
  await expect(200, desk.put(lead, account, member(PEER, 1, "Requester", false)));
  await expect(401, desk.get(peer, keptRoute));
  await expect(200, desk.act(agent, kept, "release"));
  await undeletable();
  await expect(200, desk.put(lead, account, member(PEER, 1, "Requester")));
  peer = await desk.signIn(PEER);
  const released = (await expect(200, desk.get(peer, keptRoute))).value;
  assert.deepEqual([released.stage, released.member_id, released.requester, released.contact_id], ["Open", peerId, 0, contacts.get(peerId)]);
  assert.deepEqual(await actions(peer, keptRoute), ["create", "update", "update"]);
  // Resolution keeps the requester as well.
  await expect(200, desk.act(agent, kept, "assign", { input_assignee: agentId }));
  await expect(200, desk.act(agent, kept, "resolve", { input_resolution: "Answered" }));
  await undeletable();
  assert.equal((await expect(200, desk.get(peer, keptRoute))).value.requester, peerId);
  await expect(200, desk.act(lead, kept, "reopen"));

  // Search, filters, pages and sorting.
  for (let n = 1; n <= 27; n++) await created(user, "ticket", ticket(1, userId, `Batch ${n}`));
  const window = async (query) => (await expect(200, desk.get(lead, "/api/ticket/window?" + query))).value;
  assert.deepEqual([(await window("page=1&q=batch")).total, (await window("page=2&q=batch")).rows.length], [27, 2]);
  assert.deepEqual((await window("page=1&filter.stage=Resolved")).rows.map((found) => found.id), [id]);
  assert.equal((await window("page=1&sort=priority&dir=desc")).rows[0].id, id);
  await expect(400, desk.get(lead, "/api/ticket/window?page=0"));

  // Readdressing (#4213). The new requester reads the current ticket and only
  // the history after the handover. Staff keep every entry. The former
  // requester and the other workspace get the answer for a missing row.
  const PRIVATE = "badge 4471";
  const handed = await created(user, "ticket", ticket(1, userId, `Door refuses ${PRIVATE}`, { details: `My door code is ${PRIVATE}.` }));
  const handedRoute = `/api/ticket/${handed}`, handedViews = [handedRoute, handedRoute + "/history", handedRoute + "/links"];
  const stored = async (by) => {
    const value = (await expect(200, desk.get(by, handedRoute))).value;
    return Object.fromEntries(Object.keys(row).map((name) => [name, value[name]]));
  };
  await expect(200, desk.put(user, handedRoute, { ...(await stored(user)), details: `Still locked out. The code is ${PRIVATE}.` }));
  assert.deepEqual(await actions(user, handedRoute), ["create", "update"]);
  // One edit replaces the requester's contact, the holder and the text.
  await expect(200, desk.put(lead, handedRoute, { ...(await stored(lead)),
    contact_id: contacts.get(peerId), member_id: peerId, subject: "Door refuses a badge", details: "The door refuses a badge." }));
  const received = await expect(200, desk.get(peer, handedRoute));
  assert.deepEqual([received.value.member_id, received.value.contact_id, received.value.subject],
    [peerId, contacts.get(peerId), "Door refuses a badge"]);
  assert.ok(!received.text.includes(PRIVATE));
  // The handover entry names the former requester, so nothing is readable yet.
  assert.deepEqual((await expect(200, desk.get(peer, handedRoute + "/history"))).value, []);
  for (const outsider of [user, rival]) for (const hidden of handedViews) await expect(404, desk.get(outsider, hidden));
  // Later changes are ordinary history for the new requester.
  await expect(200, desk.put(peer, handedRoute, { ...(await stored(peer)), details: "The door refuses my new badge." }));
  await expect(200, desk.act(agent, handed, "assign", { input_assignee: agentId }));
  const handover = async ({ staffed, owner, outsiders }) => {
    const texts = [];
    let full;
    for (const reader of staffed) {
      full = await expect(200, desk.get(reader, handedRoute + "/history"));
      assert.deepEqual(full.value.map((entry) => entry.action), ["create", "update", "update", "update", "update"]);
      assert.ok(full.text.includes(PRIVATE), "staff lost the earlier values");
      texts.push(full.text);
    }
    const shown = await expect(200, desk.get(owner, handedRoute));
    const suffix = await expect(200, desk.get(owner, handedRoute + "/history"));
    assert.deepEqual([shown.value.stage, shown.value.member_id, shown.value.requester], ["Assigned", agentId, peerId]);
    assert.deepEqual(suffix.value, full.value.slice(-2));
    assert.ok(!(shown.text + suffix.text).includes(PRIVATE), "the new requester received an earlier value");
    for (const outsider of outsiders) for (const hidden of handedViews) await expect(404, desk.get(outsider, hidden));
    return [...texts, shown.text, suffix.text];
  };
  const handedOver = await handover({ staffed: [lead, agent], owner: peer, outsiders: [user, rival] });

  // Disabling an account ends its open session at once.
  await expect(200, desk.put(lead, `/api/member/${secondId}`, member(SECOND, 1, "Agent", false)));
  await expect(401, desk.get(second, route));
  screen.close();
  foreign.close();
  await close();

  // ---- restart: sessions survive, pins of the old process do not ----
  await open(app, at("live"), SERVE);
  await expect(401, desk.get(user, route));
  user = await desk.pin(user);
  agent = await desk.pin(agent);
  await permanent(at("live"));
  const before = (await expect(200, desk.get(user, route))).text;
  // The readdressed ticket gives every reader the same bytes from stored data.
  assert.deepEqual(await handover({ staffed: [await desk.pin(lead), agent], owner: await desk.pin(peer),
    outsiders: [user, await desk.pin(rival)] }), handedOver);
  // A backup runs beside the serving writer.
  const saved = hex(succeed(app, ["--data", at("live"), "--backup-to", at("backup")]), "sha256");
  await close();
  assert.notEqual(offline(app, ["--restore-from", at("backup"), "--expect-sha256", "0".repeat(64), "--data", at("bad")]).status, 0);
  succeed(app, ["--restore-from", at("backup"), "--expect-sha256", saved, "--data", at("restored")]);
  await open(app, at("restored"), SERVE);
  await expect(401, desk.get(user, route));
  user = await desk.signIn(USER);
  agent = await desk.signIn(AGENT);
  assert.equal((await expect(200, desk.get(user, route))).text, before);
  await permanent(at("restored"));
  await close();

  // ---- rollback: the first release opens its own snapshot again ----
  succeed(v1, ["--restore-from", at("v1-backup"), "--expect-sha256", rollback, "--data", at("rolled-back")]);
  await open(v1, at("rolled-back"), GUARDS);
  user = await desk.signIn(USER);
  const rows = (await expect(200, desk.get(user, "/api/ticket"))).value;
  assert.deepEqual(rows.map((kept) => [kept.id, kept.subject, "priority" in kept]), [[migrated, "Printer offline", false]]);
  await close();
  console.log(`support-desk-ok requests=${requests} elapsed_ms=${Math.round(performance.now() - began)}`);
} finally {
  await close();
  fs.rmSync(root, { recursive: true, force: true });
}
