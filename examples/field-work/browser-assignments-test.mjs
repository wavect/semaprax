// Offline assignment scenario for the opt-in browser regression. The caller
// supplies a page in Ana's signed-in Chromium context, the generated loopback
// server, the generated Wasm rules and an empty outbox whose three earlier
// entries are already on the server.
//
// Workload: two team assignments and one new reading, 82, as sequence 3.
// The interrupted write is synthetic. The page needs a connection
// to load, so every reload happens online. This covers neither a packaged
// offline client nor a physical device, browser restart or power loss.
//
// Two tabs: openPeer() resolves to another page of the same context with the
// queue already open. While 82 is still queued, the tabs race refreshes whose
// /api/assignment replies are held by the driver after the server answered.
// A reply that arrives after another tab stored a hold or a newer snapshot
// must return "stale", change no stored byte, and leave that tab without
// titles or captures until it is reloaded.
//
// Offline: a refresh returns "retry" in every tab and changes nothing. The
// saved titles stay usable for capture. A tab cannot learn of a revocation or
// a newer server list until it is online again, and tabs coordinate only
// within one browser profile on one device.
//
// This file drives and asserts only. Every decision comes from fieldwork.* rules.
import assert from "node:assert/strict";

export async function assignmentScenario({ page, context, reload, call, record, stored, meter, activate, signIn, openPeer }) {
  const snapshot = () => page.evaluate(() => localStorage.getItem("assignments"));
  const versions = rows => rows.map(row => [row.sequence, row.reading]);
  const earlier = [[0, 85], [1, 81], [2, 80]], unsent = [[3, 82]];

  // page.evaluate has no timeout of its own, so every two-tab wait is bounded here.
  const within = (promise, what, ms = 15_000) => {
    let timer;
    const limit = new Promise((_, fail) => { timer = setTimeout(() => fail(new Error("timed out: " + what)), ms); });
    return Promise.race([promise, limit]).finally(() => clearTimeout(timer));
  };
  // The outcome is awaited later; an early refusal must still reach that await.
  const started = promise => { promise.catch(() => {}); return promise; };
  const on = (tab, name, ...args) => tab.evaluate(([name, args]) => globalThis.queue[name](...args), [name, args]);
  const exclusive = tab => tab.evaluate(async () =>
    (await navigator.locks.query()).held.filter(lock => lock.mode === "exclusive").map(lock => lock.name));

  // Holds one tab's assignment list reply. The server answers first, so the
  // held reply is a real success from before whatever the other tab does.
  // It must be released within the page's 10 second fetch limit.
  const listPath = url => url.pathname === "/api/assignment", delays = [];
  const delay = async (tab, finish = "fulfill") => {
    let release, reached;
    const gate = new Promise(ok => { release = ok; }), arrived = new Promise(ok => { reached = ok; });
    const handler = async route => {
      if (route.request().method() !== "GET") return route.fallback();
      try {
        const response = await route.fetch();
        reached(response.status());
        await gate;
        await (finish === "abort" ? route.abort() : route.fulfill({ response }));
      } catch {
        reached(0);
        await route.abort().catch(() => {});
      }
    };
    await tab.route(listPath, handler);
    const entry = { arrived, release, remove: () => { release(); return tab.unroute(listPath, handler).catch(() => {}); } };
    delays.push(entry);
    return entry;
  };
  // A new refresh needs a tab that loaded the current bytes, so peers are reopened.
  const peers = [];
  const fresh = async () => {
    await peers.at(-1)?.close();
    const tab = await within(openPeer(), "peer tab");
    peers.push(tab);
    return tab;
  };

  try {
    await reload();
    const before = await stored();
    assert.deepEqual(versions(before), earlier);
    assert.deepEqual(await call("waiting"), []);

    // Nothing can be captured before the first authorized fetch.
    const empty = await record();
    assert.equal(await snapshot(), null);
    assert.deepEqual(await call("list"), []);
    assert.equal(await call("captureAssignment", meter, 82), "not-assigned");
    assert.equal(await record(), empty);

    // The server returns only the assignments of Ana's team.
    assert.equal(await call("refresh"), "updated");
    const visible = await call("list"), fetched = await snapshot();
    assert.deepEqual(visible.map(([, title]) => title), ["Inspect pump", "Read meter"]);

    // Another identity cannot open the saved snapshot or change either record.
    await reload();
    await assert.rejects(call("mismatch"), /another worker or device/);
    assert.equal(await snapshot(), fetched);
    assert.equal(await record(), empty);

    // Offline, the worker picks an assignment by its saved title.
    await context.setOffline(true);
    assert.equal(await call("refresh"), "retry");
    assert.equal(await snapshot(), fetched);
    const offline = await call("list");
    assert.deepEqual(offline, visible);
    const [chosen] = offline.find(([, title]) => title === "Read meter");
    assert.equal(chosen, meter);
    const absent = Math.max(...offline.map(([id]) => id)) + 1;
    assert.equal(await call("captureAssignment", absent, 82), "not-assigned");
    assert.equal(await record(), empty);
    assert.equal(await call("captureAssignment", chosen, 82), "stored");
    assert.deepEqual(await call("waiting"), unsent);
    const queued = await record();
    assert.notEqual(queued, empty);
    await context.setOffline(false);

    const keepsReading = async () => {
      assert.equal(await record(), queued);
      assert.deepEqual(await call("waiting"), unsent);
      assert.deepEqual(await stored(), before);
    };
    await reload();
    await keepsReading();

    // A successful refresh always changes the record, so equal bytes show that
    // the interrupted one replaced nothing.
    await call("interrupt");
    await assert.rejects(call("refresh"), /interrupted write/);
    assert.equal(await snapshot(), fetched);
    assert.deepEqual(await call("list"), visible);
    await reload();
    assert.equal(await snapshot(), fetched);
    assert.deepEqual(await call("list"), visible);
    await keepsReading();

    // A real account change on the loopback server ends the worker session.
    await activate(false);
    const refusal = page.waitForResponse(r => new URL(r.url()).pathname === "/api/session");
    assert.equal(await call("refresh"), "held");
    assert.equal((await refusal).status(), 401);
    const held = await snapshot();
    assert.notEqual(held, fetched);
    const refusesCapture = async () => {
      assert.deepEqual(await call("list"), []);
      assert.equal(await call("captureAssignment", meter, 83), "not-assigned");
      assert.equal(await snapshot(), held);
      await keepsReading();
    };
    await refusesCapture();
    await reload();
    await refusesCapture();

    // Reactivation alone must not release the stored hold.
    await activate(true);
    await signIn();
    await reload();
    await refusesCapture();

    // An authorized refresh restores the titles and leaves the queue alone.
    assert.equal(await call("refresh"), "updated");
    assert.deepEqual(await call("list"), visible);
    await keepsReading();

    // Two tabs share the stored snapshot. 82 stays queued throughout.
    const ready = await snapshot();
    let peer = await fresh();
    const tabs = () => [["first tab", page], ["second tab", peer]];
    // A tab that may not capture shows no titles and leaves both records alone.
    const refuses = async (tab, bytes, what) => {
      assert.deepEqual(await within(on(tab, "list"), what + " list"), [], what);
      assert.equal(await within(on(tab, "captureAssignment", meter, 83), what + " capture"), "not-assigned", what);
      assert.equal(await snapshot(), bytes, what);
      await keepsReading();
    };
    for (const [name, tab] of tabs()) assert.deepEqual(await on(tab, "list"), visible, name);

    // Offline, neither tab can refresh. Both keep the saved titles.
    await context.setOffline(true);
    for (const [name, tab] of tabs()) assert.equal(await within(on(tab, "refresh"), name + " offline refresh"), "retry", name);
    await context.setOffline(false);
    assert.equal(await snapshot(), ready);
    for (const [name, tab] of tabs()) assert.deepEqual(await on(tab, "list"), visible, name);
    await keepsReading();

    // A reply cancelled in flight is a retry and replaces nothing.
    const cut = await delay(page, "abort");
    const cancelled = started(call("refresh"));
    assert.equal(await within(cut.arrived, "cancelled list request"), 200);
    cut.release();
    assert.equal(await within(cancelled, "cancelled refresh"), "retry");
    await cut.remove();
    assert.equal(await snapshot(), ready);
    for (const [name, tab] of tabs()) assert.deepEqual(await on(tab, "list"), visible, name);
    await keepsReading();

    // The first tab's list succeeds and its reply is held. No exclusive lock
    // spans that wait, so the second tab can store a hold when the account
    // is revoked. The late success must not supersede the hold.
    const slow = await delay(page);
    const late = started(call("refresh"));
    assert.equal(await within(slow.arrived, "delayed list request"), 200);
    assert.deepEqual(await within(exclusive(peer), "lock query"), []);
    await activate(false);
    assert.equal(await within(on(peer, "refresh"), "revoked refresh"), "held");
    const hold = await snapshot();
    assert.notEqual(hold, ready);
    slow.release();
    assert.equal(await within(late, "delayed refresh after a hold"), "stale");
    await slow.remove();
    await refuses(page, hold, "stale first tab");
    await refuses(peer, hold, "held second tab");

    // The hold survives a reload, and holding again stores the same bytes.
    await reload();
    await refuses(page, hold, "reloaded first tab");
    assert.equal(await within(call("refresh"), "repeated hold"), "held");
    await refuses(page, hold, "first tab held twice");

    // Reactivation releases nothing, and a later revocation holds the same bytes.
    await activate(true);
    await signIn();
    await reload();
    peer = await fresh();
    await refuses(page, hold, "reactivated first tab");
    await refuses(peer, hold, "reactivated second tab");
    // A byte comparison alone cannot distinguish this second revocation.
    const reactivated = await delay(page);
    const resuming = started(call("refresh"));
    assert.equal(await within(reactivated.arrived, "delayed reactivation"), 200);
    await activate(false);
    assert.equal(await within(on(peer, "refresh"), "second revocation"), "held");
    assert.equal(await snapshot(), hold);
    reactivated.release();
    assert.equal(await within(resuming, "previous authority after second hold"), "stale");
    await reactivated.remove();
    await refuses(peer, hold, "second tab held again");
    await reload();
    await refuses(page, hold, "first tab after the second revocation");

    // Recovery needs an authorized read. A tab that loaded the hold stays closed.
    await activate(true);
    await signIn();
    await reload();
    peer = await fresh();
    assert.equal(await within(call("refresh"), "recovery refresh"), "updated");
    const recovered = await snapshot();
    assert.notEqual(recovered, hold);
    assert.deepEqual(await call("list"), visible);
    await refuses(peer, recovered, "second tab that loaded the hold");
    await keepsReading();

    // Both replies are held independently. The tab released first publishes,
    // and the other tab's delayed success must not replace the newer snapshot.
    peer = await fresh();
    assert.deepEqual(await on(peer, "list"), visible);
    const losing = await delay(page), winning = await delay(peer);
    const loser = started(call("refresh"));
    assert.equal(await within(losing.arrived, "first delayed list request"), 200);
    const winner = started(on(peer, "refresh"));
    assert.equal(await within(winning.arrived, "second delayed list request"), 200);
    assert.deepEqual(await within(exclusive(peer), "lock query"), []);
    assert.equal(await snapshot(), recovered);
    winning.release();
    assert.equal(await within(winner, "newer refresh"), "updated");
    await winning.remove();
    const newer = await snapshot();
    assert.notEqual(newer, recovered);
    losing.release();
    assert.equal(await within(loser, "delayed refresh after an update"), "stale");
    await losing.remove();
    await refuses(page, newer, "stale first tab after an update");
    assert.deepEqual(await on(peer, "list"), visible);

    // An explicit reload shows the titles again. A tab left on older bytes
    // without any refresh of its own is refused in the same way.
    await reload();
    assert.deepEqual(await call("list"), visible);
    assert.equal(await within(call("refresh"), "newest refresh"), "updated");
    const newest = await snapshot();
    assert.notEqual(newest, newer);
    await refuses(peer, newest, "second tab on older bytes");
    peer = await fresh();
    assert.deepEqual(await on(peer, "list"), visible);
    await peer.close();
    assert.deepEqual(await call("list"), visible);
    await keepsReading();

    // The reading survives a failed sync and is sent once after reconnecting.
    await context.setOffline(true);
    assert.equal(await call("sync"), "retry");
    await keepsReading();
    await context.setOffline(false);
    assert.equal(await call("sync"), "synced");
    await reload();
    assert.deepEqual(await call("waiting"), []);
    assert.deepEqual(await call("list"), visible);
    const after = await stored();
    assert.deepEqual(versions(after), [...earlier, ...unsent]);
    assert.deepEqual(after.slice(0, before.length), before);
    assert.equal(after.at(-1).assignment_id, meter);
  } finally {
    for (const entry of delays) await entry.remove();
    for (const tab of peers) await tab.close().catch(() => {});
    await context.setOffline(false);
  }
}
