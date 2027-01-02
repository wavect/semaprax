// Offline assignment scenario, called by workload.mjs with its running
// loopback server. Replies marked "scripted" do not come from that server.
import assert from "node:assert/strict";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { openAssignments } from "./test-assignments.mjs";

export async function assignmentWorkload(context) {
  const { functions, root, fileStorage, request, expect, create, open, signIn, transport, revoke, address, stop, start, people, pump, meter } = context;
  const { north, south, ana, cy } = people;
  const tablet = await create(north, "device", { label: "Ana offline tablet", member_id: ana.id });
  const southTablet = await create(south, "device", { label: "Cy offline tablet", member_id: cy.id });
  const valve = await create(south, "assignment", { title: "South valve" });

  const pathOf = device => join(root, "assignments-" + device + ".json");
  const identity = (worker, device) => ({ device: BigInt(device), member: BigInt(worker.id), team: BigInt(worker.team) });
  const load = (worker, device, storage = fileStorage(pathOf(device))) =>
    openAssignments(functions, storage, identity(worker, device));
  const fetchAs = (worker, device) => async () => {
    const session = await request("GET", "session", worker);
    if (session.status !== 200) return { status: session.status };
    const own = await request("GET", "device/" + device, worker);
    if (own.status !== 200 && own.status !== 404) return { status: own.status };
    const list = await request("GET", "assignment", worker);
    if (list.status !== 200) return { status: list.status };
    if (!Array.isArray(list.value) || list.value.length > 32) return { status: 422 };
    return {
      status: 200,
      session: { member: BigInt(session.value.id), team: BigInt(session.value.team) },
      device: own.status === 200 ? { id: BigInt(own.value.id), member: BigInt(own.value.member_id), team: BigInt(own.value.team) } : null,
      rows: list.value.map(row => ({ assignment: BigInt(row.id), team: BigInt(row.team), title: row.title })),
    };
  };
  const labels = cache => cache.list().map(row => [Number(row.assignment), row.title]);
  const note = (assignment, reading) => ({ assignment: BigInt(assignment), reading, condition: 1n });
  const path = pathOf(tablet), outboxPath = join(root, "device-" + tablet + ".json");
  const bytes = () => readFileSync(path, "utf8"), queued = () => readFileSync(outboxPath, "utf8");
  const online = fetchAs(ana, tablet);

  // Nothing can be captured before the first authorized fetch.
  let outbox = open(ana, tablet), cache = load(ana, tablet);
  assert.equal(cache.access(), "never");
  assert.equal(cache.capture(outbox, note(meter, 1n)), "not-assigned");
  assert.equal(existsSync(outboxPath), false);
  assert.equal(await cache.refresh(online), "updated");
  const initial = [[pump, "Inspect pump"], [meter, "Read meter"]];
  assert.deepEqual(labels(cache), initial);

  // The server is down. Both records are reopened from disk and the worker
  // picks an assignment by its stored label.
  const base = address();
  await stop();
  const offline = async () => { await fetch(base + "session", { signal: AbortSignal.timeout(10000) }); return { status: 200 }; };
  await assert.rejects(offline());
  const fetched = bytes();
  outbox = open(ana, tablet);
  cache = load(ana, tablet);
  assert.deepEqual(labels(cache), initial);
  const chosen = cache.list().find(row => row.title === "Read meter");
  assert.equal(cache.capture(outbox, note(chosen.assignment, 401n)), "stored");
  assert.equal(cache.capture(outbox, note(valve, 1n)), "not-assigned");
  const otherStore = { text: null, read() { return this.text; }, write(text) { this.text = text; } };
  const otherOutbox = open(ana, tablet + 999, otherStore);
  assert.equal(cache.capture(otherOutbox, note(meter, 1n)), "not-assigned");
  assert.equal(otherStore.text, null);
  assert.equal(await cache.refresh(offline), "retry");
  assert.equal(bytes(), fetched);
  const unsent = queued();
  await start();

  // An interrupted replacement keeps the previous snapshot. A completed one
  // adds the new label. Neither touches the unsent reading.
  const added = await create(north, "assignment", { title: "Check gate" });
  const interrupted = load(ana, tablet, fileStorage(path, () => { throw new Error("power lost"); }));
  await assert.rejects(interrupted.refresh(online), /power lost/);
  assert.deepEqual(labels(interrupted), initial);
  assert.equal(bytes(), fetched);
  cache = load(ana, tablet);
  assert.deepEqual(labels(cache), initial);
  assert.equal(await cache.refresh(online), "updated");
  const current = [...initial, [added, "Check gate"]];
  assert.deepEqual(labels(cache), current);
  assert.equal(queued(), unsent);
  assert.deepEqual(open(ana, tablet).pending().map(item => item.reading), [401n]);

  // Scripted: a reply that arrives after a newer refresh is dropped.
  let release;
  const late = cache.refresh(() => new Promise(resolve => { release = resolve; }));
  const earlier = await online();
  assert.equal(await cache.refresh(online), "updated");
  const newest = bytes();
  release({ ...earlier, rows: [] });
  assert.equal(await late, "stale");
  assert.equal(bytes(), newest);
  // A second hold also supersedes an older successful request, even though
  // the persisted held state itself need not change.
  assert.equal(await cache.refresh(async () => ({ status: 401 })), "held");
  let releaseHeld;
  const oldHeld = cache.refresh(() => new Promise(resolve => { releaseHeld = resolve; }));
  assert.equal(await cache.refresh(async () => ({ status: 401 })), "held");
  releaseHeld(earlier);
  assert.equal(await oldHeld, "stale");
  assert.deepEqual(labels(cache), []);
  assert.equal(await cache.refresh(online), "updated");
  const restored = bytes();

  // Scripted: independent handles share one record, as two tabs do. A hold or
  // replacement stored by one handle outranks a success the other waits for.
  // A repeated hold leaves identical bytes, so only the browser run covers it.
  const renamed = { ...earlier, rows: earlier.rows.filter(row => row.assignment === BigInt(meter)).map(row => ({ ...row, title: "Read new meter" })) };
  const sharedMemory = () => {
    const store = { text: null, read() { return this.text; }, write(text) { this.text = text; } };
    return () => store;
  };
  const sharedFile = name => () => fileStorage(join(root, name + ".json"));
  await Promise.all([
    ["held", { status: 401 }, "held", []],
    ["replaced", renamed, "ready", [[meter, "Read new meter"]]],
  ].flatMap(([name, newer, access, expected]) => [
    [sharedMemory(), sharedMemory()],
    [sharedFile("shared-assignments-" + name), sharedFile("shared-outbox-" + name)],
  ].map(async ([record, queue]) => {
    assert.equal(await load(ana, tablet, record()).refresh(async () => earlier), "updated");
    const slow = load(ana, tablet, record()), rival = load(ana, tablet, record());
    const slowOutbox = open(ana, tablet, queue());
    assert.equal(slow.capture(slowOutbox, note(meter, 501n)), "stored");
    const began = Promise.withResolvers(), reply = Promise.withResolvers();
    const delayed = slow.refresh(() => { began.resolve(); return reply.promise; });
    await began.promise;
    assert.equal(await rival.refresh(async () => newer), access === "held" ? "held" : "updated");
    const snapshot = record().read(), pending = queue().read();
    const unchanged = () => {
      assert.deepEqual(labels(slow), []);
      assert.equal(slow.capture(slowOutbox, note(meter, 502n)), "not-assigned");
      assert.equal(record().read(), snapshot);
      assert.equal(queue().read(), pending);
    };
    unchanged();
    reply.resolve(earlier);
    assert.equal(await delayed, "stale");
    unchanged();
    const reloaded = load(ana, tablet, record());
    assert.equal(reloaded.access(), access);
    assert.deepEqual(labels(reloaded), expected);
    assert.deepEqual(open(ana, tablet, queue()).pending().map(item => item.reading), [501n]);
  })));

  // Another team's session cannot refresh, open or capture through this record.
  assert.equal(await cache.refresh(fetchAs(cy, tablet)), "refused");
  assert.throws(() => load(cy, southTablet, fileStorage(path)), /another worker/);
  const southCache = load(cy, southTablet), southOutbox = open(cy, southTablet);
  assert.equal(await southCache.refresh(fetchAs(cy, southTablet)), "updated");
  assert.deepEqual(labels(southCache), [[valve, "South valve"]]);
  assert.equal(southCache.capture(southOutbox, note(meter, 1n)), "not-assigned");
  // Scripted: a faulty reply that mixes in a real row from the other team.
  const foreign = (await fetchAs(cy, southTablet)()).rows;
  assert.equal(await cache.refresh(async () => ({ ...earlier, rows: [...earlier.rows, ...foreign] })), "refused");
  assert.equal(bytes(), restored);

  // One oversized label refuses the whole replacement instead of truncating.
  const southBytes = readFileSync(pathOf(southTablet), "utf8");
  await create(south, "assignment", { title: "x".repeat(121) });
  assert.equal(await southCache.refresh(fetchAs(cy, southTablet)), "refused");
  assert.equal(readFileSync(pathOf(southTablet), "utf8"), southBytes);
  assert.deepEqual(labels(southCache), [[valve, "South valve"]]);

  // Scripted: the row bound, and a device the server no longer shows.
  const memory = { text: null, read() { return this.text; }, write(text) { this.text = text; } };
  const bounded = load(ana, tablet, memory);
  const many = count => async () => ({ ...earlier,
    rows: Array.from({ length: count }, (_, index) => ({ assignment: BigInt(index + 1), team: 1n, title: "Synthetic " + index })) });
  assert.equal(await bounded.refresh(many(32)), "updated");
  const full = memory.text;
  assert.equal(await bounded.refresh(many(33)), "refused");
  assert.equal(memory.text, full);
  assert.equal(await bounded.refresh(async () => ({ ...earlier, rows: [{ assignment: 1n, team: 1n, title: "x".repeat(100000) }] })), "refused");
  assert.equal(memory.text, full);
  assert.equal(await bounded.refresh(async () => ({ ...earlier, rows: [{ assignment: 1n, team: 1n, title: "\ud800" }] })), "refused");
  assert.equal(memory.text, full);
  assert.throws(() => load(ana, tablet, { read: () => "x".repeat(65537), write: () => {} }), /too large/);
  assert.equal(load(ana, tablet, memory).list().length, 32);
  assert.equal(await bounded.refresh(async () => ({ ...earlier, device: null })), "held");
  assert.deepEqual(load(ana, tablet, memory).list(), []);

  // Revocation is learned on contact. It blocks capture and keeps the reading.
  outbox = open(ana, tablet);
  await revoke(false);
  assert.equal(await cache.refresh(online), "held");
  cache = load(ana, tablet);
  assert.equal(cache.access(), "held");
  assert.deepEqual(labels(cache), []);
  assert.equal(cache.capture(outbox, note(meter, 2n)), "not-assigned");
  assert.equal(queued(), unsent);
  await revoke(true);
  ana.cookie = await signIn("ana@example.test");
  assert.equal(await cache.refresh(online), "updated");
  assert.deepEqual(labels(cache), current);
  assert.equal(await outbox.sync(transport(ana, tablet)), "synced");
  const mine = async () => (await expect(200, "GET", "observation?filter.device_id=" + tablet, north))
    .map(row => [row.assignment_id, row.reading]);
  assert.deepEqual(await mine(), [[meter, 401]]);

  // The device cannot know about a deletion while offline. The server refuses
  // the reading, the device keeps it, and the next refresh drops the label.
  assert.equal(cache.capture(outbox, note(added, 402n)), "stored");
  await expect(204, "DELETE", "assignment/" + added, north);
  assert.equal(await outbox.sync(transport(ana, tablet)), "review");
  const held = queued();
  assert.equal(await cache.refresh(online), "updated");
  assert.deepEqual(labels(cache), initial);
  assert.equal(cache.capture(outbox, note(added, 403n)), "not-assigned");
  assert.equal(queued(), held);
  assert.deepEqual(open(ana, tablet).pending().map(item => item.reading), [402n]);
  assert.deepEqual(await mine(), [[meter, 401]]);

  // A refused reading no longer blocks the ones behind it. After a restart the
  // refusal must be seen again before the worker can move or change the entry.
  const link = transport(ana, tablet);
  const waiting = (device = open(ana, tablet)) => device.pending()
    .map(item => [item.sequence, item.assignment, item.reading, item.condition].map(Number));
  const delivered = async () => (await mine()).sort((a, b) => a[1] - b[1]);
  outbox = open(ana, tablet);
  assert.equal(cache.capture(outbox, note(meter, 404n)), "stored");
  assert.deepEqual(waiting(), [[1, added, 402, 1], [2, meter, 404, 1]]);
  const stuck = queued();
  const choices = (device, via) => [() => device.defer(1n, via), () => cache.reassign(device, 1n, BigInt(meter), via)];
  for (const choose of choices(outbox, link)) assert.equal(await choose(), "review");
  assert.equal(await outbox.sync(link), "review");

  // Scripted: without a completed read that finds no row, nothing changes.
  for (const [status, expected] of [[0, "retry"], [401, "sign-in"], [403, "review"], [503, "retry"]]) {
    for (const choose of choices(outbox, { lookup: async () => ({ status, row: null }) })) assert.equal(await choose(), expected, "lookup " + status);
  }
  const different = { lookup: async () => ({ status: 200, row: { assignment: BigInt(added), reading: 499n, condition: 1n } }) };
  for (const choose of choices(outbox, different)) assert.equal(await choose(), "conflict");
  assert.equal(await outbox.defer(2n, link), "stale");
  for (const target of [valve, added]) assert.equal(await cache.reassign(outbox, 1n, BigInt(target), link), "not-assigned");
  assert.equal(queued(), stuck);

  // An interrupted write keeps every stored byte for either choice.
  const failing = open(ana, tablet, fileStorage(outboxPath, () => { throw new Error("power lost"); }));
  assert.equal(await failing.sync(link), "review");
  for (const choose of choices(failing, link)) await assert.rejects(choose(), /power lost/);
  assert.equal(queued(), stuck);

  // Deferring moves the reading behind the other one, which then gets through.
  assert.equal(await outbox.defer(1n, link), "deferred");
  assert.equal(await outbox.defer(1n, link), "stale");
  assert.deepEqual(waiting(), [[2, meter, 404, 1], [3, added, 402, 1]]);
  outbox = open(ana, tablet);
  assert.equal(await outbox.sync(link), "review");
  assert.deepEqual(await delivered(), [[meter, 401], [meter, 404]]);
  const alone = queued();
  assert.equal(await outbox.defer(3n, link), "only");

  // The supervisor replaces the assignment. It can be chosen only after a
  // refresh, and not when a hold arrives while the server is being read.
  const gate = await create(north, "assignment", { title: "Check gate" });
  assert.equal(await cache.reassign(outbox, 3n, BigInt(gate), link), "not-assigned");
  assert.equal(await cache.refresh(online), "updated");
  let answer;
  const overtaken = cache.reassign(outbox, 3n, BigInt(gate), { lookup: () => new Promise(resolve => { answer = resolve; }) });
  assert.equal(await cache.refresh(async () => ({ status: 401 })), "held");
  answer({ status: 200, row: null });
  assert.equal(await overtaken, "not-assigned");
  assert.equal(queued(), alone);
  assert.equal(await cache.refresh(online), "updated");

  // Scripted: a retry of the old content is still under way when the worker
  // reassigns the reading. Its late 201 must not acknowledge the new content.
  const racedStore = { text: alone, read() { return this.text; }, write(text) { this.text = text; } };
  const raced = open(ana, tablet, racedStore);
  assert.equal(await raced.sync(link), "review");
  let confirm;
  const slowRetry = raced.sync({ submit: () => new Promise(resolve => { confirm = resolve; }) });
  assert.equal(await cache.reassign(raced, 3n, BigInt(gate), link), "reassigned");
  const reassigned = racedStore.text;
  confirm(201);
  assert.equal(await slowRetry, "stale");
  assert.equal(racedStore.text, reassigned);
  assert.deepEqual(waiting(raced), [[3, gate, 402, 1]]);

  // The reading and condition move to the new assignment under the same
  // number, and a lost reply afterwards still delivers them once.
  assert.equal(await cache.reassign(outbox, 3n, BigInt(gate), link), "reassigned");
  assert.deepEqual(waiting(), [[3, gate, 402, 1]]);
  outbox = open(ana, tablet);
  assert.equal(await outbox.sync(transport(ana, tablet, { loseReplies: 1 })), "retry");
  assert.deepEqual(waiting(), [[3, gate, 402, 1]]);
  assert.equal(await open(ana, tablet).sync(link), "synced");
  assert.deepEqual(waiting(), []);
  assert.deepEqual(await delivered(), [[meter, 401], [gate, 402], [meter, 404]]);

  // Accidental damage to a label is refused and left for recovery.
  const good = bytes(), damaged = good.replace("Read meter", "Read motor");
  assert.notEqual(damaged, good);
  writeFileSync(path, damaged);
  assert.throws(() => load(ana, tablet), /seal mismatch/);
  assert.equal(bytes(), damaged);
  writeFileSync(path, good);
  assert.deepEqual(labels(load(ana, tablet)), [...initial, [gate, "Check gate"]]);
}
